//! Map search like on the osu! website: words, tags and conditions such as "bpm>180", plus genre and play style.
use parking_lot::Mutex;
use crate::config;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Style {
    Jumps,
    Streams,
    Tapping,
    Alt,
    Tech,
    Precision,
    Reading,
}
impl Style {
    pub const ALL: [Style; 7] = [Style::Jumps, Style::Tapping, Style::Streams, Style::Alt, Style::Tech, Style::Precision, Style::Reading];
    pub fn name(self) -> &'static str {
        ["Aim", "Streams", "Speed", "Alt", "Tech", "Precision", "Reading"][self as usize]
    }
    fn tag(self) -> &'static str {
        ["skillset/jumps", "skillset/streams", "streams/bursts", "skillset/alt", "skillset/tech", "skillset/precision", "skillset/reading"][self as usize]
    }
    fn bit(self) -> u8 {
        1 << self as u8
    }
    pub fn flip(self, all: &mut u8) {
        *all ^= self.bit();
    }
    pub fn within(self, all: u8) -> bool {
        all & self.bit() != 0
    }
    /// "Streams, Tech".
    pub fn names(all: u8) -> String {
        Self::ALL.iter().filter(|s| s.within(all)).map(|s| s.name()).collect::<Vec<_>>().join(", ")
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Op {
    Eq,
    Lt,
    Le,
    Gt,
    Ge,
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Num {
    Stars,
    Ar,
    Od,
    Cs,
    Hp,
    Bpm,
    Length,
    Circles,
    Sliders,
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Txt {
    Artist,
    Title,
    Creator,
    Diff,
    Tag,
}
#[derive(Default)]
pub struct Row<'a> {
    pub stars: f32,
    pub ar: f32,
    pub od: f32,
    pub cs: f32,
    pub hp: f32,
    pub bpm: f32,
    pub length: u32,
    pub circles: u32,
    pub sliders: u32,
    pub version: &'a str,
    pub md5: &'a str,
}
pub struct Doc<'a> {
    pub hay: &'a str,
    pub artist: &'a str,
    pub title: &'a str,
    pub creator: &'a str,
    pub genre: u8,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Find {
    words: Vec<String>,
    nums: Vec<(Num, Op, f32)>,
    texts: Vec<(Txt, String)>,
    pub genre: Option<u8>,
    /// Bits of `Style`: a map must have all of them.
    pub styles: u8,
}
fn seconds(s: &str) -> Option<f32> {
    if let Some((m, s)) = s.split_once(':') {
        return Some(m.parse::<f32>().ok()? * 60. + s.parse::<f32>().ok()?);
    }
    let (mut sum, mut n) = (0., String::new());
    for c in s.chars() {
        match c {
            '0'..='9' | '.' => n.push(c),
            'h' | 'm' | 's' => sum += std::mem::take(&mut n).parse::<f32>().ok()? * match c { 'h' => 3600., 'm' => 60., _ => 1. },
            _ => return None,
        }
    }
    Some(sum + if n.is_empty() { 0. } else { n.parse::<f32>().ok()? })
}
fn split(q: &str) -> Vec<String> {
    let (mut out, mut cur, mut quote) = (vec![], String::new(), false);
    for c in q.chars() {
        match c {
            '"' => quote = !quote,
            c if c.is_whitespace() && !quote => out.push(std::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    out.push(cur);
    out.retain(|s| !s.trim().is_empty());
    out
}
impl Find {
    pub fn parse(q: &str, genre: Option<u8>, styles: u8) -> Self {
        let mut f = Find { genre, styles, ..Default::default() };
        for w in split(&q.to_lowercase()) {
            if !f.rule(&w) {
                f.words.push(w);
            }
        }
        f
    }
    fn rule(&mut self, w: &str) -> bool {
        let Some(i) = w.find(['=', '<', '>', ':']) else { return false };
        let (key, rest) = w.split_at(i);
        let n = rest.find(|c| !"=<>:".contains(c)).unwrap_or(rest.len());
        let (op, val) = rest.split_at(n);
        let op = match op.replace(':', "=").as_str() {
            "=" => Op::Eq,
            "<" => Op::Lt,
            "<=" => Op::Le,
            ">" => Op::Gt,
            ">=" => Op::Ge,
            _ => return false,
        };
        let num = match key {
            "star" | "stars" | "sr" => Num::Stars,
            "ar" => Num::Ar,
            "od" => Num::Od,
            "cs" => Num::Cs,
            "hp" | "dr" => Num::Hp,
            "bpm" => Num::Bpm,
            "length" => Num::Length,
            "circles" => Num::Circles,
            "sliders" => Num::Sliders,
            _ => {
                let t = match key {
                    "artist" => Txt::Artist,
                    "title" => Txt::Title,
                    "creator" | "mapper" => Txt::Creator,
                    "difficulty" | "diff" => Txt::Diff,
                    "tag" | "source" => Txt::Tag,
                    _ => return false,
                };
                if op != Op::Eq || val.is_empty() {
                    return false;
                }
                self.texts.push((t, val.to_owned()));
                return true;
            }
        };
        let v = if num == Num::Length { seconds(val) } else { val.replace(',', ".").parse().ok() };
        let Some(v) = v else { return false };
        self.nums.push((num, op, v));
        true
    }
    pub fn stars(&self) -> bool {
        self.nums.iter().any(|n| n.0 == Num::Stars)
    }
    pub fn names(&self) -> bool {
        !self.texts.is_empty()
    }
    /// Only conditions, no words: there is nothing to be "relevant" to.
    pub fn bare(&self) -> bool {
        self.words.is_empty() && self.texts.is_empty()
    }
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
    fn set(&self, d: &Doc) -> bool {
        self.genre.is_none_or(|g| d.genre == g)
            && self.words.iter().all(|w| d.hay.contains(w.as_str()))
            && self.texts.iter().all(|(k, v)| match k {
                Txt::Artist => d.artist.contains(v.as_str()),
                Txt::Title => d.title.contains(v.as_str()),
                Txt::Creator => d.creator.contains(v.as_str()),
                Txt::Tag => d.hay.contains(v.as_str()),
                Txt::Diff => true,
            })
    }
    fn row(&self, r: &Row, styles: Option<&Styles>) -> bool {
        self.nums.iter().all(|(k, op, v)| {
            // Same tolerance as on the website: "ar=9" also finds 8.96.
            let (x, tol) = match k {
                Num::Stars => (r.stars, 0.005),
                Num::Ar => (r.ar, 0.05),
                Num::Od => (r.od, 0.05),
                Num::Cs => (r.cs, 0.05),
                Num::Hp => (r.hp, 0.05),
                Num::Bpm => (r.bpm, 0.5),
                Num::Length => (r.length as f32, 0.5),
                Num::Circles => (r.circles as f32, 0.5),
                Num::Sliders => (r.sliders as f32, 0.5),
            };
            match op {
                Op::Eq => (x - v).abs() <= tol,
                Op::Lt => x < v - 1e-3,
                Op::Le => x <= v + 1e-3,
                Op::Gt => x > v + 1e-3,
                Op::Ge => x >= v - 1e-3,
            }
        }) && self.texts.iter().all(|(k, v)| *k != Txt::Diff || r.version.to_lowercase().contains(v.as_str()))
            && (self.styles == 0 || styles.is_some_and(|m| m.of(r) & self.styles == self.styles))
    }
    pub fn hits<'a>(&self, d: &Doc, rows: impl Iterator<Item = Row<'a>>, styles: Option<&Styles>) -> Vec<usize> {
        if !self.set(d) {
            return vec![];
        }
        rows.enumerate().filter(|r| self.row(&r.1, styles)).map(|r| r.0).collect()
    }
    /// The same query for the website, which understands these conditions itself.
    pub fn url(&self, q: &str, extra: &str) -> String {
        let mut t = format!("{} {extra}", q.trim());
        for s in Style::ALL.into_iter().filter(|s| s.within(self.styles)) {
            t += &format!(" tag=\"{}\"", s.tag());
        }
        let mut u = format!("m=0&q={}", crate::api::encode(t.trim()));
        if let Some(g) = self.genre {
            u += &format!("&g={g}");
        }
        u
    }
}

pub const HELP: &str = "Works like the osu! website: words from the title, artist, mapper or tags, and conditions such as stars>5, bpm>=180, ar=9, od, cs, length<2:00, artist=, creator=, tag=";
pub fn genre_name(g: Option<u8>) -> &'static str {
    g.and_then(|g| crate::genre::LIST.iter().find(|l| l.0 == g)).map_or("Any genre", |l| l.1)
}
pub fn genres(ui: &mut egui::Ui, v: &mut Option<u8>) {
    ui.selectable_value(v, None, "Any genre");
    for (g, n) in crate::genre::LIST {
        ui.selectable_value(v, Some(g), n);
    }
}
/// Several can be on: the list stays open.
pub fn styles(ui: &mut egui::Ui, v: &mut u8) {
    for s in Style::ALL {
        let mut on = s.within(*v);
        if ui.checkbox(&mut on, s.name()).changed() {
            s.flip(v);
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Cache {
    version: u32,
    map: HashMap<String, u8>,
}
const VERSION: u32 = 1;
#[derive(Clone, Default)]
pub struct Styles {
    map: Arc<Mutex<HashMap<String, u8>>>,
    left: Arc<std::sync::atomic::AtomicUsize>,
}
impl Styles {
    pub fn load() -> Self {
        let c: Cache = config::load("styles.json");
        Self { map: Arc::new(Mutex::new(if c.version == VERSION { c.map } else { HashMap::new() })), left: Default::default() }
    }
    /// If the file was not read yet, guess from the numbers in osu!.db instead of waiting.
    fn of(&self, r: &Row) -> u8 {
        self.map.lock().get(r.md5).copied().unwrap_or_else(|| guess(r))
    }
    pub fn left(&self) -> usize {
        self.left.load(std::sync::atomic::Ordering::Relaxed)
    }
    /// Saves as it goes: a program closed halfway does not start over.
    pub fn fill(&self, maps: Vec<(String, PathBuf)>, tick: impl Fn() + Sync, wait: impl Fn() + Sync) -> usize {
        use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
        let todo: Vec<_> = {
            let m = self.map.lock();
            maps.into_iter().filter(|x| !m.contains_key(&x.0)).collect()
        };
        if todo.is_empty() {
            return 0;
        }
        let n = todo.len();
        self.left.store(n, Relaxed);
        let next = AtomicUsize::new(0);
        std::thread::scope(|t| {
            for _ in 0..3 {
                t.spawn(|| loop {
                    let i = next.fetch_add(1, Relaxed);
                    let Some((md5, f)) = todo.get(i) else { return };
                    wait();
                    let b = std::fs::read(f).map_or(0, |b| style(&b));
                    self.map.lock().insert(md5.clone(), b);
                    self.left.fetch_sub(1, Relaxed);
                    if i % 200 == 199 {
                        tick();
                    }
                    if i % 2000 == 1999 {
                        self.save();
                    }
                });
            }
        });
        self.save();
        tick();
        n
    }
    fn save(&self) {
        static ONE: Mutex<()> = Mutex::new(());
        let _g = ONE.lock();
        // The launcher and the overlay fill the same list: merge.
        let old: Cache = config::load("styles.json");
        let mut map = self.map.lock().clone();
        if old.version == VERSION {
            old.map.into_iter().for_each(|(k, v)| _ = map.entry(k).or_insert(v));
        }
        config::save("styles.json", &Cache { version: VERSION, map });
    }
}
pub fn guess(r: &Row) -> u8 {
    let n = (r.circles + r.sliders) as f32;
    if n < 20. || r.length == 0 || r.bpm <= 0. {
        return 0;
    }
    // Old maps are often written with half or double BPM.
    let mut bpm = r.bpm;
    while bpm < 120. {
        bpm *= 2.;
    }
    while bpm > 260. {
        bpm /= 2.;
    }
    let per_beat = n / (r.length as f32 * bpm / 60.);
    let circles = r.circles as f32 / n;
    let mut b = 0;
    let mut set = |k: Style, on: bool| b |= if on { k.bit() } else { 0 };
    set(Style::Streams, per_beat >= 2. && bpm >= 140. && circles >= 0.6);
    set(Style::Tapping, per_beat >= 1.6 && bpm >= 140.);
    set(Style::Jumps, r.stars >= 3.5 && per_beat < 1.85 && r.cs < 5.5);
    set(Style::Alt, bpm >= 200. && per_beat < 1.6 && r.stars >= 5.);
    set(Style::Tech, circles <= 0.5 && r.stars >= 5.);
    set(Style::Precision, r.cs >= 5.);
    set(Style::Reading, (r.ar <= 8.2 && r.stars >= 4.) || r.ar >= 10.2);
    b
}
#[derive(Debug, Clone, Default)]
pub struct Shape {
    pub jumps: f32,
    pub stream: f32,
    pub burst: f32,
    pub longest: usize,
    pub alt: f32,
    pub sliders: f32,
    pub speeds: usize,
    /// Share of rhythm changes that are not x2 or x4.
    pub odd: f32,
    pub dense: f32,
    pub nps: f32,
    pub cs: f32,
    pub ar: f32,
}
/// An estimate from note placement: the file has no player tags.
pub fn style(raw: &[u8]) -> u8 {
    let Some(s) = shape(raw, 1.) else { return 0 };
    let mut b = 0;
    let mut set = |k: Style, on: bool| b |= if on { k.bit() } else { 0 };
    set(Style::Jumps, s.jumps >= 0.33);
    set(Style::Streams, s.stream >= 0.14 || s.longest >= 32);
    set(Style::Tapping, s.burst >= 0.16 || s.burst + s.stream >= 0.3);
    set(Style::Alt, s.alt >= 0.18);
    set(Style::Tech, (s.sliders >= 0.4 && s.speeds >= 8) || s.odd >= 0.12);
    set(Style::Precision, s.cs >= 5.);
    set(Style::Reading, (s.ar <= 8.2 && s.dense >= 0.35) || s.ar >= 10.2);
    b
}
pub fn shape(raw: &[u8], rate: f32) -> Option<Shape> {
    let t = String::from_utf8_lossy(raw);
    let (mut sec, mut cs, mut ar, mut ar_set, mut od) = ("", 5f32, 5f32, false, 5f32);
    let mut speeds: Vec<i32> = vec![];
    let mut o: Vec<(f32, f32, f32, bool)> = vec![];
    for l in t.lines() {
        let l = l.trim();
        if l.starts_with('[') {
            sec = l;
            continue;
        }
        match sec {
            "[General]" if l.starts_with("Mode:") && !l.ends_with('0') => return None,
            "[Difficulty]" => {
                if let Some((k, v)) = l.split_once(':') {
                    let v = v.trim().parse().unwrap_or(5.);
                    match k {
                        "CircleSize" => cs = v,
                        "OverallDifficulty" => od = v,
                        "ApproachRate" => (ar, ar_set) = (v, true),
                        _ => {}
                    }
                }
            }
            "[TimingPoints]" => {
                if let Some(b) = l.split(',').nth(1).and_then(|b| b.trim().parse::<f32>().ok()).filter(|b| *b < 0.) {
                    speeds.push((-1000. / b) as i32);
                }
            }
            "[HitObjects]" => {
                let mut p = l.split(',');
                let mut n = || p.next()?.trim().parse::<f32>().ok();
                if let (Some(x), Some(y), Some(t), Some(k)) = (n(), n(), n(), n())
                    && k as i32 & 8 == 0 {
                        o.push((t, x, y, k as i32 & 2 != 0));
                    }
            }
            _ => {}
        }
    }
    if o.len() < 20 {
        return None;
    }
    if !ar_set {
        ar = od;
    }
    let dia = 2. * (54.4 - 4.48 * cs).max(8.);
    let step: Vec<(f32, f32)> = o.windows(2).map(|w| ((w[1].0 - w[0].0) / rate, ((w[1].1 - w[0].1).powi(2) + (w[1].2 - w[0].2).powi(2)).sqrt() / dia)).collect();
    let n = step.len() as f32;
    let share = |f: &dyn Fn(&(f32, f32)) -> bool| step.iter().filter(|s| f(s)).count() as f32 / n;
    let (mut stream, mut burst, mut longest, mut i) = (0, 0, 0, 0);
    while i < step.len() {
        let g = step[i].0;
        let mut e = i;
        while e < step.len() && (30.0..=118.).contains(&step[e].0) && (step[e].0 - g).abs() <= g * 0.2 && !o[e].3 {
            e += 1;
        }
        let len = e - i + 1;
        if len >= 9 {
            stream += len;
        } else if len >= 3 {
            burst += len;
        }
        longest = longest.max(len);
        i = e.max(i + 1);
    }
    let (stream, burst) = (stream as f32 / n, burst as f32 / n);
    speeds.sort_unstable();
    speeds.dedup();
    let sliders = o.iter().filter(|x| x.3).count() as f32 / o.len() as f32;
    let odd = step.windows(2).filter(|w| w[0].0 > 30. && w[1].0 > 30. && w[0].0 < 700. && w[1].0 < 700.).filter(|w| {
        let k = (w[1].0 / w[0].0).max(w[0].0 / w[1].0);
        k > 1.2 && [2f32, 4., 3., 8., 6.].iter().all(|x| (k - x).abs() > x * 0.08)
    }).count() as f32 / n;
    let secs = (o[o.len() - 1].0 - o[0].0) / 1000. / rate;
    Some(Shape { jumps: share(&|s| s.1 >= 2. && (130.0..450.).contains(&s.0)), stream, burst, longest: if longest >= 3 { longest } else { 0 }, alt: share(&|s| s.1 >= 1.7 && (100.0..172.).contains(&s.0)), sliders, speeds: speeds.len(), odd, dense: share(&|s| s.0 < 260.), nps: o.len() as f32 / secs.max(1.), cs, ar })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn doc() -> Doc<'static> {
        Doc { hay: "neon orchard mirelle kaito electronic neurofunk", artist: "mirelle", title: "neon orchard", creator: "kaito", genre: 10 }
    }
    fn hit(q: &str, g: Option<u8>) -> usize {
        let rows = [Row { stars: 5.2, ar: 9.2, bpm: 174., length: 95, version: "Insane", ..Default::default() }, Row { stars: 6.4, ar: 9.6, bpm: 174., length: 95, version: "Extra", ..Default::default() }];
        Find::parse(q, g, 0).hits(&doc(), rows.into_iter(), None).len()
    }
    #[test]
    fn like_the_website() {
        assert_eq!(hit("neurofunk orchard", None), 2);
        assert_eq!(hit("neurofunk rock", None), 0);
        assert_eq!(hit("stars>6 bpm>=170", None), 1);
        assert_eq!(hit("ar=9.2 length<1:40", None), 1);
        assert_eq!(hit("length>1m40s", None), 0);
        assert_eq!(hit("artist=\"mirelle\" diff:extra", None), 1);
        assert_eq!(hit("creator=mirelle", None), 0);
        assert_eq!(hit("", Some(10)), 2);
        assert_eq!(hit("", Some(4)), 0);
        assert_eq!(hit("bpm>", None), 0, "half a condition is just a word");
        let u = Find::parse("bpm>180", Some(3), Style::Streams.bit()).url("bpm>180", "stars>=5");
        assert_eq!(u, "m=0&q=bpm%3E180%20stars%3E%3D5%20tag%3D%22skillset%2Fstreams%22&g=3");
        assert!(Find::parse("", None, Style::Streams.bit() | Style::Tech.bit()).url("", "").ends_with("q=tag%3D%22skillset%2Fstreams%22%20tag%3D%22skillset%2Ftech%22"));
        let both = |styles| Find::parse("", None, styles).hits(&doc(), std::iter::once(Row { stars: 6., cs: 5.5, circles: 100, sliders: 200, length: 100, bpm: 180., ar: 9., ..Default::default() }), Some(&Styles::default())).len();
        assert_eq!((both(Style::Tech.bit()), both(Style::Precision.bit()), both(Style::Tech.bit() | Style::Precision.bit()), both(Style::Tech.bit() | Style::Streams.bit())), (1, 1, 1, 0));
    }
    #[test]
    fn styles() {
        let map = |cs: f32, step: &dyn Fn(usize) -> (i32, i32, i32)| {
            let mut s = format!("[Difficulty]\nCircleSize:{cs}\nOverallDifficulty:8\nApproachRate:9\n[HitObjects]\n");
            let mut t = 0;
            for i in 0..200 {
                let (x, y, dt) = step(i);
                t += dt;
                s += &format!("{x},{y},{t},1,0\n");
            }
            style(s.as_bytes())
        };
        let jumps = map(4., &|i| (if i % 2 == 0 { 60 } else { 440 }, 190, 180));
        let stream = map(4., &|i| (100 + (i as i32 % 40) * 6, 190, 83));
        assert!(jumps & Style::Jumps.bit() != 0 && jumps & Style::Streams.bit() == 0);
        assert!(stream & Style::Streams.bit() != 0 && stream & Style::Jumps.bit() == 0);
        assert!(map(5.5, &|_| (100, 100, 400)) == Style::Precision.bit());
    }
    #[test]
    fn spread() {
        let Ok(d) = std::env::var("HUD_MAPS") else { return };
        let (mut q, mut n, mut all) = (vec![PathBuf::from(d)], [0; 7], 0);
        let mut hit = [[0u32; 3]; 7];
        while let Some(d) = q.pop() {
            for p in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
                if p.is_dir() {
                    q.push(p);
                } else if p.extension().is_some_and(|e| e == "osu") {
                    let raw = std::fs::read(&p).unwrap();
                    let b = style(&raw);
                    if let Ok(m) = rosu_pp::Beatmap::from_bytes(&raw) {
                        let stars = rosu_pp::Difficulty::new().calculate(&m).stars() as f32;
                        let sl = m.hit_objects.iter().filter(|o| o.is_slider()).count() as u32;
                        let len = m.hit_objects.last().map_or(0., |l| l.start_time - m.hit_objects[0].start_time) / 1000.;
                        let g = guess(&Row { stars, ar: m.ar, cs: m.cs, bpm: m.bpm() as f32, length: len as u32, circles: m.hit_objects.len() as u32 - sl, sliders: sl, ..Default::default() });
                        for (s, h) in Style::ALL.iter().zip(&mut hit) {
                            let (t, g) = (b & s.bit() != 0, g & s.bit() != 0);
                            h[0] += (t && g) as u32;
                            h[1] += (!t && g) as u32;
                            h[2] += (t && !g) as u32;
                        }
                    }
                    all += 1;
                    let l: Vec<_> = Style::ALL.iter().filter(|s| b & s.bit() != 0).map(|s| s.name()).collect();
                    Style::ALL.iter().filter(|s| b & s.bit() != 0).for_each(|s| n[*s as usize] += 1);
                    println!("{} {l:?}", p.file_name().unwrap().to_string_lossy());
                }
            }
        }
        println!("total {all}: {n:?}");
        for (s, h) in Style::ALL.iter().zip(&hit) {
            println!("{:12} right {} extra {} missed {}", s.name(), h[0], h[1], h[2]);
        }
    }
}
