//! The mouse wheel read straight from Windows. Some mouse drivers and other overlays swallow the messages the game should get,
//! and then lists in the overlay do not move. This is only a spare way: as long as normal messages come, it does nothing.
use std::time::{Duration, Instant};

/// How long a normal message may be late.
const LATE: Duration = Duration::from_millis(70);

/// Decides which of the two ways to believe, so that no step counts twice.
#[derive(Default)]
pub struct Judge {
    seen: Option<Instant>,
    wait: Vec<(Instant, f32)>,
    /// Normal messages do not come.
    pub spare: bool,
}
impl Judge {
    /// A normal message has come. False: this step has been counted already.
    pub fn normal(&mut self, now: Instant) -> bool {
        self.seen = Some(now);
        self.wait.clear();
        !std::mem::take(&mut self.spare)
    }
    pub fn raw(&mut self, now: Instant, step: f32) {
        self.wait.push((now, step));
    }
    /// Steps that no normal message has brought.
    pub fn missed(&mut self, now: Instant) -> f32 {
        let (seen, spare) = (self.seen, self.spare);
        let mut sum = 0.;
        self.wait.retain(|(t, step)| {
            if seen.is_some_and(|s| s + LATE >= *t) {
                return false;
            }
            let due = spare || now.duration_since(*t) >= LATE;
            if due {
                sum += step;
            }
            !due
        });
        self.spare |= sum != 0.;
        sum
    }
    /// When to look again.
    pub fn next(&self) -> Option<Instant> {
        self.wait.first().map(|w| w.0 + LATE)
    }
}

#[cfg(windows)]
pub use real::Wheel;
#[cfg(windows)]
mod real {
    use super::Judge;
    use std::{
        sync::{
            OnceLock,
            atomic::{AtomicIsize, Ordering::SeqCst},
            mpsc,
        },
        time::Instant,
    };
    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            System::LibraryLoader::GetModuleHandleW,
            UI::{
                Input::{GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEMOUSE, RegisterRawInputDevices},
                WindowsAndMessaging::*,
            },
        },
        core::w,
    };

    type Out = (mpsc::Sender<f32>, Box<dyn Fn() + Send + Sync>);
    static OUT: OnceLock<Out> = OnceLock::new();

    /// Listens only while the overlay is open.
    pub struct Wheel {
        window: std::sync::Arc<AtomicIsize>,
        rx: mpsc::Receiver<f32>,
        pub judge: Judge,
        open: bool,
    }
    impl Wheel {
        pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
            let (tx, rx) = mpsc::channel();
            let window = std::sync::Arc::new(AtomicIsize::new(0));
            if OUT.set((tx, Box::new(wake))).is_ok() {
                let w = window.clone();
                std::thread::spawn(move || unsafe { listen(&w) });
            }
            Self { window, rx, judge: Judge::default(), open: false }
        }
        pub fn open(&mut self, on: bool) {
            if on == self.open {
                return;
            }
            let w = self.window.load(SeqCst);
            if w != 0 && unsafe { PostMessageW(Some(HWND(w as _)), WM_APP, WPARAM(on as usize), LPARAM(0)) }.is_ok() {
                self.open = on;
                self.judge = Judge::default();
                self.rx.try_iter().for_each(drop);
            }
        }
        /// Wheel steps to add to the normal ones. `here`: the game or the overlay is the active window.
        pub fn missed(&mut self, here: bool) -> f32 {
            let now = Instant::now();
            for s in self.rx.try_iter() {
                if here && self.open {
                    self.judge.raw(now, s);
                }
            }
            let was = self.judge.spare;
            let s = self.judge.missed(now);
            if self.judge.spare && !was {
                crate::config::log("mouse wheel: no messages from the game, reading the mouse directly");
            }
            s
        }
    }
    unsafe fn listen(out: &AtomicIsize) {
        unsafe {
            let Ok(module) = GetModuleHandleW(None) else { return };
            let class = WNDCLASSW { lpfnWndProc: Some(step), hInstance: module.into(), lpszClassName: w!("osu-hud-wheel"), ..Default::default() };
            RegisterClassW(&class);
            let Ok(h) = CreateWindowExW(Default::default(), class.lpszClassName, w!(""), Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module.into()), None) else { return };
            out.store(h.0 as isize, SeqCst);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                DispatchMessageW(&m);
            }
        }
    }
    extern "system" fn step(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            match msg {
                WM_APP => {
                    let on = w.0 != 0;
                    // Usage 1:2 is any mouse.
                    let d = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE }, hwndTarget: if on { h } else { HWND::default() } };
                    if let Err(e) = RegisterRawInputDevices(&[d], size_of::<RAWINPUTDEVICE>() as u32) {
                        crate::config::log(&format!("mouse wheel: {e}"));
                    }
                }
                WM_INPUT => {
                    let mut r = RAWINPUT::default();
                    let mut n = size_of::<RAWINPUT>() as u32;
                    if GetRawInputData(HRAWINPUT(l.0 as _), RID_INPUT, Some((&raw mut r).cast()), &mut n, size_of::<RAWINPUTHEADER>() as u32) != u32::MAX && r.header.dwType == RIM_TYPEMOUSE.0 {
                        let b = r.data.mouse.Anonymous.Anonymous;
                        if b.usButtonFlags as u32 & RI_MOUSE_WHEEL != 0
                            && let Some((tx, wake)) = OUT.get() {
                                let _ = tx.send(b.usButtonData as i16 as f32 / WHEEL_DELTA as f32);
                                wake();
                            }
                    }
                }
                _ => {}
            }
            DefWindowProcW(h, msg, w, l)
        }
    }
}

#[cfg(test)]
#[test]
fn two_ways() {
    let (t, ms) = (Instant::now(), Duration::from_millis);
    let mut j = Judge::default();
    j.raw(t, 1.);
    assert!(j.next() == Some(t + LATE) && j.missed(t + ms(5)) == 0., "a normal message may still come");
    assert!(j.normal(t + ms(8)) && j.missed(t + ms(200)) == 0. && !j.spare, "it came: nothing is missed");
    // The normal message can also be the first.
    assert!(j.normal(t + ms(300)));
    j.raw(t + ms(302), 1.);
    assert!(j.missed(t + ms(500)) == 0. && j.next().is_none());
    // Nothing comes: after a moment the spare way is used, then at once.
    j.raw(t + ms(1000), -1.);
    assert!(j.missed(t + ms(1040)) == 0. && j.missed(t + ms(1075)) == -1. && j.spare);
    j.raw(t + ms(1200), -2.);
    assert_eq!(j.missed(t + ms(1201)), -2.);
    // Normal messages are back: the same step is not counted twice.
    assert!(!j.normal(t + ms(1203)) && !j.spare);
    assert!(j.normal(t + ms(1300)));
}
