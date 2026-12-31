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
/// ScoreV2: its score says nothing about the combo.
pub const V2: u32 = 1 << 29;
const NAMES: [(&str, u32); 11] = [("NF", NF), ("EZ", EZ), ("HD", HD), ("HR", HR), ("DT", DT), ("RX", RX), ("HT", HT), ("NC", NC | DT), ("FL", FL), ("SO", 4096), ("AP", AP)];

pub fn from_acronym(a: &str) -> u32 {
    if a == "DC" { HT } else { NAMES.iter().find(|n| n.0 == a).map_or(0, |n| n.1) }
}
pub fn name(m: u32) -> String {
    NAMES.iter().filter(|(a, b)| m & b == *b && !matches!(*a, "NF" | "SO") && !(*a == "DT" && m & NC != 0)).map(|n| n.0).collect()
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
    pub fn bits(self) -> u32 {
        [0, HR, DT][self as usize]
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
