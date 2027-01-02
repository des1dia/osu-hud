//! Draws the overlay inside the game frame, so it is visible in true fullscreen.
use crate::{
    config,
    engine::{Hub, Io},
    keys::{self, Keys},
    theme,
    ui::Hud,
    win,
};
use anyhow::{Context as _, Result};
use asdf_overlay_client::{
    OverlayDll,
    client::{IpcClientConn, IpcClientEventStream},
    common::{
        cursor::Cursor,
        event::{
            OverlayEvent,
            tracing::{LogLevel, TracingEvent},
            surface::{GpuLuid, SurfaceEvent, SurfaceInfo},
            window::{WindowEvent, input::*},
        },
        request::{BlockInput, SetBlockingCursor, surface::UpdateSharedHandle, window::ListenInput},
    },
};
use asdf_overlay_surface_util::surface::OverlaySurface;
use egui::{Event, Modifiers, PointerButton, Pos2, Rect, Vec2, pos2, vec2};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{sync::Notify, time::sleep_until};
use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{Direct3D::*, Direct3D11::*, Dxgi::{Common::*, *}},
    },
    core::Interface,
};

pub fn run(hub: Arc<Hub>) -> Result<()> {
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async move {
        let wake = Arc::new(Notify::new());
        let w = wake.clone();
        hub.on_wake(Box::new(move || w.notify_one()));
        let (mut bad, mut tries) = (0, 0);
        loop {
            let game = if cfg!(feature = "selftest") { Some(1) } else { win::find_osu() };
            match game {
                None => {
                    (bad, tries) = (0, 0);
                    hub.status(true, "Waiting for osu! to start");
                }
                Some(pid) if pid != bad => match play(&hub, &wake, pid).await {
                    Ok(()) => tries = 0,
                    Err(e) => {
                        tries += 1;
                        hub.status(false, &format!("Could not attach to osu!: {e:#}. If osu! runs as administrator, run the HUD the same way."));
                        if tries >= 3 {
                            bad = pid;
                        }
                    }
                },
                _ => {}
            }
            hub.update(|s| s.menu = false);
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    })
}
async fn attach(pid: u32) -> Result<(IpcClientConn, IpcClientEventStream)> {
    #[cfg(feature = "selftest")]
    if pid == 1 {
        return IpcClientConn::new(tokio::net::windows::named_pipe::ClientOptions::new().open(r"\\.\pipe\hud-selftest")?).await;
    }
    let dir = std::env::current_exe()?.parent().context("program folder not found")?.join("overlay");
    asdf_overlay_client::inject(pid, OverlayDll { x64: Some(&dir.join("asdf_overlay-x64.dll")), x86: Some(&dir.join("asdf_overlay-x86.dll")), arm64: None }, Some(Duration::from_secs(5))).await
}

struct Gpu {
    device: ID3D11Device,
    cx: ID3D11DeviceContext,
    ui: egui_directx11::Renderer,
    #[cfg_attr(feature = "selftest", allow(unused))]
    out: OverlaySurface,
    target: Option<(ID3D11Texture2D, ID3D11RenderTargetView, [u32; 2])>,
}
impl Gpu {
    fn new(luid: GpuLuid, keyed: bool) -> Result<Self> {
        unsafe {
            // The game sees the texture only if it is on the same graphics card.
            let f: IDXGIFactory1 = CreateDXGIFactory1()?;
            let mut adapter = None;
            for i in 0.. {
                let Ok(a) = f.EnumAdapters(i) else { break };
                let id = a.GetDesc()?.AdapterLuid;
                if (id.LowPart, id.HighPart) == (luid.low, luid.high) {
                    adapter = Some(a);
                    break;
                }
            }
            let (mut device, mut cx) = (None, None);
            D3D11CreateDevice(adapter.as_ref(), if adapter.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_HARDWARE }, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut cx)).context("Direct3D 11")?;
            let (device, cx) = (device.context("Direct3D 11")?, cx.context("Direct3D 11")?);
            Ok(Self { ui: egui_directx11::Renderer::new(&device)?, out: OverlaySurface::new_with_device(device.clone(), cx.clone(), keyed), device, cx, target: None })
        }
    }
    fn draw(&mut self, ctx: &egui::Context, out: egui::FullOutput, size: [u32; 2]) -> Result<Option<UpdateSharedHandle>> {
        unsafe {
            if self.target.as_ref().is_none_or(|t| t.2 != size) {
                let desc = D3D11_TEXTURE2D_DESC { Width: size[0], Height: size[1], MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32, ..Default::default() };
                let (mut tex, mut rtv) = (None, None);
                self.device.CreateTexture2D(&desc, None, Some(&mut tex))?;
                let tex: ID3D11Texture2D = tex.context("texture")?;
                self.device.CreateRenderTargetView(&tex.cast::<ID3D11Resource>()?, None, Some(&mut rtv))?;
                self.target = Some((tex, rtv.context("texture")?, size));
            }
            let (tex, rtv, _) = self.target.as_ref().unwrap();
            self.cx.ClearRenderTargetView(rtv, &[0.; 4]);
            let (r, ..) = egui_directx11::split_output(out);
            self.ui.render(&self.cx, rtv, ctx, r)?;
            #[cfg(feature = "selftest")]
            return self.dump(tex, size).map(|_| None);
            #[cfg(not(feature = "selftest"))]
            self.out.update_from_texture(size[0], size[1], tex, None)
        }
    }
}

#[cfg(feature = "selftest")]
impl Gpu {
    fn dump(&self, tex: &ID3D11Texture2D, size: [u32; 2]) -> Result<()> {
        unsafe {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut d);
            (d.Usage, d.BindFlags, d.CPUAccessFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32);
            let mut copy = None;
            self.device.CreateTexture2D(&d, None, Some(&mut copy))?;
            let copy = copy.context("copy")?;
            self.cx.CopyResource(&copy, tex);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.cx.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let mut out: Vec<u8> = size.iter().flat_map(|v| v.to_le_bytes()).collect();
            for y in 0..size[1] {
                out.extend_from_slice(std::slice::from_raw_parts((m.pData as *const u8).add((y * m.RowPitch) as usize), size[0] as usize * 4));
            }
            self.cx.Unmap(&copy, 0);
            std::fs::write(config::data_dir().join("frame.raw"), out)?;
            let n: u32 = config::load("frames.json");
            config::save("frames.json", &(n + 1));
        }
        Ok(())
    }
}

struct Surface {
    id: u64,
    size: [u32; 2],
    info: SurfaceInfo,
}
fn cursor(c: egui::CursorIcon) -> Cursor {
    use egui::CursorIcon::*;
    match c {
        PointingHand => Cursor::Pointer,
        ResizeHorizontal => Cursor::EastWestResize,
        ResizeVertical => Cursor::NorthSouthResize,
        ResizeNwSe => Cursor::NorthWestSouthEastResize,
        ResizeNeSw => Cursor::NorthEastSouthWestResize,
        _ => Cursor::Default,
    }
}

async fn play(hub: &Arc<Hub>, wake: &Notify, pid: u32) -> Result<()> {
    hub.status(true, "Attaching to osu!");
    let (mut conn, mut events) = attach(pid).await?;
    hub.status(true, "Attached. Waiting for the first osu! frame");
    let mut ctx = egui::Context::default();
    let log = std::env::var_os("HUD_LOG").is_some();
    let start = Instant::now();
    let mut list: Vec<Surface> = vec![];
    let mut gpu: Option<(u64, Gpu)> = None;
    let mut hud: Option<Hud> = None;
    let (mut input, mut mods, mut keys) = (vec![], Modifiers::NONE, Keys::default());
    // How many times the HUD itself released the input lock: the game sends an event for each.
    let mut own_ends = 0;
    let mut wheel = {
        let hub = hub.clone();
        crate::wheel::Wheel::new(move || hub.wake())
    };
    // None: the pointer of Windows is hidden, and the overlay draws its own.
    let (mut open, mut icon) = (false, Some(Cursor::Default));
    let recorder = Arc::new(AtomicBool::new(false));
    {
        let (hub, recorder) = (hub.clone(), Arc::downgrade(&recorder));
        std::thread::spawn(move || {
            while let Some(r) = recorder.upgrade() {
                let now = win::recorder();
                if r.swap(now, Ordering::Relaxed) != now {
                    hub.wake();
                }
                drop(r);
                std::thread::sleep(Duration::from_secs(2));
            }
        });
    }
    let mut next = Some(Instant::now());
    let mut last = Instant::now();
    loop {
        // Wait for a game event, new data or the time the interface asked for. Idle costs no CPU.
        let at = next.map_or(start + Duration::from_secs(86400 * 365), |t| t.max(last + Duration::from_millis(8)));
        let mut ev = tokio::select! {
            e = events.recv() => match e { Some(e) => Some(e), None => return Ok(()) },
            _ = wake.notified() => { next = Some(Instant::now()); None }
            _ = sleep_until(at.into()) => None,
        };
        while let Some(e) = ev.take() {
            if log {
                config::log(&format!("{e:?}"));
            }
            match e {
                OverlayEvent::Window { id, event: WindowEvent::Added { .. } } => {
                    if let Err(e) = conn.window(id).request(ListenInput { cursor: false, keyboard: true }).await {
                        config::log(&format!("window {id}: {e:#}"));
                    }
                }
                OverlayEvent::Window { event: WindowEvent::Input(i), .. } => {
                    let z = hud.as_ref().map_or(1., Hud::scale);
                    match i {
                        InputEvent::Keyboard(KeyboardInput::Key { key, state }) => {
                            let (code, on) = (key.code.get(), state == KeyInputState::Pressed);
                            sync(&mut keys);
                            if keys.event(code, on) {
                                if open {
                                    if let Some(k) = key_of(code) {
                                        input.push(Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: mods });
                                        next = Some(Instant::now());
                                    }
                                }
                                match code {
                                    116 => hub.io(Io::Scan),
                                    27 if open => hub.update(|s| s.menu = false),
                                    _ => {}
                                }
                                if gpu.is_some() && keys::matches(&hub.cfg.hotkey, code, |k| held(&keys, k)) {
                                    hub.update(|s| s.menu = !s.menu);
                                }
                            }
                            else if on && open && matches!(code, 8 | 33 | 34 | 37..=40 | 46) {
                                input.push(Event::Key { key: key_of(code).unwrap(), physical_key: None, pressed: true, repeat: true, modifiers: mods });
                                next = Some(Instant::now());
                            }
                            mods = Modifiers { alt: held(&keys, keys::ALT), ctrl: held(&keys, keys::CTRL), shift: held(&keys, keys::SHIFT), command: held(&keys, keys::CTRL), ..Modifiers::NONE };
                        }
                        InputEvent::Keyboard(KeyboardInput::Char(c)) if open && !c.is_control() && !mods.ctrl => {
                            input.push(Event::Text(c.to_string()));
                            next = Some(Instant::now());
                        }
                        InputEvent::Cursor(c) if open => {
                            let pos = pos2(c.pos.x as f32, c.pos.y as f32) / z;
                            match c.event {
                                // Windows may say "the mouse has left" after every move, for example with a transparent window of another program on top.
                                // Lists would then neither scroll nor move, so the last place counts.
                                CursorEvent::Leave => {}
                                CursorEvent::Enter | CursorEvent::Move => input.push(Event::PointerMoved(pos)),
                                CursorEvent::Action { state, action } => {
                                    let button = match action {
                                        CursorAction::Left => PointerButton::Primary,
                                        CursorAction::Right => PointerButton::Secondary,
                                        _ => PointerButton::Middle,
                                    };
                                    input.push(Event::PointerMoved(pos));
                                    input.push(Event::PointerButton { pos, button, pressed: matches!(state, CursorInputState::Pressed { .. }), modifiers: mods });
                                }
                                CursorEvent::Scroll { axis, delta } => {
                                    let d = delta as f32 / 120.;
                                    let fresh = axis == ScrollAxis::X || wheel.judge.normal(Instant::now());
                                    if fresh {
                                        input.push(Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: if axis == ScrollAxis::Y { vec2(0., d) } else { vec2(d, 0.) }, phase: egui::TouchPhase::Move, modifiers: mods });
                                    }
                                }
                            }
                            next = Some(Instant::now());
                        }
                        _ => {}
                    }
                }
                OverlayEvent::Surface { id, event } => {
                    match event {
                        SurfaceEvent::Added { width, height, info } if info.api.window_id().is_some() => list.push(Surface { id, size: [width, height], info }),
                        SurfaceEvent::Resized { width, height } => list.iter_mut().filter(|s| s.id == id).for_each(|s| s.size = [width, height]),
                        SurfaceEvent::Destroyed => {
                            // Fullscreen or window was switched: take the surface that is left or wait for a new one.
                            list.retain(|s| s.id != id);
                            if gpu.as_ref().is_some_and(|g| g.0 == id) {
                                gpu = None;
                            }
                        }
                        _ => {}
                    }
                    next = Some(Instant::now());
                }
                OverlayEvent::InputBlockingEnded if own_ends > 0 => own_ends -= 1,
                OverlayEvent::InputBlockingEnded => {
                    // Alt+F4 with the open overlay only releases the lock. The player means the game.
                    open = false;
                    win::close(pid);
                    hub.update(|s| s.menu = false);
                }
                OverlayEvent::Tracing(TracingEvent::Event { metadata: m, message }) if log || matches!(m.level, LogLevel::Error | LogLevel::Warn) => {
                    config::log(&format!("{:?} {}:{} {}", m.level, m.module_path.unwrap_or_default(), m.line.unwrap_or(0), message.unwrap_or_default()));
                }
                _ => {}
            }
            ev = match events_now(&mut events).await {
                Some(Some(e)) => Some(e),
                Some(None) => return Ok(()),
                None => None,
            };
        }

        let (menu, quit) = {
            let s = hub.state.lock();
            (s.menu, s.quit)
        };
        let missed = wheel.missed(win::foreground() == pid);
        if missed != 0. {
            input.push(Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0., missed), phase: egui::TouchPhase::Move, modifiers: mods });
            next = Some(Instant::now());
        } else if let Some(t) = wheel.judge.next() {
            next = Some(next.map_or(t, |n| n.min(t)));
        }
        if menu != open {
            open = menu;
            wheel.open(open);
            own_ends += !open as u32;
            conn.request(BlockInput { block: open }).await?;
            // A mouse button could stay pressed if the menu was closed while dragging.
            input.push(Event::PointerButton { pos: ctx.pointer_latest_pos().unwrap_or_default(), button: PointerButton::Primary, pressed: false, modifiers: mods });
            input.push(Event::PointerGone);
            if open {
                icon = (!recorder.load(Ordering::Relaxed)).then_some(Cursor::Default);
                conn.request(SetBlockingCursor { cursor: icon }).await?;
            }
            next = Some(Instant::now());
        }
        if quit {
            if let Some((id, _)) = &gpu {
                let _ = conn.surface(*id).request(UpdateSharedHandle::None).await;
            }
            hub.finish("the Stop button", false);
        }
        if next.is_none_or(|t| t > Instant::now()) || last.elapsed() < Duration::from_millis(8) {
            continue;
        }

        let Some(s) = gpu.as_ref().and_then(|g| list.iter().find(|s| s.id == g.0)).or(list.last()) else {
            next = None;
            continue;
        };
        let (id, size) = (s.id, s.size);
        if size[0] == 0 || size[1] == 0 {
            next = None;
            continue;
        }
        if gpu.is_none() {
            gpu = Some((id, Gpu::new(s.info.gpu_id, s.info.keyed_mutex)?));
            // A new renderer is empty, and egui sends the font atlas only once: start with a fresh context.
            ctx = egui::Context::default();
            theme::apply(&ctx);
            if let Some(h) = &mut hud {
                h.images.reset();
            }
            hub.status(true, "Overlay is running");
        }
        let px = vec2(size[0] as f32, size[1] as f32);
        let hud = hud.get_or_insert_with(|| Hud::new(hub.clone(), px));
        let z = hud.scale();
        let screen: Vec2 = px / z;
        let mut raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)), time: Some(start.elapsed().as_secs_f64()), modifiers: mods, events: std::mem::take(&mut input), focused: open, ..Default::default() };
        raw.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(z);
        let own = recorder.load(Ordering::Relaxed);
        let out = ctx.run_ui(raw, |ui| {
            hud.frame(ui.ctx(), screen);
            if own && open {
                crate::kit::mouse(ui.ctx());
            }
        });
        last = Instant::now();
        let delay = out.viewport_output.get(&egui::ViewportId::ROOT).map_or(Duration::MAX, |v| v.repaint_delay);
        next = last.checked_add(delay).filter(|_| delay < Duration::from_secs(86400));
        let want = (!own).then(|| cursor(out.platform_output.cursor_icon));
        if let Some(u) = gpu.as_mut().unwrap().1.draw(&ctx, out, size)? {
            if let Err(e) = conn.surface(id).request(u).await {
                // The surface may have vanished between frames; the event about it is on its way.
                config::log(&format!("surface: {e:#}"));
            }
        }
        if open && want.map(|c| c as u32) != icon.map(|c| c as u32) {
            icon = want;
            conn.request(SetBlockingCursor { cursor: icon }).await?;
        }
    }
}
fn key_of(vk: u8) -> Option<egui::Key> {
    use egui::Key::*;
    Some(match vk {
        8 => Backspace,
        13 => Enter,
        33 => PageUp,
        34 => PageDown,
        35 => End,
        36 => Home,
        37 => ArrowLeft,
        38 => ArrowUp,
        39 => ArrowRight,
        40 => ArrowDown,
        46 => Delete,
        65 => A,
        _ => return None,
    })
}
fn held(k: &Keys, vk: u8) -> bool {
    if cfg!(feature = "selftest") { k.has(vk) } else { win::key_held(vk) }
}
fn sync(k: &mut Keys) {
    if !cfg!(feature = "selftest") {
        k.sync(win::key_held);
    }
}
async fn events_now(e: &mut IpcClientEventStream) -> Option<Option<OverlayEvent>> {
    tokio::select! {
        biased;
        x = e.recv() => Some(x),
        _ = std::future::ready(()) => None,
    }
}
