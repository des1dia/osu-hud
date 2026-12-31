//! Autoplay: a perfect play of any map, and the places where the difficulty jumps.
use crate::{
    judge::{Judged, Kind, Map, Res},
    osr::{Frame, K1, K2, M1, M2},
};
use egui::{Pos2, pos2, vec2};

const STEP: f64 = 8.;

pub fn frames(m: &Map) -> Vec<Frame> {
    let mut path: Vec<(i64, Pos2)> = vec![(m.objs[0].t.min(0.) as i64 - 1000, pos2(256., 192.))];
    let mut press: Vec<(i64, i64, u8)> = vec![];
    let push = |path: &mut Vec<(i64, Pos2)>, t: f64, p: Pos2| {
        let t = t.round() as i64;
        match path.last_mut() {
            Some(l) if l.0 == t => l.1 = p,
            Some(l) if l.0 > t => {}
            _ => path.push((t, p)),
        }
    };
    for (i, o) in m.objs.iter().enumerate() {
        let (last, from) = *path.last().unwrap();
        let spin = matches!(o.kind, Kind::Spinner { .. });
        let to = if spin { pos2(256. + 50., 192.) } else { o.pos };
        let start = (last as f64).max(o.t - m.preempt * 0.7);
        if o.t - start > STEP {
            push(&mut path, start, from);
            let mut t = start + STEP;
            while t < o.t {
                let k = ((t - start) / (o.t - start)) as f32;
                push(&mut path, t, from + (to - from) * (k * k * (3. - 2. * k)));
                t += STEP;
            }
        }
        push(&mut path, o.t, to);
        let next = m.objs.get(i + 1).map_or(f64::MAX, |n| n.t);
        let mut end = o.t;
        match &o.kind {
            Kind::Slider(s) => {
                end = s.end;
                let mut at: Vec<f64> = s.points.iter().map(|p| p.0 as f64).chain([s.end]).collect();
                let mut t = o.t + STEP;
                while t < s.end {
                    at.push(t);
                    t += STEP;
                }
                at.sort_by(f64::total_cmp);
                at.into_iter().filter(|t| *t > o.t).for_each(|t| push(&mut path, t, s.ball(o.t, t).0));
            }
            Kind::Spinner { end: e } => {
                end = *e;
                let mut t = o.t + STEP;
                while t < *e {
                    // 477 turns per minute: the game counts no more than that.
                    let a = ((t - o.t) * 0.05) as f32;
                    push(&mut path, t, pos2(256., 192.) + vec2(a.cos(), a.sin()) * 50.);
                    t += STEP;
                }
            }
            _ => {}
        }
        let up = (end + 45.).min(next - 1.).max(o.t + 1.);
        press.push((o.t as i64, up as i64, if i % 2 == 0 { K1 | M1 } else { K2 | M2 }));
    }
    let (t, p) = *path.last().unwrap();
    path.push((t + 1500, p));
    let mut times: Vec<i64> = path.iter().map(|p| p.0).chain(press.iter().flat_map(|p| [p.0, p.1])).collect();
    times.sort_unstable();
    times.dedup();
    let (mut n, mut first) = (0, 0);
    times
        .into_iter()
        .map(|t| {
            while n + 1 < path.len() && path[n + 1].0 <= t {
                n += 1;
            }
            let (a, b) = (path[n], path[(n + 1).min(path.len() - 1)]);
            let p = if b.0 > a.0 { a.1 + (b.1 - a.1) * ((t - a.0) as f32 / (b.0 - a.0) as f32).clamp(0., 1.) } else { a.1 };
            while first < press.len() && press[first].1 <= t {
                first += 1;
            }
            let keys = press[first..].iter().take_while(|p| p.0 <= t).filter(|p| t < p.1).fold(0, |k, p| k | p.2);
            Frame { t, x: p.x, y: p.y, keys }
        })
        .collect()
}

pub const VERSION: i32 = 20250101;
/// The game limits how fast a spinner speeds up, so a short one lacks a bit of a turn. osu! always passes them for its own autoplay.
pub fn spinners(m: &Map, j: &mut Judged) {
    let mut n = [0u32; 4];
    for k in &mut j.marks {
        if k.res == Res::Break {
            k.hits = n;
            continue;
        }
        if matches!(m.objs[k.obj].kind, Kind::Spinner { .. }) && k.res != Res::Miss {
            k.res = Res::R300;
            if let Some(d) = &mut j.states[k.obj].done {
                d.1 = Res::R300;
            }
        }
        n[k.res as usize] += 1;
        k.hits = n;
    }
}

pub struct Curve {
    pub aim: Vec<f32>,
    pub speed: Vec<f32>,
}
impl Curve {
    pub fn both(&self) -> Vec<f32> {
        // This is how osu! adds skills up into stars.
        self.aim.iter().zip(&self.speed).map(|(a, s)| (a.powf(1.1) + s.powf(1.1)).powf(1. / 1.1)).collect()
    }
}
pub fn curve(raw: &[u8], mods: u32, start: f64, end: f64, n: usize) -> Option<Curve> {
    use rosu_pp::{Beatmap, Difficulty, osu::Osu};
    let m = Beatmap::from_bytes(raw).ok()?;
    m.check_suspicion().ok()?;
    let d = Difficulty::new().mods(mods).lazer(false);
    let a = d.calculate_for_mode::<Osu>(&m).ok()?;
    let s = d.strains_for_mode::<Osu>(&m).ok()?;
    let rate = if mods & crate::mods::DT != 0 { 1.5 } else if mods & crate::mods::HT != 0 { 0.75 } else { 1. };
    let place = |l: &[rosu_pp::any::StrainSegment], stars: f64| {
        let max = l.iter().map(|x| x.strain).fold(1e-9, f64::max);
        let mut v = vec![0f32; n];
        let i = |t: f64| ((t * rate - start) / (end - start) * n as f64).clamp(0., n as f64 - 1.) as usize;
        for x in l {
            let k = (x.strain / max * stars) as f32;
            v[i(x.start)..=i(x.end.max(x.start))].iter_mut().for_each(|v| *v = v.max(k));
        }
        v
    };
    Some(Curve { aim: place(&s.aim, a.aim), speed: place(&s.speed, a.speed) })
}

#[derive(Debug, Clone)]
pub struct Spike {
    pub t: f64,
    pub power: f32,
    pub what: String,
}
pub fn spikes(m: &Map, v: &[f32], start: f64, end: f64) -> Vec<Spike> {
    let max = v.iter().copied().fold(0f32, f32::max);
    if max <= 0. {
        return vec![];
    }
    let at = |i: usize| start + (end - start) * (i as f64 + 0.5) / v.len() as f64;
    let mut order: Vec<usize> = (0..v.len()).filter(|i| v[*i] >= max * 0.6).collect();
    order.sort_by(|a, b| v[*b].total_cmp(&v[*a]));
    let mut out: Vec<Spike> = vec![];
    for i in order {
        let t = at(i);
        if out.iter().all(|s| (s.t - t).abs() > 6000. * m.rate()) {
            out.push(Spike { t, power: v[i] / max, what: what(m, t) });
            if out.len() == 8 {
                break;
            }
        }
    }
    out
}
fn what(m: &Map, t: f64) -> String {
    let r = m.rate();
    let a = m.objs.partition_point(|o| o.t < t - 1600. * r);
    let b = m.objs.partition_point(|o| o.t <= t + 400. * r);
    let mut gap: Vec<f64> = vec![];
    let mut dist: Vec<f32> = vec![];
    for w in m.objs[a..b].windows(2).filter(|w| !matches!(w[0].kind, Kind::Spinner { .. }) && !matches!(w[1].kind, Kind::Spinner { .. })) {
        let from = if let Kind::Slider(s) = &w[0].kind { s.ball(w[0].t, s.end).0 } else { w[0].pos };
        gap.push((w[1].t - w[0].t) / r);
        dist.push(w[1].pos.distance(from) / (m.radius * 2.));
    }
    if gap.len() < 2 {
        return "Dense part".into();
    }
    gap.sort_by(f64::total_cmp);
    dist.sort_by(f32::total_cmp);
    let (g, d) = (gap[gap.len() / 2].max(1.), dist[dist.len() / 2]);
    if g <= 130. && d < 2.2 {
        format!("Stream at {:.0} BPM", 15000. / g)
    } else if d >= 2. {
        format!("Jumps, {d:.1} circles apart")
    } else {
        format!("{:.0} notes per second", 1000. / g)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        judge::judge,
        mods::{DT, EZ, HR},
    };
    #[test]
    fn perfect() {
        let Ok(d) = std::env::var("HUD_MAPS") else { return };
        let (mut q, mut n, mut bad) = (vec![std::path::PathBuf::from(d)], 0, 0);
        while let Some(d) = q.pop() {
            for p in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
                if p.is_dir() {
                    q.push(p);
                    continue;
                }
                if p.extension().is_none_or(|e| e != "osu") {
                    continue;
                }
                let raw = std::fs::read(&p).unwrap();
                for mods in [0, HR, DT, EZ] {
                    let Ok(m) = Map::load(&raw, mods) else { continue };
                    let f = frames(&m);
                    assert!(f.windows(2).all(|w| w[0].t < w[1].t));
                    let mut j = judge(&m, &f, VERSION);
                    spinners(&m, &mut j);
                    let c = |r: Res| j.marks.iter().filter(|k| k.res == r).count();
                    let e = c(Res::R100) + c(Res::R50) + c(Res::Miss) + c(Res::Break);
                    n += 1;
                    if e > 0 {
                        bad += 1;
                        println!("{} {mods}: {} notes, 100 {}, 50 {}, miss {}, break {}", p.display(), m.objs.len(), c(Res::R100), c(Res::R50), c(Res::Miss), c(Res::Break));
                    }
                }
            }
        }
        println!("{n} maps, {bad} with mistakes");
    }
}
