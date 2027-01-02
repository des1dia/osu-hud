//! Map covers: loaded in the background, cached on disk, a limited number of textures.
use parking_lot::Mutex;
use crate::{api::Http, config};
use egui::{ColorImage, Context, Rect, TextureHandle, TextureOptions, Ui, Vec2, pos2};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, SystemTime},
};

pub struct Job {
    pub urls: Vec<String>,
    pub local: Option<PathBuf>,
    pub own: bool,
    pub width: u32,
}
impl Job {
    pub fn card(set: i32, local: Option<PathBuf>) -> Self {
        Self { urls: cover(set, &["card.jpg", "cover.jpg"]), local, own: false, width: 400 }
    }
    pub fn avatar(url: &str) -> Self {
        Self { urls: vec![url.to_owned()], local: None, own: false, width: 128 }
    }
    pub fn hero(set: i32, local: Option<PathBuf>) -> Self {
        Self { urls: cover(set, &["fullsize.jpg", "cover@2x.jpg", "cover.jpg"]), local, own: true, width: 1600 }
    }
}
fn cover(set: i32, names: &[&str]) -> Vec<String> {
    if set <= 0 { vec![] } else { names.iter().map(|n| format!("https://assets.ppy.sh/beatmaps/{set}/covers/{n}")).collect() }
}
enum Slot {
    Wait,
    Empty,
    Ready(TextureHandle, u64),
}
pub struct Images {
    tx: mpsc::Sender<(String, Job)>,
    rx: mpsc::Receiver<(String, Option<ColorImage>)>,
    map: HashMap<String, Slot>,
    frame: u64,
}
const LIMIT: usize = 160;

impl Images {
    pub fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let ((tx, jobs), (done, rx)) = (mpsc::channel::<(String, Job)>(), mpsc::channel());
        let jobs = Arc::new(Mutex::new((jobs, Vec::new())));
        let http = Http::new();
        for i in 0..3 {
            let (jobs, done, wake, http) = (jobs.clone(), done.clone(), wake.clone(), http.clone());
            std::thread::spawn(move || {
                if i == 0 {
                    clean(&dir(), 30);
                    clean(&config::data_dir().join("maps"), 60);
                }
                loop {
                    // Last asked, first loaded: those maps are on screen now.
                    let next = {
                        let mut q = jobs.lock();
                        let (rx, wait) = &mut *q;
                        wait.extend(rx.try_iter());
                        wait.pop().or_else(|| rx.recv().ok())
                    };
                    let Some((key, job)) = next else { return };
                    if done.send((key, load(&http, &job))).is_err() {
                        return;
                    }
                    wake();
                }
            });
        }
        Self { tx, rx, map: HashMap::new(), frame: 0 }
    }
    pub fn poll(&mut self, ctx: &Context) {
        self.frame += 1;
        for (k, i) in self.rx.try_iter() {
            let s = i.map_or(Slot::Empty, |i| Slot::Ready(ctx.load_texture(&k, i, TextureOptions::LINEAR), self.frame));
            self.map.insert(k, s);
        }
        while self.map.values().filter(|s| matches!(s, Slot::Ready(..))).count() > LIMIT {
            let old = self.map.iter().filter_map(|(k, s)| if let Slot::Ready(_, f) = s { Some((*f, k.clone())) } else { None }).min();
            match old {
                Some((f, k)) if f < self.frame => self.map.remove(&k),
                _ => break,
            };
        }
    }
    /// A new egui context: old textures are no longer valid.
    #[cfg_attr(not(windows), allow(unused))]
    pub fn reset(&mut self) {
        self.map.clear();
    }
    pub fn get(&mut self, key: &str, job: impl FnOnce() -> Job) -> Option<TextureHandle> {
        match self.map.get_mut(key) {
            Some(Slot::Ready(t, f)) => {
                *f = self.frame;
                Some(t.clone())
            }
            Some(_) => None,
            None => {
                self.map.insert(key.to_owned(), Slot::Wait);
                let _ = self.tx.send((key.to_owned(), job()));
                None
            }
        }
    }
}
pub fn paint(ui: &Ui, t: &TextureHandle, r: Rect, round: impl Into<egui::CornerRadius>, tint: egui::Color32) {
    let (s, d) = (t.size_vec2(), r.size());
    let k = (d.x / s.x).max(d.y / s.y);
    let part = Vec2::new(d.x / (s.x * k), d.y / (s.y * k));
    let uv = Rect::from_center_size(pos2(0.5, 0.5), part);
    egui::Image::new((t.id(), s)).uv(uv).corner_radius(round).tint(tint).paint_at(ui, r);
}
/// A picture that melts into the background on its right side.
pub fn fade(ui: &Ui, t: &TextureHandle, r: Rect, round: u8, edge: f32) {
    let (s, d) = (t.size_vec2(), r.size());
    let k = (d.x / s.x).max(d.y / s.y);
    let part = Vec2::new(d.x / (s.x * k), d.y / (s.y * k));
    let uv = Rect::from_center_size(pos2(0.5, 0.5), part);
    let (x, u) = (r.max.x - edge, uv.max.x - uv.width() * edge / d.x);
    let left = Rect::from_min_max(r.min, pos2(x, r.max.y));
    egui::Image::new((t.id(), s)).uv(Rect::from_min_max(uv.min, pos2(u, uv.max.y))).corner_radius(egui::CornerRadius { nw: round, sw: round, ne: 0, se: 0 }).paint_at(ui, left);
    let mut m = egui::Mesh::with_texture(t.id());
    // Several strips: a single one would show its diagonal.
    const N: u32 = 8;
    for i in 0..=N {
        let k = i as f32 / N as f32;
        let color = egui::Color32::WHITE.gamma_multiply((1. - k) * (1. - k));
        for (y, v) in [(r.min.y, uv.min.y), (r.max.y, uv.max.y)] {
            m.vertices.push(egui::epaint::Vertex { pos: pos2(x + edge * k, y), uv: pos2(u + (uv.max.x - u) * k, v), color });
        }
    }
    for i in 0..N * 2 {
        m.add_triangle(i, i + 1, i + 2);
    }
    ui.painter().add(egui::Shape::mesh(m));
}

fn dir() -> PathBuf {
    config::data_dir().join("covers")
}
fn clean(dir: &Path, days: u64) {
    let old = SystemTime::now() - Duration::from_secs(days * 86400);
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < old) {
            let _ = fs::remove_file(e.path());
        }
    }
}
/// The logo of the program, loaded once.
pub fn logo(ctx: &egui::Context) -> Option<TextureHandle> {
    let id = egui::Id::new("logo");
    ctx.data(|d| d.get_temp::<TextureHandle>(id)).or_else(|| {
        let t = ctx.load_texture("logo", decode_alpha(include_bytes!("../icon.png"), 128)?, egui::TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(id, t.clone()));
        Some(t)
    })
}
pub fn decode_alpha(b: &[u8], width: u32) -> Option<ColorImage> {
    let i = image::load_from_memory(b).ok()?.resize(width, width, image::imageops::FilterType::Lanczos3).to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i))
}
pub fn decode(b: &[u8], width: u32) -> Option<ColorImage> {
    let mut i = image::load_from_memory(b).ok()?;
    if i.width() > width {
        i = i.resize(width, u32::MAX, image::imageops::FilterType::Triangle);
    }
    let i = i.to_rgb8();
    Some(ColorImage::from_rgb([i.width() as usize, i.height() as usize], &i))
}
/// Right now, on this thread.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn fetch(j: &Job) -> Option<ColorImage> {
    load(&Http::new(), j)
}
fn load(http: &Http, j: &Job) -> Option<ColorImage> {
    let own = || decode(&fs::read(background(j.local.as_deref()?)?).ok()?, j.width);
    if let Some(i) = j.own.then(own).flatten() {
        return Some(i);
    }
    for u in &j.urls {
        let name: String = u.trim_start_matches("https://assets.ppy.sh/beatmaps/").chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' { c } else { '_' }).collect();
        let file = dir().join(name);
        if let Some(i) = fs::read(&file).ok().and_then(|b| decode(&b, j.width)) {
            return Some(i);
        }
        if let Ok(b) = http.bytes(u)
            && let Some(i) = decode(&b, j.width) {
                let _ = fs::create_dir_all(dir());
                let _ = fs::write(file, b);
                return Some(i);
            }
    }
    own()
}
pub fn background(osu: &Path) -> Option<PathBuf> {
    let b = fs::read(osu).ok()?;
    let t = String::from_utf8_lossy(&b);
    let line = t.lines().skip_while(|l| l.trim() != "[Events]").skip(1).take_while(|l| !l.starts_with('[')).find(|l| l.starts_with("0,"))?;
    crate::library::inside(osu.parent()?, line.split(',').nth(2)?)
}

#[cfg(test)]
mod tests {
    #[test]
    fn background_line() {
        let d = std::env::temp_dir().join(format!("hud-bg-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("m.osu");
        std::fs::write(&f, "osu file format v14\r\n[Events]\r\n//Background\r\nVideo,1,\"v.mp4\"\r\n0,0,\"мой фон.jpg\",0,0\r\n[TimingPoints]\r\n0,1\r\n").unwrap();
        assert_eq!(super::background(&f), Some(d.join("мой фон.jpg")));
        std::fs::write(&f, "[Events]\n[HitObjects]\n0,0,1\n").unwrap();
        assert_eq!(super::background(&f), None);
        std::fs::remove_dir_all(d).unwrap();
    }
}
