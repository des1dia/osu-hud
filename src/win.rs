//! Everything that depends on Windows. Elsewhere: stubs for the demo and tests.
/// What the running launcher is asked to do.
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Call {
    /// The program was started again, with these arguments.
    Args(Vec<String>),
    /// From the icon in the tray.
    Show,
    /// A click on a notification.
    Note,
    Exit,
    /// The same, and the overlay and the process that waits for osu! too.
    All,
}
#[cfg(windows)]
mod imp {
    use anyhow::Result;
    use std::{ffi::OsStr, os::windows::ffi::OsStrExt, path::PathBuf};
    use windows::{
        Win32::{
            Foundation::*,
            Security::Cryptography::*,
            System::{Diagnostics::{Debug::ReadProcessMemory, ToolHelp::*}, Memory::*, Threading::*},
            UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
        },
        core::{PCWSTR, w},
    };
    fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
        s.as_ref().encode_wide().chain([0]).collect()
    }
    pub fn open(target: impl AsRef<OsStr>) {
        let t = wide(target);
        unsafe { ShellExecuteW(None, w!("open"), PCWSTR(t.as_ptr()), None, None, SW_SHOWNORMAL) };
    }
    pub fn zone() -> i64 {
        use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
        static Z: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
        *Z.get_or_init(|| {
            let mut t = TIME_ZONE_INFORMATION::default();
            let k = unsafe { GetTimeZoneInformation(&mut t) };
            -60 * (t.Bias + if k == 2 { t.DaylightBias } else { t.StandardBias }) as i64
        })
    }
    pub fn downloads() -> Option<PathBuf> {
        known(&FOLDERID_Downloads)
    }
    pub fn videos() -> Option<PathBuf> {
        known(&FOLDERID_Videos)
    }
    pub fn reveal(f: &std::path::Path) {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", f.display())).spawn();
    }
    fn known(id: &windows::core::GUID) -> Option<PathBuf> {
        unsafe {
            let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
            let s = p.to_string().ok();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
            s.map(PathBuf::from)
        }
    }
    fn crypt(data: &[u8], enc: bool) -> Result<Vec<u8>> {
        let i = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut o = CRYPT_INTEGER_BLOB::default();
        unsafe {
            if enc { CryptProtectData(&i, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut o)? } else { CryptUnprotectData(&i, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut o)? }
            let v = std::slice::from_raw_parts(o.pbData, o.cbData as usize).to_vec();
            let _ = LocalFree(Some(HLOCAL(o.pbData as _)));
            Ok(v)
        }
    }
    pub fn protect(b: &[u8]) -> Result<Vec<u8>> {
        crypt(b, true)
    }
    pub fn unprotect(b: &[u8]) -> Option<Vec<u8>> {
        crypt(b, false).ok()
    }
    fn processes(names: &[&str]) -> Vec<u32> {
        let mut out = vec![];
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
            let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut ok = Process32FirstW(snap, &mut e).is_ok();
            while ok {
                let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
                let exe = String::from_utf16_lossy(&e.szExeFile[..n]);
                if names.iter().any(|n| exe.eq_ignore_ascii_case(n)) {
                    out.push(e.th32ProcessID);
                }
                ok = Process32NextW(snap, &mut e).is_ok();
            }
            let _ = CloseHandle(snap);
        }
        out
    }
    /// Is OBS open? Only the name of the process is looked at.
    pub fn recorder() -> bool {
        !processes(&["obs64.exe", "obs32.exe", "Streamlabs Desktop.exe", "Streamlabs OBS.exe"]).is_empty()
    }
    /// The running osu!stable. A process that has ended stays in the Windows list while anyone holds a handle to it, and lazer has the same exe name: both are skipped.
    pub fn find_osu() -> Option<u32> {
        processes(&["osu!.exe"]).into_iter().find(|id| match Process::open(*id) {
            Ok(p) => p.alive() && !p.path().is_some_and(|p| p.with_file_name("osu.Game.dll").exists()),
            // No access: osu! runs as administrator. It is there.
            Err(e) => e.downcast_ref::<windows::core::Error>().is_some_and(|e| e.code() == E_ACCESSDENIED),
        })
    }
    /// A hidden window counts too: the boss key of osu! hides the game into the tray.
    pub fn has_window(pid: u32) -> bool {
        find_window(pid, true).is_some()
    }
    /// Ends the program at once. A normal exit runs the cleanup code of video and sound drivers, and that code sometimes waits forever.
    pub fn exit() -> ! {
        close_port();
        unsafe {
            let _ = TerminateProcess(GetCurrentProcess(), 0);
        }
        std::process::exit(0)
    }
    pub struct Process {
        pub id: u32,
        h: HANDLE,
    }
    unsafe impl Send for Process {}
    impl Process {
        pub fn open(id: u32) -> Result<Self> {
            let h = unsafe { OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_INFORMATION | PROCESS_SYNCHRONIZE, false, id)? };
            Ok(Self { id, h })
        }
        pub fn alive(&self) -> bool {
            unsafe { WaitForSingleObject(self.h, 0) == WAIT_TIMEOUT }
        }
        /// Seconds since the start.
        fn age(&self) -> Option<f64> {
            let mut t = [FILETIME::default(); 4];
            let [a, b, c, d] = &mut t;
            unsafe { GetProcessTimes(self.h, a, b, c, d).ok()? };
            let now = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
            let n = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
            Some(n(now).saturating_sub(n(t[0])) as f64 / 1e7)
        }
        pub fn path(&self) -> Option<PathBuf> {
            let (mut b, mut n) = ([0u16; 1024], 1024);
            unsafe { QueryFullProcessImageNameW(self.h, PROCESS_NAME_WIN32, windows::core::PWSTR(b.as_mut_ptr()), &mut n).ok()? };
            Some(String::from_utf16_lossy(&b[..n as usize]).into())
        }
    }
    impl Drop for Process {
        fn drop(&mut self) {
            unsafe { let _ = CloseHandle(self.h); }
        }
    }
    impl crate::mem::Memory for Process {
        fn read(&self, a: u32, b: &mut [u8]) -> bool {
            unsafe { ReadProcessMemory(self.h, a as usize as _, b.as_mut_ptr() as _, b.len(), None).is_ok() }
        }
        fn regions(&self, code: bool) -> Vec<(u32, usize)> {
            let (mut a, mut out) = (0usize, vec![]);
            let want = if code { PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_READ } else { PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_READ | PAGE_READWRITE };
            let mut i = MEMORY_BASIC_INFORMATION::default();
            // osu!stable is 32-bit: everything lies below 4 GB.
            while a < 0xffff_0000 && unsafe { VirtualQueryEx(self.h, Some(a as _), &mut i, size_of_val(&i)) } != 0 {
                if i.State == MEM_COMMIT && i.Protect.0 & want.0 != 0 && i.Protect.0 & PAGE_GUARD.0 == 0 {
                    out.push((i.BaseAddress as usize as u32, i.RegionSize));
                }
                a = i.BaseAddress as usize + i.RegionSize.max(0x1000);
            }
            out
        }
    }
    pub fn foreground() -> u32 {
        use windows::Win32::UI::WindowsAndMessaging::*;
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
        pid
    }
    fn window(pid: u32) -> Option<HWND> {
        find_window(pid, false)
    }
    fn find_window(pid: u32, hidden: bool) -> Option<HWND> {
        use windows::{Win32::UI::WindowsAndMessaging::*, core::BOOL};
        unsafe extern "system" fn each(w: HWND, p: LPARAM) -> BOOL {
            let want = unsafe { &mut *(p.0 as *mut (u32, HWND, bool)) };
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(w, Some(&mut pid)) };
            let mut t = [0u16; 16];
            let n = unsafe { GetWindowTextW(w, &mut t) } as usize;
            if pid == want.0 && (want.2 || unsafe { IsWindowVisible(w) }.as_bool()) && String::from_utf16_lossy(&t[..n]).starts_with("osu!") {
                want.1 = w;
                return false.into();
            }
            true.into()
        }
        let mut found = (pid, HWND::default(), hidden);
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut _ as isize));
        }
        (!found.1.is_invalid()).then_some(found.1)
    }
    /// Not the time for notifications: another program owns the whole screen.
    pub fn quiet() -> bool {
        unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE)
    }
    pub fn raise(pid: u32) {
        use windows::Win32::UI::WindowsAndMessaging::*;
        if foreground() == pid {
            return;
        }
        if let Some(w) = window(pid) {
            unsafe {
                if IsIconic(w).as_bool() {
                    let _ = ShowWindow(w, SW_RESTORE);
                }
                let _ = SetForegroundWindow(w);
            }
        }
    }
    /// Our own window above the others. Windows does not always let a program from the tray come to the front.
    pub fn front() {
        use windows::Win32::UI::WindowsAndMessaging::*;
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(200));
            let me = std::process::id();
            let Some(w) = window(me).filter(|_| foreground() != me) else { return };
            for z in [HWND_TOPMOST, HWND_NOTOPMOST] {
                let _ = unsafe { SetWindowPos(w, Some(z), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS) };
            }
            let _ = unsafe { SetForegroundWindow(w) };
        });
    }
    pub fn close(pid: u32) {
        use windows::Win32::UI::WindowsAndMessaging::*;
        if let Some(w) = window(pid) {
            let _ = unsafe { PostMessageW(Some(w), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
    }
    pub fn tap(vk: u8) {
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        let key = |up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk as u16), wScan: unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: 0 } } };
        unsafe { SendInput(&[key(false), key(true)], size_of::<INPUT>() as i32) };
    }
    /// The top row, if it gives digits without Shift. Otherwise the number pad.
    pub fn digit(c: u8) -> u8 {
        let k = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::VkKeyScanW(c as u16) };
        if k >> 8 == 0 && k & 0xff == c as i16 { c } else { 0x60 + (c - b'0') }
    }
    pub fn key_held(vk: u8) -> bool {
        unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(vk as i32) < 0 }
    }
    /// The event exists while the overlay is alive. Setting it stops the overlay.
    pub struct Quit(HANDLE);
    unsafe impl Send for Quit {}
    const QUIT: PCWSTR = w!("Local\\osu-hud-quit");
    impl Quit {
        pub fn create() -> Option<Self> {
            unsafe {
                let h = CreateEventW(None, true, false, QUIT).ok()?;
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    let _ = CloseHandle(h);
                    return None;
                }
                Some(Self(h))
            }
        }
        pub fn wait(self) {
            unsafe { WaitForSingleObject(self.0, INFINITE) };
        }
    }
    const WATCH: PCWSTR = w!("Local\\osu-hud-watch");
    const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    const NAME: PCWSTR = w!("osu! HUD");
    /// Waits for osu!stable and starts the overlay. Never touches game memory.
    pub fn watch() {
        // The startup entry may be older than the settings.
        if !crate::config::load::<crate::config::Config>("config.json").autostart {
            return;
        }
        unsafe {
            let Ok(h) = CreateEventW(None, true, false, WATCH) else { return };
            if GetLastError() == ERROR_ALREADY_EXISTS {
                return;
            }
            let mut seen = None;
            while WaitForSingleObject(h, 2000) == WAIT_TIMEOUT {
                let pid = find_osu();
                if pid != seen && pid.is_some_and(stable) {
                    if WaitForSingleObject(h, 2000) != WAIT_TIMEOUT {
                        return;
                    }
                    let cfg: crate::config::Config = crate::config::load("config.json");
                    if !cfg.autostart {
                        return;
                    }
                    if !overlay_running() && !cfg.no_hud {
                        if let Ok(e) = std::env::current_exe() {
                            let _ = std::process::Command::new(e).args(["--overlay", "--quiet"]).spawn();
                        }
                    }
                }
                seen = pid;
            }
        }
    }
    pub fn watching() -> bool {
        unsafe { OpenEventW(EVENT_MODIFY_STATE, false, WATCH).map(|h| { let _ = CloseHandle(h); }).is_ok() }
    }
    /// Ends everything that this program runs in the background: the overlay and the process that waits for osu!.
    pub fn stop_all() {
        stop_overlay();
        stop_watch();
    }
    /// The player closes the launcher. If nothing of ours should run any more, nothing does: a process that is stuck is ended too.
    pub fn leave() -> ! {
        if !overlay_running() && !watching() {
            strays();
        }
        exit()
    }
    /// Ends other processes of this very program file. New ones are left alone: they may be starting right now.
    fn strays() {
        let Ok(exe) = std::env::current_exe() else { return };
        let Some(name) = exe.file_name().map(|n| n.to_string_lossy().into_owned()) else { return };
        for id in processes(&[&name]).into_iter().filter(|id| *id != std::process::id()) {
            let Ok(p) = Process::open(id) else { continue };
            if p.path().is_none_or(|p| !p.to_string_lossy().eq_ignore_ascii_case(&exe.to_string_lossy())) || p.age().is_none_or(|a| a < 10.) {
                continue;
            }
            unsafe {
                if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, id) {
                    let ok = TerminateProcess(h, 0).is_ok();
                    let _ = CloseHandle(h);
                    crate::config::log(&format!("A process {id} was left behind: {}", if ok { "ended" } else { "could not end it" }));
                }
            }
        }
    }
    fn stable(pid: u32) -> bool {
        Process::open(pid).ok().and_then(|p| p.path()).is_some_and(|p| p.with_file_name("osu!.db").exists())
    }
    fn stop_watch() {
        for _ in 0..40 {
            let Ok(h) = (unsafe { OpenEventW(EVENT_MODIFY_STATE, false, WATCH) }) else { return };
            unsafe {
                let _ = SetEvent(h);
                let _ = CloseHandle(h);
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    pub fn autostart(on: bool) -> Result<()> {
        use windows::Win32::System::Registry::*;
        stop_watch();
        unsafe {
            if !on {
                let e = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
                anyhow::ensure!(e == ERROR_SUCCESS || e == ERROR_FILE_NOT_FOUND, "Windows did not remove the startup entry ({})", e.0);
                return Ok(());
            }
            let exe = std::env::current_exe()?;
            let cmd = wide(format!("\"{}\" --watch", exe.display()));
            let e = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(cmd.as_ptr() as _), cmd.len() as u32 * 2);
            anyhow::ensure!(e == ERROR_SUCCESS, "Windows did not add the startup entry ({})", e.0);
            std::process::Command::new(exe).arg("--watch").spawn()?;
        }
        Ok(())
    }
    /// The running launcher can be called by another process: a window that nobody sees takes the calls.
    /// While the launcher is hidden, the same window owns the icon in the tray.
    mod port {
        use super::*;
        use windows::Win32::{System::{DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW}, UI::WindowsAndMessaging::*};
        use std::sync::{OnceLock, atomic::{AtomicIsize, Ordering}};
        const CLASS: PCWSTR = w!("osu-hud-launcher");
        const MARK: usize = 0x4855_4431;
        const ICON: u32 = WM_APP + 1;
        const TRAY: u32 = WM_APP + 2;
        const STOP: u32 = WM_APP + 3;
        type On = Box<dyn Fn(super::super::Call) + Send + Sync>;
        static ON: OnceLock<On> = OnceLock::new();
        static HOME: AtomicIsize = AtomicIsize::new(0);
        static AGAIN: OnceLock<u32> = OnceLock::new();
        /// 0: no icon, 1: the icon is in the tray.
        static SHOWN: AtomicIsize = AtomicIsize::new(0);
        /// Calls that were sent and that the launcher has answered.
        static SENT: AtomicIsize = AtomicIsize::new(0);
        static DONE: AtomicIsize = AtomicIsize::new(0);
        use super::super::Call;

        fn home() -> Option<HWND> {
            Some(HWND(HOME.load(Ordering::Acquire) as _)).filter(|h| !h.is_invalid())
        }
        fn put<const N: usize>(to: &mut [u16; N], t: &str) {
            for (a, b) in to[..N - 1].iter_mut().zip(t.encode_utf16()) {
                *a = b;
            }
        }
        fn icon(h: HWND, on: bool) {
            unsafe {
                let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: h, uID: 1, ..Default::default() };
                if !on {
                    let _ = Shell_NotifyIconW(NIM_DELETE, &d);
                    return SHOWN.store(0, Ordering::Release);
                }
                (d.uFlags, d.uCallbackMessage) = (NIF_ICON | NIF_MESSAGE | NIF_TIP, ICON);
                d.hIcon = GetModuleHandleW(None).ok().and_then(|m| LoadIconW(Some(m.into()), PCWSTR(1 as _)).ok()).or_else(|| LoadIconW(None, IDI_APPLICATION).ok()).unwrap_or_default();
                put(&mut d.szTip, "osu! HUD");
                let _ = Shell_NotifyIconW(NIM_ADD, &d);
                SHOWN.store(1, Ordering::Release);
            }
        }
        fn menu(h: HWND) {
            unsafe {
                let Ok(m) = CreatePopupMenu() else { return };
                let _ = AppendMenuW(m, MF_STRING, 1, w!("Open osu! HUD"));
                // Something else is running too: say so, or the process in the Task Manager is a surprise.
                let (hud, wait) = (super::overlay_running(), super::watching());
                if hud || wait {
                    let t = if hud { w!("Close the launcher, keep the overlay") } else { w!("Close the launcher, wait for osu!") };
                    let _ = AppendMenuW(m, MF_STRING, 2, t);
                    let _ = AppendMenuW(m, MF_STRING, 3, w!("Close everything"));
                } else {
                    let _ = AppendMenuW(m, MF_STRING, 2, w!("Close"));
                }
                let _ = SetMenuDefaultItem(m, 1, 0);
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                // Without this the menu does not go away when the player clicks elsewhere.
                let _ = SetForegroundWindow(h);
                let k = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, p.x, p.y, None, h, None);
                let _ = DestroyMenu(m);
                match k.0 {
                    1 => call(Call::Show),
                    2 => call(Call::Exit),
                    3 => call(Call::All),
                    _ => {}
                }
            }
        }
        fn call(c: Call) {
            let Some(f) = ON.get() else { return };
            let n = SENT.fetch_add(1, Ordering::AcqRel) + 1;
            let end = matches!(c, Call::Exit | Call::All);
            let again = if let Call::Args(a) = &c { a.clone() } else { vec![] };
            f(c);
            if SHOWN.load(Ordering::Acquire) == 0 {
                return;
            }
            // A launcher in the tray has no window that could show that it is stuck. Then it ends here, and a new one takes the work.
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(6));
                if DONE.load(Ordering::Acquire) >= n || crate::export::busy() {
                    return;
                }
                crate::config::log("The launcher in the tray did not answer, so it was closed");
                close();
                if !end && let Ok(e) = std::env::current_exe() {
                    let _ = std::process::Command::new(e).args(again).spawn();
                }
                super::exit()
            });
        }
        /// The launcher has taken a call.
        pub fn done() {
            DONE.fetch_add(1, Ordering::AcqRel);
        }
        unsafe extern "system" fn takes(h: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
            match m {
                WM_COPYDATA => {
                    let d = unsafe { &*(b.0 as *const COPYDATASTRUCT) };
                    if d.dwData != MARK || d.lpData.is_null() || d.cbData > 1 << 16 {
                        return LRESULT(0);
                    }
                    let raw = unsafe { std::slice::from_raw_parts(d.lpData as *const u8, d.cbData as usize) };
                    let Ok(l) = serde_json::from_slice(raw) else { return LRESULT(0) };
                    call(Call::Args(l));
                    LRESULT(1)
                }
                ICON => {
                    match b.0 as u32 {
                        WM_LBUTTONUP => call(Call::Show),
                        WM_RBUTTONUP => menu(h),
                        _ => {}
                    }
                    LRESULT(0)
                }
                TRAY => {
                    icon(h, a.0 != 0);
                    LRESULT(0)
                }
                STOP => {
                    icon(h, false);
                    HOME.store(0, Ordering::Release);
                    let _ = unsafe { DestroyWindow(h) };
                    LRESULT(0)
                }
                // Explorer has started again: the icon is gone.
                m if Some(&m) == AGAIN.get() && SHOWN.load(Ordering::Acquire) != 0 => {
                    icon(h, true);
                    LRESULT(0)
                }
                _ => unsafe { DefWindowProcW(h, m, a, b) },
            }
        }
        pub fn listen(on: On) {
            let _ = ON.set(on);
            std::thread::spawn(|| unsafe {
                let me = GetModuleHandleW(None).unwrap_or_default();
                let c = WNDCLASSW { lpfnWndProc: Some(takes), hInstance: me.into(), lpszClassName: CLASS, ..Default::default() };
                RegisterClassW(&c);
                let _ = AGAIN.set(RegisterWindowMessageW(w!("TaskbarCreated")));
                let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE::default(), CLASS, CLASS, WS_POPUP, 0, 0, 0, 0, None, None, Some(me.into()), None) else { return };
                HOME.store(h.0 as isize, Ordering::Release);
                let mut m = MSG::default();
                while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                    DispatchMessageW(&m);
                }
            });
        }
        /// Gives the arguments to the launcher that is already running. False: there is none.
        pub fn tell(args: &[String]) -> bool {
            unsafe {
                let Ok(h) = FindWindowW(CLASS, None) else { return false };
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                // The player has just clicked in this process, so it may let the other one come to the front.
                let _ = AllowSetForegroundWindow(pid);
                let raw = serde_json::to_vec(args).unwrap_or_default();
                let d = COPYDATASTRUCT { dwData: MARK, cbData: raw.len() as u32, lpData: raw.as_ptr() as _ };
                let mut r = 0usize;
                SendMessageTimeoutW(h, WM_COPYDATA, WPARAM(0), LPARAM(&d as *const _ as _), SMTO_ABORTIFHUNG, 3000, Some(&mut r)).0 != 0 && r == 1
            }
        }
        pub fn tray(on: bool) -> bool {
            home().is_some_and(|h| unsafe { PostMessageW(Some(h), TRAY, WPARAM(on as usize), LPARAM(0)) }.is_ok())
        }
        pub fn close() {
            if let Some(h) = home() {
                unsafe { SendMessageTimeoutW(h, STOP, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 500, None) };
            }
        }
    }
    pub use port::{listen, tell, tray, done, close as close_port};
    /// Gives memory back to Windows. What is needed comes back by itself.
    pub fn trim() {
        let _ = unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
    }
    const SHARE: PCWSTR = w!("Local\\osu-hud-share-on");
    /// Closes the handle. Windows does the same when the program ends in any way.
    pub struct Held(HANDLE);
    unsafe impl Send for Held {}
    impl Drop for Held {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
    /// Only one of our programs shares replays. The other one gets None and tries again later.
    pub fn only() -> Option<Lock> {
        unsafe {
            let h = Held(CreateMutexW(None, false, w!("Local\\osu-hud-share")).ok()?);
            matches!(WaitForSingleObject(h.0, 0), WAIT_OBJECT_0 | WAIT_ABANDONED).then(|| Lock(h))
        }
    }
    /// One program at a time asks osu! for a new key: the old key stops working at that moment.
    pub fn turn() -> Option<Lock> {
        unsafe {
            let h = Held(CreateMutexW(None, false, w!("Local\\osu-hud-key")).ok()?);
            matches!(WaitForSingleObject(h.0, 30_000), WAIT_OBJECT_0 | WAIT_ABANDONED).then(|| Lock(h))
        }
    }
    pub struct Lock(Held);
    impl Drop for Lock {
        fn drop(&mut self) {
            let _ = unsafe { ReleaseMutex(self.0.0) };
        }
    }
    /// Tells the other programs that shared replays can be downloaded now.
    pub fn share_on() -> Option<Held> {
        unsafe { CreateEventW(None, true, false, SHARE) }.ok().map(Held)
    }
    pub fn share_is_on() -> bool {
        unsafe { OpenEventW(EVENT_MODIFY_STATE, false, SHARE).map(|h| { let _ = CloseHandle(h); }).is_ok() }
    }
    /// The file goes to the clipboard as if it was copied in Explorer.
    pub fn copy_file(f: &std::path::Path) -> Result<()> {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::System::{DataExchange::*, Memory::*, Ole::CF_HDROP};
        let name: Vec<u16> = f.as_os_str().encode_wide().chain([0, 0]).collect();
        let head = DROPFILES { pFiles: size_of::<DROPFILES>() as u32, fWide: true.into(), ..Default::default() };
        unsafe {
            let m = GlobalAlloc(GMEM_MOVEABLE, size_of::<DROPFILES>() + name.len() * 2)?;
            let p = GlobalLock(m) as *mut u8;
            anyhow::ensure!(!p.is_null(), "no memory");
            p.cast::<DROPFILES>().write_unaligned(head);
            p.add(size_of::<DROPFILES>()).copy_from_nonoverlapping(name.as_ptr().cast(), name.len() * 2);
            let _ = GlobalUnlock(m);
            // Another program may hold the clipboard for a moment.
            let open = (0..10).any(|_| OpenClipboard(None).is_ok() || { std::thread::sleep(std::time::Duration::from_millis(30)); false });
            anyhow::ensure!(open, "another program uses the clipboard");
            let r = EmptyClipboard().and_then(|_| SetClipboardData(CF_HDROP.0 as u32, Some(HANDLE(m.0))).map(|_| ()));
            let _ = CloseClipboard();
            Ok(r?)
        }
    }
    /// The title bar gets the color of the program instead of the white of Windows. Again when the colors change.
    pub fn title_bar(w: &impl raw_window_handle::HasWindowHandle, rgb: [u8; 3]) {
        use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
        use windows::Win32::{Graphics::Dwm::*, UI::{Shell::{DefSubclassProc, SetWindowSubclass}, WindowsAndMessaging::{WM_SETTINGCHANGE, WM_THEMECHANGED}}};
        static COLOR: AtomicU32 = AtomicU32::new(0);
        fn paint(w: HWND) {
            let set = |what: i32, v: u32| unsafe { DwmSetWindowAttribute(w, DWMWINDOWATTRIBUTE(what), (&raw const v).cast(), 4) };
            // "Dark" for Windows 10 and 11. Before 2020 the same switch had the number 19.
            if set(DWMWA_USE_IMMERSIVE_DARK_MODE.0, 1).is_err() {
                let _ = set(19, 1);
            }
            // The very color: only Windows 11 can do it.
            for a in [DWMWA_CAPTION_COLOR, DWMWA_BORDER_COLOR] {
                let _ = set(a.0, COLOR.load(Relaxed));
            }
        }
        /// When Windows changes its settings, the window library makes the bar white again.
        unsafe extern "system" fn watch(w: HWND, m: u32, a: WPARAM, b: LPARAM, _: usize, _: usize) -> LRESULT {
            let r = unsafe { DefSubclassProc(w, m, a, b) };
            if matches!(m, WM_SETTINGCHANGE | WM_THEMECHANGED) {
                paint(w);
            }
            r
        }
        let Ok(raw_window_handle::RawWindowHandle::Win32(h)) = w.window_handle().map(|h| h.as_raw()) else { return };
        let w = HWND(h.hwnd.get() as _);
        COLOR.store(u32::from_le_bytes([rgb[0], rgb[1], rgb[2], 0]), Relaxed);
        paint(w);
        let _ = unsafe { SetWindowSubclass(w, Some(watch), 1, 0) };
    }
    const LAUNCHER: PCWSTR = w!("Local\\osu-hud-launcher");
    pub fn launcher_mark() {
        let _ = unsafe { CreateEventW(None, true, false, LAUNCHER) };
    }
    pub fn launcher_open() -> bool {
        unsafe { OpenEventW(EVENT_MODIFY_STATE, false, LAUNCHER).map(|h| { let _ = CloseHandle(h); }).is_ok() }
    }
    pub fn overlay_running() -> bool {
        unsafe { OpenEventW(EVENT_MODIFY_STATE, false, QUIT).map(|h| { let _ = CloseHandle(h); }).is_ok() }
    }
    pub fn stop_overlay() {
        unsafe {
            if let Ok(h) = OpenEventW(EVENT_MODIFY_STATE, false, QUIT) {
                let _ = SetEvent(h);
                let _ = CloseHandle(h);
            }
        }
        for _ in 0..40 {
            if !overlay_running() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}
#[cfg(not(windows))]
mod imp {
    use anyhow::Result;
    use std::{ffi::OsStr, path::PathBuf};
    pub fn open(t: impl AsRef<OsStr>) {
        eprintln!("open {:?}", t.as_ref());
    }
    pub fn zone() -> i64 {
        0
    }
    pub fn downloads() -> Option<PathBuf> {
        None
    }
    pub fn videos() -> Option<PathBuf> {
        None
    }
    pub fn reveal(_: &std::path::Path) {}
    pub fn launcher_mark() {}
    pub fn title_bar(_: &impl raw_window_handle::HasWindowHandle, _: [u8; 3]) {}
    pub fn listen(_: Box<dyn Fn(super::Call) + Send + Sync>) {}
    pub fn done() {}
    pub fn watching() -> bool {
        false
    }
    pub fn stop_all() {}
    pub fn leave() -> ! {
        exit()
    }
    pub fn turn() -> Option<Held> {
        None
    }
    pub fn tell(_: &[String]) -> bool {
        false
    }
    pub fn tray(_: bool) -> bool {
        false
    }
    pub fn quiet() -> bool {
        false
    }
    pub fn close_port() {}
    pub fn trim() {}
    pub fn front() {}
    pub fn launcher_open() -> bool {
        false
    }
    static SHARING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    pub struct Held;
    impl Drop for Held {
        fn drop(&mut self) {}
    }
    pub fn only() -> Option<Held> {
        Some(Held)
    }
    pub fn share_on() -> Option<Held> {
        SHARING.store(true, std::sync::atomic::Ordering::Relaxed);
        Some(Held)
    }
    pub fn share_is_on() -> bool {
        SHARING.load(std::sync::atomic::Ordering::Relaxed)
    }
    pub fn copy_file(f: &std::path::Path) -> Result<()> {
        eprintln!("copy {}", f.display());
        Ok(())
    }
    pub fn protect(_: &[u8]) -> Result<Vec<u8>> {
        anyhow::bail!("Encryption works on Windows only")
    }
    pub fn unprotect(_: &[u8]) -> Option<Vec<u8>> {
        None
    }
    pub fn find_osu() -> Option<u32> {
        None
    }
    pub fn recorder() -> bool {
        std::env::var_os("HUD_OBS").is_some()
    }
    #[cfg_attr(feature = "demo", allow(dead_code))]
    pub fn has_window(_: u32) -> bool {
        false
    }
    pub fn exit() -> ! {
        std::process::exit(0)
    }
    pub struct Process {
        pub id: u32,
    }
    impl Process {
        pub fn open(_: u32) -> Result<Self> {
            anyhow::bail!("Windows only")
        }
        pub fn alive(&self) -> bool {
            false
        }
        pub fn path(&self) -> Option<PathBuf> {
            None
        }
    }
    impl crate::mem::Memory for Process {
        fn read(&self, _: u32, _: &mut [u8]) -> bool {
            false
        }
        fn regions(&self, _: bool) -> Vec<(u32, usize)> {
            vec![]
        }
    }
    pub fn key_held(_: u8) -> bool {
        false
    }
    pub fn watch() {}
    pub fn autostart(_: bool) -> Result<()> {
        Ok(())
    }
    pub fn raise(_: u32) {}
    pub fn close(_: u32) {}
    pub fn tap(_: u8) {}
    pub fn digit(c: u8) -> u8 {
        c
    }
    pub fn foreground() -> u32 {
        0
    }
    pub struct Quit;
    impl Quit {
        pub fn create() -> Option<Self> {
            Some(Self)
        }
        pub fn wait(self) {
            loop {
                std::thread::park();
            }
        }
    }
    pub fn overlay_running() -> bool {
        false
    }
    pub fn stop_overlay() {}
}
pub use imp::*;
/// A name that Windows accepts, not too long.
pub fn file_name(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).take(120).collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches(['.', ' ']).to_owned()
}

/// A name for a map we made. osu! asks its server by file name, and for a simple name such as "map.osu" the server knows a map of another player: the game then offers an "update" that replaces ours.
pub fn map_name(title: &str, text: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    text.hash(&mut h);
    let t: String = file_name(title).chars().take(60).collect();
    format!("{} (HUD {:016x}).osu", t.trim_end(), h.finish())
}

/// Starts osu!stable from its folder. A link like osu://b/123 opens a map, as a click on /np in chat does:
/// the second copy of osu! passes the link to the first one and quits.
pub fn osu(dir: &std::path::Path, link: Option<String>) -> anyhow::Result<()> {
    let exe = dir.join("osu!.exe");
    if !exe.exists() {
        match link {
            Some(l) => open(l),
            None => anyhow::bail!("No osu!.exe in this folder"),
        }
        return Ok(());
    }
    std::process::Command::new(&exe).current_dir(dir).args(link).spawn()?;
    Ok(())
}
#[cfg(test)]
#[test]
fn map_names_are_our_own() {
    let a = map_name("KORDHELL: \"MURDER\" / PLOT [Hard 1.05x (147bpm)]", "text");
    assert!(a.starts_with("KORDHELL MURDER PLOT [Hard 1.05x (147bpm)] (HUD ") && a.ends_with(").osu"), "{a}");
    assert_ne!(a, map_name("KORDHELL: \"MURDER\" / PLOT [Hard 1.05x (147bpm)]", "other"));
    assert!(map_name(&"x".repeat(300), "t").len() < 90);
    let n = map_name("", "t");
    assert!(n[6..14].chars().all(|c| c.is_ascii_hexdigit()), "{n}");
}
