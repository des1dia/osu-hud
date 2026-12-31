//! What a map trains: judged by note placement, not only by numbers.
use crate::{
    analyzer::{HIGH_AR, LONG, LOW_AR, Skill, Skills},
    find::{Row, Shape, Style, guess, shape},
    mods::{Eff, circle, rate},
};

/// A small label on a map card.
#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    pub name: &'static str,
    /// None: only a play style.
    pub skill: Option<Skill>,
    pub why: String,
    pub force: f32,
}
fn pc(v: f32) -> String {
    format!("{:.0}%", v * 100.)
}
/// `ratio`: speed stars to aim stars.
fn trains(f: Skill, s: &Shape, e: Eff, ratio: Option<f32>) -> Option<(f32, String)> {
    let taps = s.stream + s.burst;
    let long = format!("{}:{:02}", e.length as u32 / 60, e.length as u32 % 60);
    match f {
        Skill::Aim => (s.jumps >= 0.3 && ratio.is_none_or(|r| r <= 0.85)).then(|| (s.jumps, format!("{} of the notes are jumps", pc(s.jumps)))),
        Skill::Speed => ((taps >= 0.3 && ratio.is_none_or(|r| r >= 0.62)) || (taps >= 0.22 && ratio.is_none_or(|r| r >= 0.76))).then(|| (taps, if s.longest >= 9 { format!("{} fast notes, runs up to {}", pc(taps), s.longest) } else { format!("{} fast notes in short bursts", pc(taps)) })),
        Skill::Stamina => ((s.longest >= 16 && (s.stream >= 0.2 || s.longest >= 32) && e.length >= 110.) || (e.length >= LONG && s.nps >= 3.8)).then(|| (s.stream + e.length / 600., if s.longest >= 16 { format!("{long} long, streams up to {} notes", s.longest) } else { format!("{long} long, {:.1} notes per second", s.nps) })),
        Skill::HighAr => (e.ar >= HIGH_AR).then(|| (e.ar - 9., format!("AR {:.1}", e.ar))),
        Skill::LowAr => (e.ar <= LOW_AR && s.dense >= 0.2).then(|| (10. - e.ar, format!("AR {:.1}, many notes on the screen", e.ar))),
        Skill::Accuracy => (e.od >= 8.4 && s.odd < 0.12 && s.nps >= 2.2 && s.jumps < 0.45).then(|| (e.od / 10. - s.odd, format!("OD {:.1}, steady rhythm", e.od))),
        Skill::Consistency => ((120.0..=330.).contains(&e.length) && s.nps >= 2.5 && s.odd < 0.2).then(|| (0.5, format!("{long} long, no sharp spikes"))),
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
const EVEN: f32 = 0.63;

/// Labels of a map from its file. Without `deep` the slow check for spikes is left out.
pub fn read(raw: &[u8], e: Eff, mods: u32, ratio: Option<f32>, deep: bool) -> Vec<Tag> {
    let Some(s) = shape(raw, rate(mods)) else { return vec![] };
    let skill = |k: Skill| trains(k, &s, e, ratio).map(|(force, why)| Tag { name: k.name(), skill: Some(k), why, force });
    let style = |name, on: bool, why: String| on.then_some(Tag { name, skill: None, why, force: 0. });
    let mut l: Vec<Tag> = [
        skill(Skill::Aim),
        skill(Skill::Speed),
        style("Streams", s.stream >= 0.2 || s.longest >= 24, format!("{} in streams, up to {} notes", pc(s.stream), s.longest)),
        skill(Skill::Stamina),
        skill(Skill::HighAr),
        skill(Skill::LowAr),
        style("Tech", (s.sliders >= 0.4 && s.speeds >= 8) || s.odd >= 0.12, "Unusual rhythm or sliders of many speeds".into()),
        style("Alt", s.alt >= 0.18, "Wide fast jumps, easier with alternating keys".into()),
        style("Precision", circle(s.cs, mods) >= 5., format!("CS {:.1}, small circles", circle(s.cs, mods))),
        skill(Skill::Accuracy),
        skill(Skill::Consistency),
    ]
    .into_iter()
    .flatten()
    .collect();
    if deep && l.iter().any(|t| t.skill == Some(Skill::Consistency)) {
        match even(raw, mods).filter(|v| *v >= EVEN) {
            Some(v) => l.iter_mut().filter(|t| t.skill == Some(Skill::Consistency)).for_each(|t| t.force = v),
            None => l.retain(|t| t.skill != Some(Skill::Consistency)),
        }
    }
    // Every map gets a word.
    if l.len() < 2 && !l.iter().any(|t| matches!(t.skill, Some(Skill::Aim | Skill::Speed))) {
        l.insert(0, Tag { name: "Mixed", skill: None, why: "A bit of everything".into(), force: 0. });
    }
    l
}
/// A rough answer from numbers alone, for maps whose file is not here.
pub fn estimate(r: &Row, e: Eff) -> Vec<Tag> {
    let b = guess(r);
    let on = |s: Style| s.within(b);
    let t = |name, skill, on: bool| on.then(|| Tag { name, skill, why: "Judged by numbers. Exact after the download.".into(), force: 0. });
    let skill = |s: Skill, on| t(s.name(), Some(s), on);
    [
        skill(Skill::Aim, on(Style::Jumps)),
        skill(Skill::Speed, on(Style::Tapping)),
        t("Streams", None, on(Style::Streams)),
        skill(Skill::Stamina, e.length >= LONG),
        skill(Skill::HighAr, e.ar >= HIGH_AR),
        skill(Skill::LowAr, e.ar <= LOW_AR && r.stars >= 4.),
        t("Tech", None, on(Style::Tech)),
        t("Alt", None, on(Style::Alt)),
        t("Precision", None, on(Style::Precision)),
    ]
    .into_iter()
    .flatten()
    .collect()
}
/// How many of the wanted skills a map trains, and how well.
pub fn hits(want: Skills, l: &[Tag]) -> (usize, f32) {
    l.iter().filter(|t| t.skill.is_some_and(|s| want.has(s))).fold((0, 0.), |a, t| (a.0 + 1, a.1 + t.force))
}
/// One line about what is inside a map.
pub fn inside(s: &Shape) -> String {
    let mut l: Vec<String> = [("jumps", s.jumps), ("fast notes", s.stream + s.burst), ("sliders", s.sliders)].iter().filter(|x| x.1 >= 0.03).map(|x| format!("{} {}", pc(x.1), x.0)).collect();
    if s.longest >= 5 {
        l.push(format!("runs up to {} notes", s.longest));
    }
    l.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn map(ar: f32, step: &dyn Fn(i32) -> (i32, i32, i32)) -> (Vec<u8>, f32) {
        let mut s = format!("osu file format v14\n[General]\nMode: 0\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:9\nApproachRate:{ar}\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,333,4,2,1,50,1,0\n[HitObjects]\n");
        let mut t = 0;
        for i in 0..900 {
            let (x, y, dt) = step(i);
            t += dt;
            s += &format!("{x},{y},{t},1,0\n");
        }
        (s.into_bytes(), t as f32 / 1000.)
    }
    fn names(l: &[Tag]) -> Vec<&'static str> {
        l.iter().map(|t| t.name).collect()
    }
    #[test]
    fn labels() {
        let (jumps, a) = map(10.2, &|i| (if i % 2 == 0 { 60 } else { 440 }, 190, 180));
        let e = Eff { ar: 10.2, od: 9., bpm: 170., length: a };
        let l = read(&jumps, e, 0, Some(0.5), true);
        assert!(names(&l).starts_with(&["Aim", "High AR"]) && !names(&l).contains(&"Speed"), "{l:?}");
        assert_eq!(hits(Skills::from(Some(Skill::Aim)), &l).0, 1);
        let mut both = Skills::from(Some(Skill::Aim));
        both.flip(Skill::Speed);
        assert_eq!((both.len(), hits(both, &l).0, both.names().as_str()), (2, 1, "Aim + Speed"));
        let (stream, b) = map(8.5, &|i| (100 + (i % 40) * 6, 190, 88));
        let l = read(&stream, Eff { ar: 8.5, od: 9., bpm: 170., length: b * 2. }, 0, Some(1.), true);
        assert!(["Speed", "Streams", "Stamina", "Low AR", "Accuracy", "Consistency"].iter().all(|n| names(&l).contains(n)), "{l:?}");
        // A calm map still says what it is about.
        let (calm, c) = map(9., &|i| (200 + i % 7 * 9, 190, 500));
        assert_eq!(names(&read(&calm, Eff { ar: 9., od: 5., bpm: 120., length: c }, 0, Some(1.2), true)), ["Mixed"]);
        assert!(read(b"nothing", Eff::default(), 0, None, true).is_empty());
    }
    #[test]
    fn opposite_skills() {
        let mut s = Skills::default();
        s.flip(Skill::HighAr);
        s.flip(Skill::LowAr);
        assert_eq!(s.iter().collect::<Vec<_>>(), [Skill::LowAr]);
        s.flip(Skill::LowAr);
        assert!(s.is_empty());
    }
    /// How long it takes and what comes out on real maps.
    #[test]
    fn spread() {
        let Ok(d) = std::env::var("HUD_MAPS") else { return };
        let mut q = vec![std::path::PathBuf::from(d)];
        let (mut all, mut fast, mut slow) = (0, std::time::Duration::ZERO, std::time::Duration::ZERO);
        while let Some(d) = q.pop() {
            for f in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
                if f.is_dir() {
                    q.push(f);
                    continue;
                }
                let Some(raw) = f.extension().is_some_and(|e| e == "osu").then(|| std::fs::read(&f).unwrap()) else { continue };
                let Ok(m) = rosu_pp::Beatmap::from_bytes(&raw) else { continue };
                let rosu_pp::any::DifficultyAttributes::Osu(k) = rosu_pp::Difficulty::new().calculate(&m) else { continue };
                let len = ((m.hit_objects.last().unwrap().start_time - m.hit_objects[0].start_time) / 1000.) as u32;
                let e = crate::mods::effective(m.ar, m.od, m.bpm() as f32, len, 0);
                let ratio = Some((k.speed / k.aim) as f32);
                let t = std::time::Instant::now();
                read(&raw, e, 0, ratio, false);
                fast += t.elapsed();
                let t = std::time::Instant::now();
                let l = read(&raw, e, 0, ratio, true);
                slow += t.elapsed();
                all += 1;
                println!("{:.60} {:.2}* {:?}", f.file_name().unwrap().to_string_lossy(), k.stars, names(&l));
            }
        }
        println!("{all} maps, {:?} each, with the check for spikes {:?}", fast / all.max(1), slow / all.max(1));
    }
}
