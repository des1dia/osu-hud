//! Picks maps for the player: installed ones and from the website.
use parking_lot::Mutex;
use crate::{
    analyzer::{Analysis, BUCKETS, HIGH_AR, LONG, LOW_AR, Score, Skill, gain, median},
    api::{Api, f},
    form::Form,
    library::{Library, Status},
    mods::{Class, Eff, effective},
    pp::{Ask, PpCalc},
};
use std::{collections::HashSet};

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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Query {
    pub goal: Goal,
    pub class: Option<Class>,
    pub pool: Pool,
    pub round: usize,
    pub shift: Option<i8>,
    pub focus: Option<Skill>,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
    pub goal: Goal,
    pub class: Class,
    pub lo: f32,
    pub hi: f32,
    pub focus: Option<Skill>,
    pub max_len: Option<f32>,
}
#[derive(Debug, Clone)]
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
    pub types: Vec<Skill>,
    pub pp: Option<f32>,
    pub gain: f32,
    pub local: bool,
    pub unplayed: bool,
    pub file: Option<std::path::PathBuf>,
    pub status: Status,
    pub waiting: bool,
    pub fit: bool,
    pub why: String,
    pub step: Option<u8>,
}
impl Item {
    pub fn own(m: &crate::osudb::Map) -> Self {
        Self { id: m.id, set: m.set, md5: m.md5.to_string(), title: m.title.to_string(), version: m.version.to_string(), mods: 0, stars: m.stars[0], estimated: false, eff: effective(m.ar, m.od, m.bpm, m.length, 0), types: vec![], pp: None, gain: 0., local: true, unplayed: m.unplayed, file: None, status: Status::Installed, waiting: false, step: None, fit: false, why: String::new() }
    }
    pub fn web(s: &crate::web::Set, d: &crate::web::Diff) -> Self {
        Self { id: d.id, set: s.id, md5: d.md5.clone(), title: s.title.clone(), version: d.version.clone(), mods: 0, stars: d.stars, estimated: false, eff: effective(d.ar, d.od, d.bpm, d.length, 0), types: vec![], pp: None, gain: 0., local: false, unplayed: true, file: None, status: Status::Missing, waiting: false, step: None, fit: false, why: String::new() }
    }
}
impl Rec {
    pub fn pool(&self, q: &Query) -> Option<(String, Vec<crate::pools::Entry>, bool)> {
        let p = self.plan?;
        let today = p.goal == Goal::Today;
        let mut name = match (p.goal, q.focus.or(p.focus.filter(|_| p.goal == Goal::Weak))) {
            (Goal::Today, None) => "HUD Today".to_owned(),
            (_, Some(f)) => format!("HUD {}", f.name()),
            (g, None) => format!("HUD {}", ["Today", "Weak spots", "Farm pp", "Warm-up", "Challenge"][g as usize]),
        };
        if p.class != Class::NM {
            name += &format!(" {}", p.class.name());
        }
        if let Some(s) = q.shift {
            name += &format!(" {:+.1}", s as f32 / 10.);
        }
        let maps: Vec<_> = self.items.iter().map(|i| crate::pools::Entry { id: i.id, set: i.set, md5: i.md5.clone(), title: i.title.clone(), version: i.version.clone(), stars: i.stars, mods: i.mods }).collect();
        (!maps.is_empty()).then_some((name, maps, today))
    }
}
#[derive(Debug, Clone, Default)]
pub struct Rec {
    pub plan: Option<Plan>,
    pub items: Vec<Item>,
    pub notes: Vec<String>,
}

fn star_mul(c: Class) -> f32 {
    [1., 1.07, 1.42][c as usize]
}
pub const STEPS: [(&str, f32, f32); 3] = [("Warm up", 0.72, 0.84), ("Work", 0.84, 0.96), ("Check", 0.93, 1.02)];
pub fn plan(a: &Analysis, form: Option<&Form>, q: &Query) -> Plan {
    if q.goal == Goal::Today {
        let class = q.class.unwrap_or(a.class);
        let usual = a.comfort_by[class as usize].unwrap_or(a.comfort);
        let k = form.map_or(1., |f| f.level / f.usual);
        let focus = q.focus.or(form.map_or_else(|| a.weak.first().copied(), |f| f.focus));
        let usual = usual * k + q.shift.unwrap_or(0) as f32 / 10.;
        return Plan { goal: q.goal, class, lo: usual * STEPS[0].1, hi: usual * STEPS[2].2, focus, max_len: (focus != Some(Skill::Stamina)).then_some(240.) };
    }
    let (lo, hi) = match q.goal {
        Goal::Today => (0.72, 1.02),
        Goal::Weak => (0.86, 1.),
        Goal::Farm => (0.95, 1.06),
        Goal::Warm => (0.68, 0.84),
        Goal::Push => (1.05, 1.18),
    };
    let class = q.class.unwrap_or(a.class);
    let base = a.comfort_by[class as usize].unwrap_or(a.comfort);
    let focus = q.focus.or(match q.goal {
        Goal::Weak => a.weak.first().copied(),
        Goal::Farm => a.strong.iter().copied().find(|s| !matches!(s, Skill::Accuracy | Skill::Consistency)),
        _ => None,
    });
    let (lo, hi) = match q.shift {
        Some(s) => (base + s as f32 / 10. - 0.15, base + s as f32 / 10. + 0.15),
        None if q.goal == Goal::Weak && matches!(focus, Some(Skill::Accuracy | Skill::Consistency)) => (base * 0.8, base * 0.95),
        None => (base * lo, base * hi),
    };
    Plan { goal: q.goal, class, lo, hi, focus, max_len: (q.goal == Goal::Warm).then_some(180.) }
}
pub fn search_text(p: &Plan) -> String {
    let k = star_mul(p.class);
    let rate = if p.class == Class::DT { 1.5 } else { 1. };
    let mut q = format!("stars>={:.2} stars<={:.2}", p.lo / k, p.hi / k);
    if let Some(m) = p.max_len {
        q += &format!(" length<={:.0}", m * rate);
    }
    let i = p.class as usize;
    match p.focus {
        Some(Skill::Accuracy) => q += &format!(" od>={}", ["8.5", "6.1", "6.5"][i]),
        Some(Skill::Stamina) => q += &format!(" length>={:.0}", 110. * rate),
        Some(Skill::Speed) => q += &format!(" bpm>={:.0}", 170. / rate),
        Some(Skill::Consistency) => q += &format!(" length>={:.0} length<={:.0}", 120. * rate, 330. * rate),
        Some(Skill::HighAr) => q += &format!(" ar>={}", ["10", "7.2", "8.7"][i]),
        Some(Skill::LowAr) => q += &format!(" ar<={}", ["8.8", "6.2", "6.9"][i]),
        _ => {}
    }
    q
}
/// Judged by note placement, not only by numbers. Returns the strength and the reason.
pub fn suits(f: Skill, s: &crate::find::Shape, e: Eff, ratio: Option<f32>) -> Option<(f32, String)> {
    let p = |v: f32| format!("{:.0}%", v * 100.);
    let taps = s.stream + s.burst;
    let long = format!("{}:{:02}", e.length as u32 / 60, e.length as u32 % 60);
    match f {
        Skill::Aim => (s.jumps >= 0.3 && ratio.is_none_or(|r| r <= 0.85)).then(|| (s.jumps, format!("{} jumps", p(s.jumps)))),
        Skill::Speed => ((taps >= 0.3 && ratio.is_none_or(|r| r >= 0.62)) || (taps >= 0.22 && ratio.is_none_or(|r| r >= 0.76))).then(|| (taps, if s.longest >= 9 { format!("{} fast notes, runs up to {}", p(taps), s.longest) } else { format!("{} fast notes, short bursts", p(taps)) })),
        Skill::Stamina => ((s.longest >= 16 && (s.stream >= 0.2 || s.longest >= 32) && e.length >= 110.) || (e.length >= LONG && s.nps >= 3.8)).then(|| (s.stream + e.length / 600., if s.longest >= 16 { format!("{long} long, streams up to {}", s.longest) } else { format!("{long} long, {:.1} notes per second", s.nps) })),
        Skill::HighAr => (e.ar >= HIGH_AR).then(|| (e.ar - 9., format!("AR {:.1}", e.ar))),
        Skill::LowAr => (e.ar <= LOW_AR && s.dense >= 0.2).then(|| (10. - e.ar, format!("AR {:.1}, dense", e.ar))),
        Skill::Accuracy => (e.od >= 8.4 && s.odd < 0.12 && s.nps >= 2.2 && s.jumps < 0.45).then(|| (e.od / 10. - s.odd, format!("OD {:.1}, steady rhythm", e.od))),
        Skill::Consistency => ((120.0..=330.).contains(&e.length) && s.nps >= 2.5 && s.odd < 0.2).then(|| (0.5, format!("{long} long, no spikes"))),
    }
}
/// 1: equally hard all the way. Below 0.6: sharp spikes.
pub fn even(raw: &[u8], mods: u32) -> Option<f32> {
    let end = rosu_pp::Beatmap::from_bytes(raw).ok()?.hit_objects.last()?.start_time;
    let v = crate::auto::curve(raw, mods, 0., end + 1., 160)?.both();
    let max = v.iter().copied().fold(0f32, f32::max).max(1e-3);
    let busy: Vec<f32> = v.into_iter().filter(|x| *x > max * 0.3).collect();
    Some(busy.iter().sum::<f32>() / busy.len().max(1) as f32 / max)
}
/// About a third of maps pass.
pub const EVEN: f32 = 0.63;
fn fits(e: Eff, p: &Plan) -> bool {
    p.max_len.is_none_or(|m| e.length <= m)
        && match if p.goal == Goal::Today { None } else { p.focus } {
            Some(Skill::HighAr) => e.ar >= HIGH_AR,
            Some(Skill::LowAr) => e.ar <= LOW_AR,
            _ => true,
        }
}
fn local(lib: &Library, p: &Plan, played: &HashSet<i32>) -> Vec<Item> {
    let m = p.class.bits();
    let mut out: Vec<Item> = vec![];
    for c in &lib.db.maps {
        let sr = c.stars[p.class as usize];
        let ranked = matches!(c.status, 4 | 5) || (c.status == 7 && p.goal != Goal::Farm);
        if c.id <= 0 || !ranked || sr < p.lo || sr > p.hi || played.contains(&c.id) {
            continue;
        }
        let eff = effective(c.ar, c.od, c.bpm, c.length, m);
        if fits(eff, p) && lib.status(c.set) == Status::Installed {
            out.push(Item { id: c.id, set: c.set, md5: c.md5.to_string(), title: c.title.to_string(), version: c.version.to_string(), mods: m, stars: sr, estimated: false, eff, types: vec![], pp: None, gain: 0., local: true, unplayed: c.unplayed, file: None, status: Status::Installed, waiting: false, step: None, fit: false, why: String::new() });
        }
    }
    fastrand::shuffle(&mut out);
    out.sort_by_key(|c| !c.unplayed);
    out
}
fn tag(f: Option<Skill>) -> Option<&'static str> {
    Some(match f? {
        Skill::Aim => "skillset/jumps",
        Skill::Speed => "skillset/streams",
        Skill::Stamina => "streams/stamina",
        _ => return None,
    })
}
fn online(api: &mut Api, p: &Plan, played: &HashSet<i32>, round: usize) -> anyhow::Result<Vec<Item>> {
    let sorts = ["plays_desc", "favourites_desc", "rating_desc", "ranked_desc"];
    let (q, sort) = (search_text(p), sorts[round % sorts.len()]);
    // First maps that players tagged this way. If there are few, search without the tag.
    let few = |v: &serde_json::Value| v["beatmapsets"].as_array().is_none_or(|l| l.len() < 8);
    let v = match tag(p.focus).map(|t| api.search(&format!("{q} tag=\"{t}\""), sort)).transpose()? {
        Some(v) if !few(&v) => v,
        _ => api.search(&q, sort)?,
    };
    let (k, m) = (star_mul(p.class), p.class.bits());
    let mut out = vec![];
    for s in v["beatmapsets"].as_array().into_iter().flatten() {
        for b in s["beatmaps"].as_array().into_iter().flatten() {
            let id = b["id"].as_i64().unwrap_or(0) as i32;
            let sr = f(&b["difficulty_rating"]) * k;
            if b["mode_int"].as_i64().unwrap_or(0) != 0 || id <= 0 || played.contains(&id) || sr < p.lo - 0.05 || sr > p.hi + 0.05 {
                continue;
            }
            let str = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
            let eff = effective(f(&b["ar"]), f(&b["accuracy"]), f(&b["bpm"]), b["total_length"].as_u64().unwrap_or(0) as u32, m);
            out.push(Item { id, set: s["id"].as_i64().unwrap_or(0) as i32, md5: str(&b["checksum"]), title: str(&s["title"]), version: str(&b["version"]), mods: m, stars: sr, estimated: m != 0, eff, types: vec![], pp: None, gain: 0., local: false, unplayed: true, file: None, status: Status::Missing, waiting: false, step: None, fit: false, why: String::new() });
        }
    }
    fastrand::shuffle(&mut out);
    Ok(out)
}
fn expected_acc(top: &[Score], sr: f32) -> f32 {
    let near: Vec<f32> = top.iter().filter(|s| (s.sr() - sr).abs() < 0.35).map(|s| s.acc).collect();
    median(if near.len() >= 5 { near } else { top.iter().map(|s| s.acc).collect() })
}

fn guest(sets: &[crate::web::Set], p: &Plan, played: &HashSet<i32>) -> Vec<Item> {
    let (k, m) = (star_mul(p.class), p.class.bits());
    let mut out = vec![];
    for s in sets {
        for d in s.diffs.iter().filter(|d| !played.contains(&d.id)) {
            let sr = d.stars * k;
            let eff = effective(d.ar, d.od, d.bpm, d.length, m);
            if sr >= p.lo - 0.05 && sr <= p.hi + 0.05 && fits(eff, p) {
                out.push(Item { id: d.id, set: s.id, md5: d.md5.clone(), title: s.title.clone(), version: d.version.clone(), mods: m, stars: sr, estimated: m != 0, eff, types: vec![], pp: None, gain: 0., local: false, unplayed: true, file: None, status: Status::Missing, waiting: false, step: None, fit: false, why: String::new() });
            }
        }
    }
    fastrand::shuffle(&mut out);
    out
}

pub fn minutes(l: &[Item]) -> f32 {
    l.iter().map(|c| c.eff.length + 40.).sum::<f32>() / 60.
}
/// Two warm-up maps, about 14 minutes of work on the skill, then the check map.
fn ladder(mut all: Vec<Item>, base: f32, check: Option<Item>) -> (Vec<Item>, bool) {
    let (mut out, mut whole) = (vec![], true);
    if let Some(c) = &check {
        all.retain(|x| x.set != c.set);
    }
    for (n, (_, lo, hi)) in STEPS.iter().enumerate() {
        if let (2, Some(c)) = (n, &check) {
            out.push(Item { step: Some(2), ..c.clone() });
            break;
        }
        let (mut here, rest): (Vec<Item>, Vec<Item>) = all.into_iter().partition(|c| c.stars >= base * lo && c.stars < base * hi);
        all = rest;
        here.sort_by_key(|c| (n > 0 && !c.fit, c.status != Status::Installed));
        let mut k = [2, 0, 1][n];
        if n == 1 {
            while k < 6.min(here.len()) && (k < 3 || minutes(&here[..k]) < 14.) {
                k += 1;
            }
        }
        let extra = here.split_off(k.min(here.len()));
        all.extend(extra);
        whole &= n == 0 || here.iter().all(|c| c.fit);
        here.sort_by(|a, b| a.stars.total_cmp(&b.stars));
        here.iter_mut().for_each(|c| c.step = Some(n as u8));
        out.append(&mut here);
    }
    (out, whole)
}

pub type Key = (String, Option<u8>, Option<crate::find::Style>);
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
    use crate::find::{Doc, Find, Row};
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
    use crate::find::{Doc, Find, Row};
    let f = Find::parse(&k.0, k.1, k.2);
    let level = level(top);
    let near = |s: f32| if top.is_empty() { -s } else { (s - level).abs() };
    let (sets, next) = if api.logged_in() {
        // Without text the website would give the most popular maps of any difficulty: ask near the player level.
        let mut extra = String::new();
        if !f.stars() && k.0.trim().is_empty() && !top.is_empty() {
            extra = format!("stars>={:.1} stars<={:.1}", level - 0.8, level + 0.8);
        }
        let sort = if k.0.trim().is_empty() { "plays_desc" } else { "relevance_desc" };
        let v = api.find(&format!("{}&sort={sort}", f.url(&k.0, &extra)), cursor)?;
        (crate::web::parse(&v), v["cursor_string"].as_str().map(str::to_owned))
    } else {
        (crate::web::pool(http, false)?, None)
    };
    let plain = Find::parse(&k.0, k.1, None);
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
pub fn price(l: &mut [Item], top: &[Score], lib: &Mutex<Library>, pp: &mut PpCalc) {
    for c in l {
        let file = lib.lock().osu_file(c.id, &c.md5);
        c.file = file.clone().filter(|_| c.status == Status::Installed);
        if let Some(k) = pp.calc(&Ask { id: c.id, md5: &c.md5, local: file, mods: c.mods, lazer: false, acc: expected_acc(top, c.stars), play: None }, false) {
            (c.pp, c.gain) = (Some(k.fc), gain(top, c.id, k.fc));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn recommend(a: &Analysis, form: Option<&Form>, top: &[Score], lib: &Mutex<Library>, http: &crate::api::Http, api: &mut Api, pp: &mut PpCalc, q: &Query, train: &crate::training::Training) -> (Rec, Option<(Skill, crate::pools::Entry)>) {
    let p = plan(a, form, q);
    let today = q.goal == Goal::Today;
    let played: HashSet<i32> = top.iter().map(|s| s.id).collect();
    let mut notes = vec![];
    let mut l = if q.pool == Pool::Missing { vec![] } else { local(&lib.lock(), &p, &played) };
    let mut o = vec![];
    if q.pool != Pool::Have {
        if api.logged_in() {
            match online(api, &p, &played, q.round) {
                Ok(v) => o = v,
                Err(e) => notes.push(format!("Online pool is unavailable: {e}")),
            }
        } else {
            match crate::web::pool(http, false) {
                Ok(v) => o = guest(&v, &p, &played),
                Err(e) => notes.push(format!("Online pool is unavailable: {e}")),
            }
        }
    }
    {
        let lib = lib.lock();
        o.iter_mut().for_each(|c| c.status = lib.status(c.set));
    }
    if q.pool == Pool::Missing {
        o.retain(|c| c.status != Status::Installed);
    }
    if let Some(f) = p.focus.filter(|_| !today) {
        let rate = if p.class == Class::DT { 1.5 } else { 1. };
        let mut left = 600;
        l.retain(|c| {
            if left == 0 {
                return false;
            }
            left -= 1;
            let file = lib.lock().osu_file(c.id, &c.md5);
            file.and_then(|f| std::fs::read(f).ok()).and_then(|b| crate::find::shape(&b, rate)).is_some_and(|s| suits(f, &s, c.eff, None).is_some())
        });
    }
    let mut seen = HashSet::new();
    l.retain(|c| seen.insert(c.set));
    let both = !l.is_empty() && !o.is_empty();
    l.truncate(if today { 90 } else if both { 24 } else { 48 });
    let kept: HashSet<i32> = l.iter().map(|c| c.set).collect();
    seen = kept;
    o.retain(|c| seen.insert(c.set));
    o.truncate(if both { 14 } else { 24 });

    let mut rank: Vec<(i32, f32)> = vec![];
    let mut done: Vec<Item> = vec![];
    for mut c in l.into_iter().chain(o) {
        let file = lib.lock().osu_file(c.id, &c.md5);
        c.file = file.clone().filter(|_| c.status == Status::Installed);
        let ask = Ask { id: c.id, md5: &c.md5, local: file, mods: c.mods, lazer: false, acc: expected_acc(top, c.stars), play: None };
        // Without the file there is no way to check whether the map fits.
        let Some(k) = pp.calc(&ask, true) else {
            if !today && p.focus.is_none() && fits(c.eff, &p) {
                c.types = BUCKETS.into_iter().filter(|b| b.matches(c.eff, None)).collect();
                done.push(c);
            }
            continue;
        };
        (c.stars, c.estimated) = (k.stars, false);
        if k.stars < p.lo - 0.1 || k.stars > p.hi + 0.1 || !fits(c.eff, &p) {
            continue;
        }
        let mut force = 0.;
        if let Some(f) = p.focus {
            let raw = pp.raw(&ask);
            let hit = raw.as_ref().and_then(|b| crate::find::shape(b, if p.class == Class::DT { 1.5 } else { 1. })).and_then(|s| suits(f, &s, c.eff, Some(k.speed / k.aim.max(0.01))));
            let hit = match (f, hit) {
                (Skill::Consistency, Some((_, why))) => raw.as_ref().and_then(|b| even(b, c.mods)).filter(|e| *e >= EVEN).map(|e| (e, why)),
                (_, h) => h,
            };
            if let Some((v, why)) = hit {
                (force, c.why, c.fit) = (v, why, true);
            } else if !today {
                continue;
            }
        }
        c.pp = Some(k.fc);
        c.gain = gain(top, c.id, k.fc);
        c.types = BUCKETS.into_iter().filter(|b| b.matches(c.eff, Some(&k))).collect();
        rank.push((c.id, force));
        done.push(c);
    }
    if today {
        let base = p.hi / STEPS[2].2;
        let day = crate::training::today();
        // The check map stays the same for four weeks: only then progress is visible.
        let old = p.focus.filter(|_| q.round == 0 && q.shift.is_none()).and_then(|f| {
            let e = train.check(f, day).filter(|e| e.mods == p.class.bits())?.clone();
            let l = lib.lock();
            let c = l.by_md5(&e.md5).filter(|m| l.status(m.set) == Status::Installed)?;
            let eff = effective(c.ar, c.od, c.bpm, c.length, e.mods);
            let file = l.osu_file(c.id, &c.md5);
            Some(Item { id: c.id, set: c.set, md5: e.md5.clone(), title: e.title.clone(), version: e.version.clone(), mods: e.mods, stars: e.stars, estimated: false, eff, types: vec![], pp: None, gain: 0., local: true, unplayed: false, file, status: Status::Installed, waiting: false, step: None, fit: true, why: String::new() })
        });
        let known = old.is_some();
        let mut check = None;
        let (mut items, whole) = ladder(done, base, old);
        if let Some(c) = items.iter_mut().find(|c| c.step == Some(2)) {
            c.why = "Same map every week, to see progress".into();
            if let (false, Some(f), Status::Installed, true) = (known, p.focus, c.status, q.round == 0 && q.shift.is_none()) {
                check = Some((f, crate::pools::Entry { id: c.id, set: c.set, md5: c.md5.clone(), title: c.title.clone(), version: c.version.clone(), stars: c.stars, mods: c.mods }));
            }
        }
        if items.len() < 5 {
            notes.push("Not enough matching maps for a full plan. Try another mod, or allow maps to download.".into());
        } else if !whole {
            notes.push("Few maps train this skill at your level, so some of them are general.".into());
        }
        return (Rec { plan: Some(p), items, notes }, check);
    }
    let force = |i: &Item| rank.iter().find(|r| r.0 == i.id).map_or(0., |r| r.1);
    if p.focus.is_some() && q.goal != Goal::Farm {
        done.sort_by(|a, b| force(b).total_cmp(&force(a)));
    }
    let by_gain = |v: &mut Vec<Item>| v.sort_by(|a, b| b.gain.total_cmp(&a.gain));
    if q.goal == Goal::Farm {
        by_gain(&mut done);
    }
    let (mut items, mut net): (Vec<_>, Vec<_>) = done.into_iter().partition(|c| c.local);
    items.truncate(12usize.saturating_sub(net.len()).max(6));
    net.truncate(12 - items.len());
    items.append(&mut net);
    if q.goal == Goal::Farm {
        by_gain(&mut items);
    }
    if items.is_empty() {
        notes.push(if p.focus.is_some() { "No maps really train this skill at this level. Move the difficulty slider, choose another focus, or allow maps to download." } else { "No maps match. Change the goal, mod or pool." }.into());
    }
    (Rec { plan: Some(p), items, notes }, None)
}

#[cfg(test)]
#[test]
fn spread() {
    let Ok(d) = std::env::var("HUD_MAPS") else { return };
    let (mut q, mut n, mut evens, mut all) = (vec![std::path::PathBuf::from(d)], [0; 7], vec![], 0);
    while let Some(d) = q.pop() {
        for f in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
            if f.is_dir() {
                q.push(f);
                continue;
            }
            let Some(raw) = f.extension().is_some_and(|e| e == "osu").then(|| std::fs::read(&f).unwrap()) else { continue };
            let Ok(m) = rosu_pp::Beatmap::from_bytes(&raw) else { continue };
            let Some(s) = crate::find::shape(&raw, 1.) else { continue };
            let k = rosu_pp::Difficulty::new().calculate(&m);
            let rosu_pp::any::DifficultyAttributes::Osu(k) = k else { continue };
            let len = ((m.hit_objects.last().unwrap().start_time - m.hit_objects[0].start_time) / 1000.) as u32;
            let e = effective(m.ar, m.od, m.bpm() as f32, len, 0);
            let l: Vec<_> = [Skill::Aim, Skill::Speed, Skill::Stamina, Skill::HighAr, Skill::LowAr, Skill::Accuracy, Skill::Consistency].into_iter().filter_map(|x| Some((x, suits(x, &s, e, Some((k.speed / k.aim) as f32))?.1))).collect();
            l.iter().for_each(|x| n[x.0 as usize] += 1);
            let ev = even(&raw, 0).unwrap_or(0.);
            evens.push(ev);
            all += 1;
            println!("{:.60} {:.2}* ratio {:.2} even {ev:.2} {l:?}", f.file_name().unwrap().to_string_lossy(), k.stars, k.speed / k.aim);
        }
    }
    evens.sort_by(f32::total_cmp);
    println!("total {all}: {n:?}; even: {:?}", [10, 25, 50, 66, 75, 90].map(|p| evens[evens.len() * p / 100]));
}

#[cfg(test)]
#[test]
fn plan_of_the_day() {
    let it = |id: i32, stars: f32, fit: bool| Item { id, set: id, md5: String::new(), title: String::new(), version: String::new(), mods: 0, stars, estimated: false, eff: Eff { ar: 9., od: 8., bpm: 180., length: 110. }, types: vec![], pp: None, gain: 0., local: true, unplayed: true, file: None, status: Status::Installed, waiting: false, step: None, fit, why: String::new() };
    let all: Vec<Item> = (0..40).map(|i| it(i, 3.5 + i as f32 * 0.04, i % 2 == 0)).collect();
    let (l, whole) = ladder(all.clone(), 5., None);
    let n = |k: u8| l.iter().filter(|c| c.step == Some(k)).count();
    assert!(whole && n(0) == 2 && (4..=6).contains(&n(1)) && n(2) == 1, "{} {} {}", n(0), n(1), n(2));
    assert!((14. ..30.).contains(&minutes(&l)), "{}", minutes(&l));
    let (l, _) = ladder(all, 5., Some(it(99, 4.9, true)));
    assert_eq!(l.last().map(|c| (c.id, c.step)), Some((99, Some(2))));
    assert!(ladder(vec![], 5., None).0.is_empty());
}
