//! Strong and weak sides of the player, from the best scores.
use crate::mods::{Class, DT, Eff, HD, HR, effective};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Calc {
    pub stars: f32,
    pub aim: f32,
    pub speed: f32,
    pub ss: f32,
    pub fc: f32,
    pub pp: f32,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Score {
    pub id: i32,
    pub set: i32,
    pub md5: String,
    pub title: String,
    pub version: String,
    pub mods: u32,
    pub lazer: bool,
    pub acc: f32,
    pub pp: f32,
    pub combo: u32,
    pub misses: u32,
    #[serde(default)]
    pub hits: [u32; 4],
    #[serde(default)]
    pub score: u32,
    pub stars: f32,
    pub ar: f32,
    pub od: f32,
    pub bpm: f32,
    pub length: u32,
    pub calc: Option<Calc>,
}
impl Score {
    pub fn eff(&self) -> Eff {
        effective(self.ar, self.od, self.bpm, self.length, self.mods)
    }
    pub fn hit(&self) -> crate::pp::Hit {
        crate::pp::Hit { combo: self.combo, hits: self.hits, misses: self.misses, score: self.score }
    }
    pub fn sr(&self) -> f32 {
        self.calc.map_or(self.stars, |c| c.stars)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skill {
    Aim,
    Speed,
    Stamina,
    HighAr,
    LowAr,
    Accuracy,
    Consistency,
}
pub use Skill::*;
pub const BUCKETS: [Skill; 5] = [Aim, Speed, Stamina, HighAr, LowAr];
pub const LONG: f32 = 210.;
pub const HIGH_AR: f32 = 10.;
pub const LOW_AR: f32 = 8.8;

/// Several skills at once.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Skills(u8);
impl Skills {
    pub fn has(self, s: Skill) -> bool {
        self.0 & 1 << s as u8 != 0
    }
    pub fn iter(self) -> impl Iterator<Item = Skill> {
        Skill::ALL.into_iter().filter(move |s| self.has(*s))
    }
    pub fn len(self) -> usize {
        self.0.count_ones() as usize
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub fn flip(&mut self, s: Skill) {
        self.0 ^= 1 << s as u8;
        // No map has both.
        let other = match s {
            HighAr => LowAr,
            LowAr => HighAr,
            _ => return,
        };
        self.0 &= !(1 << other as u8);
    }
    /// "Aim + Speed".
    pub fn names(self) -> String {
        self.iter().map(Skill::name).collect::<Vec<_>>().join(" + ")
    }
}
impl From<Option<Skill>> for Skills {
    fn from(s: Option<Skill>) -> Self {
        Self(s.map_or(0, |s| 1 << s as u8))
    }
}
impl Skill {
    pub const ALL: [Skill; 7] = [Aim, Speed, Stamina, Accuracy, Consistency, HighAr, LowAr];
    pub fn name(self) -> &'static str {
        ["Aim", "Speed", "Stamina", "High AR", "Low AR", "Accuracy", "Consistency"][self as usize]
    }
    pub fn tip(self) -> &'static str {
        [
            "Play jump maps slightly below your comfort stars. Go for clean hits, not speed.",
            "Play stream maps 5–10 BPM below your limit. Raise the BPM once you hold 96% or better.",
            "Add 2–3 maps longer than 3:30 to every session. Start 0.5★ below comfort.",
            "Get used to AR 10+ on easy maps. Start 1★ lower, then work up.",
            "Play maps with AR 8–8.8. They teach you to read a crowded screen.",
            "Accuracy costs you a lot of pp. Replay familiar OD 8–9 maps and watch your UR, not your combo.",
            "Misses cost you a lot of pp. Retry maps where you had 1–3 misses: it is the fastest gain.",
        ][self as usize]
    }
    /// Tuned for the pp formula of July 2026, where speed weighs less.
    pub fn matches(self, e: Eff, calc: Option<&Calc>) -> bool {
        let ratio = calc.filter(|c| c.aim > 0.).map(|c| c.speed / c.aim);
        match self {
            Aim => ratio.is_some_and(|r| r <= 0.72),
            Speed => ratio.is_some_and(|r| r >= 0.84),
            Stamina => e.length >= LONG,
            HighAr => e.ar >= HIGH_AR,
            LowAr => e.ar <= LOW_AR,
            Accuracy | Consistency => false,
        }
    }
}

pub struct SkillRow {
    pub skill: Skill,
    pub value: Option<u32>,
    pub count: usize,
}
pub struct Choke {
    pub id: i32,
    pub set: i32,
    pub md5: String,
    pub title: String,
    /// The difficulty and the mods.
    pub version: String,
    pub misses: u32,
    pub pp: f32,
    pub fc: f32,
    pub gain: f32,
}
pub struct Analysis {
    pub count: usize,
    pub level: f32,
    pub skills: Vec<SkillRow>,
    pub strong: Vec<Skill>,
    pub weak: Vec<Skill>,
    pub loss: Option<(f32, f32)>,
    /// The most common of HD, HR, DT and their combinations.
    pub mods: u32,
    pub comfort: f32,
    pub comfort_by: [Option<f32>; 3],
    pub acc: f32,
    pub chokes: Vec<Choke>,
}

fn mean(it: impl Iterator<Item = f32>) -> f32 {
    let (s, n) = it.fold((0., 0), |a, x| (a.0 + x, a.1 + 1));
    if n == 0 { 0. } else { s / n as f32 }
}
pub fn median(mut v: Vec<f32>) -> f32 {
    if v.is_empty() {
        return 0.;
    }
    v.sort_by(f32::total_cmp);
    let m = v.len() / 2;
    if v.len() % 2 == 1 { v[m] } else { (v[m - 1] + v[m]) / 2. }
}
pub fn weighted(mut v: Vec<f32>) -> f32 {
    v.sort_by(|a, b| b.total_cmp(a));
    v.iter().take(100).enumerate().map(|(i, p)| p * 0.95f32.powi(i as i32)).sum()
}
/// What a new score adds to the total pp. An old score on the same map is replaced.
pub fn gain(top: &[Score], id: i32, pp: f32) -> f32 {
    let old = top.iter().position(|s| s.id > 0 && s.id == id);
    if old.is_some_and(|i| top[i].pp >= pp) {
        return 0.;
    }
    let mut next: Vec<f32> = top.iter().enumerate().filter(|(i, _)| Some(*i) != old).map(|(_, s)| s.pp).collect();
    next.push(pp);
    weighted(next) - weighted(top.iter().map(|s| s.pp).collect())
}

pub fn analyze(top: &[Score]) -> Option<Analysis> {
    if top.len() < 5 {
        return None;
    }
    let level = mean(top.iter().take(5).map(|s| s.pp));
    let mut skills = vec![];
    for b in BUCKETS {
        let list: Vec<&Score> = top.iter().filter(|s| b.matches(s.eff(), s.calc.as_ref())).collect();
        let v = (list.len() >= 3).then(|| (100. * mean(list.iter().take(5).map(|s| s.pp)) / level).clamp(0., 100.).round() as u32);
        skills.push(SkillRow { skill: b, value: v, count: list.len() });
    }
    let calc: Vec<Calc> = top.iter().take(50).filter_map(|s| s.calc).filter(|c| c.ss > 0.).collect();
    let loss = (calc.len() >= 5).then(|| (100. * mean(calc.iter().map(|c| ((c.ss - c.fc) / c.ss).clamp(0., 1.))), 100. * mean(calc.iter().map(|c| ((c.fc - c.pp) / c.ss).clamp(0., 1.)))));
    if let Some((a, m)) = loss {
        skills.push(SkillRow { skill: Accuracy, value: Some((100. - a).round() as u32), count: calc.len() });
        skills.push(SkillRow { skill: Consistency, value: Some((100. - m).round() as u32), count: calc.len() });
    }
    skills.sort_by_key(|s| std::cmp::Reverse(s.value));
    let known: Vec<Skill> = skills.iter().filter(|s| s.value.is_some()).map(|s| s.skill).collect();
    let half = (known.len() / 2).min(2);
    let strong = known[..half].to_vec();
    let weak = known.iter().rev().take(half).copied().collect();

    let mut groups: [Vec<f32>; 3] = Default::default();
    for s in top {
        if let Some(c) = Class::of(s.mods) {
            groups[c as usize].push(s.sr());
        }
    }
    let class = [Class::NM, Class::HR, Class::DT].into_iter().rev().max_by_key(|c| groups[*c as usize].len()).unwrap();
    let sets = [0, HD, HR, DT, HD | HR, HD | DT, HR | DT, HD | HR | DT];
    let mods = sets.into_iter().rev().filter(|m| Class::of(*m) == Some(class)).max_by_key(|m| top.iter().filter(|s| Class::of(s.mods) == Some(class) && s.mods & (HD | HR | DT) == *m).count()).unwrap_or(0);
    let comfort_by = groups.map(|g| (!g.is_empty()).then(|| median(g.into_iter().take(25).collect())));
    let mut chokes: Vec<Choke> = top
        .iter()
        .filter(|s| (1..=3).contains(&s.misses))
        .filter_map(|s| {
            let fc = s.calc?.fc;
            let m = crate::mods::name(s.mods);
            Some(Choke { id: s.id, set: s.set, md5: s.md5.clone(), misses: s.misses, title: s.title.clone(), version: format!("{}{}", s.version, if m.is_empty() { m } else { format!(" +{m}") }), pp: s.pp, fc, gain: gain(top, s.id, fc) })
        })
        .filter(|c| c.gain >= 1.)
        .collect();
    chokes.sort_by(|a, b| b.gain.total_cmp(&a.gain));
    chokes.truncate(5);
    Some(Analysis { count: top.len(), level, skills, strong, weak, loss, mods, comfort: median(top.iter().take(30).map(Score::sr).collect()), comfort_by, acc: mean(top.iter().map(|s| s.acc)), chokes })
}
