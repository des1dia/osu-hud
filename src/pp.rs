//! pp and difficulty. The .osu file comes from Songs, or from the website with a disk cache.
use crate::{
    analyzer::Calc,
    api::Http,
    mods::{AP, RX},
};
use rosu_pp::{
    Beatmap, Difficulty,
    osu::{OsuDifficultyAttributes, OsuPerformance, OsuPerformanceAttributes},
};
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    thread::sleep,
    time::{Duration, Instant},
};

/// osu! uses the old score to find how often the combo broke, so without `score` pp is not exact.
#[derive(Debug, Clone, Copy, Default)]
pub struct Hit {
    pub combo: u32,
    pub hits: [u32; 4],
    pub misses: u32,
    pub score: u32,
}
/// One function for the whole HUD: the counter and the analysis must agree.
pub fn play_pp(d: &OsuDifficultyAttributes, mods: u32, lazer: bool, acc: f32, h: &Hit) -> Option<OsuPerformanceAttributes> {
    let mut p = OsuPerformance::new(d.clone()).mods(mods).lazer(lazer).combo(h.combo.min(d.max_combo)).misses(h.misses);
    let [a, b, c, m] = h.hits;
    p = if a + b + c + m > 0 { p.n300(a).n100(b).n50(c).misses(m) } else { p.accuracy(acc as f64) };
    if h.score > 0 && !lazer {
        p = p.legacy_total_score(h.score);
    }
    p.calculate().ok()
}
pub struct Ask<'a> {
    pub id: i32,
    pub md5: &'a str,
    pub local: Option<PathBuf>,
    pub mods: u32,
    pub lazer: bool,
    pub acc: f32,
    pub play: Option<Hit>,
}
pub struct PpCalc {
    cache: PathBuf,
    http: Option<Http>,
    last: Option<Instant>,
    diff: HashMap<(String, u32, bool), OsuDifficultyAttributes>,
    tags: HashMap<(String, u32, bool), Vec<crate::tags::Tag>>,
}
fn name(a: &Ask) -> String {
    if a.md5.is_empty() { a.id.to_string() } else { a.md5.to_owned() }
}

impl PpCalc {
    pub fn new(cache: PathBuf, http: Option<Http>) -> Self {
        Self { cache, http, last: None, diff: HashMap::new(), tags: HashMap::new() }
    }
    /// What the map trains. Only for maps whose file is here. `deep`: with the slow check for spikes.
    pub fn tags(&mut self, a: &Ask, e: crate::mods::Eff, deep: bool) -> Option<Vec<crate::tags::Tag>> {
        let key = (name(a), a.mods, deep);
        if let Some(t) = self.tags.get(&key) {
            return Some(t.clone());
        }
        let ratio = self.calc(a, false).map(|c| c.speed / c.aim.max(0.01));
        let t = crate::tags::read(&self.bytes(a, false)?, e, a.mods, ratio, deep);
        if self.tags.len() > 2000 {
            self.tags.clear();
        }
        self.tags.insert(key, t.clone());
        Some(t)
    }
    fn bytes(&mut self, a: &Ask, net: bool) -> Option<Vec<u8>> {
        if let Some(b) = a.local.as_ref().and_then(|p| fs::read(p).ok()) {
            return Some(b);
        }
        if a.id <= 0 {
            return None;
        }
        let file = self.cache.join(format!("{}.osu", a.id));
        if let Ok(b) = fs::read(&file) {
            return Some(b);
        }
        let http = self.http.as_ref().filter(|_| net)?;
        if let Some(rest) = self.last.and_then(|l| Duration::from_millis(250).checked_sub(l.elapsed())) {
            sleep(rest);
        }
        self.last = Some(Instant::now());
        let b = http.bytes(&format!("https://osu.ppy.sh/osu/{}", a.id)).ok()?;
        if !b[..b.len().min(64)].windows(15).any(|w| w == b"osu file format") {
            return None;
        }
        let _ = fs::create_dir_all(&self.cache);
        let _ = fs::write(&file, &b);
        Some(b)
    }
    /// The .osu file of a map that is not installed.
    pub fn fetch(id: i32) -> Option<PathBuf> {
        let mut c = Self::new(crate::config::data_dir().join("maps"), Some(Http::new()));
        c.bytes(&Ask { id, md5: "", local: None, mods: 0, lazer: false, acc: 0., play: None }, true)?;
        Some(c.cache.join(format!("{id}.osu")))
    }
    /// How many notes the map has, if `calc` has just read it.
    pub fn notes(&self, a: &Ask) -> Option<u32> {
        self.diff.get(&(name(a), a.mods, a.lazer)).map(|d| d.n_circles + d.n_sliders + d.n_spinners)
    }
    pub fn calc(&mut self, a: &Ask, net: bool) -> Option<Calc> {
        if a.mods & (RX | AP) != 0 {
            return None;
        }
        let key = (name(a), a.mods, a.lazer);
        if !self.diff.contains_key(&key) {
            let map = Beatmap::from_bytes(&self.bytes(a, net)?).ok()?;
            if map.mode != rosu_pp::model::mode::GameMode::Osu || map.hit_objects.is_empty() || map.check_suspicion().is_err() {
                return None;
            }
            let d = Difficulty::new().mods(a.mods).lazer(a.lazer).calculate_for_mode::<rosu_pp::osu::Osu>(&map).ok()?;
            if self.diff.len() > 2000 {
                self.diff.clear();
            }
            self.diff.insert(key.clone(), d);
        }
        let d = &self.diff[&key];
        let run = |acc: f32, h: Hit| play_pp(d, a.mods, a.lazer, acc, &h).map_or(0., |p| p.pp as f32);
        let full = Hit { combo: d.max_combo, ..Default::default() };
        let fc = run(a.acc, full);
        Some(Calc { stars: d.stars as f32, aim: d.aim as f32, speed: d.speed as f32, ss: run(100., full), fc, pp: a.play.map_or(fc, |h| run(a.acc, h)) })
    }
}
