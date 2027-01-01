//! What went wrong in one play, and what goes wrong again and again.
use crate::{
    judge::{self, Judged, Kind, Map, Mark, Res, Why},
    mods, osr,
};
use anyhow::{Context, Result};
use egui::{Vec2, vec2};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub fn study(replay: &Path, map: &Path) -> Result<(osr::Head, Map, Judged)> {
    let b = std::fs::read(replay)?;
    let h = osr::head(&b)?;
    anyhow::ensure!(h.mode == 0, "osu!standard only");
    let f = osr::frames(&b, &h)?;
    let mut m = Map::load(&std::fs::read(map).context("cannot read the map file")?, h.mods)?;
    fit(&mut m, &f);
    let j = judge::judge(&m, &f, h.version);
    Ok((h, m, j))
}
/// The replay of a fail ends in the middle of the map. The notes after that are not misses.
pub fn fit(m: &mut Map, f: &[osr::Frame]) {
    let end = f.last().map_or(0., |f| f.t as f64);
    let done = m.objs.iter().map(|o| o.end()).fold(0., f64::max) <= end + 1000.;
    if !done && m.objs[0].t < end {
        m.objs.retain(|o| o.t + m.win[2] as f64 <= end);
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Bin {
    pub n: u32,
    pub miss: u32,
    pub hit: u32,
    pub sum: f32,
    pub sq: f32,
}
impl Bin {
    fn note(&mut self, miss: bool, err: Option<f32>) {
        self.n += 1;
        self.miss += miss as u32;
        if let Some(e) = err {
            (self.hit, self.sum, self.sq) = (self.hit + 1, self.sum + e, self.sq + e * e);
        }
    }
    fn add(&mut self, o: &Self) {
        (self.n, self.miss, self.hit, self.sum, self.sq) = (self.n + o.n, self.miss + o.miss, self.hit + o.hit, self.sum + o.sum, self.sq + o.sq);
    }
    pub fn rate(&self) -> f32 {
        100. * self.miss as f32 / self.n.max(1) as f32
    }
    pub fn mean(&self) -> f32 {
        self.sum / self.hit.max(1) as f32
    }
    pub fn ur(&self) -> f32 {
        (self.sq / self.hit.max(1) as f32 - self.mean().powi(2)).max(0.).sqrt() * 10.
    }
}
pub const CAUSES: [&str; 6] = ["Aim", "Too early", "Too late", "Dropped slider", "Skipped or mistapped", "Spinner"];
pub const BPM: [u32; 7] = [130, 150, 170, 190, 210, 230, 250];
pub const JUMPS: [&str; 5] = ["1–2", "2–3", "3–4", "4–5", "5+"];
pub const DIRS: [&str; 8] = ["right", "down-right", "down", "down-left", "left", "up-left", "up", "up-right"];
pub const GRID: usize = 17;
pub const REACH: f32 = 1.3;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bad {
    pub t: f32,
    pub cause: u8,
    pub bpm: Option<u8>,
    pub jump: Option<u8>,
    pub dir: Option<u8>,
    pub part: u8,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Stat {
    pub plays: u32,
    pub all: Bin,
    pub cause: [u32; 6],
    pub grid: Vec<u32>,
    pub off: (f32, f32, u32),
    pub over: (f32, u32),
    pub bpm: [Bin; 7],
    pub jump: [Bin; 5],
    pub dir: [Bin; 8],
    pub part: [Bin; 4],
    pub bad: Vec<Bad>,
}
impl Stat {
    pub fn add(&mut self, o: &Self) {
        self.plays += o.plays;
        self.all.add(&o.all);
        self.grid.resize(GRID * GRID, 0);
        self.grid.iter_mut().zip(&o.grid).for_each(|(a, b)| *a += b);
        self.cause.iter_mut().zip(o.cause).for_each(|(a, b)| *a += b);
        self.off = (self.off.0 + o.off.0, self.off.1 + o.off.1, self.off.2 + o.off.2);
        self.over = (self.over.0 + o.over.0, self.over.1 + o.over.1);
        fn all(a: &mut [Bin], b: &[Bin]) {
            a.iter_mut().zip(b).for_each(|(a, b)| a.add(b));
        }
        all(&mut self.bpm, &o.bpm);
        all(&mut self.jump, &o.jump);
        all(&mut self.dir, &o.dir);
        all(&mut self.part, &o.part);
    }
}

fn cause(w: Why) -> u8 {
    match w {
        Why::Aim(..) => 0,
        Why::Time(d) => 1 + (d > 0.) as u8,
        Why::Drop => 3,
        Why::Taken | Why::Idle => 4,
        Why::Spin => 5,
    }
}
fn is_bad(k: &Mark) -> bool {
    matches!(k.res, Res::Miss | Res::Break)
}

pub fn stat(m: &Map, j: &Judged) -> Stat {
    let mut s = Stat { plays: 1, grid: vec![0; GRID * GRID], ..Default::default() };
    let (rate, r) = (m.rate(), m.radius);
    let n = m.objs.len();
    let circle = |i: usize| matches!(m.objs[i].kind, Kind::Circle);
    // A stream: five or more circles in a row, even spacing, no big jumps.
    let gap = |i: usize| (m.objs[i].t - m.objs[i - 1].t) / rate;
    let mut stream = vec![None; n];
    let mut i = 1;
    while i < n {
        let g = gap(i);
        let mut e = i;
        while e < n && circle(e) && circle(e - 1) && (gap(e) - g).abs() < g * 0.12 + 2. && m.objs[e].pos.distance(m.objs[e - 1].pos) < r * 4. {
            e += 1;
        }
        if e - i >= 4 && (45.0..130.).contains(&g) {
            let b = 15000. / g;
            let k = BPM.iter().rposition(|x| b >= *x as f64 - 1.);
            (i..e).for_each(|x| stream[x] = k.map(|k| k as u8));
        }
        i = e.max(i + 1);
    }
    let (t0, t1) = (m.objs[0].t, m.objs.last().unwrap().t.max(m.objs[0].t + 1.));
    let place = |i: usize| {
        let o = &m.objs[i];
        let part = (((o.t - t0) / (t1 - t0) * 4.) as u8).min(3);
        let mut step: Option<(Vec2, u8)> = None;
        if i > 0 && stream[i].is_none() && !matches!(o.kind, Kind::Spinner { .. }) && !matches!(m.objs[i - 1].kind, Kind::Spinner { .. }) {
            let p = &m.objs[i - 1];
            let from = if let Kind::Slider(s) = &p.kind { s.ball(p.t, s.end).0 } else { p.pos };
            let v = o.pos - from;
            let d = v.length() / (r * 2.);
            if d >= 1. && (o.t - p.end()) / rate < 600. {
                step = Some((v.normalized(), (d as u8 - 1).min(4)));
            }
        }
        (part, step)
    };
    let sector = |v: Vec2| ((v.angle() / std::f32::consts::FRAC_PI_4).round() as i32).rem_euclid(8) as u8;
    let end = j.marks.last().map_or(0., |k| k.t);
    // The player walked away: five or more notes in a row without a press. Not mistakes of play.
    let mut away = vec![false; n];
    for k in j.marks.iter().filter(|k| is_bad(k) && judge::why(m, j, k) == Why::Idle) {
        away[k.obj] = true;
    }
    for run in away.chunk_by_mut(|a, b| a == b) {
        if run.len() < 5 {
            run.fill(false);
        }
    }
    for (i, o) in m.objs.iter().enumerate() {
        if matches!(o.kind, Kind::Spinner { .. }) || o.t > end || away[i] {
            continue;
        }
        // A circle that nobody pressed has no head, only a result.
        let st = &j.states[i];
        let Some((t, ok)) = st.head.or(st.done.map(|d| (d.0, d.1 != Res::Miss))) else { continue };
        let (part, step) = place(i);
        let err = ok.then(|| ((t - o.t) / rate) as f32);
        let put = |b: &mut Bin| b.note(!ok, err);
        put(&mut s.all);
        put(&mut s.part[part as usize]);
        if let Some(k) = stream[i] {
            put(&mut s.bpm[k as usize]);
        }
        if let Some((v, k)) = step {
            put(&mut s.jump[k as usize]);
            put(&mut s.dir[sector(v) as usize]);
        }
        let near = if ok { j.presses.binary_search_by(|p| p.0.total_cmp(&t)).ok().map(|k| j.presses[k].2) } else {
            let a = j.presses.partition_point(|p| p.0 < o.t - 80.);
            j.presses[a..].iter().take_while(|p| p.0 < o.t + 80.).filter(|p| !p.3).min_by(|a, b| (a.0 - o.t).abs().total_cmp(&(b.0 - o.t).abs())).map(|p| p.2)
        };
        if let Some(p) = near {
            let d = (p - o.pos) / r;
            if d.length() < REACH {
                let c = |v: f32| (((v / REACH + 1.) / 2. * GRID as f32) as usize).min(GRID - 1);
                s.grid[c(d.y) * GRID + c(d.x)] += 1;
                s.off = (s.off.0 + d.x, s.off.1 + d.y, s.off.2 + 1);
                if let Some((v, _)) = step {
                    s.over = (s.over.0 + d.dot(v), s.over.1 + 1);
                }
            }
        }
    }
    let mut last = usize::MAX;
    for k in j.marks.iter().filter(|k| is_bad(k)) {
        // A slider with several breaks is one mistake.
        if k.obj == last || away[k.obj] {
            continue;
        }
        last = k.obj;
        let c = cause(judge::why(m, j, k));
        s.cause[c as usize] += 1;
        let (part, step) = place(k.obj);
        s.bad.push(Bad { t: k.t as f32, cause: c, bpm: stream[k.obj], jump: step.map(|s| s.1), dir: step.map(|s| sector(s.0)), part });
    }
    s
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pick {
    Cause(u8),
    Bpm(u8),
    Jump(u8),
    Dir(u8),
    Part(u8),
}
impl Pick {
    pub fn fits(self, b: &Bad) -> bool {
        match self {
            Pick::Cause(c) => b.cause == c,
            Pick::Bpm(k) => b.bpm.is_some_and(|b| b >= k),
            Pick::Jump(k) => b.jump.is_some_and(|b| b >= k),
            Pick::Dir(k) => b.dir == Some(k),
            Pick::Part(k) => b.part == k,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    Aim,
    Timing,
    Speed,
    Sliders,
    Stamina,
    Spinners,
}
impl Topic {
    pub fn name(self) -> &'static str {
        ["Aim", "Timing", "Finger speed", "Sliders", "Consistency", "Spinners"][self as usize]
    }
}
#[derive(Debug, Clone)]
pub struct Find {
    pub topic: Topic,
    /// Stays the same between runs: this is how a card is hidden.
    pub id: String,
    pub title: String,
    pub facts: Vec<String>,
    pub tip: String,
    pub pick: Option<Pick>,
    pub weight: f32,
}
pub fn bpm_name(k: usize) -> String {
    if k + 1 == BPM.len() { format!("{}+", BPM[k]) } else { format!("{}–{}", BPM[k], BPM[k + 1]) }
}
pub fn finds(s: &Stat) -> Vec<Find> {
    struct Raw {
        topic: Topic,
        weight: f32,
        broad: bool,
        id: String,
        pick: Option<Pick>,
        title: String,
        fact: String,
        tip: &'static str,
    }
    let mut out: Vec<Raw> = vec![];
    let bad: u32 = s.cause.iter().sum();
    if bad >= 10 {
        let (c, n) = s.cause.iter().enumerate().max_by_key(|x| x.1).unwrap();
        let k = 100. * *n as f32 / bad as f32;
        if k >= 35. {
            let (topic, title, fact, tip) = [
                (Topic::Aim, "Your cursor misses the note", "pressed on time, cursor off the note", "Play jump maps a bit below your limit. Look at the next note, not the cursor."),
                (Topic::Timing, "You press too early", "pressed too early", "Play slow maps with a clear beat."),
                (Topic::Timing, "You press too late", "pressed too late", "Drop the BPM or the stars a little."),
                (Topic::Sliders, "You drop sliders", "the cursor left the ball or the key was released", "Hold the key and follow the ball to the very end."),
                (Topic::Speed, "You skip or mistap notes", "no press, or the press went to the next note", "Play short bursts at an even pace."),
                (Topic::Spinners, "Spinners cost you", "not enough spins", "Start spinning right away. Keep the circle small and close to the centre."),
            ][c];
            out.push(Raw { topic, weight: k / 25., broad: true, id: format!("cause{c}"), pick: Some(Pick::Cause(c as u8)), title: title.into(), fact: format!("{k:.0}% of your mistakes: {fact}."), tip });
        }
    }
    if s.off.2 >= 300 {
        let v = vec2(s.off.0, s.off.1) / s.off.2 as f32;
        if v.length() >= 0.07 {
            let d = ((v.angle() / std::f32::consts::FRAC_PI_4).round() as i32).rem_euclid(8) as usize;
            out.push(Raw { topic: Topic::Aim, weight: v.length() * 14., broad: false, id: format!("side{d}"), pick: None, title: format!("You click {} of centre", DIRS[d]), fact: format!("On average you click {:.0}% of the circle radius {} of centre.", v.length() * 100., DIRS[d]), tip: "If it is always the same side, shift your tablet area or mouse grip a little." });
        }
    }
    if s.over.1 >= 300 {
        let v = s.over.0 / s.over.1 as f32;
        if v.abs() >= 0.06 {
            let (id, t, x, tip) = if v > 0. { ("over", "You overshoot jumps", "past", "Try a slightly lower sensitivity or a larger area.") } else { ("under", "You undershoot jumps", "short of", "Aim for the centre, not the near edge.") };
            out.push(Raw { topic: Topic::Aim, weight: v.abs() * 14., broad: false, id: id.into(), pick: None, title: t.into(), fact: format!("On jumps you land {:.0}% of the radius {x} the centre.", v.abs() * 100.), tip });
        }
    }
    if s.all.hit >= 500 && s.all.mean().abs() >= 4. {
        let m = s.all.mean();
        let side = if m < 0. { "early" } else { "late" };
        out.push(Raw { topic: Topic::Timing, weight: m.abs() / 2.5, broad: false, id: side.into(), pick: None, title: format!("You hit {:.0} ms {side}", m.abs()), fact: "This is the average of all your hits, not one moment.".into(), tip: "If it stays the same on most maps, change the global offset in osu!." });
    }
    let cliff = |b: &[Bin]| -> Option<(usize, f32, f32)> {
        let mut low = Bin::default();
        for (i, x) in b.iter().enumerate() {
            if low.n >= 150 && x.n >= 100 && x.miss >= 5 && x.rate() >= 1. && x.rate() >= low.rate() * 1.8 {
                return Some((i, x.rate(), low.rate()));
            }
            low.add(x);
        }
        None
    };
    if let Some((i, a, b)) = cliff(&s.bpm) {
        out.push(Raw { topic: Topic::Speed, weight: (a / b.max(0.3)).min(4.), broad: false, id: format!("bpm{i}"), pick: Some(Pick::Bpm(i as u8)), title: format!("Streams break at {} BPM", BPM[i]), fact: format!("You miss {a:.1}% of notes there, {b:.1}% on slower streams."), tip: "Practise 10–20 BPM below that." });
    }
    if let Some((i, a, b)) = cliff(&s.jump) {
        out.push(Raw { topic: Topic::Aim, weight: (a / b.max(0.3)).min(4.), broad: false, id: format!("jump{i}"), pick: Some(Pick::Jump(i as u8)), title: format!("Jumps wider than {} circles are hard", i + 1), fact: format!("You miss {a:.1}% of them, {b:.1}% of shorter jumps."), tip: "Play jump maps a bit below your limit. Look at the next note, not the cursor." });
    }
    let tot = s.dir.iter().fold(Bin::default(), |mut a, b| {
        a.add(b);
        a
    });
    if let Some((i, b)) = s.dir.iter().enumerate().filter(|(_, b)| b.n >= 100 && b.miss >= 6).max_by(|a, b| a.1.rate().total_cmp(&b.1.rate()))
        && b.rate() >= tot.rate() * 1.5 {
            out.push(Raw { topic: Topic::Aim, weight: (b.rate() / tot.rate()).min(3.) * 0.9, broad: false, id: format!("dir{i}"), pick: Some(Pick::Dir(i as u8)), title: format!("Jumps going {} are weaker", DIRS[i]), fact: format!("Going {} you miss {:.1}%, all directions {:.1}%.", DIRS[i], b.rate(), tot.rate()), tip: "Pick maps with many jumps that way and start slower." });
        }
    let m: u32 = s.part.iter().map(|b| b.miss).sum();
    if m >= 12 {
        let k = |i: usize| 100. * s.part[i].miss as f32 / m as f32;
        for (i, name, title, tip) in [(3, "last", "You fall apart near the end", "Play longer maps below your limit."), (0, "first", "You start cold", "Play two or three easy maps first.")] {
            if k(i) >= 40. && s.part[i].rate() > s.all.rate() * 1.3 {
                out.push(Raw { topic: Topic::Stamina, weight: k(i) / 22., broad: false, id: name.into(), pick: Some(Pick::Part(i as u8)), title: title.into(), fact: format!("{:.0}% of your misses are in the {name} quarter of the map.", k(i)), tip });
                break;
            }
        }
    }
    out.sort_by(|a, b| a.broad.cmp(&b.broad).then(b.weight.total_cmp(&a.weight)));
    let mut l: Vec<Find> = vec![];
    for r in out {
        if let Some(f) = l.iter_mut().find(|f| f.topic == r.topic) {
            f.facts.push(r.fact);
            f.pick = f.pick.or(r.pick);
            f.weight = f.weight.max(r.weight);
        } else {
            l.push(Find { topic: r.topic, id: r.id, title: r.title, facts: vec![r.fact], tip: r.tip.into(), pick: r.pick, weight: r.weight });
        }
    }
    l.iter_mut().for_each(|f| f.facts.truncate(3));
    l.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    l
}

#[derive(Debug, Clone)]
pub struct Last {
    pub replay: Option<PathBuf>,
    pub map: PathBuf,
    pub title: String,
    pub acc: f32,
    pub ur: f32,
    pub mean: f32,
    pub strip: Vec<(f32, Res)>,
    pub list: Vec<(f64, f32, bool, String)>,
    pub advice: String,
    pub causes: (u32, u32),
    pub md5: String,
    pub failed: bool,
    pub misses: u32,
}
/// From the counters seen during play. The causes of misses stay unknown.
pub fn live(a: &crate::session::Attempt, map: PathBuf) -> Last {
    let end = a.trace.last().map_or(1., |x| x.0).max(a.last_note).max(1.);
    let rate = mods::rate(a.mods);
    let miss: Vec<f32> = a.trace.iter().filter(|x| x.1 == Res::Miss).map(|x| x.0).collect();
    let mut part = [0; 4];
    miss.iter().for_each(|t| part[((t / end * 4.) as usize).min(3)] += 1);
    let (q, n) = part.into_iter().enumerate().max_by_key(|x| x.1).unwrap();
    let failed = a.end == crate::session::End::Fail;
    let advice = if failed {
        format!("Failed at {:.0}% of the map with {} misses.", a.hits as f32 / a.objects.max(a.hits).max(1) as f32 * 100., miss.len())
    } else if miss.is_empty() {
        if a.mean.abs() >= 5. { format!("No misses. You were {:.0} ms {} on average.", a.mean.abs(), if a.mean < 0. { "early" } else { "late" }) } else { "No misses.".into() }
    } else if miss.len() >= 3 && n * 2 > miss.len() {
        format!("Most misses are in the {} quarter of the map.", ["first", "second", "third", "last"][q])
    } else {
        if miss.len() == 1 { "1 miss.".into() } else { format!("{} misses, spread over the map.", miss.len()) }
    };
    let m = if a.mods == 0 { String::new() } else { format!(" +{}", mods::name(a.mods)) };
    Last { replay: None, map, title: format!("{} [{}]{m}", a.title, a.version), acc: a.acc, ur: a.ur, mean: a.mean, strip: a.trace.iter().map(|x| ((x.0 / end).clamp(0., 1.), x.1)).collect(), list: miss.iter().map(|t| (*t as f64, t / 1000. / rate, true, String::new())).collect(), advice, causes: (0, 0), md5: a.md5.clone(), failed, misses: miss.len() as u32 }
}
pub fn last(replay: PathBuf, map: PathBuf) -> Result<Last> {
    let (h, m, j) = study(&replay, &map)?;
    let s = stat(&m, &j);
    let end = m.objs.iter().map(|o| o.end()).fold(1., f64::max);
    let strip = j.marks.iter().filter(|k| k.res != Res::R300).map(|k| ((k.t / end).clamp(0., 1.) as f32, k.res)).collect();
    let list = j.marks.iter().filter(|k| is_bad(k)).map(|k| (k.t, (k.t / 1000. / m.rate()) as f32, k.res == Res::Miss, judge::reason(&m, &j, k))).collect();
    let bad: u32 = s.cause.iter().sum();
    let (c, n) = s.cause.iter().enumerate().max_by_key(|x| x.1).unwrap();
    let part = s.part.iter().enumerate().max_by_key(|x| x.1.miss).unwrap();
    let advice = if bad == 0 {
        if s.all.mean().abs() >= 5. { format!("No breaks. You were {:.0} ms {} on average.", s.all.mean().abs(), if s.all.mean() < 0. { "early" } else { "late" }) } else { "No misses, no slider breaks. Clean play.".into() }
    } else if bad >= 3 && part.1.miss * 2 > s.all.miss.max(1) {
        format!("Most misses are in the {} quarter of the map.", ["first", "second", "third", "last"][part.0])
    } else if *n * 2 >= bad {
        format!("Main cause: {}, {n} of {bad}.", CAUSES[c].to_lowercase())
    } else {
        "Mistakes have different causes. See the list.".into()
    };
    let raw = String::from_utf8_lossy(&std::fs::read(&map)?).into_owned();
    let get = |k: &str| raw.lines().find_map(|l| l.strip_prefix(k)).unwrap_or_default().trim().to_owned();
    Ok(Last { title: format!("{} [{}]{}", get("Title:"), get("Version:"), if h.mods == 0 { String::new() } else { format!(" +{}", mods::name(h.mods)) }), acc: h.acc(), ur: s.all.ur(), mean: s.all.mean(), strip, list, advice, causes: (s.cause[0], s.cause[1] + s.cause[2] + s.cause[4]), md5: h.md5, replay: Some(replay), map, failed: false, misses: h.hits[3] })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bin(n: u32, miss: u32) -> Bin {
        Bin { n, miss, hit: n - miss, ..Default::default() }
    }
    #[test]
    fn finds_what_is_there() {
        let mut s = Stat { plays: 10, all: bin(4000, 40), cause: [22, 3, 2, 5, 6, 2], ..Default::default() };
        s.all.sum = -8. * s.all.hit as f32;
        s.off = (-60., 0., 500);
        s.bpm[1] = bin(400, 3);
        s.bpm[2] = bin(300, 2);
        s.bpm[3] = bin(200, 9);
        s.part = [bin(1000, 4), bin(1000, 5), bin(1000, 8), bin(1000, 23)];
        let f = finds(&s);
        let has = |t: &str| f.iter().any(|f| f.title.contains(t));
        assert!(has("190 BPM") && has("8 ms early") && has("near the end"), "{f:#?}");
        assert_eq!(f.iter().find(|f| f.title.contains("BPM")).unwrap().pick, Some(Pick::Bpm(3)));
        // One card per topic.
        s.jump = [bin(900, 5), bin(500, 3), bin(400, 3), bin(300, 3), bin(200, 9)];
        let f = finds(&s);
        let aim: Vec<_> = f.iter().filter(|f| f.topic == Topic::Aim).collect();
        assert_eq!(aim.len(), 1, "{f:#?}");
        assert!(aim[0].title.contains("5 circles") && aim[0].facts.iter().any(|x| x.contains("% of your mistakes")), "{aim:#?}");
        assert!(f.iter().any(|f| f.topic == Topic::Timing && f.pick.is_none()));
        assert!(finds(&Stat { all: bin(4000, 2), ..Default::default() }).is_empty(), "clean play gives no findings");
    }
    #[test]
    fn real() {
        let Ok(d) = std::env::var("HUD_PAIRS") else { return };
        let (mut maps, mut reps, mut q) = (std::collections::HashMap::new(), vec![], vec![PathBuf::from(d)]);
        while let Some(d) = q.pop() {
            for p in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
                match p.extension().and_then(|e| e.to_str()) {
                    _ if p.is_dir() => q.push(p),
                    Some("osu") => _ = maps.insert(format!("{:x}", md5::compute(std::fs::read(&p).unwrap())), p),
                    Some("osr") => reps.push(p),
                    _ => {}
                }
            }
        }
        let mut all = Stat::default();
        for p in reps {
            let Some(m) = osr::peek(p.clone()).ok().and_then(|h| maps.get(&h.md5)) else { continue };
            let Ok((h, m, j)) = study(&p, m) else { continue };
            let s = stat(&m, &j);
            let breaks = j.marks.iter().filter(|k| is_bad(k)).count() as u32;
            assert!(s.cause.iter().sum::<u32>() <= breaks && s.all.n as usize <= m.objs.len(), "{}", h.player);
            all.add(&s);
        }
        println!("{} {:?} off {:?} over {:?}\nbpm {:?}\njump {:?}\ndir {:?}\npart {:?}\nUR {}", all.plays, all.cause, all.off, all.over, all.bpm.map(|b| (b.n, b.rate(), b.ur())), all.jump.map(|b| (b.n, b.rate())), all.dir.map(|b| (b.n, b.rate())), all.part.map(|b| (b.n, b.rate())), all.all.ur());
        finds(&all).iter().for_each(|f| println!("- {:?} {} | {:?} | {}", f.topic, f.title, f.facts, f.tip));
    }
}
