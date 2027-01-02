//! osu! skins: pictures, colors and sounds. What a skin lacks is drawn here.
use crate::{
    audio::Sample,
    judge::Sound,
};
use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions, Vec2};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

const NAMES: [&str; 14] = ["hitcircle", "hitcircleoverlay", "approachcircle", "sliderstartcircle", "sliderstartcircleoverlay", "sliderb", "sliderfollowcircle", "reversearrow", "hit0", "hit50", "hit100", "cursor", "cursormiddle", "cursortrail"];

/// The two sets of spinner pictures. The game never mixes them.
const OLD: [&str; 6] = ["spinner-background", "spinner-circle", "spinner-metre", "spinner-approachcircle", "spinner-spin", "spinner-clear"];
const NEW: [&str; 8] = ["spinner-top", "spinner-bottom", "spinner-middle", "spinner-middle2", "spinner-glow", "spinner-approachcircle", "spinner-spin", "spinner-clear"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Spin {
    /// The skin has no spinner: we draw our own.
    #[default]
    Own,
    Old,
    New,
}
/// Which set the game takes. A background always means the old one.
fn spin(has: impl Fn(&str) -> bool, version: f32) -> Spin {
    let new = NEW[..5].iter().any(|n| has(n));
    match has(OLD[0]) || has(OLD[1]) && (version < 2. || !new) {
        true => Spin::Old,
        false if new => Spin::New,
        false => Spin::Own,
    }
}

#[derive(Default)]
pub struct Skin {
    img: HashMap<String, (ColorImage, Vec2)>,
    tex: HashMap<String, (TextureHandle, Vec2)>,
    pub combo: Vec<[u8; 3]>,
    pub border: [u8; 3],
    pub track: Option<[u8; 3]>,
    pub overlay_above: bool,
    pub overlap: f32,
    /// The same for the numbers of the score and of the combo.
    pub tight: [f32; 2],
    pub spin: Spin,
    /// The tint of the background of an old spinner.
    pub spin_back: [u8; 3],
    /// The top bar of an old spinner does not blink.
    pub spin_calm: bool,
    sounds: HashMap<String, Arc<Sample>>,
    dir: Option<PathBuf>,
    map: Option<PathBuf>,
}

pub fn list(osu: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(osu.join("Skins")).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort_by_key(|n| n.to_lowercase());
    v
}
fn rgb(v: &str) -> Option<[u8; 3]> {
    let mut i = v.split("//").next()?.split(',').map(|x| x.trim().parse::<u8>());
    Some([i.next()?.ok()?, i.next()?.ok()?, i.next()?.ok()?])
}
fn read(dir: &Path, name: &str) -> Option<(ColorImage, Vec2)> {
    for (suffix, k) in [("@2x", 2.), ("", 1.)] {
        let Ok(b) = fs::read(dir.join(format!("{name}{suffix}.png"))) else { continue };
        let Ok(i) = image::load_from_memory(&b) else { continue };
        let i = i.to_rgba8();
        if i.width() == 0 || i.width() > 4096 || i.height() > 4096 {
            continue;
        }
        let size = [i.width() as usize, i.height() as usize];
        return Some((ColorImage::from_rgba_unmultiplied(size, &i), Vec2::new(size[0] as f32, size[1] as f32) / k));
    }
    None
}
fn draw(px: usize, f: impl Fn(f32) -> (f32, f32)) -> (ColorImage, Vec2) {
    let c = px as f32 / 2.;
    let mut v = Vec::with_capacity(px * px);
    for y in 0..px {
        for x in 0..px {
            let d = ((x as f32 + 0.5 - c).powi(2) + (y as f32 + 0.5 - c).powi(2)).sqrt() / c;
            let (l, a) = f(d);
            let l = (l * 255.) as u8;
            v.push(Color32::from_rgba_unmultiplied(l, l, l, (a.clamp(0., 1.) * 255.) as u8));
        }
    }
    (ColorImage::new([px, px], v), Vec2::splat(px as f32 / 2.))
}
fn ring(d: f32, a: f32, b: f32) -> f32 {
    ((d - a) * 128.).clamp(0., 1.) * ((b - d) * 128.).clamp(0., 1.)
}
fn spare(name: &str) -> Option<(ColorImage, Vec2)> {
    Some(match name {
        "hitcircle" => draw(256, |d| (0.55 + 0.3 * d, ring(d, -1., 0.86))),
        "hitcircleoverlay" => draw(256, |d| (1., ring(d, 0.8, 0.92))),
        "approachcircle" => draw(256, |d| (1., ring(d, 0.9, 0.97))),
        "sliderb" => draw(256, |d| (1., ring(d, 0.62, 0.86) * 0.95 + ring(d, -1., 0.62) * 0.35)),
        "sliderfollowcircle" => {
            let mut i = draw(512, |d| (1., ring(d, 0.9, 0.96) * 0.8 + ring(d, -1., 0.9) * 0.1));
            i.1 = Vec2::splat(320.);
            i
        }
        "cursor" => {
            let mut i = draw(128, |d| (1., ring(d, -1., 0.42) + (1. - d).max(0.) * 0.35));
            i.1 = Vec2::splat(46.);
            i
        }
        "cursortrail" => {
            let mut i = draw(64, |d| (1., (1. - d).max(0.) * 0.6));
            i.1 = Vec2::splat(22.);
            i
        }
        _ => return None,
    })
}
impl Skin {
    pub fn load(dir: Option<PathBuf>, map: Option<PathBuf>) -> Self {
        let mut s = Self { border: [255; 3], overlay_above: true, overlap: -2., spin_back: [100; 3], dir, map, ..Default::default() };
        let (mut prefix, mut score, mut count) = ("default".to_owned(), "score".to_owned(), "score".to_owned());
        if let Some(d) = s.dir.clone() {
            let ini = fs::read(d.join("skin.ini")).map(|b| String::from_utf8_lossy(&b).into_owned()).ok();
            // Without the file the newest version counts, without the line in it the first one.
            let mut version = if ini.is_some() { 1. } else { f32::MAX };
            let ini = ini.unwrap_or_default();
            let mut combo: Vec<(u8, [u8; 3])> = vec![];
            for (k, v) in ini.lines().filter(|l| !l.trim_start().starts_with("//")).filter_map(|l| l.split_once(':')) {
                let v = v.trim();
                match k.trim().to_ascii_lowercase().as_str() {
                    "hitcircleprefix" => prefix = v.replace('\\', "/"),
                    "scoreprefix" => score = v.replace('\\', "/"),
                    "comboprefix" => count = v.replace('\\', "/"),
                    "scoreoverlap" => s.tight[0] = v.parse().unwrap_or(0.),
                    "combooverlap" => s.tight[1] = v.parse().unwrap_or(0.),
                    "hitcircleoverlap" => s.overlap = v.parse().unwrap_or(-2.),
                    "hitcircleoverlayabovenumber" | "hitcircleoverlayabovenumer" => s.overlay_above = v != "0",
                    "sliderborder" => s.border = rgb(v).unwrap_or([255; 3]),
                    "slidertrackoverride" => s.track = rgb(v),
                    "version" => version = v.split("//").next().unwrap_or_default().trim().parse().unwrap_or(f32::MAX),
                    "spinnerbackground" => s.spin_back = rgb(v).unwrap_or([100; 3]),
                    "spinnernoblink" => s.spin_calm = v.starts_with('1'),
                    c if c.starts_with("combo") => combo.extend(c[5..].parse().ok().zip(rgb(v))),
                    _ => {}
                }
            }
            combo.sort();
            s.combo = combo.into_iter().map(|c| c.1).collect();
            for n in NAMES {
                let alt = format!("{n}{}", if n == "sliderb" { "0" } else { "-0" });
                if let Some(i) = read(&d, &alt).or_else(|| read(&d, n)) {
                    s.img.insert(n.into(), i);
                }
            }
            s.spin = spin(|n| ["", "@2x"].iter().any(|x| d.join(format!("{n}{x}.png")).exists()), version);
            let set: &[&str] = match s.spin {
                Spin::Own => &[],
                Spin::Old => &OLD,
                Spin::New => &NEW,
            };
            for n in set {
                if let Some(i) = read(&d, n) {
                    s.img.insert((*n).into(), i);
                }
            }
            for i in 0..10 {
                if let Some(t) = read(&d, &format!("{prefix}-{i}")) {
                    s.img.insert(format!("n{i}"), t);
                }
            }
        }
        // Numbers of the score and the combo. A set with a missing digit is of no use.
        if let Some(d) = s.dir.clone() {
            for (k, name) in [("s", &score), ("c", &count)] {
                let l: Vec<_> = ('0'..='9').map(|c| (c, c.to_string())).chain([('.', "dot".into()), ('%', "percent".into()), ('x', "x".into())]).filter_map(|(c, n)| Some((c, read(&d, &format!("{name}-{n}"))?))).collect();
                if l.iter().filter(|x| x.0.is_ascii_digit()).count() == 10 {
                    s.img.extend(l.into_iter().map(|(c, i)| (format!("{k}{c}"), i)));
                }
            }
        }
        // An overlay from another set looks wrong on this circle, so both are taken from one place.
        if !s.img.contains_key("hitcircle") {
            s.img.remove("hitcircleoverlay");
        }
        let (circle, cursor) = (s.img.contains_key("hitcircle"), s.img.contains_key("cursor"));
        for n in NAMES {
            let skip = (n == "hitcircleoverlay" && circle) || (n == "cursortrail" && cursor);
            if !s.img.contains_key(n) && !skip
                && let Some(i) = spare(n) {
                    s.img.insert(n.into(), i);
                }
        }
        if s.combo.is_empty() {
            s.combo = vec![[255, 192, 0], [0, 202, 0], [18, 124, 255], [242, 24, 57]];
        }
        s
    }
    pub fn map_dir(&self) -> Option<PathBuf> {
        self.map.clone()
    }
    pub fn tex(&mut self, ctx: &Context, name: &str) -> Option<(TextureHandle, Vec2)> {
        if let Some((i, size)) = self.img.remove(name) {
            let t = ctx.load_texture(format!("skin-{name}"), i, TextureOptions::LINEAR);
            self.tex.insert(name.into(), (t, size));
        }
        self.tex.get(name).cloned()
    }
    /// Numbers drawn with pictures of the skin. `kind`: 's' of the score, 'c' of the combo.
    pub fn digits(&mut self, ctx: &Context, kind: char, t: &str) -> Option<Vec<(TextureHandle, Vec2)>> {
        t.chars().map(|c| self.tex(ctx, &format!("{kind}{c}"))).collect()
    }
    fn file(dir: &Path, name: &str) -> Option<Arc<Sample>> {
        for e in ["", ".wav", ".ogg", ".mp3"] {
            if let Ok(b) = fs::read(dir.join(format!("{name}{e}"))) {
                // An empty file in a skin is a sound turned off on purpose.
                return Some(Arc::new(Sample::decode(b).unwrap_or_else(Sample::silent)));
            }
        }
        None
    }
    pub fn sound(&mut self, s: &Sound, own: bool) -> Arc<Sample> {
        let file = s.custom.as_ref().filter(|_| own);
        let key = file.cloned().unwrap_or_default() + "|" + &s.name;
        if let Some(x) = self.sounds.get(&key) {
            return x.clone();
        }
        let custom = file.filter(|n| !n.contains("..")).and_then(|n| Self::file(self.map.as_deref()?, n));
        let x = custom.or_else(|| Self::file(self.dir.as_deref()?, &s.name)).unwrap_or_else(|| {
            let n = &s.name;
            let base = if n.starts_with("soft") { 0.7 } else if n.starts_with("drum") { 0.5 } else { 1. };
            Arc::new(if n.ends_with("hitwhistle") {
                Sample::click(1900. * base, 90., 0., 0.12)
            } else if n.ends_with("hitfinish") {
                Sample::click(5200. * base, 320., 0.85, 0.22)
            } else if n.ends_with("hitclap") {
                Sample::click(900. * base, 70., 0.9, 0.4)
            } else if n.ends_with("slidertick") {
                Sample::click(1300. * base, 22., 0.1, 0.18)
            } else if n == "combobreak" {
                Sample::click(150., 260., 0.1, 0.5)
            } else {
                Sample::click(420. * base, 48., 0.35, 0.5)
            })
        });
        self.sounds.insert(key, x.clone());
        x
    }
}

/// One picture with border and soft edges, so that parts do not overlap.
pub fn slider(path: &[egui::Pos2], radius: f32, k: f32, track: [u8; 3], border: [u8; 3]) -> (ColorImage, egui::Rect) {
    let r = radius * 118. / 128.;
    let mut b = egui::Rect::NOTHING;
    path.iter().for_each(|p| b.extend_with(*p));
    // Maps with huge sliders must not eat all memory.
    let b = b.expand(r + 2.).intersect(egui::Rect::from_min_max(egui::pos2(-300., -300.), egui::pos2(812., 684.)));
    if !b.is_positive() {
        return (ColorImage::filled([1, 1], Color32::TRANSPARENT), egui::Rect::from_min_size(path[0], Vec2::splat(1.)));
    }
    let k = k.clamp(0.5, 2.5);
    let (w, h) = ((b.width() * k).ceil() as usize, (b.height() * k).ceil() as usize);
    let mut d = vec![f32::MAX; w * h];
    let mut pts: Vec<egui::Pos2> = vec![];
    for p in path {
        let q = ((*p - b.min) * k).to_pos2();
        if pts.last().is_none_or(|l| l.distance(q) > 1.5) {
            pts.push(q);
        }
    }
    pts.push(((*path.last().unwrap() - b.min) * k).to_pos2());
    let rk = r * k + 1.;
    for s in pts.windows(2) {
        let (a, v) = (s[0], s[1] - s[0]);
        let l = v.length_sq().max(1e-6);
        let clip = |x: f32, m: usize| (x.max(0.) as usize).min(m);
        let (x0, x1) = (clip(a.x.min(s[1].x) - rk, w), clip(a.x.max(s[1].x) + rk + 1., w));
        let (y0, y1) = (clip(a.y.min(s[1].y) - rk, h), clip(a.y.max(s[1].y) + rk + 1., h));
        for y in y0..y1 {
            for x in x0..x1 {
                let q = egui::pos2(x as f32 + 0.5, y as f32 + 0.5) - a;
                let t = (q.dot(v) / l).clamp(0., 1.);
                let e = (q - v * t).length_sq();
                let c = &mut d[y * w + x];
                if e < *c {
                    *c = e;
                }
            }
        }
    }
    let rr = r * k;
    let px = d
        .into_iter()
        .map(|e| {
            if e > rk * rk {
                return Color32::TRANSPARENT;
            }
            let e = e.sqrt();
            let edge = (rr - e + 0.5).clamp(0., 1.);
            let body = ((rr * 0.87 - e) + 0.5).clamp(0., 1.);
            let glow = 1. - e / (rr * 0.87);
            let c = |i: usize| {
                let t = track[i] as f32;
                let inner = t * 0.45 + (t * 0.8 + 45. - t * 0.45) * glow.max(0.);
                (border[i] as f32 + (inner - border[i] as f32) * body) as u8
            };
            Color32::from_rgba_unmultiplied(c(0), c(1), c(2), (edge * (1. - 0.28 * body) * 255.) as u8)
        })
        .collect();
    (ColorImage::new([w, h], px), egui::Rect::from_min_size(b.min, Vec2::new(w as f32, h as f32) / k))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spinner_sets() {
        let of = |l: &[&str], v: f32| spin(|n| l.contains(&n), v);
        assert_eq!(of(&["hitcircle", "spinner-approachcircle", "spinner-clear"], 2.), Spin::Own);
        assert_eq!(of(&["spinner-circle"], 2.5), Spin::Old);
        assert_eq!(of(&["spinner-top", "spinner-middle2"], 2.), Spin::New);
        assert_eq!(of(&["spinner-glow", "spinner-circle"], 2.), Spin::New, "the circle is for taiko here");
        assert_eq!(of(&["spinner-top", "spinner-circle"], 1.), Spin::Old);
        assert_eq!(of(&["spinner-top", "spinner-circle", "spinner-background"], 2.7), Spin::Old);
    }
    #[test]
    fn slider_body() {
        let (i, r) = slider(&[egui::pos2(100., 100.), egui::pos2(200., 100.)], 32., 2., [200, 0, 0], [255; 3]);
        let at = |x: f32, y: f32| i.pixels[(((y - r.min.y) * 2.) as usize) * i.size[0] + ((x - r.min.x) * 2.) as usize];
        assert!(at(150., 100.).a() > 150 && at(150., 100.).g() < 90, "combo color inside");
        assert!(at(150., 128.).g() > 200, "border at the edge");
        assert_eq!(at(150., 130.7).a(), 0);
        let huge = [egui::pos2(-1e6, 0.), egui::pos2(1e6, 0.)];
        assert!(slider(&huge, 32., 9., [0; 3], [0; 3]).0.pixels.len() < 8_000_000);
    }
    #[test]
    fn ini() {
        let d = std::env::temp_dir().join(format!("hud-skin-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("skin.ini"), "[Colours]\nCombo2: 1,2,3\nCombo1: 9,8,7 // первый\nSliderBorder: 5,5,5\n[Fonts]\nHitCircleOverlap: 3\n").unwrap();
        fs::write(d.join("normal-hitnormal.wav"), "").unwrap();
        let mut s = Skin::load(Some(d.clone()), None);
        assert_eq!((s.combo.clone(), s.border, s.overlap), (vec![[9, 8, 7], [1, 2, 3]], [5; 3], 3.));
        s.sound(&Sound { custom: Some("нет.wav".into()), name: "normal-hitnormal".into(), vol: 1. }, true);
        assert!(s.img.contains_key("hitcircle") && s.img.contains_key("cursor"));
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn map_sounds() {
        let d = std::env::temp_dir().join(format!("hud-snd-{}", std::process::id()));
        let wav = |n: u32| {
            let mut b = b"RIFF".to_vec();
            b.extend((36 + n * 2).to_le_bytes());
            b.extend(b"WAVEfmt ");
            b.extend(16u32.to_le_bytes());
            b.extend([1, 0, 1, 0]);
            b.extend(44100u32.to_le_bytes());
            b.extend(88200u32.to_le_bytes());
            b.extend([2, 0, 16, 0]);
            b.extend(b"data");
            b.extend((n * 2).to_le_bytes());
            b.extend(vec![1u8; n as usize * 2]);
            b
        };
        let (skin, map) = (d.join("skin"), d.join("map"));
        fs::create_dir_all(&skin).unwrap();
        fs::create_dir_all(&map).unwrap();
        fs::write(skin.join("soft-hitnormal.wav"), wav(500)).unwrap();
        fs::write(map.join("soft-hitnormal2.wav"), wav(900)).unwrap();
        let mut s = Skin::load(Some(skin), Some(map));
        let q = Sound { custom: Some("soft-hitnormal2".into()), name: "soft-hitnormal".into(), vol: 1. };
        assert_eq!(s.sound(&q, true).frames(), 900);
        assert_eq!(s.sound(&q, false).frames(), 500, "the skin sound");
        assert_eq!(s.sound(&q, true).frames(), 900, "turned back on");
        fs::remove_dir_all(d).unwrap();
    }
}
