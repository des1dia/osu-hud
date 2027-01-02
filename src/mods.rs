//! Mods are bits, as in osu!stable.
pub const NF: u32 = 1;
pub const EZ: u32 = 2;
pub const HD: u32 = 8;
pub const HR: u32 = 16;
pub const DT: u32 = 64;
pub const RX: u32 = 128;
pub const HT: u32 = 256;
pub const NC: u32 = 512;
pub const FL: u32 = 1024;
pub const AP: u32 = 8192;
/// The game helps or plays itself: Relax, Autoplay, Autopilot, Cinema, Target Practice. Such plays say nothing about you.
pub const HELP: u32 = RX | AP | 1 << 11 | 1 << 22 | 1 << 23;
/// ScoreV2: its score says nothing about the combo.
pub const V2: u32 = 1 << 29;
const NAMES: [(&str, u32); 11] = [("NF", NF), ("EZ", EZ), ("HD", HD), ("HR", HR), ("DT", DT), ("RX", RX), ("HT", HT), ("NC", NC | DT), ("FL", FL), ("SO", 4096), ("AP", AP)];

pub fn from_acronym(a: &str) -> u32 {
    if a == "DC" { HT } else { NAMES.iter().find(|n| n.0 == a).map_or(0, |n| n.1) }
}
pub fn name(m: u32) -> String {
    NAMES.iter().filter(|(a, b)| m & b == *b && !matches!(*a, "NF" | "SO") && !(*a == "DT" && m & NC != 0)).map(|n| n.0).collect()
}
/// Place of the star rating in `osudb::Map::stars`.
pub fn slot(m: u32) -> usize {
    (m & HR != 0) as usize + 2 * (m & DT != 0) as usize
}
pub fn rate(m: u32) -> f32 {
    if m & DT != 0 { 1.5 } else if m & HT != 0 { 0.75 } else { 1. }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Class {
    NM = 0,
    HR = 1,
    DT = 2,
}
impl Class {
    pub fn of(m: u32) -> Option<Self> {
        if m & (EZ | HT) != 0 { None } else if m & DT != 0 { Some(Self::DT) } else if m & HR != 0 { Some(Self::HR) } else { Some(Self::NM) }
    }
    pub fn name(self) -> &'static str {
        ["NM", "HR", "DT"][self as usize]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Eff {
    pub ar: f32,
    pub od: f32,
    pub bpm: f32,
    pub length: f32,
}
pub fn effective(ar: f32, od: f32, bpm: f32, length: u32, m: u32) -> Eff {
    let k = rate(m);
    let mul = if m & HR != 0 { 1.4 } else if m & EZ != 0 { 0.5 } else { 1. };
    let (a, o) = ((ar * mul).min(10.), (od * mul).min(10.));
    let pre = if a <= 5. { 1800. - 120. * a } else { 1950. - 150. * a } / k;
    let r2 = |x: f32| (x * 100.).round() / 100.;
    Eff { ar: r2(if pre > 1200. { (1800. - pre) / 120. } else { (1950. - pre) / 150. }), od: r2((80. - (80. - 6. * o) / k) / 6.), bpm: (bpm * k).round(), length: (length as f32 / k).round() }
}
/// Circle size with mods.
pub fn circle(cs: f32, m: u32) -> f32 {
    let k = if m & HR != 0 { 1.3 } else if m & EZ != 0 { 0.5 } else { 1. };
    (cs * k * 100.).round().min(1000.) / 100.
}
/// The other way round: which AR and OD a map must have to feel like this with the mods.
pub fn raw_ar(ar: f32, m: u32) -> f32 {
    let pre = if ar > 5. { 1950. - 150. * ar } else { 1800. - 120. * ar } * rate(m);
    (if pre > 1200. { (1800. - pre) / 120. } else { (1950. - pre) / 150. }) / if m & HR != 0 { 1.4 } else { 1. }
}
pub fn raw_od(od: f32, m: u32) -> f32 {
    (80. - (80. - 6. * od) * rate(m)) / 6. / if m & HR != 0 { 1.4 } else { 1. }
}

#[cfg(test)]
#[test]
fn there_and_back() {
    for m in [0, HR, DT, HR | DT, HD | DT] {
        for v in [3., 5.5, 6.8, 7.] {
            let e = effective(v, v, 180., 100, m);
            assert!((raw_ar(e.ar, m) - v).abs() < 0.02 && (raw_od(e.od, m) - v).abs() < 0.02, "{m} {v} {e:?}");
        }
    }
    assert_eq!([0, HD, HR, DT, HR | DT | HD].map(slot), [0, 0, 1, 2, 3]);
    assert_eq!((circle(4., HR), circle(4., DT), circle(9., HR)), (5.2, 4., 10.));
}
