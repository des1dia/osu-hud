//! A transparent window above the screen, for borderless and windowed modes.
use crate::{engine::Hub, engine::Io, theme, ui::Hud};
use eframe::egui::{self, ViewportCommand as V};
use std::sync::Arc;

struct App {
    hud: Option<Hud>,
    hub: Arc<Hub>,
    open: bool,
    want: Option<(f32, u32)>,
    #[cfg(windows)]
    wheel: crate::wheel::Wheel,
}
pub fn run(hub: Arc<Hub>) -> anyhow::Result<()> {
    let vp = egui::ViewportBuilder::default().with_title("osu! HUD Overlay").with_decorations(false).with_transparent(true).with_always_on_top().with_taskbar(false).with_mouse_passthrough(true).with_active(false).with_resizable(false).with_position([0., 0.]).with_inner_size([1280., 720.]);
    hub.status(true, "Waiting for osu!. The overlay shows while the game is active.");
    eframe::run_native("osu! HUD Overlay", eframe::NativeOptions { viewport: vp, ..Default::default() }, Box::new(move |cc| {
        theme::apply(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        hub.on_wake(Box::new(move || ctx.request_repaint()));
        #[cfg(windows)]
        hotkey(hub.clone());
        if std::env::var_os("HUD_DEMO").is_some() {
            hub.update(|s| s.menu = true);
        }
        #[cfg(windows)]
        let wheel = {
            let ctx = cc.egui_ctx.clone();
            crate::wheel::Wheel::new(move || ctx.request_repaint())
        };
        Ok(Box::new(App {
            hud: None,
            hub,
            open: false,
            want: None,
            #[cfg(windows)]
            wheel,
        }))
    }))
    .map_err(|e| anyhow::anyhow!("{e}"))
}
impl eframe::App for App {
    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] {
        [0.; 4]
    }
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        // The last place of the mouse counts while the menu is open, as in fullscreen.
        if self.open {
            raw.events.retain(|e| !matches!(e, egui::Event::PointerGone));
        }
        #[cfg(windows)]
        {
            use egui::Event::MouseWheel;
            self.wheel.open(self.open);
            let judge = &mut self.wheel.judge;
            raw.events.retain(|e| !matches!(e, MouseWheel { .. }) || judge.normal(std::time::Instant::now()));
            let here = self.open && (raw.focused || self.hub.state.lock().focused);
            let missed = self.wheel.missed(here);
            if missed != 0. {
                raw.events.push(MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0., missed), phase: egui::TouchPhase::Move, modifiers: raw.modifiers });
            } else if let Some(t) = self.wheel.judge.next() {
                _ctx.request_repaint_after(t.saturating_duration_since(std::time::Instant::now()));
            }
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, _f: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        match self.want {
            None => {
                let Some(m) = ctx.input(|i| i.viewport().monitor_size).filter(|m| m.x > 0.) else { return ctx.request_repaint() };
                // One pixel less than the screen: otherwise Windows takes the window for a fullscreen one and drops transparency.
                ctx.send_viewport_cmd(V::InnerSize(m - egui::vec2(0., 1.)));
                self.want = Some((m.x, 0));
                return ctx.request_repaint();
            }
            Some((w, n)) if n < 60 && (ctx.content_rect().width() - w).abs() > 2. => {
                self.want = Some((w, n + 1));
                return ctx.request_repaint();
            }
            Some((w, _)) => self.want = Some((w, 60)),
        }
        let (menu, focused, quit) = {
            let s = self.hub.state.lock();
            (s.menu, s.focused, s.quit)
        };
        if quit {
            self.hub.finish("the Stop button", false);
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            // The open overlay has the focus, so Alt+F4 comes here. The player means the game.
            ctx.send_viewport_cmd(V::CancelClose);
            self.hub.update(|s| s.menu = false);
            if let Some(p) = crate::win::find_osu() {
                crate::win::close(p);
            }
        }
        if menu != self.open {
            self.open = menu;
            ctx.send_viewport_cmd(V::MousePassthrough(!menu));
            if menu {
                ctx.send_viewport_cmd(V::Focus);
            }
        }
        if menu {
            let (esc, f5) = ctx.input(|i| (i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::F5)));
            if f5 {
                self.hub.io(Io::Scan);
            }
            if esc {
                self.hub.update(|s| s.menu = false);
            }
        }
        let size = ctx.content_rect().size();
        let hud = self.hud.get_or_insert_with(|| Hud::new(self.hub.clone(), size));
        if focused || menu || std::env::var_os("HUD_DEMO").is_some() {
            hud.frame(&ctx, size);
        }
        let z = hud.scale();
        if (ctx.zoom_factor() - z).abs() > 0.01 {
            ctx.set_zoom_factor(z);
        }
    }
}
/// The hotkey is taken only while osu! is active.
#[cfg(windows)]
fn hotkey(hub: Arc<Hub>) {
    use windows::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
    std::thread::spawn(move || unsafe {
        let h = &hub.cfg.hotkey;
        let mut m = MOD_NOREPEAT;
        for (on, f) in [(h.ctrl, MOD_CONTROL), (h.shift, MOD_SHIFT), (h.alt, MOD_ALT)] {
            if on {
                m |= f;
            }
        }
        let (mut on, mut said) = (false, false);
        loop {
            // A layered window may stay invisible until its attributes are set.
            if let Ok(w) = FindWindowW(None, windows::core::w!("osu! HUD Overlay")) {
                let layered = GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 != 0;
                if layered && GetLayeredWindowAttributes(w, None, None, None).is_err() {
                    let _ = SetLayeredWindowAttributes(w, windows::Win32::Foundation::COLORREF(0), 255, LWA_ALPHA);
                }
            }
            let want = {
                let s = hub.state.lock();
                s.focused || s.menu
            };
            if want != on {
                if want {
                    on = RegisterHotKey(None, 1, m, h.vk as u32).is_ok();
                    if !said {
                        said = true;
                        hub.status(on, if on { "Overlay is running" } else { "The hotkey is taken by another program" });
                    }
                } else {
                    let _ = UnregisterHotKey(None, 1);
                    on = false;
                }
            }
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_HOTKEY {
                    hub.update(|s| s.menu = !s.menu);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
    });
}
