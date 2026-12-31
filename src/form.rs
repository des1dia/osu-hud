//! How the player plays today, compared with their usual level.
use crate::{
    analyzer::{Analysis, HIGH_AR, LONG, LOW_AR, Skill},
    session::{Attempt, End},
};

pub const MAPS: usize = 6;
pub const PARTS: [&str; 5] = ["Aim", "Speed", "Accuracy", "Reading", "Stamina"];

#[derive(Debug, Clone, PartialEq)]
pub struct Rated {
    pub title: String,
    pub stars: f32,
    pub end: End,
    pub score: f32,
    parts: [(f32, f32); 5],
    rel: f32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Few,
    Easy,
    Cold,
    Close,
    Ready,
    Tired,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    pub maps: Vec<Rated>,
    pub score: f32,
    pub level: f32,
    pub usual: f32,
    pub parts: [Option<f32>; 5],
    pub mood: Mood,
    pub focus: Option<Skill>,
    pub fresh: bool,
}

fn expected(rel: f32) -> f32 {
    const P: [(f32, f32); 6] = [(0.8, 1.), (0.9, 0.95), (1., 0.86), (1.1, 0.7), (1.2, 0.52), (1.35, 0.35)];
    if rel <= P[0].0 {
        return 1.;
    }
    P.windows(2).find(|w| rel <= w[1].0).map_or(P[5].1, |w| w[0].1 + (w[1].1 - w[0].1) * (rel - w[0].0) / (w[1].0 - w[0].0))
}
fn rate(a: &Attempt, comfort: f32, acc: f32) -> Option<Rated> {
    // A short scrap of a play says nothing.
    let done = if a.objects > 0 { a.hits as f32 / a.objects as f32 } else { 1. };
    if a.title.ends_with(crate::practice::MARK) {
        return None;
    }
    if a.hits < 60 || done < 0.25 || a.fc <= 0. || a.stars <= 0. {
        return None;
    }
    let rel = a.stars / comfort;
    let want = expected(rel);
    let grade = |got: f32, full: f32| (100. * got / full.max(0.01) / want).clamp(40., 115.);
    let known = a.full.iter().sum::<f32>() > 0.;
    let (got, full) = if known { (a.parts, a.full) } else { ([a.pp; 4], [a.fc; 4]) };
    let ratio = if known { full[1] / full[0].max(0.01) } else { 0.7 };
    let share = |i: usize| a.causes.filter(|c| c.0 + c.1 >= 3).map_or(1., |c| (2. * [c.0, c.1][i] as f32 / (c.0 + c.1) as f32).min(1.));
    let soft = |i: usize| full[i] - (full[i] - got[i]) * share(i);
    let near = (acc + (1. - rel) * 5.).min(99.5) - 1.;
    let precise = (100. + (a.acc - near) * 7.).clamp(40., 115.);
    let whole = grade(a.pp, a.fc);
    let sum: f32 = full.iter().sum();
    let parts = [
        (grade(soft(0), full[0]), ((1.15 - ratio) / 0.4).clamp(0.15, 1.)),
        (grade(soft(1), full[1]), ((ratio - 0.4) / 0.4).clamp(0.15, 1.)),
        (precise, 1.),
        (grade(got[3], full[3]), if known { (full[3] / sum * 4.).clamp(0., 1.) } else if a.ar >= HIGH_AR || a.ar <= LOW_AR { 1. } else { 0.2 }),
        (whole, if a.length >= LONG { 1. } else if a.length >= 150. { 0.5 } else { 0. }),
    ];
    let mut score = whole * 0.7 + precise * 0.3;
    if a.end == End::Fail {
        score *= 0.7 + 0.3 * done.min(1.);
    }
    Some(Rated { title: a.title.clone(), stars: a.stars, end: a.end, score, parts, rel })
}
pub fn parts(p: &Attempt, a: &Analysis) -> Option<[(f32, f32); 5]> {
    if a.comfort <= 0. {
        return None;
    }
    Some(rate(p, p.class.and_then(|c| a.comfort_by[c as usize]).unwrap_or(a.comfort), a.acc)?.parts)
}
pub fn check(plays: &[Attempt], a: &Analysis) -> Option<Form> {
    if a.comfort <= 0. {
        return None;
    }
    let mut maps: Vec<Rated> = plays.iter().rev().filter_map(|p| rate(p, p.class.and_then(|c| a.comfort_by[c as usize]).unwrap_or(a.comfort), a.acc)).take(MAPS).collect();
    maps.reverse();
    let n = maps.len();
    let fresh = |i: usize| 0.88f32.powi((n - 1 - i) as i32);
    let avg = |f: &dyn Fn(&Rated) -> (f32, f32), min: f32| {
        let (s, w, raw) = maps.iter().enumerate().fold((0., 0., 0.), |t, (i, m)| {
            let (v, w) = f(m);
            (t.0 + v * w * fresh(i), t.1 + w * fresh(i), t.2 + w)
        });
        (w > 0. && raw >= min).then(|| s / w)
    };
    let score = avg(&|m| (m.score, 1.), 0.)?;
    let parts = [0, 1, 2, 3, 4].map(|k| avg(&|m| m.parts[k], 1.));
    let hard = maps.iter().any(|m| m.rel >= 0.88);
    let half = |r: std::ops::Range<usize>| maps[r].iter().map(|m| m.score).sum::<f32>() / 3.;
    let mood = if n < 3 {
        Mood::Few
    } else if !hard {
        Mood::Easy
    } else if n == MAPS && half(0..3) - half(3..6) >= 12. {
        Mood::Tired
    } else if score >= 95. {
        Mood::Ready
    } else if score >= 84. {
        Mood::Close
    } else {
        Mood::Cold
    };
    let mut level = a.comfort * (1. + ((score - 100.) / 100. * 0.6).clamp(-0.15, 0.05));
    if !hard {
        level = level.min(a.comfort * 0.95);
    }
    let worst = parts.iter().enumerate().filter_map(|(i, p)| Some((i, (*p)?))).filter(|p| p.1 < 92.).min_by(|a, b| a.1.total_cmp(&b.1));
    let own = worst.filter(|_| n >= 3).map(|(i, _)| match i {
        0 => Skill::Aim,
        1 => Skill::Speed,
        2 => Skill::Accuracy,
        3 => {
            let fast = plays.iter().rev().take(MAPS).filter(|p| p.ar >= 9.7).count();
            if fast * 2 > n { Skill::HighAr } else { Skill::LowAr }
        }
        _ => Skill::Stamina,
    });
    let focus = own.or_else(|| a.weak.iter().copied().find(|s| *s != Skill::Consistency));
    Some(Form { score, level, usual: a.comfort, parts, mood, focus, fresh: own.is_some(), maps })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{analyzer::SkillRow, mods::Class};
    fn anal() -> Analysis {
        Analysis { count: 50, level: 200., skills: Vec::<SkillRow>::new(), strong: vec![], weak: vec![Skill::Speed], loss: None, class: Class::NM, comfort: 5., comfort_by: [Some(5.), None, None], acc: 97.5, chokes: vec![] }
    }
    fn play(stars: f32, acc: f32, q: [f32; 4]) -> Attempt {
        let full = [100., 70., 50., 25.];
        let parts = [0, 1, 2, 3].map(|i| full[i] * q[i]);
        let pp = 200. * q.iter().sum::<f32>() / 4.;
        Attempt { title: "x".into(), stars, acc, pp, fc: 200., parts, full, hits: 500, objects: 500, length: 120., ar: 9.3, end: End::Pass, class: Some(Class::NM), ..Default::default() }
    }
    #[test]
    fn judges_the_session() {
        let a = anal();
        assert!(check(&[], &a).is_none());
        let good = vec![play(5., 97.5, [0.9; 4]); 6];
        let f = check(&good, &a).unwrap();
        assert!(f.mood == Mood::Ready && (f.level - 5.).abs() < 0.2, "{f:?}");
        assert!(f.focus == Some(Skill::Speed) && !f.fresh, "no clear weakness: taken from the general analysis");
        // Easy maps played cleanly do not prove good form, but do not spoil it either.
        let easy = check(&vec![play(3.8, 99.5, [1.; 4]); 4], &a).unwrap();
        assert!(easy.mood == Mood::Easy && easy.score >= 98., "{easy:?}");
        let aim = check(&vec![play(5., 97., [0.45, 0.85, 0.9, 0.85]); 4], &a).unwrap();
        assert!(aim.focus == Some(Skill::Aim) && aim.fresh && aim.level < 5., "{aim:?}");
        let bad = play(5., 92., [0.4; 4]);
        let tired: Vec<_> = good[..3].iter().cloned().chain(vec![bad; 3]).collect();
        assert_eq!(check(&tired, &a).unwrap().mood, Mood::Tired);
        assert_eq!(check(&good[..2], &a).unwrap().mood, Mood::Few);
        assert!(check(&[Attempt { hits: 30, ..play(5., 80., [0.1; 4]) }], &a).is_none());
        assert_eq!(check(&vec![play(5., 97.5, [0.9; 4]); 9], &a).unwrap().maps.len(), MAPS);
    }
    #[test]
    fn causes_split_aim_and_speed() {
        let mut p = play(5., 97., [0.5, 0.5, 0.9, 0.8]);
        p.causes = Some((8, 1));
        let f = check(&vec![p; 4], &anal()).unwrap();
        assert!(f.parts[0].unwrap() + 15. < f.parts[1].unwrap(), "{f:?}");
    }
}
