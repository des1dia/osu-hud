//! Background work: game, disk, search and pp threads, and the state they share with the interface.
use parking_lot::Mutex;
use crate::{
    form,
    analyzer::{self, Analysis, Score},
    api::{Api, Http},
    config::{self, Auth, Config, Get},
    feed,
    library::{self, Library, Status},
    mods,
    pp::{Ask, PpCalc},
    recommend::{Query, Rec, recommend},
    session::{End, Session},
    win,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{Arc, OnceLock, mpsc},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tick {
    pub live: bool,
    pub play: bool,
    pub select: bool,
    pub id: i32,
    pub md5: String,
    pub set: i32,
    pub path: String,
    pub pp: f32,
    pub fc: f32,
    pub ss: f32,
    pub acc: f32,
    pub ur: f32,
    pub n100: u32,
    pub n50: u32,
    pub miss: u32,
    pub title: String,
    pub version: String,
    pub stars: f32,
    pub ar: f32,
    pub od: f32,
    pub cs: f32,
    pub bpm: f32,
    pub length: f32,
    pub pp_at: [f32; 4],
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Info,
    Ok,
    Bad,
}
/// What the current map trains. Read once per map, not with every frame of the game.
#[derive(Default, Clone)]
pub struct What {
    key: (String, u32),
    pub tags: Vec<crate::tags::Tag>,
    pub inside: String,
}
#[derive(Default)]
pub struct State {
    pub game: bool,
    pub focused: bool,
    pub tick: Tick,
    pub what: What,
    pub session: Session,
    pub analysis: Option<Analysis>,
    pub source: &'static str,
    pub note: Option<String>,
    pub loading: bool,
    pub scores: usize,
    pub player: Option<String>,
    pub pp: f32,
    pub rank: i32,
    pub rec: Option<Rec>,
    pub rec_busy: bool,
    pub found: Option<crate::recommend::Found>,
    pub old: Option<Old>,
    pub training: crate::training::Training,
    pub supporter: bool,
    pub toasts: Vec<(String, Kind)>,
    pub last: Option<crate::review::Last>,
    pub pools: crate::pools::Pools,
    /// Sets the player went to download, with names for the message.
    pub waiting: HashMap<i32, String>,
    pub menu: bool,
    pub quit: bool,
}
pub enum Io {
    Scan,
    Click { set: i32, id: i32, name: String, how: Option<Get> },
    Dir(std::path::PathBuf),
    Pools(Option<String>),
    /// A pool has another name now: the old and the new one.
    Rename(String, String),
    Step(i32),
    Go(usize),
    Passed { md5: String, map: String, end: End },
}
pub enum Work {
    Analyze,
    AnalyzeSoon,
    Rec(Query),
}
pub enum Look {
    Find(crate::recommend::Key),
    More,
    /// Maps not played for a long time: the age and the seed of the random order.
    Old(usize, u64),
}
#[derive(Default)]
pub struct Old {
    pub key: (usize, u64),
    pub busy: bool,
    pub all: usize,
    pub own: Vec<crate::recommend::Item>,
    pub site: Vec<crate::recommend::Item>,
    pub note: Option<String>,
}
type Wake = Box<dyn Fn() + Send + Sync>;

pub struct Hub {
    pub state: Mutex<State>,
    pub cfg: Config,
    wake: OnceLock<Wake>,
    start: Instant,
    last: Mutex<String>,
    pub jump: Mutex<Option<(i32, String, std::path::PathBuf)>>,
    /// Real game memory is being read, so instant jumps are possible.
    pub reads: std::sync::atomic::AtomicBool,
    pub osu: Mutex<std::path::PathBuf>,
    pub restart: std::sync::atomic::AtomicBool,
    io: mpsc::Sender<Io>,
    work: mpsc::Sender<Work>,
    look: mpsc::Sender<Look>,
    what: mpsc::Sender<((String, u32), String, mods::Eff)>,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Cache {
    pub online: bool,
    pub top: Vec<Score>,
}

impl Hub {
    pub fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }
    pub fn on_wake(&self, f: Wake) {
        let _ = self.wake.set(f);
    }
    pub fn wake(&self) {
        if let Some(w) = self.wake.get() {
            w();
        }
    }
    pub fn update<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        let r = f(&mut self.state.lock());
        self.wake();
        r
    }
    pub fn toast(&self, t: impl Into<String>, k: Kind) {
        self.update(|s| s.toasts.push((t.into(), k)));
    }
    pub fn io(&self, c: Io) {
        let _ = self.io.send(c);
    }
    pub fn work(&self, c: Work) {
        let _ = self.work.send(c);
    }
    pub fn find(&self, k: crate::recommend::Key) {
        self.update(|s| s.found = Some(crate::recommend::Found { key: k.clone(), busy: true, ..Default::default() }));
        let _ = self.look.send(Look::Find(k));
    }
    pub fn find_more(&self) {
        self.update(|s| s.found.iter_mut().for_each(|f| f.busy = true));
        let _ = self.look.send(Look::More);
    }
    pub fn old(&self, age: usize, seed: u64) {
        self.update(|s| s.old = Some(Old { key: (age, seed), busy: true, ..Default::default() }));
        let _ = self.look.send(Look::Old(age, seed));
    }
    pub fn practice(self: &Arc<Self>, map: std::path::PathBuf, at: Option<f64>) {
        self.toast("Preparing the practice map…", Kind::Info);
        let hub = self.clone();
        thread::spawn(move || {
            let mut dir = hub.osu.lock().clone();
            if dir.as_os_str().is_empty() {
                dir = hub.cfg.osu_dir.clone().or_else(library::detect_dir).unwrap_or_default();
            }
            match crate::practice::send(&dir, &map, at) {
                Ok(n) => {
                    hub.update(|s| s.menu = false);
                    hub.toast(format!("Sent to osu!: {n}"), Kind::Ok)
                }
                Err(e) => hub.toast(format!("Practice map: {e:#}"), Kind::Bad),
            }
        });
    }
    pub fn recommend(&self, q: Query) {
        self.update(|s| s.rec_busy = true);
        self.work(Work::Rec(q));
    }
    pub fn status(&self, ok: bool, text: &str) {
        if std::mem::replace(&mut *self.last.lock(), text.into()) == text {
            return;
        }
        config::save("status.json", &(ok, text));
        config::log(text);
    }

    /// Writes pools that waited for osu! to close.
    /// `last` — no more tries, so tell the player. Returns true when nothing is left to write.
    pub fn pools(&self, last: bool) -> bool {
        match crate::collections::flush() {
            Ok(0) => {}
            Ok(n) => {
                config::log(&format!("collection.db: {n} collections written"));
                self.update(|s| s.pools.waiting = false);
                self.toast("Pools saved to osu! collections", Kind::Ok);
            }
            Err(_) if !last => return false,
            Err(e) => {
                config::log(&format!("collection.db: {e:#}"));
                self.toast(format!("Collections were not saved: {e:#}"), Kind::Bad);
            }
        }
        true
    }
    /// Saves pools without holding up the interface: the disk may be slow.
    fn save_pools(&self) {
        let p = self.state.lock().pools.clone();
        p.save();
    }
    /// `back` — bring the launcher back. Waits for nobody: other threads may be stuck with the game.
    pub fn finish(&self, why: &str, back: bool) -> ! {
        config::log(&format!("HUD stopped: {why}"));
        // Whatever happens below, this process ends: a slow disk or a stuck launcher must not keep it.
        thread::spawn(|| {
            thread::sleep(Duration::from_secs(10));
            win::exit()
        });
        if let Err(e) = crate::collections::flush() {
            config::log(&format!("collection.db: {e:#}"));
        }
        // The launcher may be waiting in the tray.
        if self.cfg.quit_after {
            win::tell(&["--quit".into()]);
        } else if back && !std::env::args().any(|a| a == "--quiet") && !win::tell(&["--back".into()]) && !win::launcher_open()
            && let Ok(e) = std::env::current_exe() {
                let _ = std::process::Command::new(e).spawn();
            }
        win::exit()
    }
    pub fn start(cfg: Config) -> Arc<Self> {
        let ((io, io_rx), (work, work_rx), (look, look_rx), (what, what_rx)) = (mpsc::channel(), mpsc::channel(), mpsc::channel(), mpsc::channel());
        let hub = Arc::new(Self { state: Mutex::new(State { pools: crate::pools::Pools::load(), training: crate::training::Training::load(), ..Default::default() }), osu: Default::default(), restart: Default::default(), cfg, wake: OnceLock::new(), jump: Mutex::new(None), reads: Default::default(), start: Instant::now(), last: Default::default(), io, work, look, what });
        let lib = Arc::new(Mutex::new(Library::default()));
        // A crash in one of the threads must not leave the HUD half alive: it is logged by the hook, and the thread starts again.
        let spawn = |n: &str, f: Box<dyn Fn() + Send>| thread::Builder::new().name(n.into()).spawn(move || {
            while std::panic::catch_unwind(std::panic::AssertUnwindSafe(&f)).is_err() {
                thread::sleep(Duration::from_secs(1));
            }
        }).unwrap();
        let h = hub.clone();
        spawn("game", Box::new(move || game_loop(&h)));
        #[cfg(not(feature = "demo"))]
        {
            let h = hub.clone();
            spawn("closer", Box::new(move || crate::game::closer(&h)));
        }
        let h = hub.clone();
        spawn("labels", Box::new(move || what_loop(&h, &what_rx)));
        let (h, l) = (hub.clone(), lib.clone());
        spawn("disk", Box::new(move || disk_loop(&h, &l, &io_rx)));
        let h = hub.clone();
        spawn("pool keys", Box::new(move || crate::pools::keys(&h)));
        let (h, l) = (hub.clone(), lib.clone());
        spawn("find", Box::new(move || find_loop(&h, &l, &look_rx)));
        let h = hub.clone();
        spawn("work", Box::new(move || work_loop(&h, &lib, &work_rx)));
        hub
    }
}

fn what_loop(hub: &Hub, rx: &mpsc::Receiver<((String, u32), String, mods::Eff)>) {
    let mut pp = PpCalc::new(config::data_dir().join("maps"), None);
    while let Ok(mut m) = rx.recv() {
        // The player runs through the song list: only the last map matters.
        while let Ok(n) = rx.recv_timeout(Duration::from_millis(120)) {
            m = n;
        }
        let (key, path, e) = m;
        let tags = pp.tags(&Ask { id: 0, md5: &key.0, local: Some(path.clone().into()), mods: key.1, lazer: false, acc: 0., play: None }, e, true).unwrap_or_default();
        let inside = std::fs::read(path).ok().and_then(|b| crate::find::shape(&b, mods::rate(key.1))).map(|s| crate::tags::inside(&s)).unwrap_or_default();
        hub.update(|s| {
            if s.what.key == key {
                (s.what.tags, s.what.inside) = (tags, inside);
            }
        });
    }
}
fn game_loop(hub: &Hub) {
    #[cfg(feature = "demo")]
    if let Ok(url) = std::env::var("HUD_TOSU") {
        loop {
            if let Ok((mut ws, _)) = tungstenite::connect(&url) {
                hub.update(|s| s.game = true);
                while let Ok(m) = ws.read() {
                    if let Some(d) = m.to_text().ok().and_then(|t| serde_json::from_str::<feed::Data>(t).ok()) {
                        on_data(hub, d);
                    }
                }
            }
            thread::sleep(Duration::from_secs(2));
        }
    }
    crate::game::run(hub);
}
pub fn on_data(hub: &Hub, d: feed::Data) {
    let st = d.state.as_ref().map_or(-1, |s| s.number);
    let (b, p, r) = (&d.beatmap, &d.play, &d.results_screen);
    let live = matches!(st, feed::PLAY | feed::RESULT);
    let (pp, acc, hits) = if st == feed::RESULT { (&r.pp, r.accuracy, &r.hits) } else { (&p.pp, p.accuracy, &p.hits) };
    let a = &d.performance.accuracy;
    let mut t = Tick { live, play: st == feed::PLAY, select: matches!(st, 5 | 13), id: b.id, md5: b.checksum.clone(), set: b.set, path: b.path.clone(), title: b.title.clone(), version: b.version.clone(), stars: b.stats.stars.total, ar: b.stats.ar.converted, od: b.stats.od.converted, cs: b.stats.cs.converted, bpm: b.stats.bpm.common, length: ((b.time.last_object - b.time.first_object) / 1000.).max(0.), pp_at: [a.a95, a.a97, a.a99, a.a100], ss: if p.pp.max_achievable > 0. && live { p.pp.max_achievable } else { a.a100 }, ..Default::default() };
    if live {
        // Rounded as on screen: changes nobody can see do not cause a redraw.
        (t.pp, t.fc, t.acc, t.ur) = (pp.current.round(), pp.fc.round(), (acc * 100.).round() / 100., p.unstable_rate.round());
        (t.n100, t.n50, t.miss) = (hits.n100, hits.n50, hits.miss);
    }
    let now = hub.now();
    let mut diary = None;
    let mut s = hub.state.lock();
    let mut changed = s.tick != t || s.focused != d.game.focused;
    let key = (t.md5.clone(), d.mods.unwrap_or(0));
    if s.what.key != key && t.stars > 0. {
        let _ = hub.what.send((key.clone(), t.path.clone(), mods::Eff { ar: t.ar, od: t.od, bpm: t.bpm, length: t.length }));
        s.what = What { key, ..Default::default() };
    }
    (s.tick, s.focused) = (t, d.game.focused);
    if d.profile.pp > 0. {
        (s.pp, s.rank) = (d.profile.pp, d.profile.global_rank);
    }
    let first = s.player.is_none() && !d.profile.name.is_empty() && d.profile.name != "Guest";
    if first {
        s.player = Some(d.profile.name.clone());
    }
    if s.session.feed(&d, now) {
        changed = true;
        let ready = s.analysis.as_ref().and_then(|a| form::check(&s.session.plays, a)).filter(|f| f.maps.len() == form::MAPS);
        if let (Some(f), false) = (ready, s.session.told) {
            s.session.told = true;
            s.toasts.push((format!("Form check is ready. Your level today: {:.1}★", f.level), Kind::Info));
        }
        let st = &mut *s;
        if let (Some(a), Some(an)) = (st.session.plays.last(), &st.analysis)
            && a.end != End::Quit && a.end != End::Retry && st.training.note(a, an, crate::training::today()) {
                diary = Some(st.training.clone());
            }
        if let Some(a) = s.session.plays.last().filter(|a| matches!(a.end, End::Pass | End::Fail)) {
            let l = crate::review::live(a, b.path.clone().into());
            s.last = Some(l);
        }
        if s.session.plays.last().is_some_and(|a| a.end == End::Pass) {
            hub.work(Work::AnalyzeSoon);
            hub.io(Io::Passed { md5: b.checksum.clone(), map: b.path.clone(), end: End::Pass });
        } else if s.session.plays.last().is_some_and(|a| a.end == End::Fail) {
            hub.io(Io::Passed { md5: b.checksum.clone(), map: b.path.clone(), end: End::Fail });
        }
    }
    let need = first && s.analysis.is_none() && !s.loading;
    drop(s);
    if let Some(d) = diary {
        d.save();
    }
    if need {
        hub.work(Work::Analyze);
    }
    if changed {
        hub.wake();
    }
}

fn disk_loop(hub: &Arc<Hub>, lib: &Mutex<Library>, rx: &mpsc::Receiver<Io>) {
    let open = |d| {
        let l = Library::open(d, config::downloads_dir());
        let sup = l.db.supporter;
        let err = l.error.clone();
        *lib.lock() = l;
        hub.update(|s| s.supporter |= sup);
        if let Some(e) = err {
            hub.toast(e, Kind::Bad);
        }
        hub.work(Work::Analyze);
    };
    if let Some(d) = hub.cfg.osu_dir.clone().or_else(library::detect_dir) {
        open(d);
    }
    refresh(hub, lib);
    if crate::collections::waits() {
        hub.update(|s| s.pools.waiting = true);
    }
    loop {
        let (mut scan, mut manual) = (false, false);
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Io::Dir(d)) => {
                let same = d.canonicalize().ok() == lib.lock().dir.canonicalize().ok();
                if !same {
                    open(d);
                    refresh(hub, lib);
                }
            }
            Ok(Io::Pools(name)) => {
                hub.save_pools();
                let pool = hub.state.lock().pools.list.iter().find(|p| Some(&p.name) == name.as_ref()).cloned();
                // The folder of the running game beats the found one: there can be two copies.
                let mut dir = hub.osu.lock().clone();
                if dir.as_os_str().is_empty() {
                    dir = lib.lock().dir.clone();
                }
                if let Some(p) = pool {
                    let maps = p.maps.iter().filter(|m| m.md5.len() == 32).map(|m| m.md5.clone()).collect();
                    crate::collections::queue(&dir, crate::collections::Collection { fresh: p.name.starts_with(crate::pools::TODAY), name: p.name, maps });
                    hub.update(|s| s.pools.waiting = true);
                }
                refresh(hub, lib);
            }
            Ok(Io::Rename(old, new)) => {
                hub.save_pools();
                let mut dir = hub.osu.lock().clone();
                if dir.as_os_str().is_empty() {
                    dir = lib.lock().dir.clone();
                }
                let maps: Vec<String> = hub.state.lock().pools.list.iter().filter(|p| p.name == new).flat_map(|p| p.maps.iter().map(|m| m.md5.clone())).collect();
                if crate::collections::rename(&dir, &old, &new, maps) {
                    hub.update(|s| s.pools.waiting = true);
                }
            }
            Ok(Io::Step(d)) => {
                let got = hub.update(|s| {
                    let n = s.pools.current().map_or(0, |p| p.maps.len());
                    s.pools.step(d).map(|(i, m)| (i, n, m))
                });
                hub.save_pools();
                match got {
                    Some((i, n, m)) => {
                        let dir = lib.lock().dir.clone();
                        click(hub, dir, Status::Installed, None, m.set, m.id, &format!("{} [{}]   {} of {n}", m.title, m.version, i + 1), None);
                    }
                    None => hub.toast("No installed maps in this pool", Kind::Info),
                }
            }
            Ok(Io::Go(i)) => {
                let got = hub.update(|s| {
                    let now = s.pools.now;
                    let p = s.pools.list.get_mut(now)?;
                    let m = p.maps.get(i)?.clone();
                    p.at = Some(i);
                    Some(m)
                });
                hub.save_pools();
                if let Some(m) = got {
                    hub.io(Io::Click { set: m.set, id: m.id, name: format!("{} [{}]", m.title, m.version), how: None });
                }
            }
            Ok(Io::Scan) => (scan, manual) = (true, true),
            Ok(Io::Passed { md5, map, end }) => {
                let l = lib.lock();
                let file = l.by_md5(&md5).and_then(|m| l.osu_file(m.id, &m.md5)).unwrap_or_else(|| map.into());
                passed(hub.clone(), l.dir.clone(), md5, file, end);
            }
            Ok(Io::Click { set, id, name, how }) => {
                let (st, file, dir) = {
                    let mut l = lib.lock();
                    (l.check(set), l.archive(set).map(|p| p.to_owned()), l.dir.clone())
                };
                click(hub, dir, st, file, set, id, &name, how);
                if st == Status::Missing || st == Status::Downloaded || how.is_some() {
                    hub.state.lock().waiting.insert(set, name);
                }
                refresh(hub, lib);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => scan = lib.lock().changed(),
            Err(_) => return,
        }
        if scan {
            let (added, err) = {
                let mut l = lib.lock();
                (l.rescan(), l.error.clone())
            };
            refresh(hub, lib);
            if manual {
                match err {
                    Some(e) => hub.toast(e, Kind::Bad),
                    None if added > 0 => hub.toast(format!("New maps: {added}"), Kind::Info),
                    None => hub.toast("Scan finished. No new maps.", Kind::Info),
                }
            }
        }
    }
}
/// Finds the replay of the last play. After a fail osu! writes it only when the player presses F2, so we look longer.
fn passed(hub: Arc<Hub>, osu: std::path::PathBuf, md5: String, map: std::path::PathBuf, end: End) {
    thread::spawn(move || {
        let from = std::time::SystemTime::now() - Duration::from_secs(8);
        let mut why = "osu! did not write a replay file".to_owned();
        // The folder may hold thousands of files, so look at it less and less often.
        let plays = hub.state.lock().session.plays.len();
        for wait in [500; 12].into_iter().chain([3000; 6]).chain(std::iter::repeat_n(8000, if end == End::Fail { 15 } else { 4 })) {
            thread::sleep(Duration::from_millis(wait));
            if end == End::Fail && hub.state.lock().session.plays.len() != plays {
                return;
            }
            let new = [osu.join("Data").join("r"), osu.join("Replays")].iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).filter(|f| f.0 >= from && f.1.extension().is_some_and(|x| x == "osr") && crate::osr::peek(f.1.clone()).is_ok_and(|h| h.mode == 0 && h.md5 == md5)).max();
            let Some((_, f)) = new else { continue };
            // The file may still be growing. Then it fails to parse and we try again.
            match crate::review::last(f, map.clone()) {
                Ok(mut l) => {
                    hub.update(|s| {
                        if end == End::Fail {
                            // Keep the line that says where the play ended.
                            let was = s.last.as_ref().filter(|x| x.md5 == l.md5 && x.failed).map(|x| x.advice.clone());
                            (l.failed, l.advice) = (true, was.map_or(l.advice.clone(), |w| format!("{w} {}", l.advice)));
                        }
                        if let Some(a) = s.session.plays.iter_mut().rev().find(|a| a.md5 == l.md5 && a.end == end) {
                            a.causes = Some(l.causes);
                        }
                        // The player may have finished another map by now.
                        if s.last.as_ref().is_none_or(|x| x.md5 == l.md5) {
                            s.last = Some(l);
                        }
                    });
                    return;
                }
                Err(e) => why = format!("{e:#}"),
            }
        }
        if end != End::Fail {
            config::log(&format!("Last play has no replay, showing live data only: {why}"));
        }
    });
}
/// All maps on the cards.
fn cards(s: &mut State) -> impl Iterator<Item = &mut crate::recommend::Item> {
    let State { rec, found, old, .. } = s;
    rec.iter_mut().flat_map(|r| &mut r.items).chain(found.iter_mut().flat_map(|f| f.own.iter_mut().chain(&mut f.site))).chain(old.iter_mut().flat_map(|f| f.own.iter_mut().chain(&mut f.site)))
}
fn refresh(hub: &Hub, lib: &Mutex<Library>) {
    status(hub, lib);
    // Autoplay needs the map and its song. This reads files, so nobody waits for it.
    let ask: std::collections::HashSet<(i32, i32, String)> = cards(&mut hub.state.lock()).filter(|i| i.auto.is_none() && i.status != Status::Missing).map(|i| (i.set, i.id, i.md5.clone())).collect();
    for (set, id, md5) in ask {
        let from = lib.lock().source(set, id, &md5);
        if let Some(f) = from.and_then(|f| library::auto_file(f, id)) {
            hub.update(|s| cards(s).filter(|i| i.id == id && i.set == set && i.status != Status::Missing).for_each(|i| i.auto = Some(f.clone())));
        }
    }
}
fn status(hub: &Hub, lib: &Mutex<Library>) {
    let l = lib.lock();
    hub.update(|s| {
        let State { waiting, toasts, pools, .. } = &mut *s;
        waiting.retain(|set, name| {
            let there = l.status(*set) == Status::Installed;
            if there {
                toasts.push((format!("Map installed: {name}"), Kind::Ok));
            }
            !there
        });
        pools.have = pools.list.iter().flat_map(|p| &p.maps).map(|m| m.set).filter(|x| l.status(*x) == Status::Installed).collect();
        let waiting = s.waiting.clone();
        mark(cards(s), &l, &waiting);
    });
}
fn mark<'a>(items: impl Iterator<Item = &'a mut crate::recommend::Item>, l: &Library, waiting: &HashMap<i32, String>) {
    for i in items {
        let was = std::mem::replace(&mut i.status, l.status(i.set));
        if was != i.status {
            i.auto = None;
            if i.status == Status::Installed {
                i.file = l.osu_file(i.id, &i.md5);
            }
        }
        i.waiting = waiting.contains_key(&i.set) && i.status != Status::Installed;
    }
}
fn click(hub: &Hub, dir: std::path::PathBuf, st: Status, file: Option<std::path::PathBuf>, set: i32, id: i32, name: &str, how: Option<Get>) {
    match (st, how) {
        (Status::Installed, _) if !hub.cfg.slow_jump && hub.reads.load(std::sync::atomic::Ordering::Relaxed) => {
            hub.update(|s| s.menu = false);
            *hub.jump.lock() = Some((id, name.to_owned(), dir));
        }
        (Status::Installed, _) => match win::osu(&dir, Some(format!("osu://b/{id}"))) {
            Ok(()) => {
                hub.update(|s| s.menu = false);
                hub.toast(format!("Opening: {name}"), Kind::Ok);
            }
            Err(e) => hub.toast(format!("Could not open the map: {e}"), Kind::Bad),
        },
        (Status::InSongs, None) => hub.toast("Map downloaded. Press F5 in song select", Kind::Info),
        (Status::Downloaded, None) => {
            if let Some(f) = file {
                win::open(f);
            }
            hub.toast("Opening the .osz in osu!", Kind::Info);
        }
        (_, how) => {
            let sup = hub.state.lock().supporter;
            let direct = match how.unwrap_or(hub.cfg.get) {
                Get::Auto => sup,
                g => g == Get::Direct,
            };
            if direct {
                win::open(format!("osu://s/{set}"));
                hub.toast("Sent to osu!direct. Press F5 afterwards", Kind::Info);
            } else {
                win::open(format!("https://osu.ppy.sh/beatmapsets/{set}#osu/{id}"));
                hub.toast("Page opened in your browser. Install the map and press F5", Kind::Info);
            }
        }
    }
}

fn work_loop(hub: &Hub, lib: &Mutex<Library>, rx: &mpsc::Receiver<Work>) {
    let http = Http::new();
    let mut api = Api::new(http.clone(), Auth::load());
    let mut pp = PpCalc::new(config::data_dir().join("maps"), Some(http.clone()));
    let cache: Cache = config::load("top5.json");
    let mut top = cache.top;
    if !top.is_empty() {
        hub.update(|s| (s.analysis, s.scores, s.source) = (analyzer::analyze(&top), top.len(), "from saved data"));
    }
    let mut soon: Option<Instant> = None;
    loop {
        let wait = soon.map_or(Duration::from_secs(3600), |t| t.saturating_duration_since(Instant::now()));
        let mut list = match rx.recv_timeout(wait) {
            Ok(c) => vec![c],
            Err(mpsc::RecvTimeoutError::Timeout) => vec![Work::Analyze],
            Err(_) => return,
        };
        list.extend(rx.try_iter());
        let mut analyze = false;
        let mut query = None;
        for c in list {
            match c {
                Work::Analyze => analyze = true,
                Work::AnalyzeSoon => soon = Some(Instant::now() + Duration::from_secs(20)), // the website needs time
                Work::Rec(q) => query = Some(q),
            }
        }
        if soon.is_some_and(|t| t <= Instant::now()) {
            analyze = true;
        }
        if analyze {
            soon = None;
            hub.update(|s| s.loading = true);
            let player = hub.state.lock().player.clone();
            let (online, note) = collect(lib, &mut api, &mut pp, &mut top, player, &mut |u| hub.update(|s| {
                s.supporter |= u.supporter;
                (s.pp, s.rank, s.player) = (u.pp, u.rank, Some(u.name));
            }));
            config::save("top5.json", &Cache { online, top: top.clone() });
            let a = analyzer::analyze(&top);
            hub.update(|s| (s.loading, s.analysis, s.scores, s.note, s.source) = (false, a, top.len(), note, origin(online)));
        }
        if let Some(q) = query {
            let r = match analyzer::analyze(&top) {
                Some(a) => {
                    let form = {
                        let s = hub.state.lock();
                        form::check(&s.session.plays, &a)
                    };
                    let train = hub.state.lock().training.clone();
                    let (mut r, check) = recommend(&a, form.as_ref(), &top, lib, &http, &mut api, &mut pp, &q, &train);
                    // Plays may have been added while we were searching: change the live diary, not the copy.
                    if let Some((f, e)) = check {
                        let t = hub.update(|s| {
                            s.training.set_check(f, e, crate::training::today());
                            s.training.clone()
                        });
                        t.save();
                    }
                    mark(r.items.iter_mut(), &lib.lock(), &hub.state.lock().waiting);
                    r
                }
                None => Rec { query: Some(q), notes: vec!["At least 5 scores are needed. Sign in to osu! or play a few ranked maps.".into()], ..Default::default() },
            };
            hub.update(|s| (s.rec, s.rec_busy) = (Some(r), false));
        }
    }
}
fn find_loop(hub: &Arc<Hub>, lib: &Arc<Mutex<Library>>, rx: &mpsc::Receiver<Look>) {
    use crate::recommend::{Found, Key, own, price, site};
    let http = Http::new();
    let mut api = Api::new(http.clone(), Auth::load());
    let mut pp = PpCalc::new(config::data_dir().join("maps"), Some(http.clone()));
    let styles = crate::find::Styles::load();
    let genres = Arc::new(Mutex::new(crate::genre::load()));
    {
        let (hub, lib, styles, genres) = (hub.clone(), lib.clone(), styles.clone(), genres.clone());
        thread::spawn(move || refine(&hub, &lib, &styles, &genres));
    }
    let mut cur: Option<Found> = None;
    let mut cursor: Option<String> = None;
    let mut old: Vec<(Found, Option<String>)> = vec![];
    let mut left = 0;
    // Only if the player still waits for this very query.
    let show = |f: &Found| {
        let l = lib.lock();
        hub.update(|s| {
            if s.found.as_ref().is_some_and(|x| x.key == f.key) {
                let mut f = f.clone();
                mark(f.own.iter_mut().chain(&mut f.site), &l, &s.waiting);
                s.found = Some(f);
            }
        })
    };
    loop {
        let refine = cur.as_ref().is_some_and(|f| f.key.2 != 0) && (styles.left() > 0 || left > 0);
        let c = match rx.recv_timeout(Duration::from_secs(if refine { 3 } else { 3600 })) {
            // Old maps have their own thread, and only the last search is needed.
            Ok(c) => {
                let (mut last, all) = (None, std::iter::once(c).chain(rx.try_iter()));
                for c in all {
                    match c {
                        Look::Old(age, seed) => {
                            let (hub, lib) = (hub.clone(), lib.clone());
                            thread::spawn(move || old_maps(&hub, &lib, age, seed));
                        }
                        c => last = Some(c),
                    }
                }
                let Some(c) = last else { continue };
                c
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                left = styles.left();
                let top = config::load::<Cache>("top5.json").top;
                if let Some(f) = &mut cur {
                    (f.own, f.all) = own(&f.key, &top, &lib.lock(), &styles, &genres.lock());
                    price(&mut f.own, &top, lib, &mut pp);
                    show(f);
                }
                continue;
            }
            Err(_) => return,
        };
        let top = config::load::<Cache>("top5.json").top;
        match c {
            Look::Find(k) => {
                if let Some(i) = old.iter().position(|o| o.0.key == k && o.0.notes.is_empty()) {
                    let (mut f, c) = old.remove(i);
                    (f.own, f.all) = own(&k, &top, &lib.lock(), &styles, &genres.lock());
                    price(&mut f.own, &top, lib, &mut pp);
                    show(&f);
                    (cur, cursor) = (Some(f.clone()), c.clone());
                    old.push((f, c));
                    continue;
                }
                let mut f = Found { key: k.clone(), busy: true, ..Default::default() };
                (f.own, f.all) = own(&k, &top, &lib.lock(), &styles, &genres.lock());
                left = styles.left();
                show(&f);
                page(&k, &mut f, &mut cursor, None, &top, lib, &http, &mut api);
                show(&f);
                price(&mut f.own, &top, lib, &mut pp);
                price(&mut f.site, &top, lib, &mut pp);
                show(&f);
                old.push((f.clone(), cursor.clone()));
                let extra = old.len().saturating_sub(20);
                old.drain(..extra);
                cur = Some(f);
            }
            Look::More => {
                let Some(f) = &mut cur else { continue };
                let (k, c): (Key, _) = (f.key.clone(), cursor.take());
                page(&k, f, &mut cursor, c.as_deref(), &top, lib, &http, &mut api);
                price(&mut f.site, &top, lib, &mut pp);
                show(f);
            }
            Look::Old(..) => {}
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn page(k: &Key, f: &mut Found, cursor: &mut Option<String>, from: Option<&str>, top: &[Score], lib: &Mutex<Library>, http: &Http, api: &mut Api) {
        let seen = f.own.iter().chain(&f.site).map(|i| i.set).collect();
        f.notes.clear();
        match site(k, top, lib, http, api, &seen, from) {
            Ok((l, next)) => {
                f.site.extend(l);
                *cursor = next;
            }
            Err(e) => {
                f.notes.push(format!("osu! website is unavailable: {e}"));
                *cursor = from.map(str::to_owned);
            }
        }
        if !api.logged_in() {
            f.notes.push("Sign in to osu! in the launcher to search all maps on the website.".into());
        }
        (f.busy, f.more) = (false, cursor.is_some());
    }
}
/// Random maps for the Nostalgia tab: installed ones at once, then those the website remembers.
fn old_maps(hub: &Hub, lib: &Mutex<Library>, age: usize, seed: u64) {
    use crate::{nostalgia, recommend::{Item, price}};
    let http = Http::new();
    let mut pp = PpCalc::new(config::data_dir().join("maps"), Some(http.clone()));
    let top = config::load::<Cache>("top5.json").top;
    let now = nostalgia::now();
    // The player may have asked for other maps in the meantime.
    let put = |f: &dyn Fn(&mut Old)| hub.update(|s| s.old.as_mut().filter(|o| o.key == (age, seed)).map(f).is_some());
    let (all, mut own) = {
        let l = lib.lock();
        let list = nostalgia::old(nostalgia::local(&l), age, now, seed);
        let own: Vec<Item> = list.iter().take(12).filter_map(|p| l.db.maps.iter().find(|m| m.id == p.id).map(|m| Item { note: p.about(now), ..Item::own(m) })).collect();
        (list.len(), own)
    };
    price(&mut own, &top, lib, &mut pp);
    let mut api = Api::new(http, Auth::load());
    let more = api.logged_in();
    if !put(&|o| (o.all, o.own, o.busy) = (all, own.clone(), more)) || !more {
        return;
    }
    let r = nostalgia::Online::load().away(&mut api, age, seed, 6, |set| lib.lock().status(set) == Status::Installed);
    let (mut site, note) = match r {
        Ok(l) => (l.iter().filter_map(|(s, p)| Some(Item { note: p.about(now), ..Item::web(s, s.diffs.first()?) })).collect::<Vec<_>>(), None),
        Err(e) => (vec![], Some(format!("osu! website is unavailable: {e}"))),
    };
    mark(site.iter_mut(), &lib.lock(), &hub.state.lock().waiting);
    price(&mut site, &top, lib, &mut pp);
    put(&|o| (o.site, o.note, o.busy) = (site.clone(), note.clone(), false));
}
fn refine(hub: &Hub, lib: &Mutex<Library>, styles: &crate::find::Styles, genres: &Mutex<HashMap<i32, u8>>) {
    let calm = || while hub.state.lock().tick.play {
        thread::sleep(Duration::from_millis(500));
    };
    let mut api = Api::new(Http::new(), Auth::load());
    let mut seen = 0;
    loop {
        thread::sleep(Duration::from_secs(5));
        let (n, maps, sets): (usize, Vec<_>, HashMap<i32, i32>) = {
            let l = lib.lock();
            if l.db.maps.len() == seen {
                continue;
            }
            (l.db.maps.len(), l.db.maps.iter().filter(|m| m.id > 0).map(|m| (m.md5.to_string(), l.songs.join(&*m.folder).join(&*m.file))).collect(), l.db.maps.iter().filter(|m| m.id > 0 && m.set > 0).map(|m| (m.set, m.id)).collect())
        };
        seen = n;
        if api.logged_in() {
            let mut ask: Vec<(i32, i32)> = {
                let g = genres.lock();
                sets.into_iter().filter(|s| !g.contains_key(&s.0)).collect()
            };
            while !ask.is_empty() {
                calm();
                match crate::genre::fetch(&mut api, &ask) {
                    Ok(l) => {
                        ask.drain(..l.len());
                        let mut g = genres.lock();
                        g.extend(l);
                        crate::genre::save(&g);
                    }
                    Err(_) => break,
                }
                thread::sleep(Duration::from_millis(1500));
            }
        }
        styles.fill(maps, || (), calm);
    }
}
/// Where the plays came from, for the pages.
pub fn origin(online: bool) -> &'static str {
    if online { "from your top plays online" } else { "from local scores" }
}
/// Reads the best plays: from the website, or without sign-in from the local scores. `found` gets the account.
pub fn collect(lib: &Mutex<Library>, api: &mut Api, pp: &mut PpCalc, top: &mut Vec<Score>, player: Option<String>, found: &mut dyn FnMut(crate::api::User)) -> (bool, Option<String>) {
    let mut note = None;
    if api.logged_in() {
        let r = api.me().and_then(|u| Ok((api.best(u.id)?, u)));
        match r {
            Ok((mut l, u)) => {
                found(u);
                for s in &mut l {
                    let local = lib.lock().osu_file(s.id, &s.md5);
                    s.calc = pp.calc(&Ask { id: s.id, md5: &s.md5, local, mods: s.mods, lazer: s.lazer, acc: s.acc, play: Some(s.hit()) }, true);
                }
                let off = drift(&l);
                *top = l;
                return (true, off.filter(|x| x.abs() >= 0.03).map(|x| format!("The website gives {:.0}% {} pp than the HUD. osu! may have changed its formula: look for an update.", x.abs() * 100., if x > 0. { "more" } else { "less" })));
            }
            Err(e) => note = Some(format!("osu!api: {e}")),
        }
        if !top.is_empty() {
            return (true, note);
        }
    }
    *top = local_top(lib, pp, player);
    (false, note)
}
/// How far website pp is from ours: median over the best scores. Catches a change of the formula.
fn drift(l: &[Score]) -> Option<f32> {
    let v: Vec<f32> = l.iter().filter(|s| s.pp > 20.).filter_map(|s| Some(s.pp / s.calc?.pp - 1.)).filter(|x| x.is_finite()).collect();
    let n = v.len();
    let m = analyzer::median(v);
    if n >= 10 {
        config::log(&format!("pp check: {n} scores, the website differs by {:+.1}%", m * 100.));
    }
    (n >= 10).then_some(m)
}
fn local_top(lib: &Mutex<Library>, pp: &mut PpCalc, player: Option<String>) -> Vec<Score> {
    let l = lib.lock();
    let player = player.or_else(|| Some(l.db.player.clone()).filter(|p| !p.is_empty()));
    let mut list: Vec<(f32, Score, std::path::PathBuf)> = l
        .local_scores(player.as_deref())
        .iter()
        .filter_map(|s| {
            let m = l.by_md5(&s.md5).filter(|m| matches!(m.status, 4 | 5))?;
            let n = (s.n300 as f32 + s.n100 as f32 + s.n50 as f32 + s.misses as f32).max(1.);
            let acc = 100. * (s.n300 as f32 * 300. + s.n100 as f32 * 100. + s.n50 as f32 * 50.) / (n * 300.);
            let class = mods::Class::of(s.mods).unwrap_or(mods::Class::NM);
            let stars = Some(m.stars[class as usize]).filter(|x| *x > 0.).unwrap_or(m.stars[0]);
            let guess = stars.powf(2.6) * (acc / 100.).powi(14) * 0.97f32.powi(s.misses as i32);
            let score = Score { id: m.id, set: m.set, md5: m.md5.to_string(), title: m.title.to_string(), version: m.version.to_string(), mods: s.mods, lazer: false, acc, pp: 0., combo: s.combo as u32, misses: s.misses as u32, hits: [s.n300, s.n100, s.n50, s.misses].map(|x| x as u32), score: s.score, stars, ar: m.ar, od: m.od, bpm: m.bpm, length: m.length, calc: None };
            Some((guess, score, l.osu_file(m.id, &m.md5)?))
        })
        .collect();
    drop(l);
    list.sort_by(|a, b| b.0.total_cmp(&a.0));
    list.truncate(350);
    let mut out: Vec<Score> = vec![];
    for (_, mut s, file) in list {
        s.calc = pp.calc(&Ask { id: s.id, md5: &s.md5, local: Some(file), mods: s.mods, lazer: false, acc: s.acc, play: Some(s.hit()) }, false);
        let Some(c) = s.calc else { continue };
        s.pp = c.pp;
        match out.iter_mut().find(|o| o.md5 == s.md5) {
            Some(o) if o.pp < s.pp => *o = s,
            Some(_) => {}
            None => out.push(s),
        }
    }
    out.sort_by(|a, b| b.pp.total_cmp(&a.pp));
    out.truncate(100);
    out
}
