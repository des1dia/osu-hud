//! Recent maps from the osu! website. Everyone gets this list, no sign-in needed.
use crate::{
    api::{Http, encode, f},
    config,
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Diff {
    pub id: i32,
    pub version: String,
    pub stars: f32,
    pub ar: f32,
    pub od: f32,
    pub bpm: f32,
    pub length: u32,
    pub md5: String,
    pub cs: f32,
    pub hp: f32,
    pub circles: u32,
    pub sliders: u32,
    pub combo: u32,
    pub plays: u32,
    pub passes: u32,
    #[serde(skip)]
    pub file: Option<std::path::PathBuf>,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Set {
    pub id: i32,
    pub title: String,
    pub artist: String,
    pub creator: String,
    pub status: String,
    pub plays: u32,
    pub favs: u32,
    pub day: f32,
    pub genre: u8,
    pub hay: String,
    pub diffs: Vec<Diff>,
}
impl Set {
    pub fn heat(&self, today: f32) -> f32 {
        (self.plays as f32 + 60. * self.favs as f32) / ((today - self.day).max(0.) + 3.).powf(0.9)
    }
}
pub fn today() -> f32 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0., |d| d.as_secs_f64() / 86400.) as f32
}
pub fn days(s: &str) -> Option<f32> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let day = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 1 - 719468;
    Some(day as f32 + n(11, 13).unwrap_or(0) as f32 / 24.)
}
pub fn parse(v: &Value) -> Vec<Set> {
    let str = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let int = |v: &Value| v.as_i64().unwrap_or(0);
    v["beatmapsets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let mut diffs: Vec<Diff> = s["beatmaps"].as_array()?.iter().filter(|b| int(&b["mode_int"]) == 0).map(|b| Diff { id: int(&b["id"]) as i32, version: str(&b["version"]), stars: f(&b["difficulty_rating"]), ar: f(&b["ar"]), od: f(&b["accuracy"]), bpm: f(&b["bpm"]), length: int(&b["total_length"]) as u32, md5: str(&b["checksum"]), cs: f(&b["cs"]), hp: f(&b["drain"]), circles: int(&b["count_circles"]) as u32, sliders: int(&b["count_sliders"]) as u32, combo: int(&b["max_combo"]) as u32, plays: int(&b["playcount"]) as u32, passes: int(&b["passcount"]) as u32, file: None }).collect();
            diffs.sort_by(|a, b| a.stars.total_cmp(&b.stars));
            let date = s["ranked_date"].as_str().or(s["last_updated"].as_str()).unwrap_or_default();
            let hay = ["title", "title_unicode", "artist", "artist_unicode", "creator", "source", "tags"].map(|k| s[k].as_str().unwrap_or_default()).join(" ").to_lowercase();
            (!diffs.is_empty()).then(|| Set { hay, genre: int(&s["genre_id"]).clamp(0, 255) as u8, id: int(&s["id"]) as i32, title: str(&s["title"]), artist: str(&s["artist"]), creator: str(&s["creator"]), status: str(&s["status"]), plays: int(&s["play_count"]) as u32, favs: int(&s["favourite_count"]) as u32, day: days(date).unwrap_or(0.), diffs })
        })
        .collect()
}
pub fn page(http: &Http, cursor: Option<&str>) -> Result<(Vec<Set>, Option<String>)> {
    let c = cursor.map(|c| format!("&cursor_string={}", encode(c))).unwrap_or_default();
    let v = http.json(&format!("https://osu.ppy.sh/beatmapsets/search?m=0{c}"))?;
    v["beatmapsets"].as_array().context("unexpected reply from osu!")?;
    Ok((parse(&v), v["cursor_string"].as_str().map(str::to_owned)))
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Cache {
    at: f32,
    sets: Vec<Set>,
}
pub fn pool(http: &Http, force: bool) -> Result<Vec<Set>> {
    let old: Cache = config::load("new6.json");
    if !force && !old.sets.is_empty() && today() - old.at < 1. / 48. {
        return Ok(old.sets);
    }
    let (mut sets, mut cur) = (Vec::<Set>::new(), None);
    for i in 0..6 {
        match page(http, cur.as_deref()) {
            Ok((l, next)) => {
                for s in l {
                    if !sets.iter().any(|o| o.id == s.id) {
                        sets.push(s);
                    }
                }
                cur = next;
            }
            Err(_) if i == 0 && !old.sets.is_empty() => return Ok(old.sets),
            Err(e) if i == 0 => return Err(e),
            Err(_) => break,
        }
        if cur.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    config::save("new6.json", &Cache { at: today(), sets: sets.clone() });
    Ok(sets)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates() {
        assert_eq!(days("1970-01-01T00:00:00Z"), Some(0.));
        assert_eq!(days("2024-03-01T12:00:00Z"), Some(19783.5));
        assert_eq!(days("2026-12-29"), Some(20816.));
        assert_eq!(days("oops"), None);
    }
    #[test]
    fn sets() {
        let v = serde_json::json!({"beatmapsets": [
            {"id": 5, "title": "T", "play_count": 100, "favourite_count": 2, "ranked_date": "2026-12-28T00:00:00Z", "beatmaps": [{"id": 2, "mode_int": 0, "difficulty_rating": 5.5}, {"id": 3, "mode_int": 3, "difficulty_rating": 1}, {"id": 1, "mode_int": 0, "difficulty_rating": 2.5}]},
            {"id": 6, "beatmaps": [{"id": 9, "mode_int": 1}]}]});
        let s = parse(&v);
        assert_eq!((s.len(), s[0].diffs[0].stars, s[0].diffs.last().unwrap().stars), (1, 2.5, 5.5));
        assert!(s[0].heat(20816.) > s[0].heat(20900.));
    }
}
