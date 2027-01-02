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
    /// The shorter side.
    pub h: usize,
    /// For phones: higher than wide.
    pub tall: bool,
    pub fps: u32,
    pub best: bool,
    /// Fast moves are drawn several times in a frame and mixed. At 60 frames per second the cursor looks even then.
    pub blur: bool,
    pub sound: bool,
    pub speed: f64,
    pub range: Option<(f64, f64)>,
}
impl Default for Opts {
    fn default() -> Self {
        Self { h: 1080, tall: false, fps: 60, best: true, blur: true, sound: true, speed: 1., range: None }
    }
}
impl Opts {
    #[cfg_attr(not(windows), allow(dead_code))]
    fn qp(&self) -> i32 {
        if self.best { 18 } else { 24 }
    }
    /// Megabytes, roughly: a bright picture with many details takes more.
    pub fn size(&self, secs: f32) -> f32 {
        let base = self.h.pow(2) as f32 / 720f32.powi(2) * if self.best { 1.1 } else { 0.55 };
        (base * (self.fps as f32 / 60.).powf(0.7) + 0.024) * secs
    }
}
/// How long the shutter is open: a part of the time of one frame.
const OPEN: f64 = 0.5;
/// How often to draw a frame in which the cursor goes this far, in pixels.
fn times(far: f32) -> usize {
    // Never fewer than three: otherwise the rings of notes are sharp in one frame and soft in the next.
    (far * OPEN as f32 / 3.).ceil().clamp(3., 20.) as usize
}
/// When to draw the picture `i` of `count`, in frames from the middle of the shutter.
/// The average is always 0. It was not in 8.7: a frame with a fast cursor was a quarter of a frame late, and all notes jerked.
fn moment(i: usize, count: usize) -> f64 {
    #[cfg(feature = "demo")]
    if std::env::var_os("HUD_OLDBLUR").is_some() {
        return i as f64 / count as f64 * OPEN;
    }
    ((i as f64 + 0.5) / count as f64 - 0.5) * OPEN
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
/// Videos without the window, for checks. `o`: size, tall, frames, best, from, to, seconds of the result.
#[cfg(feature = "demo")]
pub fn by_hand(args: &[String], o: &str) {
    let n: Vec<f64> = o.split(',').map(|x| x.parse().unwrap()).collect();
    let arg = |k: &str| args.iter().skip_while(|a| *a != k).nth(1).cloned().unwrap();
    let map = PathBuf::from(arg("--map"));
    let osu = map.ancestors().nth(3).unwrap().to_path_buf();
    let play = if args.iter().any(|a| a == "--replay") { crate::view::Play::Replay(arg("--replay").into()) } else { crate::view::Play::Auto(0) };
    let opts = Opts { h: n[0] as usize, tall: n[1] != 0., fps: n[2] as u32, best: n[3] != 0., range: (n[5] > n[4]).then_some((n[4], n[5])), ..Default::default() };
    start(Source { play, map, osu, prefs: Prefs::load(), name: format!("check-{}{}{}", o.split(',').next().unwrap(), if opts.tall { "v" } else { "w" }, opts.fps) }, opts, || {});
    while busy() {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    println!("{:?}", current().unwrap().end.lock());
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

    let long = o.h * 16 / 9;
    let (w, h) = if o.tall { (o.h, long) } else { (long, o.h) };
    let view_size = if o.tall { egui::vec2(720., 1280.) } else { egui::vec2(1280., 720.) };
    let gl = Arc::new(gl::Window::new().context("cannot start OpenGL")?);
    let g = gl.gl.clone();
    let mut painter = egui_glow::Painter::new(g.clone(), "", None, false).map_err(|e| anyhow!("OpenGL: {e}"))?;
    let (shot, fbo) = gl::target(&g, w, h, 0)?;
    // Without the mixer the video is still fine, only not as even.
    let mix = if o.blur { gl::Mixer::new(&g, w, h).map_err(|e| crate::config::log(&format!("Video without motion blur: {e:#}"))).ok() } else { None };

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
    let scene = if o.tall { &p.look.tall } else { &p.look.wide };
    let play = ((b - a) / step).ceil().max(1.) as u32;
    // The result window comes after the last frame of the play.
    let more = if scene.result { (scene.secs * o.fps as f32).round() as u32 } else { 0 };
    let total = play + more;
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
            let mut f = mp4::Writer::new(part, w, h, o.fps, o.sound, o.qp())?;
            for (img, pcm) in rx {
                f.frame(&img)?;
                f.sound(&pcm)?;
                j.done.fetch_add(1, Relaxed);
                let _ = back.send(img);
            }
            f.finish()
        });
        let ppp = o.h as f32 / 720.;
        for n in 0..total {
            if j.stop.load(Relaxed) {
                break;
            }
            let at = a + step * n.min(play) as f64;
            let past = n.saturating_sub(play) as f32 / o.fps as f32;
            if n == play {
                v.hush();
            }
            let count = if mix.is_some() && n < play { times(v.far(at, at + step, o.tall) * ppp) } else { 1 };
            for i in 0..count {
                let part = moment(i, count);
                let mut raw = egui::RawInput { time: Some((n as f64 + 0.5 + part) / o.fps as f64), screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, view_size)), max_texture_side: Some(painter.max_texture_side()), ..Default::default() };
                raw.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
                let f = ctx.run_ui(raw, |ui| v.shot(ui, at + step * part, at, past, &p));
                let prims = ctx.tessellate(f.shapes, f.pixels_per_point);
                unsafe { g.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo)) };
                painter.clear([w as u32, h as u32], [0., 0., 0., 1.]);
                painter.paint_and_update_textures([w as u32, h as u32], f.pixels_per_point, &prims, &f.textures_delta);
                // Every frame takes the same way, also those with one picture: otherwise the whole background changes by a hair.
                if let Some(m) = &mix {
                    m.add(shot, i == 0, 1. / count as f32);
                }
            }
            let mut img = free.try_recv().unwrap_or_default();
            img.resize(w * h * 4, 0);
            unsafe {
                g.bind_framebuffer(glow::FRAMEBUFFER, Some(mix.as_ref().map_or(fbo, |m| m.sum)));
                g.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
                g.read_pixels(0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut img)));
            }
            let mut pcm = vec![[0f32; 2]; if o.sound { mp4::RATE / o.fps as usize } else { 0 }];
            sound.render(&mut pcm);
            if n >= play {
                // The music goes away together with the picture.
                let k = ((total - n) as f32 / more as f32).clamp(0., 1.);
                pcm.iter_mut().flatten().for_each(|x| *x *= k);
            }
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
    use anyhow::{Context, Result, anyhow};
    use eframe::glow::{self, HasContext};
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
    /// A picture to draw into. `deep`: with numbers after the point, for adding many pictures up. 1: about three digits, 2: seven.
    pub fn target(g: &glow::Context, w: usize, h: usize, deep: u8) -> Result<(glow::Texture, glow::Framebuffer)> {
        unsafe {
            let t = g.create_texture().map_err(|e| anyhow!(e))?;
            g.bind_texture(glow::TEXTURE_2D, Some(t));
            let (kind, each) = [(glow::RGBA8, glow::UNSIGNED_BYTE), (glow::RGBA16F, glow::HALF_FLOAT), (glow::RGBA32F, glow::FLOAT)][deep as usize];
            g.tex_image_2d(glow::TEXTURE_2D, 0, kind as i32, w as i32, h as i32, 0, glow::RGBA, each, glow::PixelUnpackData::Slice(None));
            for k in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                g.tex_parameter_i32(glow::TEXTURE_2D, k, glow::NEAREST as i32);
            }
            let f = g.create_framebuffer().map_err(|e| anyhow!(e))?;
            g.bind_framebuffer(glow::FRAMEBUFFER, Some(f));
            g.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(t), 0);
            if g.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                anyhow::bail!("OpenGL cannot draw a {w}×{h} picture");
            }
            Ok((t, f))
        }
    }
    /// Mixes several pictures into one.
    pub struct Mixer {
        g: Arc<glow::Context>,
        pub sum: glow::Framebuffer,
        prog: glow::Program,
        vao: glow::VertexArray,
        size: (i32, i32),
    }
    impl Mixer {
        pub fn new(g: &Arc<glow::Context>, w: usize, h: usize) -> Result<Self> {
            // One large triangle covers the picture.
            const V: &str = "#version 130\nvoid main(){vec2 p=vec2(gl_VertexID==1?3.:-1.,gl_VertexID==2?3.:-1.);gl_Position=vec4(p,0.,1.);}";
            const F: &str = "#version 130\nuniform sampler2D s;uniform float k;out vec4 o;void main(){o=vec4(texelFetch(s,ivec2(gl_FragCoord.xy),0).rgb*k,k);}";
            // With three digits the sum of a picture that stands still is sometimes one step off, and it flickers.
            let (_, sum) = target(g, w, h, 2).or_else(|_| target(g, w, h, 1))?;
            unsafe {
                let prog = g.create_program().map_err(|e| anyhow!(e))?;
                for (kind, text) in [(glow::VERTEX_SHADER, V), (glow::FRAGMENT_SHADER, F)] {
                    let s = g.create_shader(kind).map_err(|e| anyhow!(e))?;
                    g.shader_source(s, text);
                    g.compile_shader(s);
                    anyhow::ensure!(g.get_shader_compile_status(s), "{}", g.get_shader_info_log(s));
                    g.attach_shader(prog, s);
                }
                g.link_program(prog);
                anyhow::ensure!(g.get_program_link_status(prog), "{}", g.get_program_info_log(prog));
                Ok(Self { g: g.clone(), sum, prog, vao: g.create_vertex_array().map_err(|e| anyhow!(e))?, size: (w as i32, h as i32) })
            }
        }
        pub fn add(&self, t: glow::Texture, first: bool, k: f32) {
            let g = &self.g;
            unsafe {
                g.bind_framebuffer(glow::FRAMEBUFFER, Some(self.sum));
                g.viewport(0, 0, self.size.0, self.size.1);
                for x in [glow::SCISSOR_TEST, glow::DEPTH_TEST, glow::CULL_FACE] {
                    g.disable(x);
                }
                g.color_mask(true, true, true, true);
                if first {
                    g.clear_color(0., 0., 0., 0.);
                    g.clear(glow::COLOR_BUFFER_BIT);
                }
                g.enable(glow::BLEND);
                g.blend_equation_separate(glow::FUNC_ADD, glow::FUNC_ADD);
                g.blend_func_separate(glow::ONE, glow::ONE, glow::ONE, glow::ONE);
                g.active_texture(glow::TEXTURE0);
                g.bind_texture(glow::TEXTURE_2D, Some(t));
                g.use_program(Some(self.prog));
                g.uniform_1_i32(g.get_uniform_location(self.prog, "s").as_ref(), 0);
                g.uniform_1_f32(g.get_uniform_location(self.prog, "k").as_ref(), k);
                g.bind_vertex_array(Some(self.vao));
                g.draw_arrays(glow::TRIANGLES, 0, 3);
                g.bind_vertex_array(None);
            }
        }
    }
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
    /// Draws a part of a map without a graphics card, for looking at what the encoder does to it. HUD_FILM: a map file.
    #[test]
    fn film() {
        use crate::{audio::Audio, notice, theme, view};
        use eframe::egui;
        use std::io::Write;
        let Some(map) = std::env::var_os("HUD_FILM") else { return };
        let (w, h, fps, count) = if std::env::var_os("HUD_TALL").is_some() { (720usize, 1280usize, 60, 300) } else { (1280, 720, 60, 300) };
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let p = crate::player::Prefs { dim: std::env::var("HUD_DIM").map_or(0.6, |d| d.parse().unwrap()), skin: std::env::var("HUD_SKIN").unwrap_or_default(), ..Default::default() };
        let map = std::path::PathBuf::from(map);
        let osu = map.ancestors().nth(3).unwrap().to_path_buf();
        let l = view::load(view::Play::Auto(0), map, osu.clone(), p.clone()).unwrap();
        let mut v = view::View::new(&ctx, l, Audio::offline(), osu, &p);
        let a = v.bounds().0 + std::env::var("HUD_AT").map_or(6000., |d| d.parse().unwrap());
        let step = v.film(1., a) * 1000. / fps as f64;
        let mut soft = notice::Soft::default();
        let mut f = std::io::BufWriter::new(std::fs::File::create("/tmp/film.rgba").unwrap());
        for n in 0..count {
            let mut raw = egui::RawInput { time: Some(n as f64 / fps as f64), screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h as f32))), ..Default::default() };
            raw.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(1.);
            let o = ctx.run_ui(raw, |ui| v.shot(ui, a + step * n as f64, a + step * n as f64, 0., &p));
            o.textures_delta.set.iter().for_each(|(i, d)| soft.load(*i, d));
            let mut pic = notice::Picture { w, h, px: vec![egui::Color32::BLACK; w * h] };
            for c in ctx.tessellate(o.shapes, o.pixels_per_point) {
                if let egui::epaint::Primitive::Mesh(m) = c.primitive {
                    soft.mesh(&mut pic, &m, c.clip_rect, 1.);
                }
            }
            // From bottom to top, like OpenGL.
            for y in (0..h).rev() {
                let row: Vec<u8> = pic.px[y * w..][..w].iter().flat_map(|c| [c.r(), c.g(), c.b(), 255]).collect();
                f.write_all(&row).unwrap();
            }
        }
    }
    #[test]
    fn blur() {
        use super::times;
        assert_eq!((times(0.), times(5.), times(60.), times(900.)), (3, 3, 10, 20));
        for n in 1..=12 {
            let l: Vec<f64> = (0..n).map(|i| super::moment(i, n)).collect();
            assert!(l.iter().sum::<f64>().abs() < 1e-9 && l.iter().all(|x| x.abs() < 0.25), "{l:?}");
        }
        let big = super::Opts::default().size(60.);
        assert!((100.0..200.).contains(&big) && super::Opts { best: false, ..Default::default() }.size(60.) < big * 0.6, "{big}");
    }
    #[test]
    fn names() {
        assert_eq!(crate::win::file_name("a: b/c? \"d\" <e>|*..."), "a b c d e");
    }
}
