//! Statistics of the current session.
use crate::{
    feed::{Data, Hits, PLAY, RESULT},
    judge::Res,
    mods::{Class, NF},
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum End {
    Pass,
    Fail,
    Retry,
    #[default]
    Quit,
}
#[derive(Debug, Clone, Default)]
pub struct Attempt {
    pub md5: String,
    pub id: i32,
    pub set: i32,
    pub path: String,
    pub title: String,
    pub version: String,
    pub acc: f32,
    pub pp: f32,
    pub ur: f32,
    pub stars: f32,
    pub end: End,
    pub fc: f32,
    pub parts: [f32; 4],
    pub full: [f32; 4],
    pub hits: u32,
    pub objects: u32,
    pub ar: f32,
    pub length: f32,
    pub class: Option<Class>,
    pub causes: Option<(u32, u32)>,
    pub trace: Vec<(f32, Res)>,
    pub mean: f32,
    pub last_note: f32,
    pub mods: u32,
}
struct Cur {
    md5: String,
    started: f64,
    t: f32,
    score: f64,
    hits: u32,
    failed: bool,
    seen: [u32; 3],
    a: Attempt,
}
impl Cur {
    fn note(&mut self, h: &Hits, t: f32) {
        let now = [h.n100, h.n50, h.miss];
        for (i, r) in [Res::R100, Res::R50, Res::Miss].into_iter().enumerate() {
            for _ in 0..now[i].saturating_sub(self.seen[i]).min(200) {
                self.a.trace.push((t, r));
            }
        }
        self.seen = now;
    }
}
#[derive(Default)]
pub struct Session {
    pub start: f64,
    pub plays: Vec<Attempt>,
    pub play_secs: f64,
    cur: Option<Cur>,
    pp: Option<(f32, f32)>,
    rank: Option<(i32, i32)>,
    pub told: bool,
}
fn avg(it: impl Iterator<Item = f32>) -> Option<f32> {
    let (s, n) = it.fold((0., 0), |a, x| (a.0 + x, a.1 + 1));
    (n > 0).then(|| s / n as f32)
}

impl Session {
    pub fn new(now: f64) -> Self {
        Self { start: now, ..Default::default() }
    }
    pub fn feed(&mut self, d: &Data, now: f64) -> bool {
        let before = self.plays.len();
        let (p, prof) = (&d.play, &d.profile);
        if prof.pp > 0. {
            self.pp = Some((self.pp.map_or(prof.pp, |x| x.0), prof.pp));
        }
        if prof.global_rank > 0 {
            self.rank = Some((self.rank.map_or(prof.global_rank, |x| x.0), prof.global_rank));
        }
        let state = d.state.as_ref().map_or(-1, |s| s.number);
        if state == PLAY {
            let t = d.beatmap.time.live;
            if self.cur.as_ref().is_some_and(|c| c.md5 != d.beatmap.checksum || (t < c.t - 1500. && p.score < c.score)) {
                self.finish(End::Retry, now);
            }
            if self.cur.is_none() {
                let own = prof.name.is_empty() || p.player_name.is_empty() || p.player_name == prof.name;
                if !own || d.game.paused {
                    return self.plays.len() > before;
                }
                let b = &d.beatmap;
                let a = Attempt { md5: b.checksum.clone(), id: b.id, set: b.set, path: b.path.clone(), title: b.title.clone(), version: b.version.clone(), stars: b.stats.stars.total, objects: b.stats.objects, ar: b.stats.ar.converted, length: ((b.time.last_object - b.time.first_object) / 1000.).max(0.), class: d.mods.and_then(Class::of), ..Default::default() };
                self.cur = Some(Cur { md5: d.beatmap.checksum.clone(), started: now, t, score: 0., hits: 0, failed: false, seen: [0; 3], a });
            }
            let c = self.cur.as_mut().unwrap();
            (c.t, c.score) = (t, p.score);
            let hits = p.hits.n300 + p.hits.n100 + p.hits.n50 + p.hits.miss;
            if hits > 0 {
                c.note(&p.hits, t);
                (c.a.mean, c.a.last_note, c.a.mods) = (p.mean, d.beatmap.time.end, d.mods.unwrap_or(0));
                (c.hits, c.failed) = (hits, p.failed);
                (c.a.acc, c.a.pp, c.a.ur, c.a.stars) = (p.accuracy, p.pp.current, p.unstable_rate, d.beatmap.stats.stars.total);
                (c.a.parts, c.a.full, c.a.fc) = (p.pp.parts, p.pp.full, if p.pp.fc > 0. { p.pp.full_total() } else { 0. });
            }
        } else if let Some(c) = &mut self.cur {
            // The last notes can fall between snapshots. On a short map this matters.
            let r = &d.results_screen.hits;
            let all = r.n300 + r.n100 + r.n50 + r.miss;
            if state == RESULT && all >= c.hits {
                let end = c.a.last_note.max(c.t);
                c.note(r, end);
                c.hits = all;
                c.a.acc = d.results_screen.accuracy;
            }
            // The results screen knows all hits and the score, so pp is exact there.
            if state == RESULT && d.results_screen.pp.current > 0. {
                (c.a.acc, c.a.pp) = (d.results_screen.accuracy, d.results_screen.pp.current);
                c.a.fc = c.a.fc.max(d.results_screen.pp.fc);
            }
            // Every note is played: the map is finished, whatever screen comes next.
            let whole = c.a.objects > 0 && c.hits >= c.a.objects;
            // A match goes on without health. With No Fail that is fine.
            let lost = c.failed && c.a.mods & NF == 0;
            let done = state == RESULT || d.multi;
            let end = if done && !(d.multi && lost) || whole && !lost { End::Pass } else if c.failed { End::Fail } else { End::Quit };
            self.finish(end, now);
        }
        self.plays.len() > before
    }
    fn finish(&mut self, end: End, now: f64) {
        let Some(mut c) = self.cur.take() else { return };
        if c.hits < 10 && end != End::Pass {
            return;
        }
        (c.a.end, c.a.hits) = (end, c.hits);
        self.play_secs += now - c.started;
        self.plays.push(c.a);
    }
    pub fn passes(&self) -> impl DoubleEndedIterator<Item = &Attempt> {
        self.plays.iter().filter(|p| p.end == End::Pass)
    }
    pub fn pp_gain(&self) -> Option<f32> {
        self.pp.map(|(a, b)| b - a)
    }
    pub fn rank_gain(&self) -> Option<i32> {
        self.rank.map(|(a, b)| a - b)
    }
    pub fn tips(&self, now: f64) -> Vec<String> {
        let mut out = vec![];
        let pass: Vec<&Attempt> = self.passes().collect();
        if pass.len() >= 8 {
            let (a, b) = (&pass[..4], &pass[pass.len() - 4..]);
            let m = |l: &[&Attempt], f: fn(&Attempt) -> f32| avg(l.iter().map(|p| f(p))).unwrap_or(0.);
            if (m(a, |p| p.stars) - m(b, |p| p.stars)).abs() < 0.5 {
                let (ua, ub) = (m(a, |p| p.ur), m(b, |p| p.ur));
                if ua > 0. && ub > ua * 1.12 {
                    out.push(format!("UR is up {:.0}% at the same stars. Take a 10 minute break.", (ub / ua - 1.) * 100.));
                }
                let d = m(a, |p| p.acc) - m(b, |p| p.acc);
                if d > 1. {
                    out.push(format!("Accuracy is down {d:.1}% since the session started. Pick an easier map."));
                }
            }
        }
        if self.plays.len() >= 10 && self.plays.iter().rev().take(10).filter(|p| p.end != End::Pass).count() >= 8 {
            out.push("8 or more of your last 10 attempts were not finished. Drop 0.3–0.5★.".into());
        }
        if self.play_secs > 5400. {
            out.push("Over an hour and a half of pure play time. Give your hands a rest.".into());
        }
        if pass.is_empty() && self.plays.len() < 3 && now - self.start < 1200. {
            out.push("Start with a warm-up: 2–3 maps 1★ below comfort.".into());
        }
        out
    }
}

/// A short map: misses on the last notes are not lost.
#[cfg(test)]
#[test]
fn short_map() {
    let d = |st: i32, t: f32, n: u32, miss: u32| -> Data {
        let mut d = Data { state: Some(crate::feed::Num { number: st }), ..Default::default() };
        (d.beatmap.checksum, d.beatmap.time.live, d.beatmap.time.end) = ("a".into(), t, 4000.);
        let h = Hits { n300: n, miss, ..Default::default() };
        if st == RESULT { d.results_screen.hits = h } else { d.play.hits = h }
        d
    };
    let mut s = Session::new(0.);
    for x in [d(PLAY, 0., 0, 0), d(PLAY, 1000., 2, 0), d(PLAY, 2000., 3, 1)] {
        assert!(!s.feed(&x, 1.));
    }
    assert!(s.feed(&d(RESULT, 4100., 5, 3), 5.));
    let a = &s.plays[0];
    assert_eq!((a.end, a.hits, a.trace.clone()), (End::Pass, 8, vec![(2000., Res::Miss), (4000., Res::Miss), (4000., Res::Miss)]));
    let l = crate::review::live(a, "x".into());
    assert_eq!((l.list.len(), l.strip.len(), l.replay), (3, 3, None));
    assert!(l.advice.contains("last quarter"), "{}", l.advice);
}
