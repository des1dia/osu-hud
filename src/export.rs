//! Video of a replay. Drawn in a hidden window on its own thread, so the launcher stays free.
use parking_lot::Mutex;
use crate::{player::Prefs, win};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32},
    },
    time::Instant,
};

#[derive(Clone, Copy, PartialEq)]
pub struct Opts {
    pub h: usize,
    pub fps: u32,
    pub sound: bool,
    pub speed: f64,
    pub range: Option<(f64, f64)>,
}
impl Default for Opts {
    fn default() -> Self {
        Self { h: 1080, fps: 60, sound: true, speed: 1., range: None }
    }
}
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Source {
    pub play: crate::view::Play,
    pub map: PathBuf,
    pub osu: PathBuf,
    pub prefs: Prefs,
    pub name: String,
}
pub struct Job {
    pub name: String,
    pub done: AtomicU32,
    pub total: AtomicU32,
    pub stop: AtomicBool,
    pub end: Mutex<Option<Result<PathBuf, String>>>,
    pub start: Instant,
}
static JOB: Mutex<Option<Arc<Job>>> = Mutex::new(None);
pub fn current() -> Option<Arc<Job>> {
    JOB.lock().clone()
}
pub fn busy() -> bool {
    current().is_some_and(|j| j.end.lock().is_none())
}
pub fn clear() {
    *JOB.lock() = None;
}
pub fn folder() -> PathBuf {
    win::videos().unwrap_or_else(crate::config::data_dir).join("osu! HUD")
}
pub fn start(s: Source, o: Opts, wake: impl Fn() + Send + 'static) {
    if busy() {
        return;
    }
    let j = Arc::new(Job { name: s.name.clone(), done: 0.into(), total: 0.into(), stop: false.into(), end: Mutex::new(None), start: Instant::now() });
    *JOB.lock() = Some(j.clone());
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(s, o, &j))).unwrap_or_else(|_| Err(anyhow::anyhow!("something broke inside the renderer")));
        if let Err(e) = &r {
            crate::config::log(&format!("Video: {e:#}"));
        }
        *j.end.lock() = Some(r.map_err(|e| format!("{e:#}")));
        wake();
    });
}
#[cfg(not(windows))]
fn run(_: Source, _: Opts, _: &Job) -> anyhow::Result<PathBuf> {
    let _ = (folder(), win::file_name(""));
    anyhow::bail!("Windows only")
}
#[cfg(windows)]
fn run(s: Source, o: Opts, j: &Job) -> anyhow::Result<PathBuf> {
    use crate::{audio::Audio, mp4, theme, view};
    use anyhow::{Context, anyhow};
    use eframe::{egui, egui_glow, glow::{self, HasContext}};
    use std::sync::{atomic::Ordering::Relaxed, mpsc};

    let (w, h) = (o.h * 16 / 9, o.h);
    let gl = Arc::new(gl::Window::new().context("cannot start OpenGL")?);
    let g = gl.gl.clone();
    let mut painter = egui_glow::Painter::new(g.clone(), "", None, false).map_err(|e| anyhow!("OpenGL: {e}"))?;
    let fbo = unsafe {
        let t = g.create_texture().map_err(|e| anyhow!(e))?;
        g.bind_texture(glow::TEXTURE_2D, Some(t));
        g.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w as i32, h as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
        g.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
        let f = g.create_framebuffer().map_err(|e| anyhow!(e))?;
        g.bind_framebuffer(glow::FRAMEBUFFER, Some(f));
        g.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(t), 0);
        if g.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
            anyhow::bail!("OpenGL cannot draw a {w}×{h} picture");
        }
        f
    };

    let ctx = egui::Context::default();
    theme::apply(&ctx);
    // The volume on screen is not used here: the file must be neither silent nor deafening.
    let p = Prefs { muted: false, master: 0.6, ..s.prefs.clone() };
    let l = view::load(s.play, s.map, s.osu.clone(), p.clone())?;
    let sound = Audio::offline();
    let mut v = view::View::new(&ctx, l, sound.clone(), s.osu, &p);
    let (a, b) = o.range.unwrap_or(v.bounds());
    let step = v.film(o.speed, a) * 1000. / o.fps as f64;
    if o.sound {
        v.wait_track(&j.stop);
    }
    let total = ((b - a) / step).ceil().max(1.) as u32;
    j.total.store(total, Relaxed);

    let dir = folder();
    std::fs::create_dir_all(&dir).context("cannot create the video folder")?;
    let base = win::file_name(&s.name);
    let out = (1..).map(|n| dir.join(if n == 1 { format!("{base}.mp4") } else { format!("{base} ({n}).mp4") })).find(|p| !p.exists()).unwrap();
    let part = out.with_extension("part");

    let (tx, rx) = mpsc::sync_channel::<(Vec<u8>, Vec<[f32; 2]>)>(3);
    let (back, free) = mpsc::channel::<Vec<u8>>();
    let r = std::thread::scope(|sc| -> anyhow::Result<()> {
        let part = &part;
        let enc = sc.spawn(move || -> anyhow::Result<()> {
            let mut f = mp4::Writer::new(part, w, h, o.fps, o.sound)?;
            for (img, pcm) in rx {
                f.frame(&img)?;
                f.sound(&pcm)?;
                j.done.fetch_add(1, Relaxed);
                let _ = back.send(img);
            }
            f.finish()
        });
        let ppp = h as f32 / 720.;
        for n in 0..total {
            if j.stop.load(Relaxed) {
                break;
            }
            let mut raw = egui::RawInput { time: Some(n as f64 / o.fps as f64), screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280., 720.))), max_texture_side: Some(painter.max_texture_side()), ..Default::default() };
            raw.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
            let f = ctx.run_ui(raw, |ui| v.shot(ui, a + step * n as f64, &p));
            let prims = ctx.tessellate(f.shapes, f.pixels_per_point);
            let mut img = free.try_recv().unwrap_or_default();
            img.resize(w * h * 4, 0);
            unsafe {
                g.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                painter.clear([w as u32, h as u32], [0., 0., 0., 1.]);
                painter.paint_and_update_textures([w as u32, h as u32], f.pixels_per_point, &prims, &f.textures_delta);
                g.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                g.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
                g.read_pixels(0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut img)));
            }
            let mut pcm = vec![[0f32; 2]; if o.sound { mp4::RATE / o.fps as usize } else { 0 }];
            sound.render(&mut pcm);
            if tx.send((img, pcm)).is_err() {
                break;
            }
        }
        drop(tx);
        enc.join().map_err(|_| anyhow!("the encoder stopped"))?
    });
    painter.destroy();
    if r.is_err() || j.stop.load(Relaxed) {
        let _ = std::fs::remove_file(&part);
        r?;
        anyhow::bail!("Cancelled");
    }
    std::fs::rename(&part, &out).context("cannot save the video file")?;
    Ok(out)
}

#[cfg(windows)]
mod gl {
    use anyhow::{Context, Result};
    use eframe::glow;
    use std::sync::Arc;
    use windows::{
        Win32::{
            Foundation::HWND,
            Graphics::{Gdi::*, OpenGL::*},
            System::LibraryLoader::{GetProcAddress, LoadLibraryW},
            UI::WindowsAndMessaging::*,
        },
        core::{PCSTR, w},
    };
    pub struct Window {
        pub gl: Arc<glow::Context>,
        w: HWND,
        dc: HDC,
        rc: HGLRC,
    }
    impl Window {
        pub fn new() -> Result<Self> {
            unsafe {
                let w = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("osu! HUD video"), WS_POPUP, 0, 0, 16, 16, None, None, None, None)?;
                let dc = GetDC(Some(w));
                let pf = PIXELFORMATDESCRIPTOR { nSize: size_of::<PIXELFORMATDESCRIPTOR>() as u16, nVersion: 1, dwFlags: PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER, iPixelType: PFD_TYPE_RGBA, cColorBits: 32, ..Default::default() };
                SetPixelFormat(dc, ChoosePixelFormat(dc, &pf), &pf)?;
                let rc = wglCreateContext(dc)?;
                wglMakeCurrent(dc, rc)?;
                let lib = LoadLibraryW(w!("opengl32.dll")).context("no opengl32.dll")?;
                let gl = glow::Context::from_loader_function_cstr(|n| {
                    let n = PCSTR(n.as_ptr() as _);
                    let p = wglGetProcAddress(n).map_or(0isize, |f| f as usize as isize);
                    if matches!(p, -1..=3) { GetProcAddress(lib, n).map_or(std::ptr::null(), |f| f as *const _) } else { p as *const _ }
                });
                Ok(Self { gl: Arc::new(gl), w, dc, rc })
            }
        }
    }
    impl Drop for Window {
        fn drop(&mut self) {
            unsafe {
                let _ = wglMakeCurrent(HDC::default(), HGLRC::default());
                let _ = wglDeleteContext(self.rc);
                ReleaseDC(Some(self.w), self.dc);
                let _ = DestroyWindow(self.w);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn names() {
        assert_eq!(crate::win::file_name("a: b/c? \"d\" <e>|*..."), "a b c d e");
    }
}
