//! Maps the player has not opened for a long time.
//!
//! osu!.db keeps the date of the last play of every installed map, and local scores add to it.
//! The website counts plays but gives no dates for them. It has dates of scores, so for a map
//! that is no longer installed the newest score tells the time.
use crate::{
    api::{Api, Missing},
    config,
    library::{Library, Status},
    web::{self, Set},
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;

/// A set the player knows.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Past {
    pub set: i32,
    /// The difficulty with the most plays.
    pub id: i32,
    /// Unix time of the last play.
    pub last: i64,
    /// Plays on the website. 0: unknown.
    pub plays: u32,
    /// Scores on this computer.
    pub scores: u32,
}
impl Past {
    pub fn about(&self, now: i64) -> String {
        let n = if self.plays > 0 { format!(", {} play{}", self.plays, if self.plays == 1 { "" } else { "s" }) } else { String::new() };
        ago(self.last, now) + &n
    }
    /// The same with the month. For maps from the website only the date of a score is known.
    pub fn story(&self, own: bool) -> String {
        let days = self.last / 86400;
        let year = crate::setup::year(self.last);
        let day = |m: usize| web::days(&format!("{year:04}-{m:02}-01")).unwrap_or(0.) as i64;
        let m = (1..=12).rev().find(|m| day(*m) <= days).unwrap_or(1);
        let month = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"][m - 1];
        let n = if self.plays > 0 { format!(", {} play{} in total", self.plays, if self.plays == 1 { "" } else { "s" }) } else { String::new() };
        format!("{} in {month} {year}{n}", if own { "Last played" } else { "Last score" })
    }
}
pub const AGES: [(usize, &str); 5] = [(0, "6 months"), (1, "1 year"), (2, "2 years"), (3, "3 years"), (4, "5 years")];
const MONTHS: [i64; 5] = [6, 12, 24, 36, 60];
const MONTH: i64 = 2_629_746;
/// osu! did not exist before 2007: such dates are junk.
const FIRST: i64 = 1_167_600_000;

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
pub fn ago(last: i64, now: i64) -> String {
    let m = (now - last).max(0) / MONTH;
    let (n, t) = if m < 12 { (m.max(1), "month") } else { (m / 12, "year") };
    format!("{n} {t}{} ago", if n == 1 { "" } else { "s" })
}

/// Installed sets that were played, whenever it was.
pub fn local(l: &Library) -> Vec<Past> {
    let mut scores: HashMap<Box<str>, (i64, u32)> = HashMap::new();
    for s in l.local_scores(None) {
        let e = scores.entry(s.md5).or_default();
        *e = (e.0.max(s.date), e.1 + 1);
    }
    let web: HashMap<i32, u32> = Online::load().rows.iter().map(|r| (r.set, r.plays)).collect();
    // The set, and how well its difficulty is known: scores first, then the date.
    let mut by: HashMap<i32, (Past, (u32, i64))> = HashMap::new();
    for m in l.db.maps.iter().filter(|m| m.id > 0 && m.set > 0 && m.stars[0] > 0.) {
        let (date, n) = scores.get(&m.md5).copied().unwrap_or_default();
        let last = m.last.max(date);
        if last < FIRST {
            continue;
        }
        let (p, best) = by.entry(m.set).or_insert((Past { set: m.set, id: m.id, plays: web.get(&m.set).copied().unwrap_or(0), ..Default::default() }, (0, 0)));
        if (n, last) > *best {
            (p.id, *best) = (m.id, (n, last));
        }
        (p.last, p.scores) = (p.last.max(last), p.scores + n);
    }
    by.into_values().map(|p| p.0).filter(|p| l.status(p.set) == Status::Installed).collect()
}

/// A random order in which sets with more plays tend to come first. The same `seed` gives the same order.
fn mix(l: &mut Vec<Past>, seed: u64) {
    l.sort_by_key(|p| p.set);
    let mut rng = fastrand::Rng::with_seed(seed);
    let mut v: Vec<(f64, Past)> = l.iter().map(|p| (rng.f64().powf(1. / (1. + (p.plays.max(p.scores).min(100) as f64).sqrt())), *p)).collect();
    v.sort_by(|a, b| b.0.total_cmp(&a.0));
    *l = v.into_iter().map(|v| v.1).collect();
}
/// Sets that were last played longer ago than `age`, a number in `AGES`.
pub fn old(mut l: Vec<Past>, age: usize, now: i64, seed: u64) -> Vec<Past> {
    l.retain(|p| p.last >= FIRST && p.last <= now - MONTHS[age] * MONTH);
    mix(&mut l, seed);
    l
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Row {
    set: i32,
    id: i32,
    plays: u32,
}
/// What the website knows about the player.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Online {
    user: i64,
    /// The day of the last request.
    at: f32,
    rows: Vec<Row>,
    /// The newest score on a difficulty, Unix time. 0: no scores.
    dates: HashMap<i32, i64>,
}
impl Online {
    pub fn load() -> Self {
        config::load("played.json")
    }
    /// The list changes slowly, and asking for it takes many requests: once a week is enough.
    fn refresh(&mut self, api: &mut Api) -> Result<()> {
        if !self.rows.is_empty() && web::today() - self.at < 7. {
            return Ok(());
        }
        let user = api.me()?.id;
        if user != self.user {
            *self = Self { user, ..Default::default() };
        }
        let mut by: HashMap<i32, (Row, u32)> = HashMap::new();
        let (mut from, mut full) = (0, 0);
        for _ in 0..40 {
            let v = api.get(&format!("users/{user}/beatmapsets/most_played?limit=100&offset={from}"))?;
            let l = v.as_array().context("unexpected reply from osu!")?;
            for x in l {
                let (b, n) = (&x["beatmap"], x["count"].as_u64().unwrap_or(0) as u32);
                let (Some(id), Some(set)) = (b["id"].as_i64().or(x["beatmap_id"].as_i64()), b["beatmapset_id"].as_i64()) else { continue };
                if b["mode"].as_str().is_some_and(|m| m != "osu") {
                    continue;
                }
                let (r, most) = by.entry(set as i32).or_insert((Row { set: set as i32, id: id as i32, plays: 0 }, 0));
                r.plays += n;
                if n > *most {
                    (r.id, *most) = (id as i32, n);
                }
            }
            (from, full) = (from + l.len(), full.max(l.len()));
            if l.len() < full || l.is_empty() {
                break;
            }
        }
        (self.rows, self.at) = (by.into_values().map(|r| r.0).collect(), web::today());
        self.save();
        Ok(())
    }
    fn save(&self) {
        config::save("played.json", self);
    }
    /// Up to `n` random sets that are not installed. Every date that is not known yet costs a request.
    pub fn away(&mut self, api: &mut Api, age: usize, seed: u64, n: usize, have: impl Fn(i32) -> bool) -> Result<Vec<(Set, Past)>> {
        self.refresh(api)?;
        let end = now() - MONTHS[age] * MONTH;
        let mut l: Vec<Past> = self.rows.iter().filter(|r| !have(r.set)).map(|r| Past { set: r.set, id: r.id, last: 0, plays: r.plays, scores: 0 }).collect();
        mix(&mut l, seed);
        let (mut out, mut asked, mut fail) = (vec![], 0, None);
        for mut p in l {
            if out.len() >= n {
                break;
            }
            p.last = match self.dates.get(&p.id) {
                Some(d) => *d,
                None if asked < n * 2 && fail.is_none() => {
                    asked += 1;
                    match newest(api, self.user, p.id) {
                        Ok(d) => *self.dates.entry(p.id).or_insert(d),
                        Err(e) => {
                            fail = Some(e);
                            continue;
                        }
                    }
                }
                None => continue,
            };
            if p.last >= FIRST && p.last <= end {
                out.push(p);
            }
        }
        if asked > 0 {
            self.save();
        }
        match fail {
            Some(e) if out.is_empty() => return Err(e),
            _ if out.is_empty() => return Ok(vec![]),
            _ => {}
        }
        let mut sets = sets(api, &out.iter().map(|p| p.id).collect::<Vec<_>>())?;
        Ok(out.into_iter().filter_map(|p| Some((sets.swap_remove(sets.iter().position(|s| s.id == p.set)?), p))).collect())
    }
}
/// The date of the newest score of the player on a difficulty.
fn newest(api: &mut Api, user: i64, id: i32) -> Result<i64> {
    match api.get(&format!("beatmaps/{id}/scores/users/{user}/all?ruleset=osu")) {
        Ok(v) => Ok(v["scores"].as_array().into_iter().flatten().filter_map(|s| crate::social::time(s["ended_at"].as_str().or(s["created_at"].as_str())?)).max().unwrap_or(0)),
        Err(e) if e.is::<Missing>() => Ok(0),
        Err(e) => Err(e),
    }
}
/// Everything about these difficulties: one set for each of them.
fn sets(api: &mut Api, ids: &[i32]) -> Result<Vec<Set>> {
    let mut v = api.get(&format!("beatmaps?{}", ids.iter().take(50).map(|i| format!("ids[]={i}")).collect::<Vec<_>>().join("&")))?;
    let l: Vec<_> = v["beatmaps"]
        .as_array_mut()
        .context("unexpected reply from osu!")?
        .iter_mut()
        .map(|b| {
            let mut s = b["beatmapset"].take();
            s["beatmaps"] = json!([b.take()]);
            s
        })
        .collect();
    Ok(web::parse(&json!({ "beatmapsets": l })))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn words() {
        let now = 1_800_000_000;
        let t = |m: i64| ago(now - m * MONTH - 5, now);
        assert_eq!([t(0), t(1), t(7), t(12), t(23), t(24), t(90)], ["1 month ago", "1 month ago", "7 months ago", "1 year ago", "1 year ago", "2 years ago", "7 years ago"]);
        assert_eq!(Past { last: 1_552_000_000, plays: 43, ..Default::default() }.story(true), "Last played in March 2019, 43 plays in total");
        assert_eq!(Past { last: 1_546_300_800, ..Default::default() }.story(false), "Last score in January 2019");
        assert_eq!(Past { last: now - 30 * MONTH, plays: 1, ..Default::default() }.about(now), "2 years ago, 1 play");
    }
    #[test]
    fn choice() {
        let now = 1_800_000_000;
        let all: Vec<Past> = (0..400).map(|i| Past { set: i, id: i, last: if i % 4 == 0 { 0 } else { now - i as i64 * MONTH / 4 }, plays: if i % 10 == 1 { 80 } else { 1 }, scores: 0 }).collect();
        let l = old(all.clone(), 2, now, 7);
        assert!(l.len() > 100 && l.iter().all(|p| p.last > 0 && now - p.last >= 24 * MONTH));
        // The same seed gives the same list, whatever the order of the maps was.
        assert_eq!(l, old(all.iter().rev().copied().collect(), 2, now, 7));
        assert_ne!(l[..10], old(all.clone(), 2, now, 8)[..10]);
        // One in ten was played a lot, and among the first there are many more of them.
        let many: usize = (0..50).map(|s| old(all.clone(), 2, now, s)[..10].iter().filter(|p| p.plays > 1).count()).sum();
        assert!(many > 150, "{many} of 500");
        assert!(old(all, 4, 0, 1).is_empty());
    }
}
