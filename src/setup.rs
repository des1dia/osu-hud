//! Settings page of the launcher and the background map scan.
use crate::{
    api::{Api, Http, REDIRECT, User},
    config::{self, Auth, Config, Get, Mode},
    library::{self, Library, Status},
    osr::{self, Head},
    theme::*,
    ui::seg,
    web::{Diff, Set},
    win,
};
use eframe::egui::{self, RichText};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

type LoginResult = (anyhow::Result<User>, Auth);
pub struct Setup {
    pub cfg: Config,
    pub auth: Auth,
    secret: String,
    form: bool,
    pub lib: Option<Local>,
    pub fresh: bool,
    pub replays: Option<Vec<Rep>>,
    pub years: Vec<Year>,
    scan: Option<mpsc::Receiver<Msg>>,
    login: Option<(mpsc::Receiver<LoginResult>, Arc<AtomicBool>)>,
    pub error: Option<String>,
    recording: bool,
    pub running: bool,
    pub status: Option<(bool, String)>,
    pub update: crate::update::Updater,
    pub again: bool,
    polled: Option<Instant>,
    /// When we counted the shared replays, and how many there were.
    shared: (Option<Instant>, usize),
    /// OBS is open, and the player has not read how to record.
    obs: bool,
}

#[derive(Default)]
pub struct Local {
    pub dir: PathBuf,
    /// The player of this osu!.
    pub player: String,
    pub maps: usize,
    pub error: Option<String>,
    pub supporter: bool,
    pub sets: std::sync::Arc<Vec<LocalSet>>,
    pub status: HashMap<i32, (Status, Option<PathBuf>)>,
    /// Sets that are not installed, but whose archive has the map and the song.
    pub full: std::collections::HashSet<i32>,
}
pub struct LocalSet {
    pub set: Set,
    pub file: PathBuf,
    pub unplayed: bool,
    pub past: Option<crate::nostalgia::Past>,
}
pub struct Rep {
    pub head: Head,
    pub title: String,
    pub version: String,
    pub search: String,
    pub set: i32,
    pub stars: f32,
    pub file: Option<PathBuf>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Year {
    pub year: i32,
    pub count: u32,
    pub acc: f32,
    pub stars: f32,
    /// Stars and pp of the two best plays.
    pub hard: Option<(f32, Play)>,
    pub best: Option<(f32, Play)>,
}
/// One play of a year, to find it again.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Play {
    pub set: i32,
    pub id: i32,
    pub md5: String,
    pub score: u32,
    pub title: String,
    /// The difficulty and the mods.
    pub version: String,
}
impl Play {
    fn new(m: &crate::osudb::Map, s: &crate::osudb::LocalScore) -> Self {
        let n = crate::mods::name(s.mods);
        Self { set: m.set, id: m.id, md5: m.md5.to_string(), score: s.score, title: m.title.to_string(), version: format!("{}{}", m.version, if n.is_empty() { n } else { format!(" +{n}") }) }
    }
}
pub fn year(unix: i64) -> i32 {
    let mut y = 1970 + (unix / 31_556_952) as i32;
    let start = |y: i32| crate::web::days(&format!("{y:04}-01-01")).unwrap_or(0.) as i64 * 86400;
    while start(y) > unix {
        y -= 1;
    }
    while start(y + 1) <= unix {
        y += 1;
    }
    y
}
fn years(l: &Library, mut send: impl FnMut(Vec<Year>)) {
    use crate::{
        mods::Class,
        pp::{Ask, Hit, PpCalc},
    };
    let mut by: std::collections::BTreeMap<i32, Vec<crate::osudb::LocalScore>> = Default::default();
    // osu! did not exist before 2007: such dates are junk.
    for s in l.my_scores(None).into_iter().filter(|s| s.date > 1_167_600_000 && s.mods & crate::mods::HELP == 0) {
        by.entry(year(s.date)).or_default().push(s);
    }
    let map = |s: &crate::osudb::LocalScore| l.by_md5(&s.md5).map(|m| (m, m.stars[Class::of(s.mods).unwrap_or(Class::NM) as usize]));
    let mut out: Vec<Year> = by
        .iter()
        .rev()
        .map(|(y, v)| {
            let st: Vec<f32> = v.iter().filter_map(|s| map(s).map(|m| m.1)).filter(|s| *s > 0.).collect();
            let clean = v.iter().filter(|s| s.mods & 1 == 0).filter_map(|s| map(s).map(|m| (m.1, m.0, s))).filter(|m| m.0 > 0.).max_by(|a, b| a.0.total_cmp(&b.0)).map(|(n, m, s)| (n, Play::new(m, s)));
            let acc = v.iter().map(|s| osr::accuracy([s.n300 as u32, s.n100 as u32, s.n50 as u32, s.misses as u32])).sum::<f32>() / v.len() as f32;
            Year { year: *y, count: v.len() as u32, acc, stars: st.iter().sum::<f32>() / st.len().max(1) as f32, hard: clean, best: None }
        })
        .collect();
    send(out.clone());
    // Only for likely best scores: counting all of them would take minutes.
    let mut calc = PpCalc::new(config::data_dir().join("maps"), None);
    for y in &mut out {
        let mut top: Vec<(f32, &crate::osudb::LocalScore)> = by[&y.year]
            .iter()
            .filter_map(|s| {
                let (m, st) = map(s).filter(|m| matches!(m.0.status, 4 | 5))?;
                let acc = osr::accuracy([s.n300 as u32, s.n100 as u32, s.n50 as u32, s.misses as u32]) / 100.;
                let notes = (m.circles + m.sliders).max(1) as f32;
                Some((st.powf(2.6) * acc.powi(5) * (s.combo as f32 / notes).min(1.).powf(0.7) * 0.97f32.powi(s.misses as i32), s))
            })
            .collect();
        top.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, s) in top.into_iter().take(12) {
            let Some(m) = l.by_md5(&s.md5) else { continue };
            let hits = [s.n300 as u32, s.n100 as u32, s.n50 as u32, s.misses as u32];
            let ask = Ask { id: m.id, md5: &m.md5, local: l.osu_file(m.id, &m.md5), mods: s.mods, lazer: false, acc: osr::accuracy(hits), play: Some(Hit { combo: s.combo as u32, hits, misses: hits[3], score: s.score }) };
            if let Some(p) = calc.calc(&ask, false).map(|c| c.pp).filter(|p| y.best.as_ref().is_none_or(|b| *p > b.0)) {
                y.best = Some((p, Play::new(m, s)));
            }
        }
    }
    send(out);
}
enum Msg {
    Years(Vec<Year>),
    Local(Local),
    Replays(Vec<Rep>),
}
fn local(l: &Library) -> Local {
    let past: HashMap<i32, crate::nostalgia::Past> = crate::nostalgia::local(l).into_iter().map(|p| (p.set, p)).collect();
    let mut by: HashMap<&str, LocalSet> = HashMap::new();
    for m in l.db.maps.iter().filter(|m| m.id > 0 && m.stars[0] > 0. && l.status(m.set) == Status::Installed) {
        add(by.entry(&m.folder), m, l.songs.join(&*m.folder).join(&*m.file), &past);
    }
    let mut sets: Vec<LocalSet> = by.into_values().collect();
    sets.iter_mut().for_each(|s| s.set.diffs.sort_by(|a, b| a.stars.total_cmp(&b.stars)));
    sets.sort_by_key(|s| std::cmp::Reverse(s.set.id));
    Local { dir: l.dir.clone(), player: l.db.player.clone(), maps: l.db.maps.len(), error: l.error.clone(), supporter: l.db.supporter, sets: sets.into(), status: l.known(), full: l.full() }
}
/// The set in this folder, read from its files: osu! has not told about it yet.
pub fn from_folder(dir: &Path) -> Option<LocalSet> {
    let name = dir.file_name()?.to_string_lossy().into_owned();
    let maps = crate::osudb::folder(dir, &name, library::set_id(&name).unwrap_or(0), &|_| false).0;
    let mut by: HashMap<&str, LocalSet> = HashMap::new();
    for m in &maps {
        add(by.entry(""), m, dir.join(&*m.file), &HashMap::new());
    }
    let mut s = by.remove("")?;
    s.set.diffs.sort_by(|a, b| a.stars.total_cmp(&b.stars));
    Some(s)
}
fn add(e: std::collections::hash_map::Entry<&str, LocalSet>, m: &crate::osudb::Map, file: PathBuf, past: &HashMap<i32, crate::nostalgia::Past>) {
    let e = e.or_insert_with(|| {
        let status = match m.status {
            4 => "ranked",
            5 => "approved",
            6 => "qualified",
            7 => "loved",
            _ => "",
        };
        LocalSet { set: Set { id: m.set, title: m.title.to_string(), artist: m.artist.to_string(), creator: m.creator.to_string(), status: status.into(), genre: m.genre, hay: format!("{} {} {} {}", m.title, m.artist, m.creator, m.tags).to_lowercase(), ..Default::default() }, file: file.clone(), unplayed: true, past: past.get(&m.set).copied() }
    });
    e.unplayed &= m.unplayed;
    e.set.diffs.push(Diff { id: m.id, version: m.version.to_string(), stars: m.stars[0], ar: m.ar, od: m.od, cs: m.cs, hp: m.hp, bpm: m.bpm, length: m.length, md5: m.md5.to_string(), circles: m.circles as u32, sliders: m.sliders as u32, file: Some(file), ..Default::default() });
}
/// Replays downloaded from the website. The game folder is left alone.
pub fn own_replays() -> PathBuf {
    config::data_dir().join("replays")
}
fn replay_dirs(osu: &Path) -> [PathBuf; 4] {
    [osu.join("Replays"), osu.join("Data").join("r"), own_replays(), crate::share::received()]
}
fn replays(l: &Library, seen: &mut HashMap<PathBuf, Option<Head>>) -> Vec<Rep> {
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = replay_dirs(&l.dir)
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("osr")))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by(|a, b| b.cmp(a));
    files.truncate(20_000);
    let mut out: Vec<Rep> = files
        .into_iter()
        .filter_map(|(_, p)| {
            let h = seen.entry(p.clone()).or_insert_with(|| osr::peek(p).ok().filter(|h| h.mode == 0).map(|h| Head { life: vec![], ..h })).clone()?;
            Some(rep(l, h))
        })
        .collect();
    // One play can be in several folders.
    // Keep the copy from Replays: it shows that the replay is saved.
    out.sort_by_key(|r| (std::cmp::Reverse(r.head.date), !r.head.path.starts_with(l.dir.join("Replays"))));
    let mut keys = std::collections::HashSet::new();
    out.retain(|r| keys.insert((r.head.md5.clone(), r.head.player.clone(), r.head.score)));
    out
}
fn rep(l: &Library, h: Head) -> Rep {
    let m = l.by_md5(&h.md5);
    let file = m.and_then(|m| l.osu_file(m.id, &m.md5)).filter(|_| m.is_some_and(|m| l.status(m.set) == Status::Installed || m.set <= 0));
    let (title, version) = m.map_or(("Map is not installed".to_owned(), String::new()), |m| (m.title.to_string(), m.version.to_string()));
    let stars = m.map_or(0., |m| m.stars[crate::mods::Class::of(h.mods).unwrap_or(crate::mods::Class::NM) as usize]);
    Rep { search: format!("{title} {version} {}", h.player).to_lowercase(), title, version, set: m.map_or(0, |m| m.set), stars, file, head: h }
}

fn vk(k: egui::Key) -> Option<(u8, String)> {
    use egui::Key::*;
    let n = k.name();
    let b = n.as_bytes();
    let code = match k {
        Tab => 9,
        Space => 32,
        Insert => 45,
        Home => 36,
        End => 35,
        PageUp => 33,
        PageDown => 34,
        Backtick => 192,
        _ if b.len() == 1 && b[0].is_ascii_alphanumeric() => b[0],
        _ => match n.strip_prefix('F').and_then(|x| x.parse::<u8>().ok()) {
            Some(f @ 1..=12) => 111 + f,
            _ => return None,
        },
    };
    Some((code, if code == 192 { "`".into() } else { n.into() }))
}

/// The launcher is in the tray: the player is probably in a map, so nothing works in the background.
static REST: AtomicBool = AtomicBool::new(false);
pub fn resting(on: bool) {
    REST.store(on, Ordering::Relaxed);
}
pub fn is_resting() -> bool {
    REST.load(Ordering::Relaxed)
}
/// Waits while the launcher is in the tray.
pub fn rest() {
    while is_resting() {
        std::thread::sleep(Duration::from_millis(400));
    }
}
impl Setup {
    pub fn store(&self) {
        config::save("config.json", &self.cfg);
    }
    pub fn new(ctx: &egui::Context) -> Self {
        let mut s = Self { cfg: config::load("config.json"), auth: Auth::load(), secret: String::new(), form: false, lib: None, fresh: false, replays: None, years: vec![], scan: None, login: None, error: None, recording: false, running: false, status: None, polled: None, update: Default::default(), again: false, shared: (None, 0), obs: false };
        s.scan(ctx);
        s
    }
    fn scan(&mut self, ctx: &egui::Context) {
        let Some(d) = self.cfg.osu_dir.clone().or_else(library::detect_dir) else { return };
        let ((tx, rx), ctx) = (mpsc::channel(), ctx.clone());
        std::thread::spawn(move || {
            let mut l = Library::open(d, config::downloads_dir());
            let mut seen = HashMap::new();
            let (mut scores, mut first, mut names) = (None, true, vec![]);
            let stamp = |l: &Library| replay_dirs(&l.dir).map(|d| std::fs::metadata(d).and_then(|m| m.modified()).ok());
            loop {
                if tx.send(Msg::Local(local(&l))).is_err() {
                    return;
                }
                ctx.request_repaint();
                loop {
                    let s = stamp(&l);
                    if tx.send(Msg::Replays(replays(&l, &mut seen))).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                    let db = std::fs::metadata(l.dir.join("scores.db")).and_then(|m| m.modified()).ok();
                    let who = crate::home::names();
                    if db != scores || who != names || first {
                        (scores, first, names) = (db, false, who);
                        years(&l, |y| {
                            let _ = tx.send(Msg::Years(y));
                            ctx.request_repaint();
                        });
                    }
                    // A scan that finds nothing new changes nothing: the lists are long.
                    let mut new = false;
                    while !new && s == stamp(&l) && names == crate::home::names() {
                        std::thread::sleep(Duration::from_secs(if l.waits() { 1 } else { 2 }));
                        rest();
                        if l.changed() {
                            let v = l.version;
                            l.rescan();
                            new = l.version != v;
                        }
                    }
                    if new {
                        break;
                    }
                }
            }
        });
        (self.scan, self.lib) = (Some(rx), None);
    }
    pub fn renew(&mut self, ctx: &egui::Context) {
        if self.login.is_none() {
            self.sign_in(ctx);
        }
    }
    pub fn signing(&self) -> bool {
        self.login.is_some()
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        for m in self.scan.iter().flat_map(|r| r.try_iter()) {
            match m {
                Msg::Local(l) => (self.lib, self.fresh) = (Some(l), true),
                Msg::Years(y) => self.years = y,
                Msg::Replays(r) => self.replays = Some(r),
            }
        }
        if let Some((r, auth)) = self.login.as_ref().and_then(|r| r.0.try_recv().ok()) {
            self.login = None;
            self.auth = auth;
            match r {
                Ok(u) => {
                    (self.cfg.user, self.form, self.error) = (Some(format!("{}{}", u.name, if u.supporter { ", supporter" } else { "" })), false, None);
                    self.secret.clear();
                    self.store();
                }
                Err(e) => self.error = Some(e.to_string()),
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if self.polled.is_none_or(|t| t.elapsed() > Duration::from_millis(900)) {
            self.polled = Some(Instant::now());
            self.running = win::overlay_running();
            self.obs = !self.cfg.obs_told && win::recorder();
            self.status = Some(config::load::<(bool, String)>("status.json")).filter(|s| self.running && !s.1.is_empty());
        }
        ctx.request_repaint_after(Duration::from_secs(1));
    }
    pub fn collections(&mut self) {
        if let Err(e) = crate::collections::flush() {
            self.error = Some(format!("Collections were not saved: {e:#}"));
        }
    }
    pub fn overlay(&mut self) -> bool {
        self.store();
        self.collections();
        win::stop_overlay();
        let _ = std::fs::remove_file(config::data_dir().join("status.json"));
        self.polled = None;
        match std::env::current_exe().and_then(|e| std::process::Command::new(e).arg("--overlay").spawn()) {
            Ok(_) => true,
            Err(e) => {
                self.error = Some(e.to_string());
                false
            }
        }
    }
    fn sign_in(&mut self, ctx: &egui::Context) {
        if !self.secret.trim().is_empty() {
            self.auth.client_secret = self.secret.trim().into();
        }
        let ((tx, rx), ctx, auth) = (mpsc::channel(), ctx.clone(), self.auth.clone());
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        std::thread::spawn(move || {
            let mut api = Api::new(Http::new(), auth);
            let r = api.login(|| s.load(Ordering::Relaxed));
            let _ = tx.send((r, api.auth));
            ctx.request_repaint();
        });
        (self.login, self.error) = (Some((rx, stop)), None);
    }
}

fn section(ui: &mut egui::Ui, t: &str) {
    ui.add_space(12.);
    ui.label(RichText::new(t).font(bold(16.)));
    ui.add_space(2.);
}
/// One setting: the name on the left, the control on the right, a short note under it.
fn row(ui: &mut egui::Ui, name: &str, hint: &str, f: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(c::panel()).corner_radius(8.).inner_margin(egui::Margin::symmetric(14, 9)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(170., 30.), egui::Sense::hover());
            ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(14.5), c::text());
            ui.vertical(|ui| {
                f(ui);
                if !hint.is_empty() {
                    dim(ui, hint);
                }
            });
        });
    });
}
fn mark(ui: &mut egui::Ui, ok: bool, t: impl Into<String>) {
    ui.label(RichText::new(t).color(if ok { c::green() } else { c::red() }));
}
/// Which source of OBS shows osu! together with the HUD.
fn obs_help(m: Mode) -> &'static str {
    match m {
        Mode::Inject => "Add a Game Capture source and turn on “Capture third-party overlays (such as steam)”. In true fullscreen, Display Capture and Window Capture can freeze.",
        Mode::Desktop => "Add a Display Capture source. Game Capture shows osu! without the HUD.",
    }
}
fn dim(ui: &mut egui::Ui, t: &str) {
    ui.label(RichText::new(t).color(c::dim()));
}
pub fn pick_replay() -> Option<PathBuf> {
    #[cfg(windows)]
    return rfd::FileDialog::new().add_filter("osu! replay", &["osr"]).pick_file();
    #[cfg(not(windows))]
    None
}
fn pick() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        rfd::FileDialog::new().set_title("osu! folder").pick_folder()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

impl Setup {
    pub fn page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.record(&ctx);
        crate::theme::finger(egui::ScrollArea::vertical()).id_salt("settings").auto_shrink(false).show(ui, |ui| {
            ui.set_max_width((ui.available_width() - 10.).min(760.));
            ui.spacing_mut().interact_size.y = 30.;
            ui.label(RichText::new("Settings").font(bold(25.)));
            if self.running {
                dim(ui, "The overlay takes new settings after a restart.");
            }
            section(ui, "osu!");
            row(ui, "Folder", "", |ui| self.folder_ui(ui));
            row(ui, "Account", "", |ui| self.login_ui(ui, &ctx));
            section(ui, "Overlay");
            row(ui, "My osu! runs in", "", |ui| self.mode_ui(ui));
            row(ui, "Shortcut", "", |ui| self.key_ui(ui));
            row(ui, "Start with osu!", "", |ui| self.start_ui(ui));
            row(ui, "When osu! closes", "", |ui| {
                if seg(ui, &mut self.cfg.quit_after, &[(false, "Open the launcher"), (true, "Close the HUD")]) {
                    self.store();
                }
            });
            section(ui, "Maps");
            row(ui, "Download with", "Auto: osu!direct for supporters, the browser for everyone else.", |ui| {
                if seg(ui, &mut self.cfg.get, &[(Get::Auto, "Auto"), (Get::Browser, "Browser"), (Get::Direct, "osu!direct")]) {
                    self.store();
                }
            });
            row(ui, "Open a map in osu!", if self.cfg.slow_jump { "osu! opens the map itself. Slower." } else { "The HUD types the map number into the song select search and clears it. It never types while you play." }, |ui| {
                if seg(ui, &mut self.cfg.slow_jump, &[(false, "Instantly"), (true, "With a link")]) {
                    self.store();
                }
            });
            section(ui, "Replays for friends");
            let about = if crate::cloud::on() {
                format!("Encrypted copies wait for your friends on a server of this project at Cloudflare, {} days. If it does not answer, the replay goes from HUD to HUD through a relay of iroh. Friends do not see your IP address, Cloudflare and the relay do.", crate::share::DAYS)
            } else {
                format!("Friends download them while the HUD runs, up to {} days. The data goes through a relay of iroh, encrypted: friends do not see your IP address, the relay does.", crate::share::DAYS)
            };
            row(ui, "Shared now", &about, |ui| {
                // Not on every frame: this looks at the disk.
                if self.shared.0.is_none_or(|t| t.elapsed().as_secs() > 2) {
                    self.shared = (Some(std::time::Instant::now()), crate::share::count());
                }
                ui.horizontal(|ui| {
                    ui.label(if self.shared.1 == 0 { "Nothing".to_owned() } else { self.shared.1.to_string() });
                    if self.shared.1 > 0 && ui.button("Stop sharing").clicked() {
                        crate::share::stop_all();
                        self.shared.0 = None;
                    }
                });
            });
            section(ui, "Look");
            row(ui, "Theme", "", picker);
            row(ui, "Launcher size", "", |ui| {
                if seg(ui, &mut self.cfg.size, &[(0.9, "90%"), (1., "100%"), (1.1, "110%"), (1.25, "125%")]) {
                    ctx.set_zoom_factor(self.cfg.size);
                    self.store();
                }
            });
            section(ui, "Program");
            row(ui, "Version", "", |ui| self.version_ui(ui));
            if crate::update::repo().is_some() {
                row(ui, "New versions", "", |ui| {
                    if seg(ui, &mut self.cfg.news, &[(true, "Show a window"), (false, "Only the Update button")]) {
                        self.store();
                    }
                });
            }
            row(ui, "Close button", "In the tray the launcher stays ready for Trainer and Autoplay from the overlay. Play hides it there too, unless you choose Close.", |ui| {
                if seg(ui, &mut self.cfg.close, &[(config::Close::Ask, "Ask"), (config::Close::Tray, "Hide in tray"), (config::Close::Exit, "Close")]) {
                    self.store();
                }
            });
            row(ui, "Chat messages", "A private message in the osu! chat shows a card on the desktop, whether the launcher is open, minimized or in the tray. While osu! is on the screen there is no card: the game shows messages itself. A click opens the chat.", |ui| {
                if seg(ui, &mut self.cfg.pings, &[(true, "Notify"), (false, "Off")]) {
                    self.store();
                }
            });
            row(ui, "First setup", "", |ui| {
                if ui.button("Run again").clicked() {
                    self.again = true;
                }
            });
            ui.add_space(16.);
        });
    }
}
impl Setup {
    fn version_ui(&mut self, ui: &mut egui::Ui) {
        use crate::update::{State, VERSION, repo};
        let Some(repo) = repo() else {
            ui.label(VERSION);
            return;
        };
        let (ctx, mut look, mut load) = (ui.ctx().clone(), false, false);
        ui.horizontal(|ui| {
            ui.label(VERSION);
            match &self.update.state {
                State::Unknown => look = ui.button("Check for updates").clicked(),
                State::Checking => _ = ui.label(RichText::new("Checking…").color(c::dim())),
                State::Latest => {
                    ui.label(RichText::new("This is the latest version").color(c::green()));
                    look = ui.button("Check again").clicked();
                }
                State::Found(n) => {
                    load = crate::ui::main_button(ui, &format!("Update to {}", n.version), true);
                    if !n.page.is_empty() && ui.button("What is new").clicked() {
                        win::open(&n.page);
                    }
                }
                State::Loading(..) | State::Ready(..) => {
                    let k = self.update.button().and_then(|b| b.1).unwrap_or(0.);
                    ui.label(RichText::new(format!("Downloading… {:.0}%", k * 100.)).color(c::dim()));
                }
            }
            if ui.link("GitHub").clicked() {
                win::open(format!("https://github.com/{repo}"));
            }
        });
        if let Some(e) = &self.update.error {
            ui.label(RichText::new(e).color(c::red()));
        }
        let wake = move || ctx.request_repaint();
        if look {
            self.update.check(wake);
        } else if load {
            self.update.download(wake);
        }
    }
    fn record(&mut self, ctx: &egui::Context) {
        if self.recording {
            let hit = ctx.input_mut(|i| {
                let e = i.events.iter().find_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => vk(*key).map(|k| (k, *modifiers)),
                    _ => None,
                });
                i.events.clear();
                e
            });
            if let Some(((code, key), m)) = hit {
                self.recording = false;
                self.cfg.hotkey = config::Hotkey { ctrl: m.ctrl, shift: m.shift, alt: m.alt, vk: code, key };
                self.store();
            }
        }
    }
    pub fn wizard(&mut self, ui: &mut egui::Ui, step: &mut u8) -> bool {
        let ctx = ui.ctx().clone();
        self.record(&ctx);
        let r = ui.max_rect();
        let w = 560f32.min(r.width() - 60.);
        let area = egui::Rect::from_min_size(egui::pos2(r.center().x - w / 2., r.min.y + (r.height() * 0.1).min(70.)), egui::vec2(w, r.height() - 60.));
        let mut done = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.spacing_mut().interact_size.y = 32.;
            let (d, _) = ui.allocate_exact_size(egui::vec2(w, 14.), egui::Sense::hover());
            for i in 0..3u8 {
                let b = egui::Rect::from_min_size(d.min + egui::vec2(i as f32 * (w / 3.), 4.), egui::vec2(w / 3. - 8., 5.));
                ui.painter().rect_filled(b, 2.5, if i <= *step { c::accent() } else { c::raise() });
            }
            ui.add_space(18.);
            let (title, text) = [
                ("Where is osu!?", "The HUD reads your maps, scores and replays from this folder."),
                ("Sign in to osu!", "You can also do it later in Settings."),
                ("How do you play?", "Pick what matches your osu! settings."),
            ][*step as usize];
            ui.label(RichText::new(title).font(bold(28.)));
            ui.add_space(4.);
            ui.label(RichText::new(text).color(c::dim()).size(15.));
            ui.add_space(20.);
            crate::theme::finger(egui::ScrollArea::vertical()).max_height(area.height() - 240.).auto_shrink([false, true]).show(ui, |ui| match *step {
                0 => self.folder_ui(ui),
                1 => self.login_ui(ui, &ctx),
                _ => {
                    self.mode_ui(ui);
                    ui.add_space(14.);
                    ui.label(RichText::new("Open the overlay with").font(bold(16.)));
                    self.key_ui(ui);
                    ui.add_space(14.);
                    ui.label(RichText::new("Start with osu!").font(bold(16.)));
                    self.start_ui(ui);
                }
            });
            if let Some(e) = &self.error {
                ui.label(RichText::new(e).color(c::red()));
            }
            ui.add_space(22.);
            ui.horizontal(|ui| {
                ui.spacing_mut().button_padding = egui::vec2(18., 9.);
                if *step > 0 && ui.button("Back").clicked() {
                    *step -= 1;
                }
                let ready = *step != 0 || self.lib.as_ref().is_some_and(|l| l.error.is_none());
                let skip = *step == 1 && self.auth.refresh.is_empty();
                let t = if *step == 2 { "Finish" } else if skip { "Skip" } else { "Next" };
                if crate::ui::main_button(ui, t, ready) {
                    if *step == 2 {
                        self.cfg.ready = true;
                        self.store();
                        done = true;
                    } else {
                        *step += 1;
                    }
                }
                if *step == 0 && !ready && self.scan.is_some() {
                    dim(ui, "Reading maps…");
                }
            });
        });
        done
    }
    fn folder_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        match &self.lib {
            Some(l) => {
                mark(ui, l.error.is_none(), l.error.clone().unwrap_or_else(|| format!("{} sets, {} difficulties", l.sets.len(), l.maps)));
                dim(ui, &l.dir.display().to_string());
            }
            None if self.scan.is_some() => dim(ui, "Reading maps…"),
            None => mark(ui, false, "Not found. Choose the folder yourself."),
        }
        if ui.button("Choose folder").clicked()
            && let Some(p) = pick() {
                self.cfg.osu_dir = Some(p);
                self.store();
                self.scan(&ctx);
            }
    }
    /// How to record, for a player who has OBS open and has not read it yet.
    pub fn obs_tip(&self) -> Option<&'static str> {
        (self.obs && !self.cfg.obs_told).then(|| obs_help(self.cfg.mode))
    }
    fn mode_ui(&mut self, ui: &mut egui::Ui) {
        if seg(ui, &mut self.cfg.mode, &[(Mode::Inject, "Fullscreen"), (Mode::Desktop, "Borderless or windowed")]) {
            self.store();
        }
        dim(ui, match self.cfg.mode {
            Mode::Inject => "The HUD attaches to osu!, like the Steam overlay. osu! has not approved this, so the risk is yours.",
            Mode::Desktop => "A transparent window above the game. Not visible in true fullscreen.",
        });
        ui.add_space(6.);
        ui.label(RichText::new("Recording with OBS").font(bold(14.)));
        dim(ui, obs_help(self.cfg.mode));
    }
    fn start_ui(&mut self, ui: &mut egui::Ui) {
        if seg(ui, &mut self.cfg.autostart, &[(false, "Off"), (true, "On")]) {
            // The background process reads the settings when it starts.
            self.store();
            if let Err(e) = win::autostart(self.cfg.autostart) {
                self.error = Some(e.to_string());
                self.cfg.autostart = false;
                self.store();
            }
        }
        dim(ui, "While it is on, a small osu-hud process waits for osu! in the background. You see it in the Task Manager. To end it, turn this off, or choose Close everything in the menu of the tray icon.");
    }
    fn key_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(if self.recording { "Press a shortcut…".into() } else { self.cfg.hotkey.text() }).font(bold(14.)));
            if ui.button(if self.recording { "Cancel" } else { "Change" }).clicked() {
                self.recording = !self.recording;
            }
        });
    }
    fn login_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if !self.auth.refresh.is_empty() {
            let out = ui.horizontal(|ui| {
                mark(ui, true, format!("Signed in{}", self.cfg.user.as_ref().map_or(String::new(), |u| format!(": {u}"))));
                ui.button("Sign out").clicked()
            });
            if out.inner {
                (self.auth.access, self.auth.refresh, self.cfg.user) = Default::default();
                let _ = self.auth.save();
                let _ = std::fs::remove_file(config::data_dir().join("top5.json"));
                self.store();
            }
            return;
        }
        if let Some((_, stop)) = &self.login {
            dim(ui, "Waiting for confirmation in the browser…");
            if ui.button("Cancel").clicked() {
                stop.store(true, Ordering::Relaxed);
            }
            return;
        }
        dim(ui, "Optional. Gives you your top 100, search over all maps, friends and chat.");
        if !self.form {
            self.form = ui.button("Set up sign-in").clicked();
            return;
        }
        ui.label("1. In osu! settings create an OAuth application with any name.");
        ui.horizontal(|ui| {
            ui.label("2. Paste this into Callback URL");
            ui.label(RichText::new(REDIRECT).monospace());
            if ui.button("Copy").clicked() {
                ctx.copy_text(REDIRECT.into());
            }
        });
        ui.label("3. Copy Client ID and Client Secret here.");
        if ui.button("Open osu! settings").clicked() {
            win::open("https://osu.ppy.sh/home/account/edit#oauth");
        }
        let l = ui.label("Client ID");
        ui.add(egui::TextEdit::singleline(&mut self.auth.client_id).desired_width(f32::INFINITY)).labelled_by(l.id);
        self.auth.client_id.retain(|c| c.is_ascii_digit());
        let l = ui.label("Client Secret");
        ui.add(egui::TextEdit::singleline(&mut self.secret).password(true).hint_text(if self.auth.client_secret.is_empty() { "" } else { "Saved" }).desired_width(f32::INFINITY)).labelled_by(l.id);
        if ui.add(egui::Button::new(RichText::new("Sign in with browser").font(bold(14.)).color(c::on_accent())).fill(c::accent())).clicked() {
            self.sign_in(ctx);
        }
    }
}
/// Named the way osu! names them.
pub fn save_replay(osu: &Path, r: &Rep) -> std::io::Result<PathBuf> {
    let day = crate::launcher::date(r.head.date + win::zone());
    let name = if r.version.is_empty() { r.head.md5.clone() } else { format!("{} [{}]", r.title, r.version) };
    let base: String = format!("{} - {name} ({day}) Osu", r.head.player).chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).take(180).collect();
    let dir = osu.join("Replays");
    std::fs::create_dir_all(&dir)?;
    let to = (1..).map(|n| dir.join(if n == 1 { format!("{base}.osr") } else { format!("{base} {n}.osr") })).find(|p| !p.exists()).unwrap();
    std::fs::copy(&r.head.path, &to)?;
    Ok(to)
}

#[cfg(test)]
#[test]
fn year_edges() {
    assert_eq!([year(0), year(1577836799), year(1577836800), year(1798761600 - 1)], [1970, 2019, 2020, 2026]);
}
