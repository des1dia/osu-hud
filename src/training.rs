//! Skill diary: grades by day and check maps that show progress.
use crate::{
    analyzer::{Analysis, Skill},
    config, form,
    pools::Entry,
    session::{Attempt, End},
    win,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const FILE: &str = "training.json";
const KEEP: i64 = 28;
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Check {
    pub skill: String,
    pub since: i64,
    pub map: Entry,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Done {
    pub day: i64,
    pub skill: String,
    pub md5: String,
    pub title: String,
    pub acc: f32,
    pub miss: u32,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Training {
    pub days: BTreeMap<i64, [(f32, f32); 5]>,
    pub checks: Vec<Check>,
    pub done: Vec<Done>,
}
pub fn today() -> i64 {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    (s + win::zone()).div_euclid(86400)
}
impl Training {
    pub fn load() -> Self {
        config::load(FILE)
    }
    pub fn save(&self) {
        config::save(FILE, self);
    }
    pub fn note(&mut self, a: &Attempt, an: &Analysis, day: i64) -> bool {
        let Some(p) = form::parts(a, an) else { return false };
        let d = self.days.entry(day).or_default();
        for (d, (v, w)) in d.iter_mut().zip(p) {
            *d = (d.0 + v * w, d.1 + w);
        }
        while self.days.len() > 400 {
            self.days.pop_first();
        }
        if a.end == End::Pass
            && let Some(c) = self.checks.iter().find(|c| c.map.md5 == a.md5) {
                let miss = a.trace.iter().filter(|t| t.1 == crate::judge::Res::Miss).count() as u32;
                self.done.push(Done { day, skill: c.skill.clone(), md5: a.md5.clone(), title: a.title.clone(), acc: a.acc, miss });
                let extra = self.done.len().saturating_sub(300);
                self.done.drain(..extra);
            }
        true
    }
    pub fn mean(&self, part: usize, from: i64, to: i64) -> Option<f32> {
        let (s, w) = self.days.range(from..to).fold((0., 0.), |a, (_, d)| (a.0 + d[part].0, a.1 + d[part].1));
        (w >= 2.).then(|| s / w)
    }
    pub fn check(&self, f: Skill, day: i64) -> Option<&Entry> {
        self.checks.iter().find(|c| c.skill == f.name() && day - c.since < KEEP).map(|c| &c.map)
    }
    pub fn set_check(&mut self, f: Skill, map: Entry, day: i64) {
        self.checks.retain(|c| c.skill != f.name());
        self.checks.push(Check { skill: f.name().into(), since: day, map });
    }
    pub fn growth(&self, skill: &str) -> Option<(&Done, &Done)> {
        let c = self.checks.iter().find(|c| c.skill == skill)?;
        let mut l = self.done.iter().filter(|d| d.md5 == c.map.md5);
        let a = l.next()?;
        Some((a, l.next_back()?))
    }
}

#[cfg(test)]
#[test]
fn diary() {
    let mut t = Training::default();
    t.days.insert(100, [(180., 2.), (0., 0.), (90., 1.), (0., 0.), (0., 0.)]);
    t.days.insert(107, [(200., 2.), (0., 0.), (0., 0.), (0., 0.), (0., 0.)]);
    assert_eq!((t.mean(0, 100, 107), t.mean(0, 101, 108), t.mean(2, 100, 108), t.mean(1, 0, 200)), (Some(90.), Some(100.), None, None));
    let e = |m: &str| Entry { md5: m.into(), ..Default::default() };
    t.set_check(Skill::Aim, e("a"), 100);
    assert!(t.check(Skill::Aim, 120).is_some() && t.check(Skill::Aim, 128).is_none() && t.check(Skill::Speed, 100).is_none());
    let d = |day, acc| Done { day, skill: "Aim".into(), md5: "a".into(), acc, ..Default::default() };
    t.done = vec![d(100, 95.)];
    assert!(t.growth("Aim").is_none(), "two plays are needed");
    t.done.extend([d(103, 96.), d(107, 97.)]);
    let g = t.growth("Aim").unwrap();
    assert_eq!((g.0.acc, g.1.acc), (95., 97.));
    t.set_check(Skill::Aim, e("b"), 130);
    assert!(t.growth("Aim").is_none(), "a new map starts over");
}
