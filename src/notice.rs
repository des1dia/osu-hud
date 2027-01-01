//! Notifications of the HUD: a small card above the other windows, drawn like the rest of the program.
//! It takes no focus and needs no graphics card: the picture is made by the processor and given to Windows as it is.
use crate::theme::*;
use egui::{Align2, Color32, ColorImage, Context, FontId, Pos2, Rect, Stroke, TextureId, Vec2, epaint, pos2, vec2};
use std::collections::HashMap;

#[derive(Debug, Clone, Default)]
pub struct Notice {
    pub title: String,
    pub text: String,
    /// Where it comes from, on the right.
    pub from: &'static str,
    /// Address of a picture. Without it: the first letter of the title, or the logo if there is no `from`.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub pic: String,
}
const W: f32 = 384.;
/// Room for the shadow.
const EDGE: f32 = 20.;
const CLOSE: f32 = 34.;

/// A finished picture. Colors are premultiplied.
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub px: Vec<Color32>,
}
struct Look {
    ctx: Context,
    soft: Soft,
    face: Option<egui::TextureHandle>,
    logo: Option<egui::TextureHandle>,
    n: Notice,
    scale: f32,
    time: f64,
}
impl Look {
    fn new(n: Notice, face: Option<ColorImage>, scale: f32) -> Self {
        let ctx = Context::default();
        apply(&ctx);
        let load = |name: &str, i: Option<ColorImage>| i.map(|i| ctx.load_texture(name, i, egui::TextureOptions::LINEAR));
        let (face, logo) = (load("face", face), load("logo", crate::images::decode_alpha(include_bytes!("../icon.png"), 96)));
        Self { ctx, soft: Soft::default(), face, logo, n, scale, time: 0. }
    }
    fn draw(&mut self, hover: bool, cross: bool) -> Picture {
        let mut size = Vec2::ZERO;
        let mut out = None;
        // The first pass loads the fonts.
        for _ in 0..2 {
            self.time += 0.1;
            let mut raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(W + EDGE * 2., 400.))), time: Some(self.time), ..Default::default() };
            raw.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(self.scale);
            let (n, face, logo) = (&self.n, &self.face, &self.logo);
            let o = self.ctx.run_ui(raw, |ui| size = card(ui.painter(), n, face.as_ref(), logo.as_ref(), hover, cross));
            for (id, d) in &o.textures_delta.set {
                self.soft.load(*id, d);
            }
            out = Some(o);
        }
        let o = out.unwrap();
        let (w, h) = ((size.x * self.scale).ceil() as usize, (size.y * self.scale).ceil() as usize);
        let mut p = Picture { w, h, px: vec![Color32::TRANSPARENT; w * h] };
        for c in self.ctx.tessellate(o.shapes, o.pixels_per_point) {
            if let epaint::Primitive::Mesh(m) = c.primitive {
                self.soft.mesh(&mut p, &m, c.clip_rect, o.pixels_per_point);
            }
        }
        p
    }
}
/// Returns the size of the picture with the shadow.
fn card(p: &egui::Painter, n: &Notice, face: Option<&egui::TextureHandle>, logo: Option<&egui::TextureHandle>, hover: bool, cross: bool) -> Vec2 {
    const PIC: f32 = 52.;
    let x = EDGE + 16. + PIC + 14.;
    let right = EDGE + W - 16.;
    let mut j = egui::text::LayoutJob::simple(n.text.clone(), FontId::proportional(14.5), c::text(), right - x);
    j.wrap.max_rows = 3;
    let text = p.layout_job(j);
    let h = (48. + text.size().y + 14.).max(84.);
    let r = Rect::from_min_size(pos2(EDGE, EDGE), vec2(W, h));
    p.add(epaint::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(130) }.as_shape(r, 14.));
    p.rect(r, 14., if hover { c::raise() } else { c::ink() }, Stroke::new(1.2, if hover { c::accent() } else { c::line() }), egui::StrokeKind::Inside);

    let f = Rect::from_min_size(r.min + vec2(16., 16.), Vec2::splat(PIC));
    let paint = |t: &egui::TextureHandle, r: Rect, round: f32| {
        let mut s = epaint::RectShape::filled(r, round, Color32::WHITE);
        s.brush = Some(std::sync::Arc::new(epaint::Brush { fill_texture_id: t.id(), uv: Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)) }));
        p.add(s);
    };
    match (face, logo) {
        (Some(t), _) => paint(t, f, PIC / 2.),
        (None, Some(t)) if n.from.is_empty() => paint(t, f, 12.),
        _ => {
            p.circle_filled(f.center(), PIC / 2., c::hover());
            p.text(f.center(), Align2::CENTER_CENTER, n.title.chars().find(|c| c.is_alphanumeric()).map_or("?".into(), |c| c.to_uppercase().to_string()), bold(24.), c::dim());
        }
    }
    // The small logo says whose card this is.
    if let Some(t) = logo.filter(|_| !n.from.is_empty()) {
        let b = Rect::from_center_size(f.max - vec2(5., 5.), Vec2::splat(20.));
        p.rect_filled(b.expand(2.5), 8., if hover { c::raise() } else { c::ink() });
        paint(t, b, 6.);
    }

    let y = r.min.y + 15.;
    let mut end = right;
    if hover {
        let k = pos2(r.max.x - CLOSE / 2. - 3., r.min.y + CLOSE / 2. + 3.);
        if cross {
            p.circle_filled(k, 12., c::line());
        }
        let s = Stroke::new(1.8, if cross { c::text() } else { c::dim() });
        p.line_segment([k + vec2(-4.5, -4.5), k + vec2(4.5, 4.5)], s);
        p.line_segment([k + vec2(-4.5, 4.5), k + vec2(4.5, -4.5)], s);
        end = k.x - 16.;
    }
    let from = p.text(pos2(end, y + 3.), Align2::RIGHT_TOP, n.from, FontId::proportional(12.5), c::dim());
    let mut j = egui::text::LayoutJob::simple_singleline(n.title.clone(), bold(16.), c::text());
    j.wrap = egui::text::TextWrapping::truncate_at_width(from.min.x - x - 12.);
    let g = p.layout_job(j);
    p.galley(pos2(x, y), g, c::text());
    p.galley(pos2(x, y + 27.), text, c::text());
    r.max.to_vec2() + Vec2::splat(EDGE)
}

/// Draws what egui draws, without a graphics card.
#[derive(Default)]
pub struct Soft {
    textures: HashMap<TextureId, (usize, usize, Vec<Color32>)>,
}
impl Soft {
    pub fn load(&mut self, id: TextureId, d: &epaint::ImageDelta) {
        let epaint::ImageData::Color(i) = &d.image;
        let [w, h] = i.size;
        let Some([x, y]) = d.pos else {
            self.textures.insert(id, (w, h, i.pixels.clone()));
            return;
        };
        if let Some((tw, th, t)) = self.textures.get_mut(&id) {
            for k in 0..h.min(th.saturating_sub(y)) {
                let n = w.min(tw.saturating_sub(x));
                t[(y + k) * *tw + x..][..n].copy_from_slice(&i.pixels[k * w..][..n]);
            }
        }
    }
    pub fn mesh(&self, out: &mut Picture, m: &epaint::Mesh, clip: Rect, scale: f32) {
        let Some((tw, th, tex)) = self.textures.get(&m.texture_id) else { return };
        let edge = |v: f32, max: usize| (v * scale).round().clamp(0., max as f32) as i64;
        let (cx, cy) = ((edge(clip.min.x, out.w), edge(clip.max.x, out.w)), (edge(clip.min.y, out.h), edge(clip.max.y, out.h)));
        let at = |x: i64, y: i64| tex[y.clamp(0, *th as i64 - 1) as usize * tw + x.clamp(0, *tw as i64 - 1) as usize].to_array();
        for t in m.indices.as_chunks::<3>().0 {
            let mut v = [0, 1, 2].map(|i| &m.vertices[t[i] as usize]);
            // Whole numbers, so that triangles side by side neither overlap nor leave a gap.
            const ONE: i64 = 256;
            let fix = |p: Pos2| ((p.x * scale * ONE as f32).round() as i64, (p.y * scale * ONE as f32).round() as i64);
            let mut q = v.map(|v| fix(v.pos));
            let cross = |a: (i64, i64), b: (i64, i64), p: (i64, i64)| (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
            let mut area = cross(q[0], q[1], q[2]);
            if area == 0 {
                continue;
            }
            if area < 0 {
                v.swap(1, 2);
                q.swap(1, 2);
                area = -area;
            }
            // A pixel right on a shared edge belongs to one triangle only.
            let own = |a: (i64, i64), b: (i64, i64)| if (a.1 == b.1 && b.0 > a.0) || b.1 < a.1 { 0 } else { -1 };
            let bias = [own(q[1], q[2]), own(q[2], q[0]), own(q[0], q[1])];
            let span = |f: fn(&(i64, i64)) -> i64, c: (i64, i64)| {
                let (lo, hi) = (q.iter().map(f).min().unwrap(), q.iter().map(f).max().unwrap());
                (lo.div_euclid(ONE).max(c.0), (hi.div_euclid(ONE) + 1).min(c.1))
            };
            let (xs, ys) = (span(|p| p.0, cx), span(|p| p.1, cy));
            let flat = v[0].uv == v[1].uv && v[1].uv == v[2].uv;
            let look = |u: f32, w: f32| {
                let (x, y) = (u * *tw as f32 - 0.5, w * *th as f32 - 0.5);
                let (x0, y0) = (x.floor(), y.floor());
                let (fx, fy) = (x - x0, y - y0);
                let (x0, y0) = (x0 as i64, y0 as i64);
                let (a, b, c, d) = (at(x0, y0), at(x0 + 1, y0), at(x0, y0 + 1), at(x0 + 1, y0 + 1));
                std::array::from_fn::<f32, 4, _>(|i| {
                    let top = a[i] as f32 * (1. - fx) + b[i] as f32 * fx;
                    let low = c[i] as f32 * (1. - fx) + d[i] as f32 * fx;
                    (top * (1. - fy) + low * fy) / 255.
                })
            };
            let one = look(v[0].uv.x, v[0].uv.y);
            let colors = v.map(|v| v.color.to_array().map(f32::from));
            for y in ys.0..ys.1 {
                for x in xs.0..xs.1 {
                    let p = (x * ONE + ONE / 2, y * ONE + ONE / 2);
                    let w = [cross(q[1], q[2], p), cross(q[2], q[0], p), cross(q[0], q[1], p)];
                    if (0..3).any(|i| w[i] + bias[i] < 0) {
                        continue;
                    }
                    let k = w.map(|w| w as f32 / area as f32);
                    let t = if flat { one } else { look(k[0] * v[0].uv.x + k[1] * v[1].uv.x + k[2] * v[2].uv.x, k[0] * v[0].uv.y + k[1] * v[1].uv.y + k[2] * v[2].uv.y) };
                    let c: [f32; 4] = std::array::from_fn(|i| (k[0] * colors[0][i] + k[1] * colors[1][i] + k[2] * colors[2][i]) * t[i]);
                    let d = &mut out.px[y as usize * out.w + x as usize];
                    let was = d.to_array();
                    let keep = 1. - c[3] / 255.;
                    let [r, g, b, a] = std::array::from_fn(|i| (c[i] + was[i] as f32 * keep).round().clamp(0., 255.) as u8);
                    *d = Color32::from_rgba_premultiplied(r, g, b, a);
                }
            }
        }
    }
}

#[cfg(not(windows))]
#[allow(dead_code)]
pub fn show(n: Notice, _click: impl Fn() + Send + 'static) {
    eprintln!("notice: {}: {}", n.title, n.text);
    let _ = (Look::new(n, None, 1.).draw(false, false).w, CLOSE);
}
#[cfg(not(windows))]
pub fn clear() {}
#[cfg(not(windows))]
pub fn busy() -> bool {
    false
}
#[cfg(windows)]
pub use real::{busy, clear, show};
#[cfg(windows)]
mod real {
    use super::*;
    use std::{
        cell::Cell,
        sync::{
            Mutex, OnceLock,
            atomic::{AtomicU32, Ordering::SeqCst},
            mpsc,
        },
        time::{Duration, Instant},
    };
    use windows::{
        Win32::{
            Foundation::*,
            Graphics::Gdi::*,
            System::LibraryLoader::GetModuleHandleW,
            UI::{
                Controls::WM_MOUSELEAVE,
                HiDpi::GetDpiForWindow,
                Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
                WindowsAndMessaging::*,
            },
        },
        core::w,
    };
    type Click = Box<dyn Fn() + Send>;
    static TX: OnceLock<Mutex<mpsc::Sender<(u32, Notice, Click)>>> = OnceLock::new();
    /// Cards from before the last `clear` are not shown.
    static AGE: AtomicU32 = AtomicU32::new(0);
    /// Cards that wait or are on the screen.
    static LEFT: AtomicU32 = AtomicU32::new(0);
    const STAY: Duration = Duration::from_secs(7);
    const MOVE: Duration = Duration::from_millis(200);

    pub fn show(n: Notice, click: impl Fn() + Send + 'static) {
        #[cfg(feature = "demo")]
        crate::config::log(&format!("notice: {:?} {:?}", n.title, n.text));
        let tx = TX.get_or_init(|| {
            let (tx, rx) = mpsc::channel::<(u32, Notice, Click)>();
            std::thread::spawn(move || {
                for (age, n, click) in rx {
                    if age == AGE.load(SeqCst) {
                        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe { run(age, n) }));
                        match r {
                            Ok(Ok(true)) => click(),
                            Ok(Err(e)) => crate::config::log(&format!("notice: {e}")),
                            _ => {}
                        }
                    }
                    LEFT.fetch_sub(1, SeqCst);
                }
            });
            Mutex::new(tx)
        });
        LEFT.fetch_add(1, SeqCst);
        if let Ok(tx) = tx.lock() {
            let _ = tx.send((AGE.load(SeqCst), n, Box::new(click)));
        }
    }
    /// Takes away the card on the screen and those that wait.
    pub fn clear() {
        AGE.fetch_add(1, SeqCst);
    }
    pub fn busy() -> bool {
        LEFT.load(SeqCst) > 0
    }
    thread_local! {
        static MOUSE: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
        static HIT: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
        static SHUT: Cell<bool> = const { Cell::new(false) };
    }
    extern "system" fn takes(h: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
        let at = (b.0 as i16 as i32, (b.0 >> 16) as i16 as i32);
        match m {
            WM_MOUSEMOVE => {
                if MOUSE.replace(Some(at)).is_none() {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = unsafe { TrackMouseEvent(&mut t) };
                }
            }
            WM_MOUSELEAVE => MOUSE.set(None),
            WM_LBUTTONUP => HIT.set(Some(at)),
            WM_RBUTTONUP => SHUT.set(true),
            // The game or the browser below keeps the keyboard.
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            _ => return unsafe { DefWindowProcW(h, m, a, b) },
        }
        LRESULT(0)
    }
    /// Shows one card. True: the player has clicked it.
    unsafe fn run(age: u32, n: Notice) -> windows::core::Result<bool> {
        unsafe {
            let face = (!n.pic.is_empty()).then(|| crate::images::fetch(&crate::images::Job::avatar(&n.pic))).flatten();
            let me = GetModuleHandleW(None)?;
            let class = WNDCLASSW { lpfnWndProc: Some(takes), hInstance: me.into(), lpszClassName: w!("osu-hud-notice"), hCursor: LoadCursorW(None, IDC_HAND)?, ..Default::default() };
            RegisterClassW(&class);
            let h = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class.lpszClassName, w!("osu! HUD message"), WS_POPUP, 0, 0, 1, 1, None, None, Some(me.into()), None)?;
            (MOUSE.set(None), HIT.set(None), SHUT.set(false));
            let scale = (GetDpiForWindow(h) as f32 / 96.).clamp(1., 4.);
            let mut look = Look::new(n, face, scale);
            let mut area = RECT::default();
            SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut area).cast()), Default::default())?;
            let mut pic = Dib::new(&look.draw(false, false))?;
            let gap = (8. * scale - EDGE * scale) as i32;
            // The card comes from the right and goes back there.
            let put = |pic: &Dib, k: f32| pic.put(h, area.right - pic.w - gap + ((1. - k) * 60. * scale) as i32, area.bottom - pic.h - gap, (k * 255.) as u8);
            put(&pic, 0.)?;
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            let (start, mut until, mut leave, mut state, mut hit) = (Instant::now(), Instant::now() + STAY, None::<Instant>, (false, false), false);
            loop {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
                let now = Instant::now();
                let inside = |p: (i32, i32)| p.0 as f32 > pic.w as f32 - (EDGE + CLOSE) * scale && (p.1 as f32) < (EDGE + CLOSE) * scale;
                let new = (MOUSE.get().is_some(), MOUSE.get().is_some_and(inside));
                if new.0 {
                    // Nothing runs away from under the hand.
                    until = until.max(now + Duration::from_millis(2500));
                }
                if let Some(p) = HIT.take() {
                    hit = !inside(p);
                    leave = leave.or(Some(now));
                }
                if leave.is_none() && (now >= until || SHUT.get() || age != AGE.load(SeqCst)) {
                    leave = Some(now);
                }
                let part = |t: Instant| (now - t).as_secs_f32() / MOVE.as_secs_f32();
                let k = leave.map_or(part(start), |t| 1. - part(t)).clamp(0., 1.);
                if leave.is_some() && k <= 0. {
                    break;
                }
                let moving = k < 1.;
                if new != state && leave.is_none() {
                    state = new;
                    pic = Dib::new(&look.draw(new.0, new.1))?;
                    put(&pic, k)?;
                } else if moving || now - start < MOVE * 2 {
                    put(&pic, 1. - (1. - k) * (1. - k))?;
                }
                MsgWaitForMultipleObjectsEx(None, if moving || now - start < MOVE * 2 { 12 } else { 150 }, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
            let _ = DestroyWindow(h);
            Ok(hit)
        }
    }
    /// A picture in the memory of Windows.
    struct Dib {
        dc: HDC,
        map: HBITMAP,
        old: HGDIOBJ,
        w: i32,
        h: i32,
    }
    impl Dib {
        unsafe fn new(p: &Picture) -> windows::core::Result<Self> {
            unsafe {
                let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: p.w as i32, biHeight: -(p.h as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() };
                let mut bits = std::ptr::null_mut();
                let map = CreateDIBSection(None, &BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0)?;
                for (to, c) in std::slice::from_raw_parts_mut(bits as *mut [u8; 4], p.w * p.h).iter_mut().zip(&p.px) {
                    *to = [c.b(), c.g(), c.r(), c.a()];
                }
                let dc = CreateCompatibleDC(None);
                let old = SelectObject(dc, map.into());
                Ok(Self { dc, map, old, w: p.w as i32, h: p.h as i32 })
            }
        }
        unsafe fn put(&self, h: HWND, x: i32, y: i32, alpha: u8) -> windows::core::Result<()> {
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8 };
            unsafe { UpdateLayeredWindow(h, None, Some(&POINT { x, y }), Some(&SIZE { cx: self.w, cy: self.h }), Some(self.dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA) }
        }
    }
    impl Drop for Dib {
        fn drop(&mut self) {
            unsafe {
                SelectObject(self.dc, self.old);
                let _ = DeleteObject(self.map.into());
                let _ = DeleteDC(self.dc);
            }
        }
    }
}

#[cfg(test)]
#[test]
fn picture() {
    let n = Notice { title: "Quiet Fox".into(), text: "gg! did you see the new map? it has a stream at the end that you will like, I got 97% but the last part broke my combo and I had to start again, twice, and then once more just to be sure".into(), from: "osu! chat", pic: String::new() };
    let face = std::env::var("HUD_SHOT").ok().and_then(|d| crate::images::decode(&std::fs::read(format!("{d}/face")).ok()?, 128));
    for (name, n, face, state, scale) in [
        ("long", n.clone(), face.clone(), (false, false), 1.5),
        ("hover", Notice { text: "hi! wanna play multi?".into(), ..n.clone() }, face, (true, true), 1.),
        ("logo", Notice { title: "osu! HUD is in the tray".into(), text: "Click the icon to open it. A right click closes it.".into(), ..Default::default() }, None, (false, false), 1.5),
        ("letter", Notice { text: "ok".into(), ..n }, None, (false, false), 1.),
    ] {
        let p = Look::new(n, face, scale).draw(state.0, state.1);
        let at = |x: f32, y: f32| p.px[(y * scale) as usize * p.w + (x * scale) as usize];
        assert!(p.w as f32 >= (W + EDGE * 2.) * scale && at(0., 0.).a() == 0, "{name}: the corner is see-through");
        let inside = if state.0 { c::raise() } else { c::ink() };
        assert_eq!(at(EDGE + W / 2., EDGE + 6.), inside, "{name}: the card is solid");
        assert!(p.px.iter().all(|c| c.r() <= c.a() && c.g() <= c.a() && c.b() <= c.a()), "{name}: Windows needs premultiplied colors");
        // Something is written there.
        assert!((0..120).any(|x| at(EDGE + 84. + x as f32, EDGE + 25.).r() > 150), "{name}");
        if let Ok(d) = std::env::var("HUD_SHOT") {
            let raw: Vec<u8> = p.px.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
            image::save_buffer(format!("{d}/{name}.png"), &raw, p.w as u32, p.h as u32, image::ExtendedColorType::Rgba8).unwrap();
        }
    }
}
