//! Picks maps for the player: installed ones and from the website.
use crate::{
    analyzer::{Analysis, HIGH_AR, LOW_AR, Score, Skill, Skills, gain, median},
    api::Api,
    find::{Doc, Find, Row},
    form::Form,
    library::{Library, Status},
    mods::{self, Class, DT, Eff, HD, HR, circle, effective, rate, raw_ar, raw_od, slot},
    pools::Entry,
    pp::{Ask, PpCalc},
    tags::{Tag, estimate, hits},
};
use parking_lot::Mutex;
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goal {
    Today,
    Weak,
    Farm,
    Warm,
    Push,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pool {
    All,
    Have,
    Missing,
}
/// Something a map can be chosen by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Stars,
    Length,
    Bpm,
    Ar,
    Od,
    Cs,
}
use Field::*;
impl Field {
    pub const ALL: [Field; 6] = [Stars, Length, Bpm, Ar, Od, Cs];
    pub fn name(self) -> &'static str {
        ["Stars", "Length", "BPM", "AR", "OD", "CS"][self as usize]
    }
    /// From, to and step. Both ends mean "no limit".
    pub fn span(self) -> (f32, f32, f32) {
        [(0., 12., 0.1), (0., 600., 10.), (60., 300., 5.), (0., 11., 0.1), (0., 11., 0.1), (0., 8., 0.1)][self as usize]
    }
    pub fn show(self, v: f32) -> String {
        match self {
            Length => format!("{}:{:02}", v as u32 / 60, v as u32 % 60),
            Bpm => format!("{v:.0}"),
            _ => format!("{v:.1}"),
        }
    }
    /// "5.0–6.5★", "AR 9.0+", "up to 3:00".
    pub fn text(self, (a, b): (f32, f32)) -> String {
        let (lo, hi, _) = self.span();
        let t = match (a > lo, b < hi) {
            (true, true) => format!("{}–{}", self.show(a), self.show(b)),
            (true, false) => format!("{}+", self.show(a)),
            (false, true) => format!("up to {}", self.show(b)),
            _ => return "Any".into(),
        };
        match self {
            Stars => t + "★",
            Length => t,
            Bpm => t + " BPM",
            _ => format!("{} {t}", self.name()),
        }
    }
}
/// What the player asked for by hand.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Want {
    pub skills: Skills,
    /// None: the usual mods of the player.
    pub mods: Option<u32>,
    range: [Option<(f32, f32)>; 6],
}
impl Want {
    pub fn with(mods: Option<u32>) -> Self {
        Self { mods, ..Default::default() }
    }
    pub fn get(&self, f: Field) -> Option<(f32, f32)> {
        self.range[f as usize]
    }
    pub fn set(&mut self, f: Field, v: Option<(f32, f32)>) {
        let (lo, hi, _) = f.span();
        self.range[f as usize] = v.filter(|(a, b)| *a > lo || *b < hi);
    }
    pub fn ranges(&self) -> impl Iterator<Item = (Field, (f32, f32))> {
        Field::ALL.into_iter().filter_map(|f| Some((f, self.get(f)?)))
    }
    fn fits(&self, e: Eff, cs: f32) -> bool {
        self.ranges().all(|(f, (a, b))| {
            let v = match f {
                Stars => return true,
                Length => e.length,
                Bpm => e.bpm,
                Ar => e.ar,
                Od => e.od,
                Cs => cs,
            };
            let (lo, hi, _) = f.span();
            (a <= lo || v >= a - 0.051) && (b >= hi || v <= b + 0.051)
        })
    }
    /// Conditions for the search on the website, for maps that will be played with these mods.
    pub fn rules(&self, m: u32) -> String {
        let hr = m & HR != 0;
        let mut out = vec![];
        for (f, (a, b)) in self.ranges() {
            let (lo, hi, _) = f.span();
            let (key, raw, cap): (_, &dyn Fn(f32) -> f32, _) = match f {
                Stars => ("stars", &|v| v / star_mul(m), false),
                Length => ("length", &|v| v * rate(m), false),
                Bpm => ("bpm", &|v| v / rate(m), false),
                Ar => ("ar", &|v| raw_ar(v, m), hr),
                Od => ("od", &|v| raw_od(v, m), hr),
                Cs => ("cs", &|v| if hr { v / 1.3 } else { v }, hr),
            };
            if a > lo {
                out.push(format!("{key}>={}", (raw(a) * 10. + 0.02).floor().max(0.) / 10.));
            }
            // With HR everything above 10 becomes 10.
            if b < hi && !(cap && raw(b) * if f == Cs { 1.3 } else { 1.4 } >= 9.95) {
                out.push(format!("{key}<={}", (raw(b) * 10. - 0.02).ceil().max(0.) / 10.));
            }
        }
        out.join(" ")
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Query {
    pub goal: Goal,
    pub pool: Pool,
    pub round: usize,
    pub want: Want,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
    pub goal: Goal,
    pub mods: u32,
    pub lo: f32,
    pub hi: f32,
    pub focus: Skills,
    pub max_len: Option<f32>,
    pub want: Want,
}
#[derive(Debug, Clone, Default)]
pub struct Item {
    pub id: i32,
    pub set: i32,
    pub md5: String,
    pub title: String,
    pub version: String,
    pub mods: u32,
    pub stars: f32,
    pub estimated: bool,
    pub eff: Eff,
    pub cs: f32,
    pub tags: Vec<Tag>,
    pub pp: Option<f32>,
    pub gain: f32,
    pub local: bool,
    pub unplayed: bool,
    pub file: Option<std::path::PathBuf>,
    /// What autoplay opens. None: the map or its song is not on this computer.
    pub auto: Option<std::path::PathBuf>,
    pub status: Status,
    pub waiting: bool,
    /// How many of the wanted skills it trains.
    pub hits: usize,
    /// An extra line on the card.
    pub note: String,
    pub step: Option<u8>,
}
impl Item {
    pub fn own(m: &crate::osudb::Map) -> Self {
        Self::own_with(m, 0)
    }
    fn own_with(m: &crate::osudb::Map, k: u32) -> Self {
        Self { id: m.id, set: m.set, md5: m.md5.to_string(), title: m.title.to_string(), version: m.version.to_string(), mods: k, stars: m.stars[slot(k)], eff: effective(m.ar, m.od, m.bpm, m.length, k), cs: circle(m.cs, k), local: true, unplayed: m.unplayed, status: Status::Installed, ..Default::default() }
    }
    pub fn web(s: &crate::web::Set, d: &crate::web::Diff) -> Self {
        Self::web_with(s, d, 0)
    }
    fn web_with(s: &crate::web::Set, d: &crate::web::Diff, k: u32) -> Self {
        let (eff, cs, stars) = (effective(d.ar, d.od, d.bpm, d.length, k), circle(d.cs, k), d.stars * star_mul(k));
        let tags = estimate(&Row { stars, ar: eff.ar, od: eff.od, cs, bpm: eff.bpm, length: eff.length as u32, circles: d.circles, sliders: d.sliders, ..Default::default() }, eff);
        Self { id: d.id, set: s.id, md5: d.md5.clone(), title: s.title.clone(), version: d.version.clone(), mods: k, stars, estimated: k & (HR | DT) != 0, eff, cs, tags, unplayed: true, ..Default::default() }
    }
    pub fn find_auto(&mut self, lib: &Mutex<Library>) {
        let f = lib.lock().source(self.set, self.id, &self.md5);
        self.auto = f.and_then(|f| crate::library::auto_file(f, self.id));
    }
    fn entry(&self) -> Entry {
        Entry { id: self.id, set: self.set, md5: self.md5.clone(), title: self.title.clone(), version: self.version.clone(), stars: self.stars, mods: self.mods }
    }
}
#[derive(Debug, Clone, Default)]
pub struct Rec {
    /// What was asked for.
    pub query: Option<Query>,
    pub plan: Option<Plan>,
    pub items: Vec<Item>,
    pub notes: Vec<String>,
}
impl Rec {
    /// The list as a pool: its name, maps, and whether it replaces the one from yesterday.
    pub fn pool(&self, q: &Query) -> Option<(String, Vec<Entry>, bool)> {
        let p = self.plan?;
        let mut name = if !q.want.skills.is_empty() || (p.goal == Goal::Weak && !p.focus.is_empty()) { format!("HUD {}", p.focus.names()) } else { format!("HUD {}", ["Today", "Weak spots", "Farm pp", "Warm-up", "Challenge"][p.goal as usize]) };
        if p.mods != 0 {
            name += &format!(" {}", mods::name(p.mods));
        }
        if let Some((a, b)) = q.want.get(Stars) {
            name += &format!(" {a:.1}-{b:.1}");
        }
        let maps: Vec<_> = self.items.iter().map(Item::entry).collect();
        (!maps.is_empty()).then_some((name, maps, p.goal == Goal::Today))
    }
}

fn star_mul(m: u32) -> f32 {
    [1., 1.07, 1.42, 1.52][slot(m)]
}
/// Parts of a training list and their places between the lowest and the highest stars.
pub const STEPS: [(&str, f32, f32); 3] = [("Warm up", 0., 0.4), ("Work", 0.4, 0.8), ("Check", 0.7, 1.)];
pub fn plan(a: &Analysis, form: Option<&Form>, q: &Query) -> Plan {
    let w = q.want;
    let mods = w.mods.unwrap_or(a.mods);
    let base = a.comfort_by[Class::of(mods).unwrap_or(Class::NM) as usize].unwrap_or(a.comfort);
    let focus = if !w.skills.is_empty() {
        w.skills
    } else {
        Skills::from(match q.goal {
            Goal::Today => form.map_or_else(|| a.weak.first().copied(), |f| f.focus),
            Goal::Weak => a.weak.first().copied(),
            Goal::Farm => a.strong.iter().copied().find(|s| !matches!(s, Skill::Accuracy | Skill::Consistency)),
            _ => None,
        })
    };
    let calm = !focus.is_empty() && focus.iter().all(|s| matches!(s, Skill::Accuracy | Skill::Consistency));
    let (lo, hi) = match q.goal {
        Goal::Today => (0.72, 1.02),
        Goal::Weak if calm => (0.8, 0.95),
        Goal::Weak => (0.86, 1.),
        Goal::Farm => (0.95, 1.06),
        Goal::Warm => (0.68, 0.84),
        Goal::Push => (1.05, 1.18),
    };
    let k = base * if q.goal == Goal::Today { form.map_or(1., |f| f.level / f.usual) } else { 1. };
    let (lo, hi) = match w.get(Stars) {
        Some((a, b)) if b < Stars.span().1 => (a, b),
        Some((a, _)) => (a, a * 1.4),
        None => (lo * k, hi * k),
    };
    let max_len = match q.goal {
        _ if w.get(Length).is_some() => None,
        Goal::Today if !focus.has(Skill::Stamina) => Some(240.),
        Goal::Warm => Some(180.),
        _ => None,
    };
    Plan { goal: q.goal, mods, lo, hi, focus, max_len, want: w }
}
/// The same plan as a search on the website.
pub fn search_text(p: &Plan, skills: Skills) -> String {
    let (k, r) = (star_mul(p.mods), rate(p.mods));
    let mut q = format!("stars>={:.2} stars<={:.2}", p.lo / k, p.hi / k);
    let mut w = p.want;
    w.set(Stars, None);
    if let Some(m) = p.max_len {
        q += &format!(" length<={:.0}", m * r);
    }
    let up = |v: f32| (v * 10. - 0.02).ceil() / 10.;
    for s in skills.iter() {
        let (f, t) = match s {
            Skill::Accuracy => (Od, format!("od>={}", up(raw_od(8.4, p.mods)))),
            Skill::Stamina => (Length, format!("length>={:.0}", 110. * r)),
            Skill::Speed => (Bpm, format!("bpm>={:.0}", 170. / r)),
            Skill::Consistency => (Length, format!("length>={:.0} length<={:.0}", 120. * r, 330. * r)),
            Skill::HighAr => (Ar, format!("ar>={}", up(raw_ar(HIGH_AR, p.mods)))),
            Skill::LowAr => (Ar, format!("ar<={}", (raw_ar(LOW_AR, p.mods) * 10. + 0.02).floor() / 10.)),
            Skill::Aim => continue,
        };
        if w.get(f).is_none() {
            q += &format!(" {t}");
        }
    }
    let rules = w.rules(p.mods);
    if rules.is_empty() { q } else { format!("{q} {rules}") }
}
fn fits(e: Eff, cs: f32, p: &Plan) -> bool {
    // The warm-up of a training list may be about anything.
    let hard = p.goal != Goal::Today;
    p.max_len.is_none_or(|m| e.length <= m)
        && p.want.fits(e, cs)
        // For a pair of skills one of them is enough: the list shows the best maps first.
        && (!hard || p.focus.len() > 1 || ((!p.focus.has(Skill::HighAr) || e.ar >= HIGH_AR) && (!p.focus.has(Skill::LowAr) || e.ar <= LOW_AR)))
}
fn local(lib: &Library, p: &Plan, played: &HashSet<i32>) -> Vec<Item> {
    let mut out: Vec<Item> = vec![];
    for c in &lib.db.maps {
        let sr = c.stars[slot(p.mods)];
        let ranked = matches!(c.status, 4 | 5) || (c.status == 7 && p.goal != Goal::Farm);
        if c.id <= 0 || !ranked || sr < p.lo || sr > p.hi || played.contains(&c.id) {
            continue;
        }
        let i = Item::own_with(c, p.mods);
        if fits(i.eff, i.cs, p) && lib.status(c.set) == Status::Installed {
            out.push(i);
        }
    }
    fastrand::shuffle(&mut out);
    out.sort_by_key(|c| !c.unplayed);
    out
}
fn site_tag(f: Skill) -> Option<&'static str> {
    Some(match f {
        Skill::Aim => "skillset/jumps",
        Skill::Speed => "skillset/streams",
        Skill::Stamina => "streams/stamina",
        _ => return None,
    })
}
/// Searches to try one after another until there are enough maps: from exact to loose.
fn asks(p: &Plan) -> Vec<String> {
    let ask = |s: Skills, tags: bool| {
        let t: String = s.iter().filter(|_| tags).filter_map(site_tag).map(|t| format!(" tag=\"{t}\"")).collect();
        search_text(p, s) + &t
    };
    let mut l = vec![ask(p.focus, true), ask(p.focus, false)];
    if p.focus.len() > 1 {
        l.extend(p.focus.iter().map(|s| ask(Some(s).into(), true)));
    }
    l.dedup();
    l
}
fn online(api: &mut Api, p: &Plan, played: &HashSet<i32>, round: usize) -> anyhow::Result<Vec<Item>> {
    let sorts = ["plays_desc", "favourites_desc", "rating_desc", "ranked_desc"];
    let (mut sets, mut seen) = (vec![], HashSet::new());
    for q in asks(p) {
        let v = api.search(&q, sorts[round % sorts.len()])?;
        sets.extend(crate::web::parse(&v).into_iter().filter(|s| seen.insert(s.id)));
        if sets.len() >= 8 {
            break;
        }
    }
    Ok(from_web(&sets, p, played))
}
fn from_web(sets: &[crate::web::Set], p: &Plan, played: &HashSet<i32>) -> Vec<Item> {
    let mut out = vec![];
    for s in sets {
        for d in s.diffs.iter().filter(|d| d.id > 0 && !played.contains(&d.id)) {
            let i = Item::web_with(s, d, p.mods);
            if i.stars >= p.lo - 0.05 && i.stars <= p.hi + 0.05 && fits(i.eff, i.cs, p) {
                out.push(i);
            }
        }
    }
    fastrand::shuffle(&mut out);
    out
}
fn expected_acc(top: &[Score], sr: f32) -> f32 {
    let near: Vec<f32> = top.iter().filter(|s| (s.sr() - sr).abs() < 0.35).map(|s| s.acc).collect();
    median(if near.len() >= 5 { near } else { top.iter().map(|s| s.acc).collect() })
}

pub fn minutes(l: &[Item]) -> f32 {
    l.iter().map(|c| c.eff.length + 40.).sum::<f32>() / 60.
}
/// Two warm-up maps, about 14 minutes of work on the skills, then the check map.
fn ladder(mut all: Vec<Item>, (lo, hi): (f32, f32), skills: usize, check: Option<Item>) -> (Vec<Item>, bool) {
    let (mut out, mut whole) = (vec![], true);
    if let Some(c) = &check {
        all.retain(|x| x.set != c.set);
    }
    for (n, (_, a, b)) in STEPS.iter().enumerate() {
        if let (2, Some(c)) = (n, &check) {
            out.push(Item { step: Some(2), ..c.clone() });
            break;
        }
        let (a, b) = (lo + (hi - lo) * a, lo + (hi - lo) * b);
        let (mut here, rest): (Vec<Item>, Vec<Item>) = all.into_iter().partition(|c| c.stars >= a && c.stars < b);
        all = rest;
        here.sort_by_key(|c| (if n > 0 { skills.saturating_sub(c.hits) } else { 0 }, c.status != Status::Installed));
        let mut k = [2, 0, 1][n];
        if n == 1 {
            while k < 6.min(here.len()) && (k < 3 || minutes(&here[..k]) < 14.) {
                k += 1;
            }
        }
        let extra = here.split_off(k.min(here.len()));
        all.extend(extra);
        whole &= n == 0 || here.iter().all(|c| c.hits >= skills);
        here.sort_by(|a, b| a.stars.total_cmp(&b.stars));
        here.iter_mut().for_each(|c| c.step = Some(n as u8));
        out.append(&mut here);
    }
    (out, whole)
}

/// Text, genre and styles of a search.
pub type Key = (String, Option<u8>, u8);
#[derive(Debug, Clone, Default)]
pub struct Found {
    pub key: Key,
    pub own: Vec<Item>,
    pub all: usize,
    pub site: Vec<Item>,
    pub busy: bool,
    pub more: bool,
    pub notes: Vec<String>,
}
fn level(top: &[Score]) -> f32 {
    median(top.iter().take(30).map(Score::sr).collect())
}
pub fn own(k: &Key, top: &[Score], lib: &Library, styles: &crate::find::Styles, genres: &std::collections::HashMap<i32, u8>) -> (Vec<Item>, usize) {
    let f = Find::parse(&k.0, k.1, k.2);
    let mut out: Vec<Item> = vec![];
    for m in lib.db.maps.iter().filter(|m| m.id > 0 && m.stars[0] > 0.) {
        let (a, t, c) = (m.artist.to_lowercase(), m.title.to_lowercase(), m.creator.to_lowercase());
        let hay = format!("{t} {a} {c} {}", m.tags);
        let row = Row { stars: m.stars[0], ar: m.ar, od: m.od, cs: m.cs, hp: m.hp, bpm: m.bpm, length: m.length, circles: m.circles as u32, sliders: m.sliders as u32, version: &m.version, md5: &m.md5 };
        let genre = genres.get(&m.set).map_or(m.genre, |g| crate::genre::known(*g));
        if !f.hits(&Doc { hay: &hay, artist: &a, title: &t, creator: &c, genre }, std::iter::once(row), Some(styles)).is_empty() && lib.status(m.set) == Status::Installed {
            out.push(Item::own(m));
        }
    }
    let level = level(top);
    let near = |s: f32| if top.is_empty() { -s } else { (s - level).abs() };
    out.sort_by(|a, b| near(a.stars).total_cmp(&near(b.stars)));
    let mut seen = HashSet::new();
    out.retain(|c| seen.insert(c.set));
    let all = out.len();
    out.truncate(30);
    (out, all)
}
pub fn site(k: &Key, top: &[Score], lib: &Mutex<Library>, http: &crate::api::Http, api: &mut Api, seen: &HashSet<i32>, cursor: Option<&str>) -> anyhow::Result<(Vec<Item>, Option<String>)> {
    let f = Find::parse(&k.0, k.1, k.2);
    let level = level(top);
    let near = |s: f32| if top.is_empty() { -s } else { (s - level).abs() };
    let (sets, next) = if api.logged_in() {
        // Without text the website would give the most popular maps of any difficulty: ask near the player level.
        let mut extra = String::new();
        if !f.stars() && f.bare() && !top.is_empty() {
            extra = format!("stars>={:.1} stars<={:.1}", level - 0.8, level + 0.8);
        }
        let sort = if f.bare() { "plays_desc" } else { "relevance_desc" };
        let v = api.find(&format!("{}&sort={sort}", f.url(&k.0, &extra)), cursor)?;
        (crate::web::parse(&v), v["cursor_string"].as_str().map(str::to_owned))
    } else {
        (crate::web::pool(http, false)?, None)
    };
    let plain = Find::parse(&k.0, k.1, 0);
    let mut out: Vec<Item> = vec![];
    for s in sets.into_iter().filter(|s| !seen.contains(&s.id)) {
        let (a, t, c) = (s.artist.to_lowercase(), s.title.to_lowercase(), s.creator.to_lowercase());
        let doc = Doc { hay: &s.hay, artist: &a, title: &t, creator: &c, genre: crate::genre::known(s.genre) };
        let rows = s.diffs.iter().map(|d| Row { stars: d.stars, ar: d.ar, od: d.od, cs: d.cs, hp: d.hp, bpm: d.bpm, length: d.length, circles: d.circles, sliders: d.sliders, version: &d.version, md5: "" });
        let hit = if api.logged_in() { plain.hits(&doc, rows, None) } else { f.hits(&doc, rows, Some(&crate::find::Styles::default())) };
        let pick: Vec<usize> = if api.logged_in() && hit.is_empty() { (0..s.diffs.len()).collect() } else { hit };
        let Some(d) = pick.into_iter().map(|i| &s.diffs[i]).min_by(|a, b| near(a.stars).total_cmp(&near(b.stars))) else { continue };
        out.push(Item::web(&s, d));
    }
    let l = lib.lock();
    out.iter_mut().for_each(|c| c.status = l.status(c.set));
    Ok((out, next))
}
/// Maps that train only a part of the wanted skills take turns: otherwise one skill fills the list.
/// `mix`: those that train everything take turns with them too, or else come first.
fn turns<T>(l: &mut Vec<T>, item: impl Fn(&T) -> &Item, focus: Skills, mix: bool) {
    let mut turn = [0; 9];
    let mut out: Vec<((usize, usize), T)> = vec![];
    for x in std::mem::take(l) {
        let c = item(&x);
        let kind = if c.hits == 0 { 8 } else if c.hits >= focus.len() { 7 } else { focus.iter().find(|s| c.tags.iter().any(|t| t.skill == Some(*s))).map_or(8, |s| s as usize) };
        let less = if c.hits == 0 { 9 } else if mix { 0 } else { focus.len() - c.hits.min(focus.len()) };
        turn[kind] += 1;
        out.push(((less, if less == 0 && !mix { 0 } else { turn[kind] }), x));
    }
    out.sort_by_key(|x| x.0);
    l.extend(out.into_iter().map(|x| x.1));
}
/// Fills in pp and labels where the map file is here.
pub fn price(l: &mut [Item], top: &[Score], lib: &Mutex<Library>, pp: &mut PpCalc) {
    for c in l {
        let file = lib.lock().osu_file(c.id, &c.md5);
        c.file = file.clone().filter(|_| c.status == Status::Installed);
        let ask = Ask { id: c.id, md5: &c.md5, local: file, mods: c.mods, lazer: false, acc: expected_acc(top, c.stars), play: None };
        if let Some(k) = pp.calc(&ask, false) {
            (c.pp, c.gain) = (Some(k.fc), gain(top, c.id, k.fc));
        }
        if let Some(t) = pp.tags(&ask, c.eff, true) {
            c.tags = t;
        }
        c.find_auto(lib);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn recommend(a: &Analysis, form: Option<&Form>, top: &[Score], lib: &Mutex<Library>, http: &crate::api::Http, api: &mut Api, pp: &mut PpCalc, q: &Query, train: &crate::training::Training) -> (Rec, Option<(Skill, Entry)>) {
    let p = plan(a, form, q);
    let today = q.goal == Goal::Today;
    let need = p.focus.len();
    let played: HashSet<i32> = top.iter().map(|s| s.id).collect();
    let mut notes = vec![];
    let mut l = if q.pool == Pool::Missing { vec![] } else { local(&lib.lock(), &p, &played) };
    let mut o = vec![];
    if q.pool != Pool::Have {
        let r = if api.logged_in() { online(api, &p, &played, q.round) } else { crate::web::pool(http, false).map(|v| from_web(&v, &p, &played)) };
        match r {
            Ok(v) => o = v,
            Err(e) => notes.push(format!("Online pool is unavailable: {e}")),
        }
    }
    {
        let lib = lib.lock();
        o.iter_mut().for_each(|c| c.status = lib.status(c.set));
    }
    if q.pool == Pool::Missing {
        o.retain(|c| c.status != Status::Installed);
    }
    if need > 0 {
        // Read the files until there are enough maps that train everything.
        let (mut left, mut full) = (if need > 1 { 1200 } else { 600 }, 0);
        l.retain_mut(|c| {
            if left > 0 && full < 60 {
                left -= 1;
                let file = lib.lock().osu_file(c.id, &c.md5);
                c.tags = file.and_then(|f| std::fs::read(f).ok()).map_or(vec![], |b| crate::tags::read(&b, c.eff, c.mods, None, false));
                c.hits = hits(p.focus, &c.tags).0;
                full += (c.hits >= need) as usize;
            }
            today || c.hits > 0
        });
        l.sort_by_key(|c| std::cmp::Reverse(c.hits));
        // This look at the files is rough: keep some maps of every kind for the exact one.
        turns(&mut l, |c| c, p.focus, true);
    }
    let mut seen = HashSet::new();
    l.retain(|c| seen.insert(c.set));
    let both = !l.is_empty() && !o.is_empty();
    l.truncate(if today { 90 } else if both { if need > 1 { 40 } else { 24 } } else { 48 });
    seen = l.iter().map(|c| c.set).collect();
    o.retain(|c| seen.insert(c.set));
    o.truncate(if both { 14 } else { 24 });

    let mut done: Vec<(f32, Item)> = vec![];
    for mut c in l.into_iter().chain(o) {
        let file = lib.lock().osu_file(c.id, &c.md5);
        c.file = file.clone().filter(|_| c.status == Status::Installed);
        let ask = Ask { id: c.id, md5: &c.md5, local: file, mods: c.mods, lazer: false, acc: expected_acc(top, c.stars), play: None };
        // Without the file there is no way to check whether the map fits.
        let Some(k) = pp.calc(&ask, true) else {
            if !today && need == 0 {
                done.push((0., c));
            }
            continue;
        };
        (c.stars, c.estimated) = (k.stars, false);
        if k.stars < p.lo - 0.1 || k.stars > p.hi + 0.1 {
            continue;
        }
        c.tags = pp.tags(&ask, c.eff, p.focus.has(Skill::Consistency)).unwrap_or_default();
        let (n, force) = hits(p.focus, &c.tags);
        if n == 0 && need > 0 && !today {
            continue;
        }
        c.hits = n;
        (c.pp, c.gain) = (Some(k.fc), gain(top, c.id, k.fc));
        done.push((force, c));
    }
    let mut check = None;
    let mut items = if today {
        let done: Vec<Item> = done.into_iter().map(|d| d.1).collect();
        // The check map stays the same for four weeks: only then progress is visible. It belongs to the plan the HUD makes itself.
        let auto = q.round == 0 && q.want == Want::default();
        let day = crate::training::today();
        let skill = p.focus.iter().next().filter(|_| auto);
        let old = skill.and_then(|f| {
            let e = train.check(f, day).filter(|e| e.mods & !HD == p.mods & !HD)?.clone();
            let l = lib.lock();
            let m = l.by_md5(&e.md5).filter(|m| l.status(m.set) == Status::Installed)?;
            Some(Item { mods: e.mods, stars: e.stars, unplayed: false, file: l.osu_file(m.id, &m.md5), hits: need, ..Item::own_with(m, e.mods) })
        });
        let known = old.is_some();
        let (mut items, whole) = ladder(done, (p.lo, p.hi), need, old);
        if let Some(c) = items.iter_mut().find(|c| c.step == Some(2) && auto) {
            c.note = "The same map for 4 weeks, to see progress".into();
            if let (false, Some(f), Status::Installed) = (known, skill, c.status) {
                check = Some((f, c.entry()));
            }
        }
        if items.len() < 5 {
            notes.push("Not enough matching maps for a full plan. Loosen a filter, or allow maps to download.".into());
        } else if !whole {
            notes.push(if need > 1 { "Few maps train all of this at your level, so some train only one part." } else { "Few maps train this skill at your level, so some of them are general." }.into());
        }
        items
    } else {
        let full = done.iter().filter(|d| d.1.hits >= need).count();
        if need > 1 && full >= 6 {
            done.retain(|d| d.1.hits >= need);
        } else if need > 1 && done.len() > full {
            notes.push(match full {
                0 => "No map trains all of this at once. These train one part of it.".into(),
                n => format!("Maps that train all of this: {n}. The others train one part of it."),
            });
        }
        if q.goal != Goal::Farm {
            done.sort_by(|a, b| b.0.total_cmp(&a.0));
            turns(&mut done, |d| &d.1, p.focus, false);
        } else {
            done.sort_by(|a, b| b.1.gain.total_cmp(&a.1.gain));
        }
        let (mut items, mut net): (Vec<_>, Vec<_>) = done.into_iter().map(|d| d.1).partition(|c| c.local);
        items.truncate(12usize.saturating_sub(net.len()).max(6));
        net.truncate(12 - items.len());
        items.append(&mut net);
        if q.goal == Goal::Farm {
            items.sort_by(|a, b| b.gain.total_cmp(&a.gain));
        } else {
            items.sort_by_key(|c| std::cmp::Reverse(c.hits));
        }
        items
    };
    for c in &mut items {
        c.find_auto(lib);
        let ask = Ask { id: c.id, md5: &c.md5, local: lib.lock().osu_file(c.id, &c.md5), mods: c.mods, lazer: false, acc: 0., play: None };
        if let Some(t) = pp.tags(&ask, c.eff, true) {
            c.tags = t;
        }
    }
    (Rec { query: Some(*q), plan: Some(p), items, notes }, check)
}

#[cfg(test)]
#[test]
fn plan_of_the_day() {
    let it = |id: i32, stars: f32, fit: bool| Item { id, set: id, stars, eff: Eff { ar: 9., od: 8., bpm: 180., length: 110. }, local: true, unplayed: true, status: Status::Installed, hits: fit as usize, ..Default::default() };
    let all: Vec<Item> = (0..40).map(|i| it(i, 3.5 + i as f32 * 0.04, i % 2 == 0)).collect();
    let ladder = |all, check| ladder(all, (3.6, 5.1), 1, check);
    let (l, whole) = ladder(all.clone(), None);
    let n = |k: u8| l.iter().filter(|c| c.step == Some(k)).count();
    assert!(whole && n(0) == 2 && (4..=6).contains(&n(1)) && n(2) == 1, "{} {} {}", n(0), n(1), n(2));
    assert!((14. ..30.).contains(&minutes(&l)), "{}", minutes(&l));
    let (l, _) = ladder(all, Some(it(99, 4.9, true)));
    assert_eq!(l.last().map(|c| (c.id, c.step)), Some((99, Some(2))));
    assert!(ladder(vec![], None).0.is_empty());
}
#[cfg(test)]
#[test]
fn skills_take_turns() {
    let mut focus = Skills::from(Some(Skill::Aim));
    focus.flip(Skill::Speed);
    let it = |id: i32, l: &[Skill]| Item { id, hits: l.len(), tags: l.iter().map(|s| Tag { name: s.name(), skill: Some(*s), why: String::new(), force: 0. }).collect(), ..Default::default() };
    let (a, s) = (Skill::Aim, Skill::Speed);
    let all = || vec![it(1, &[s]), it(2, &[s]), it(3, &[s]), it(4, &[a]), it(5, &[a, s]), it(6, &[]), it(7, &[a, s]), it(8, &[a])];
    let ids = |l: &[Item]| l.iter().map(|c| c.id).collect::<Vec<_>>();
    let (mut x, mut y) = (all(), all());
    turns(&mut x, |c| c, focus, false);
    assert_eq!(ids(&x), [5, 7, 1, 4, 2, 8, 3, 6]);
    turns(&mut y, |c| c, focus, true);
    assert_eq!(ids(&y), [1, 4, 5, 2, 7, 8, 3, 6]);
}
#[cfg(test)]
#[test]
fn filters() {
    let mut w = Want::default();
    w.set(Ar, Some((9., 9.6)));
    w.set(Length, Some((60., 180.)));
    w.set(Bpm, Some((60., 200.)));
    w.set(Cs, Some((0., 8.)));
    assert_eq!(w.ranges().map(|r| r.0.text(r.1)).collect::<Vec<_>>(), ["1:00–3:00", "up to 200 BPM", "AR 9.0–9.6"], "both ends mean no limit");
    assert_eq!(w.rules(0), "length>=60 length<=180 bpm<=200 ar>=9 ar<=9.6");
    assert_eq!(w.rules(DT), "length>=90 length<=270 bpm<=133.4 ar>=7 ar<=7.9");
    assert_eq!(w.rules(HR), "length>=60 length<=180 bpm<=200 ar>=6.4 ar<=6.9");
    w.set(Ar, Some((9.5, 10.)));
    assert!(w.rules(HR).ends_with("ar>=6.7"), "HR stops at 10, so there is no upper limit: {}", w.rules(HR));
    let e = |ar, length, bpm| Eff { ar, od: 9., bpm, length };
    assert!(w.fits(e(9.5, 60., 200.), 4.) && !w.fits(e(9.3, 60., 200.), 4.) && !w.fits(e(9.8, 181., 200.), 4.) && !w.fits(e(9.8, 90., 205.), 4.));
    // The website finds the same maps as the check here.
    for m in [0, HR, DT, HR | DT] {
        for f in [Ar, Od, Cs] {
            for (a, b) in [(5., 7.5), (8.5, 9.3), (9.5, 10.)] {
                let mut w = Want::default();
                w.set(f, Some((a, b)));
                let q = Find::parse(&w.rules(m), None, 0);
                for v in (0..=100).map(|v| v as f32 / 10.) {
                    let row = Row { ar: v, od: v, cs: v, ..Default::default() };
                    let site = !q.hits(&Doc { hay: "", artist: "", title: "", creator: "", genre: 0 }, std::iter::once(row), None).is_empty();
                    assert!(site || !w.fits(effective(v, v, 180., 60, m), circle(v, m)), "{} {f:?} {a}-{b} at {v}: {}", mods::name(m), w.rules(m));
                }
            }
        }
    }
}
