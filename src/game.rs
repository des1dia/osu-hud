//! The thread that follows osu!: reads its memory, counts pp and hands out snapshots.
use crate::{
    engine::{Hub, Io, on_data},
    feed::*,
    mem::{Game, Memory, Play as Raw, unstable_rate},
    mods,
    pp::{Hit, play_pp},
    win,
};
use rosu_pp::{
    Beatmap as RosuMap, Difficulty,
    osu::{Osu, OsuDifficultyAttributes, OsuGradualPerformance, OsuPerformanceAttributes, OsuScoreState},
};
use std::{
    path::PathBuf,
    thread::sleep,
    time::{Duration, Instant},
};

struct Loaded {
    key: (String, u32),
    map: RosuMap,
    diff: OsuDifficultyAttributes,
    acc_pp: [f32; 4],
}
impl Loaded {
    fn new(path: &PathBuf, key: (String, u32)) -> Option<Self> {
        let map = RosuMap::from_bytes(&std::fs::read(path).ok()?).ok()?;
        if map.mode != rosu_pp::model::mode::GameMode::Osu || map.hit_objects.is_empty() || map.check_suspicion().is_err() {
            return None;
        }
        let diff = Difficulty::new().mods(key.1).lazer(false).calculate_for_mode::<Osu>(&map).ok()?;
        let mut l = Self { key, map, diff, acc_pp: [0.; 4] };
        l.acc_pp = [95., 97., 99., 100.].map(|a| l.pp(a, None));
        Some(l)
    }
    fn pp(&self, acc: f32, play: Option<Hit>) -> f32 {
        let h = play.unwrap_or(Hit { combo: self.diff.max_combo, ..Default::default() });
        play_pp(&self.diff, self.key.1, false, acc, &h).map_or(0., |p| p.pp as f32)
    }
}
fn parts(p: &OsuPerformanceAttributes) -> [f32; 4] {
    [p.pp_aim, p.pp_speed, p.pp_acc, p.pp_reading].map(|x| x as f32)
}
struct Live {
    grad: OsuGradualPerformance,
    done: u32,
    pp: f32,
    parts: [f32; 4],
    full: [f32; 4],
    full_pp: f32,
    errors: Vec<i32>,
}

fn base(l: Option<&Loaded>, m: &crate::mem::Map, mods: u32, status: i32, time: i32) -> Data {
    let mut d = Data { state: Some(Num { number: status }), mods: Some(mods), ..Default::default() };
    d.beatmap = Beatmap { id: m.id, set: m.set, checksum: m.md5.clone(), title: m.title.clone(), version: m.version.clone(), ..Default::default() };
    d.beatmap.time.live = time as f32;
    if let Some(l) = l {
        let bpm = l.map.bpm() as f32;
        let (first, last) = (l.map.hit_objects[0].start_time as f32, l.map.hit_objects.last().unwrap().start_time as f32);
        let e = mods::effective(l.map.ar, l.map.od, bpm, 0, mods);
        let mul = if mods & mods::HR != 0 { 1.3 } else if mods & mods::EZ != 0 { 0.5 } else { 1. };
        d.beatmap.stats = Stats { stars: Stars { total: l.diff.stars as f32 }, ar: Conv { converted: e.ar }, od: Conv { converted: e.od }, cs: Conv { converted: (l.map.cs * mul).min(10.) }, bpm: Bpm { common: e.bpm }, objects: l.map.hit_objects.len() as u32 };
        d.beatmap.time.end = last;
        d.beatmap.time.last_object = (last - first) / mods::rate(mods);
        let [a95, a97, a99, a100] = l.acc_pp;
        d.performance.accuracy = AccPp { a95, a97, a99, a100 };
    }
    d
}
fn old_score(p: &Raw) -> u32 {
    if p.mods & mods::V2 != 0 { 0 } else { p.score.max(0) as u32 }
}
fn hits(p: &Raw) -> Hits {
    Hits { n300: p.hits[0], n100: p.hits[1], n50: p.hits[2], miss: p.hits[3] }
}

pub struct Watcher {
    songs: PathBuf,
    loaded: Option<Loaded>,
    failed: Option<(String, u32)>,
    live: Option<Live>,
    /// The last state of the play, with its map.
    last: Option<(String, Raw)>,
}
impl Watcher {
    pub fn new(songs: PathBuf) -> Self {
        Self { songs, loaded: None, failed: None, live: None, last: None }
    }
    pub fn snapshot<M: Memory>(&mut self, g: &mut Game<M>) -> anyhow::Result<Data> {
        let mut status = g.status()?;
        let time = g.time().unwrap_or(0);
        let play = if status == PLAY { g.play().ok() } else { None };
        let mut result = if status == RESULT { g.result().ok() } else { None };
        let multi = MATCH.contains(&status);
        if multi {
            // These screens have no result of their own in memory, so the end of the play is shown.
            result = self.last.as_ref().filter(|l| g.map().is_ok_and(|m| m.md5 == l.0)).map(|l| l.1.clone());
            if result.is_some() {
                status = RESULT;
            }
        }
        let mods = play.as_ref().or(result.as_ref()).map(|p| p.mods).or_else(|| g.menu_mods().ok()).unwrap_or(0);
        let m = g.map()?.clone();
        let key = (m.md5.clone(), mods);
        if self.loaded.as_ref().is_none_or(|l| l.key != key) {
            (self.loaded, self.live) = (None, None);
            if self.failed.as_ref() != Some(&key) {
                self.loaded = Loaded::new(&self.songs.join(&m.folder).join(&m.file), key.clone());
                self.failed = self.loaded.is_none().then_some(key);
            }
        }
        let l = self.loaded.as_ref();
        let path = self.songs.join(&m.folder).join(&m.file).display().to_string();
        let mut d = base(l, &m, mods, status, time);
        d.beatmap.path = path;
        d.multi = multi;
        if let Ok(p) = g.profile() {
            d.profile = Profile { name: p.name, pp: p.pp as f32, global_rank: p.rank };
        }
        if let Some(p) = play {
            let (mut ur, mut mean) = (0., 0.);
            let mut pp = Pp::default();
            if let Some(l) = l.filter(|_| p.mode == 0) {
                let n = p.total();
                // A restart or a rewind: count from the start.
                if self.live.as_ref().is_none_or(|v| n < v.done) {
                    let grad = OsuGradualPerformance::new(Difficulty::new().mods(mods).lazer(false), &l.map).map_err(|e| anyhow::anyhow!("{e:?}"))?;
                    self.live = Some(Live { grad, done: 0, pp: 0., parts: [0.; 4], full: [0.; 4], full_pp: 0., errors: vec![] });
                }
                let v = self.live.as_mut().unwrap();
                if n > v.done {
                    let mut s = OsuScoreState::new();
                    s.max_combo = p.max_combo;
                    s.legacy_total_score = Some(old_score(&p)).filter(|s| *s > 0);
                    (s.hitresults.n300, s.hitresults.n100, s.hitresults.n50, s.hitresults.misses) = (p.hits[0], p.hits[1], p.hits[2], p.hits[3]);
                    if let Some(a) = v.grad.nth(s, (n - v.done - 1) as usize) {
                        v.pp = a.pp as f32;
                        v.parts = parts(&a);
                        let h = Hit { combo: a.difficulty.max_combo, ..Default::default() };
                        (v.full, v.full_pp) = play_pp(&a.difficulty, mods, false, p.acc(), &h).map_or(([0.; 4], 0.), |p| (parts(&p), p.pp as f32));
                    }
                    v.done = n;
                }
                let _ = g.hit_errors(&mut v.errors);
                ur = unstable_rate(&v.errors);
                mean = v.errors.iter().sum::<i32>() as f32 / v.errors.len().max(1) as f32;
                pp = Pp { current: v.pp, fc: l.pp(p.acc(), None), max_achievable: l.acc_pp[3], parts: v.parts, full: v.full, full_pp: v.full_pp };
            }
            // Watching a replay is not a play: give it a name that matches nobody.
            let name = if g.watching_replay() { "\u{0}replay".into() } else { p.player.clone() };
            d.play = Play { failed: p.failed, player_name: name, score: p.score as f64, accuracy: p.acc(), hits: hits(&p), pp, unstable_rate: ur, mean };
            self.last = Some((m.md5, p));
        } else {
            if let Some(p) = &result {
                let mut pp = Pp::default();
                if let Some(l) = l.filter(|_| p.mode == 0) {
                    pp = Pp { current: l.pp(p.acc(), Some(Hit { combo: p.max_combo, hits: p.hits, misses: p.hits[3], score: old_score(p) })), fc: l.pp(p.acc(), None), max_achievable: l.acc_pp[3], ..Default::default() };
                }
                d.results_screen = Results { accuracy: p.acc(), hits: hits(p), pp };
                d.play.unstable_rate = self.live.as_ref().map_or(0., |v| unstable_rate(&v.errors));
            } else {
                self.live = None;
            }
        }
        Ok(d)
    }
}

pub fn run(hub: &Hub) {
    loop {
        if let Some(pid) = win::find_osu() {
            match win::Process::open(pid) {
                Ok(p) => watch(hub, p),
                Err(e) => hub.status(false, &format!("No access to osu!: {e}. If osu! runs as administrator, run the HUD the same way.")),
            }
            hub.reads.store(false, std::sync::atomic::Ordering::Relaxed);
            hub.update(|s| (s.game, s.focused) = (false, false));
        }
        sleep(Duration::from_secs(1));
    }
}
/// When to stop because osu! is gone. Time is in seconds.
#[derive(Default)]
pub struct Closing {
    seen: bool,
    window: bool,
    gone: Option<f64>,
    hidden: Option<f64>,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Close {
    Wait,
    /// osu! has just ended.
    Gone,
    Exit(&'static str),
}
impl Closing {
    /// `game` — None: no process, Some(true): the process has a window.
    pub fn step(&mut self, now: f64, game: Option<bool>) -> Close {
        match game {
            Some(w) => {
                (self.seen, self.gone) = (true, None);
                self.window |= w;
                // osu! sometimes hangs in the background after its window is closed.
                self.hidden = if w || !self.window { None } else { self.hidden.or(Some(now)) };
                if self.hidden.is_some_and(|t| now - t > 10.) { Close::Exit("the osu! window is closed") } else { Close::Wait }
            }
            None if self.seen => {
                self.hidden = None;
                let first = self.gone.is_none();
                // After an update osu! starts itself again: give it a moment.
                match now - *self.gone.get_or_insert(now) {
                    t if t > 4. => Close::Exit("osu! is closed"),
                    _ if first => Close::Gone,
                    _ => Close::Wait,
                }
            }
            None if now > 600. => Close::Exit("osu! was not started for 10 minutes"),
            None => Close::Wait,
        }
    }
}
#[cfg_attr(feature = "demo", allow(dead_code))]
/// Ends the HUD together with osu!. This thread waits for no locks and does not read the game, so nothing can hold it up.
pub fn closer(hub: &std::sync::Arc<Hub>) {
    let mut c = Closing::default();
    loop {
        let game = win::find_osu().map(win::has_window);
        match c.step(hub.now(), game) {
            Close::Wait => {}
            // Pools go into collection.db before osu! is opened again.
            Close::Gone => {
                let h = hub.clone();
                std::thread::spawn(move || h.pools(false));
            }
            Close::Exit(why) => hub.finish(why, c.seen),
        }
        sleep(Duration::from_millis(500));
    }
}
fn watch(hub: &Hub, p: win::Process) {
    // The folder of the running game beats the saved one: there can be two copies of osu!.
    let run = p.path().and_then(|p| Some(p.parent()?.to_owned())).filter(|d| d.join("osu!.db").exists());
    if let Some(d) = &run {
        hub.io(Io::Dir(d.clone()));
    }
    let pid = p.id;
    let dir = run.or_else(|| hub.cfg.osu_dir.clone()).or_else(|| p.path().and_then(|p| Some(p.parent()?.to_owned()))).unwrap_or_default();
    let mut w = Watcher::new(crate::library::detect_songs(&dir));
    if !dir.as_os_str().is_empty() {
        *hub.osu.lock() = dir.clone();
    }
    let mut back: Option<(i32, Instant)> = None;
    let mut playing = false;
    let mut g = Game::new(p);
    #[cfg(feature = "demo")]
    if std::env::var_os("HUD_RESTART").is_some() && hub.now() < 8. {
        hub.restart.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let (mut scanned, mut missing, mut error) = (None::<Instant>, vec!["?"], String::new());
    let mut scans = 0;
    while g.m.alive() {
        // Look for less important things less and less often.
        let pause = if !g.ready() { 2 } else { 5 << scans.min(4) };
        if !missing.is_empty() && scanned.is_none_or(|t| t.elapsed() > Duration::from_secs(pause)) {
            let now = g.scan();
            scans += g.ready() as u32;
            if now != missing {
                crate::config::log(&if now.is_empty() { "osu! memory: everything found".to_owned() } else { format!("osu! memory: still looking for {}", now.join(", ")) });
            }
            missing = now;
            scanned = Some(Instant::now());
        }
        let mut fast = false;
        hub.reads.store(g.ready(), std::sync::atomic::Ordering::Relaxed);
        if hub.restart.swap(false, std::sync::atomic::Ordering::Relaxed) {
            if playing {
                hub.toast("Finish the map first", crate::engine::Kind::Info);
            } else {
                back = Some((g.map().map_or(0, |m| m.id), Instant::now() + Duration::from_secs(20)));
                win::close(pid);
            }
        }
        if back.is_some_and(|b| b.1 < Instant::now()) {
            back = None;
            hub.toast("osu! did not close. Close it yourself: the pools are saved when it exits.", crate::engine::Kind::Bad);
        }
        let ask = hub.jump.lock().take();
        if let Some((id, name, dir)) = ask {
            use crate::{engine::Kind, jump};
            match jump::go(&mut g, &mut jump::Real(pid), id) {
                jump::Jump::Done => hub.toast(format!("Selected: {name}"), Kind::Ok),
                _ => match win::osu(&dir, Some(format!("osu://b/{id}"))) {
                    Ok(()) => hub.toast(format!("Opening: {name}"), Kind::Ok),
                    Err(e) => hub.toast(format!("Could not open the map: {e}"), Kind::Bad),
                },
            }
        }
        if g.ready() {
            match w.snapshot(&mut g) {
                Ok(mut d) => {
                    d.game.focused = win::foreground() == pid;
                    fast = d.state.as_ref().is_some_and(|s| s.number == PLAY);
                    playing = fast;
                    error.clear();
                    hub.state.lock().game = true;
                    on_data(hub, d);
                }
                Err(e) => {
                    let t = e.to_string();
                    focus(hub, pid);
                    // While the map changes, links are empty for a moment: log only new errors.
                    if t != error {
                        crate::config::log(&format!("osu! memory: {t}"));
                        error = t;
                    }
                }
            }
        } else {
            focus(hub, pid);
        }
        sleep(Duration::from_millis(if fast { 100 } else { 200 }));
    }
    if let Some((id, _)) = back {
        for _ in 0..50 {
            if win::find_osu().is_none() {
                break;
            }
            sleep(Duration::from_millis(100));
        }
        hub.pools(false);
        if let Err(e) = win::osu(&dir, (id > 0).then(|| format!("osu://b/{id}"))) {
            hub.toast(format!("osu! did not start: {e}"), crate::engine::Kind::Bad);
        }
    }
}
fn focus(hub: &Hub, pid: u32) {
    let f = win::foreground() == pid;
    if hub.state.lock().focused != f {
        hub.update(|s| s.focused = f);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closes_with_the_game() {
        let run = |l: &[(f64, Option<bool>)]| {
            let mut c = Closing::default();
            l.iter().map(|(t, g)| c.step(*t, *g)).collect::<Vec<_>>()
        };
        let (on, off) = (Some(true), None);
        assert!(matches!(run(&[(0., off), (1., on), (50., on), (50.5, off), (52., off), (54.6, off)])[..], [Close::Wait, Close::Wait, Close::Wait, Close::Gone, Close::Wait, Close::Exit(_)]));
        // An update: osu! comes back in two seconds.
        assert!(run(&[(1., on), (2., off), (4., on), (5., off), (8., off)]).iter().all(|x| !matches!(x, Close::Exit(_))));
        // The window is gone, the process hangs.
        assert!(matches!(run(&[(1., on), (2., Some(false)), (13., Some(false))])[..], [Close::Wait, Close::Wait, Close::Exit(_)]));
        // osu! is still loading and has no window yet, or the window was made again.
        assert!(run(&[(1., Some(false)), (40., Some(false)), (41., on), (42., Some(false)), (43., on), (53., on)]).iter().all(|x| *x == Close::Wait));
        assert_eq!(run(&[(599., off)]), [Close::Wait]);
        assert!(matches!(run(&[(601., off)])[..], [Close::Exit(_)]));
    }
    /// A note inside a break sent rosu-pp 4.0.1 into an endless loop, see vendor/rosu-pp.
    #[test]
    fn note_inside_break() {
        let mut t = "osu file format v14\n[Events]\n2,1500,4000\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:8\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,300,4,2,1,50,1,0\n[HitObjects]\n".to_owned();
        for i in 0..20 {
            t += &format!("{},{},{},1,0\n", 60 + i * 20, 100 + i * 9, 500 + i * 300);
        }
        let map = RosuMap::from_bytes(t.as_bytes()).unwrap();
        let mut g = OsuGradualPerformance::new(Difficulty::new().lazer(false), &map).unwrap();
        for n in 1..=20 {
            let mut s = OsuScoreState::new();
            (s.max_combo, s.hitresults.n300) = (n, n);
            assert!(g.nth(s, 0).unwrap().pp > 0.);
        }
    }
}
