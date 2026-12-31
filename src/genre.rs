//! Genres of installed maps, from the website.
use std::collections::HashMap;

pub const OTHER: u8 = 6;
pub const LIST: [(u8, &str); 11] = [(3, "Anime"), (10, "Electronic"), (2, "Video game"), (4, "Rock"), (11, "Metal"), (5, "Pop"), (9, "Hip hop"), (14, "Jazz"), (12, "Classical"), (13, "Folk"), (OTHER, "Other")];
pub fn known(g: u8) -> u8 {
    if LIST.iter().any(|l| l.0 == g) { g } else { OTHER }
}
pub fn fetch(api: &mut crate::api::Api, l: &[(i32, i32)]) -> anyhow::Result<Vec<(i32, u8)>> {
    let q: Vec<String> = l.iter().take(BATCH).map(|x| format!("ids[]={}", x.1)).collect();
    let v = api.get(&format!("beatmaps?{}", q.join("&")))?;
    let mut out: HashMap<i32, u8> = HashMap::new();
    for b in v["beatmaps"].as_array().into_iter().flatten() {
        let s = &b["beatmapset"];
        if let (Some(id), Some(g)) = (s["id"].as_i64(), s["genre_id"].as_u64()) {
            out.insert(id as i32, g as u8);
        }
    }
    anyhow::ensure!(!out.is_empty() || v["beatmaps"].is_array(), "unexpected reply");
    Ok(l.iter().take(BATCH).map(|x| (x.0, out.get(&x.0).copied().unwrap_or(0))).collect())
}
pub const BATCH: usize = 50;
pub fn load() -> HashMap<i32, u8> {
    crate::config::load("genres.json")
}
pub fn save(m: &HashMap<i32, u8>) {
    let mut all = load();
    all.extend(m);
    crate::config::save("genres.json", &all);
}
pub fn guess(title: &str, source: &str, tags: &str) -> u8 {
    let t = format!(" {} ", tags.to_lowercase().replace(['-', '_', ',', '/'], " "));
    let has = |l: &[&str]| l.iter().any(|w| t.contains(&format!(" {w} ")));
    let title = title.to_lowercase();
    if has(&["metal", "metalcore", "deathcore", "djent", "thrash", "grindcore"]) {
        11
    } else if has(&["jazz", "swing", "bossa nova", "big band"]) {
        14
    } else if has(&["classical", "orchestral", "orchestra", "symphony", "baroque"]) {
        12
    } else if has(&["hip hop", "hiphop", "rap", "trap"]) {
        9
    } else if has(&["folk", "celtic", "acoustic folk"]) {
        13
    } else if has(&["rock", "punk", "grunge", "shoegaze", "pop punk"]) {
        4
    } else if has(&["electronic", "edm", "dubstep", "techno", "trance", "house", "dnb", "drum and bass", "drum & bass", "drumstep", "hardstyle", "hardcore", "speedcore", "breakcore", "gabber", "electro", "synthwave", "eurobeat", "hardtek", "neurofunk", "future bass", "brostep", "psytrance"]) {
        10
    } else if title.contains("(tv size)") || title.contains("(tv edit)") || has(&["anime", "opening", "ending"]) {
        3
    } else if has(&["video game", "game", "touhou", "bemani", "arcaea", "cytus", "deemo", "sdvx", "sound voltex", "iidx", "maimai", "chunithm", "nintendo"]) || source.contains("東方") {
        2
    } else if has(&["pop", "jpop", "j pop", "kpop", "k pop", "city pop"]) {
        5
    } else {
        OTHER
    }
}
#[cfg(test)]
#[test]
fn tags() {
    assert_eq!(guess("x", "", "english Drum-and-Bass neurofunk"), 10);
    assert_eq!(guess("Song (TV Size)", "Show", "japanese pop rock"), 4);
    assert_eq!(guess("Song (TV Size)", "Show", "japanese opening"), 3);
    assert_eq!(guess("x", "", "rocket gamer"), OTHER, "parts of words do not count");
    assert_eq!((known(1), known(7), known(14)), (OTHER, OTHER, 14));
}
