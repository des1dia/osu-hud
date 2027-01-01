use crate::{
    find::{Doc, Find, Row, Style, Styles},
    jump::{Jump, Jumper},
    analyzer::{Score, median},
    api::{Api, Http},
    audio::{Audio, Slot, Track},
    config::{self, Get},
    ends::{Hold, Line},
    export,
    images::{self, Images, Job},
    info::{Ask as InfoAsk, Info},
    library::Status,
    mods,
    nostalgia::Past,
    player::{Player, Prefs, Song},
    setup::{Local, LocalSet, Rep, Setup},
    theme::{self, *},
    notice::{self, Notice},
    social::{Ping, Room, Social},
    trends::{Tour, Trends},
    ui::{clock, cut, spaced},
    view::{self, Icon, View, icon},
    web::{self, Set},
    win,
};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Mesh, Rect, RichText, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Home,
    Maps,
    Friends,
    Replays,
    Settings,
}
#[derive(Clone, Copy, PartialEq)]
enum Own {
    All,
    Installed,
    Missing,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Cat {
    Browse,
    Fit,
    Hot,
    New,
    Unplayed,
    Fast,
    Short,
    Long,
    Old,
}
impl Cat {
    fn name(self) -> &'static str {
        ["Browse", "For you", "Hot", "New", "Not played", "Fast", "Short", "Long", "Nostalgia"][self as usize]
    }
    fn about(self) -> &'static str {
        ["", "Close to your comfort stars", "Most played now", "Newest first", "Installed, never opened", "180 BPM and up", "Under 1:30", "4 minutes and up", "Random maps you played long ago"][self as usize]
    }
    fn color(self) -> Color32 {
        [c::text(), c::accent(), c::red(), c::blue(), c::teal(), c::amber(), c::green(), c::violet(), Color32::from_rgb(208, 172, 126)][self as usize]
    }
    fn fits(self, s: &Set, fit: Option<f32>, unplayed: bool) -> bool {
        let len = s.diffs.iter().map(|d| d.length).max().unwrap_or(0);
        match self {
            Self::Browse | Self::Hot | Self::New | Self::Old => true,
            Self::Fit => fit.is_some_and(|c| s.diffs.iter().any(|d| d.stars >= c * 0.92 && d.stars <= c * 1.06)),
            Self::Unplayed => unplayed,
            Self::Fast => s.diffs.iter().any(|d| d.bpm >= 180.),
            Self::Short => len > 0 && len < 90,
            Self::Long => len >= 240,
        }
    }
}
const MAX_STAR: f32 = 10.;
/// Stars that the hand is moving. The lists follow when it stops for a moment.
struct Stars {
    ends: (f32, f32),
    held: bool,
    since: f64,
}
impl Default for Stars {
    fn default() -> Self {
        Self { ends: (0., MAX_STAR), held: false, since: 0. }
    }
}
impl Stars {
    const LINE: Line = Line { min: 0., max: MAX_STAR, step: 0., gap: 0.6, both: false };
    fn range(&self) -> (f32, f32) {
        let r = |v: f32| (v * 10.).round() / 10.;
        (r(self.ends.0), r(self.ends.1))
    }
}
/// A map in one of the lists. Lists are kept between frames, so they hold numbers, not links.
#[derive(Clone, Copy)]
enum Ref {
    Own(usize),
    Pool(usize),
    Found(usize),
    Old(usize),
}
/// All sets the Maps page can show.
struct Src {
    own: Arc<Vec<LocalSet>>,
    pool: Vec<Set>,
    found: Option<Vec<Set>>,
    old: Vec<(Set, Past)>,
}
struct Tile<'a> {
    set: &'a Set,
    file: Option<&'a std::path::Path>,
    right: String,
    past: Option<Past>,
}
impl Src {
    fn tile(&self, r: Ref, c: Cat) -> Option<Tile<'_>> {
        let (set, file) = match r {
            Ref::Own(i) => self.own.get(i).map(|s| (&s.set, Some(&*s.file)))?,
            Ref::Pool(i) => (self.pool.get(i)?, None),
            Ref::Found(i) => (self.found.as_ref()?.get(i)?, None),
            Ref::Old(i) => (&self.old.get(i)?.0, None),
        };
        let past = match r {
            Ref::Own(i) if c == Cat::Old => self.own[i].past,
            Ref::Old(i) => Some(self.old[i].1),
            _ => None,
        };
        let right = if let Some(p) = &past {
            crate::nostalgia::ago(p.last, crate::nostalgia::now())
        } else if file.is_some() {
            String::new()
        } else if c == Cat::New && set.day > 0. {
            let age = (web::today() - set.day).max(0.);
            if age < 1. { "today".into() } else { format!("{age:.0} d ago") }
        } else {
            format!("{} plays", spaced(set.plays as i32))
        };
        Some(Tile { set, file, right, past })
    }
}
/// What the Maps page shows now: a grid or shelves.
#[derive(Default)]
struct Lists {
    key: u64,
    flat: Option<Vec<Ref>>,
    shelves: Vec<(Cat, Vec<Ref>)>,
}
enum Loaded {
    Pool(anyhow::Result<Vec<Set>>),
    Found(String, bool, anyhow::Result<(Vec<Set>, Option<String>)>),
    Old((usize, u64), anyhow::Result<Vec<(Set, Past)>>),
}
/// The Nostalgia list. `key`: how long ago and the seed of the random order.
struct Old {
    key: (usize, u64),
    /// The website was asked for this key.
    asked: Option<(usize, u64)>,
    busy: bool,
    note: Option<String>,
    web: Vec<(Set, Past)>,
}

struct App {
    set: Setup,
    page: Page,
    images: Images,
    pool: Vec<Set>,
    audio: Audio,
    player: Player,
    prefs: Prefs,
    songs: (String, usize, Vec<usize>),
    find: String,
    scroll: bool,
    info: Option<Info>,
    view: Option<View>,
    opening: Option<mpsc::Receiver<anyhow::Result<view::Loaded>>>,
    resume: bool,
    rfind: String,
    year: Option<i32>,
    preview: Option<(i32, Arc<Track>)>,
    hot: Vec<usize>,
    found: Option<Vec<Set>>,
    old: Old,
    net: (mpsc::Sender<Loaded>, mpsc::Receiver<Loaded>),
    busy: bool,
    net_error: Option<String>,
    range: (f32, f32),
    star: Stars,
    cats: [Cat; 2],
    shelf: HashMap<(bool, Cat), usize>,
    own: Own,
    social: Social,
    genres: (usize, Option<Instant>),
    genre: Option<u8>,
    auto: Option<AutoAsk>,
    text: String,
    /// Grows with every change of maps, genres and search results.
    rev: u64,
    lists: Arc<Lists>,
    filters: bool,
    mistakes: bool,
    /// The trainer or practice is making a map: Ok — what to say, or a file to watch.
    making: Option<mpsc::Receiver<anyhow::Result<Made>>>,
    after: Open,
    /// Genre and play styles.
    pick: (Option<u8>, u8),
    /// Maps on the cards that autoplay can show.
    able: HashMap<(i32, i32), bool>,
    styles: Styles,
    styled: usize,
    ask: (String, Instant, bool),
    cursor: Option<String>,
    jumper: Jumper,
    slide: Option<f32>,
    fit: Option<f32>,
    waiting: HashSet<i32>,
    toast: Option<(String, Instant)>,
    playing: bool,
    checked: Option<Instant>,
    trends: Trends,
    tour: Option<Tour>,
    at: Option<f64>,
    filming: bool,
    wizard: Option<u8>,
    update_error: Option<String>,
    calls: (mpsc::Sender<win::Call>, mpsc::Receiver<win::Call>),
    /// Only the icon in the tray is left.
    hidden: bool,
    /// The question about closing is open. True: do not ask again.
    asking: Option<bool>,
    /// The window about a new version is open. True: do not show it again.
    news: Option<bool>,
    told: String,
    /// Whose message the last notification showed.
    pinged: Option<(Room, String)>,
    /// What the chat has to say in the window itself.
    note: Option<String>,
    /// A replay on its way to a friend.
    send: Option<crate::send::Picker>,
}

struct AutoAsk {
    diffs: Vec<(String, f32, PathBuf)>,
    from: Option<(f64, f64, bool)>,
}
enum Made {
    Sent(String),
    Watch(PathBuf, u32),
}
/// What the overlay asked the launcher to show.
pub enum Open {
    Nothing,
    Replay { replay: PathBuf, map: PathBuf, at: Option<f64> },
    Auto(PathBuf),
    Trainer(PathBuf),
}
impl Open {
    pub fn parse(args: &[String]) -> Self {
        let arg = |k: &str| args.iter().skip_while(|a| *a != k).nth(1).cloned();
        match (arg("--replay"), arg("--map"), arg("--auto"), arg("--trainer")) {
            (Some(r), Some(m), ..) => Self::Replay { replay: r.into(), map: m.into(), at: arg("--at").and_then(|t| t.parse().ok()) },
            (_, _, Some(m), _) => Self::Auto(m.into()),
            (_, _, _, Some(m)) => Self::Trainer(m.into()),
            _ => Self::Nothing,
        }
    }
}
#[test]
fn arguments() {
    let p = |l: &[&str]| Open::parse(&l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
    assert!(matches!(p(&["--replay", "a.osr", "--map", "b c.osu", "--at", "12.5"]), Open::Replay { map, at: Some(12.5), .. } if map.ends_with("b c.osu")));
    assert!(matches!(p(&["--auto", "x.osu"]), Open::Auto(_)) && matches!(p(&["--trainer", "x.osu"]), Open::Trainer(_)));
    assert!([&["--replay", "a.osr"][..], &["--auto"], &["--back"], &[]].iter().all(|l| matches!(p(l), Open::Nothing)));
}
pub fn run(mut open: Open) -> anyhow::Result<()> {
    win::launcher_mark();
    crate::update::sweep();
    let mut cfg: config::Config = config::load("config.json");
    let new = !config::data_dir().join("config.json").exists();
    if !new && !cfg.ready {
        cfg.ready = true;
        config::save("config.json", &cfg);
    }
    if let Err(e) = crate::collections::flush() {
        config::log(&format!("collection.db: {e:#}"));
    }
    // The program may have been moved: fix the path in autostart.
    // If it is off, nothing may be left in the startup list either: settings can get lost, a Windows entry does not.
    let on = cfg.autostart;
    std::thread::spawn(move || win::autostart(on).map_err(|e| config::log(&e.to_string())));
    let vp = egui::ViewportBuilder::default().with_title("osu! HUD").with_inner_size([1180., 720.]).with_min_inner_size([860., 560.]).with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../icon.png"))?);
    eframe::run_native("osu! HUD", eframe::NativeOptions { viewport: vp, centered: true, ..Default::default() }, Box::new(move |cc| {
        theme::apply(&cc.egui_ctx);
        let c = cc.egui_ctx.clone();
        let (audio, w) = (Audio::new(), cc.egui_ctx.clone());
        let player = Player::new(audio.clone(), move || w.request_repaint());
        let prefs = Prefs::load();
        player.mode(prefs.shuffle, prefs.repeat);
        audio.volume(Slot::Player, prefs.player, 0.);
        audio.volume(Slot::Preview, prefs.player, 0.);
        let mut a = App { audio, player, prefs, songs: Default::default(), find: String::new(), scroll: true, info: None, view: None, opening: None, resume: false, rfind: String::new(), year: None, preview: None, set: Setup::new(&cc.egui_ctx), page: Page::Home, images: Images::new(Arc::new(move || c.request_repaint())), pool: vec![], hot: vec![], found: None, old: Old { key: (1, fastrand::u64(..)), asked: None, busy: false, note: None, web: vec![] }, net: mpsc::channel(), busy: false, net_error: None, range: (0., MAX_STAR), star: Stars::default(), cats: [Cat::Browse; 2], shelf: HashMap::new(), own: Own::All, social: Social::new(), genres: (0, None), genre: None, auto: None, text: String::new(), rev: 0, lists: Default::default(), filters: false, mistakes: false, making: None, after: Open::Nothing, pick: (None, 0), able: HashMap::new(), styles: Styles::load(), styled: 0, ask: (String::new(), Instant::now(), true), cursor: None, jumper: { let c = cc.egui_ctx.clone(); Jumper::new(move || c.request_repaint()) }, slide: None, fit: comfort(), waiting: HashSet::new(), toast: None, playing: false, checked: None, trends: Trends::new(), tour: None, at: None, filming: false, wizard: new.then_some(0), update_error: None, calls: mpsc::channel(), hidden: false, asking: None, news: None, told: String::new(), pinged: None, note: None, send: None };
        let (tx, c) = (a.calls.0.clone(), cc.egui_ctx.clone());
        crate::share::serve();
        win::listen(Box::new(move |call| {
            let _ = tx.send(call);
            c.request_repaint();
        }));
        a.go(&cc.egui_ctx, std::mem::replace(&mut open, Open::Nothing));
        cc.egui_ctx.set_zoom_factor(a.set.cfg.size);
        a.load(&cc.egui_ctx, false);
        Ok(Box::new(a))
    }))
    .map_err(|e| anyhow::anyhow!("{e}"))
}
/// All osu! difficulties in the folder of this map, for the switch in the viewer.
fn near(map: &std::path::Path) -> Vec<(String, f32, PathBuf)> {
    let files = map.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path());
    let mut l: Vec<_> = files.filter(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu"))).filter_map(|f| {
        let raw = std::fs::read(&f).ok()?;
        let m = rosu_pp::Beatmap::from_bytes(&raw).ok().filter(|m| m.mode == rosu_pp::model::mode::GameMode::Osu && m.check_suspicion().is_ok())?;
        let name = String::from_utf8_lossy(&raw).lines().find_map(|l| l.strip_prefix("Version:")).unwrap_or("").trim().to_owned();
        Some((name, rosu_pp::Difficulty::new().lazer(false).calculate(&m).stars() as f32, f))
    }).collect();
    l.sort_by(|a, b| a.1.total_cmp(&b.1));
    l
}
fn comfort() -> Option<f32> {
    #[derive(Default, serde::Deserialize)]
    #[serde(default)]
    struct Cache {
        top: Vec<Score>,
    }
    let t = config::load::<Cache>("top5.json").top;
    (t.len() >= 5).then(|| median(t.iter().take(30).map(Score::sr).collect()))
}
fn fade(ui: &Ui, r: Rect, c: [Color32; 4]) {
    let mut m = Mesh::default();
    for (p, c) in [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].into_iter().zip(c) {
        m.colored_vertex(p, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    ui.painter().add(Shape::mesh(m));
}
fn check(ui: &mut Ui, v: &mut bool, t: &str) -> bool {
    ui.scope(|ui| {
        ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1., c::dim());
        ui.checkbox(v, t).changed()
    })
    .inner
}
fn ink(a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c::ink().r(), c::ink().g(), c::ink().b(), a)
}
fn status(l: Option<&Local>, set: i32) -> Status {
    l.and_then(|l| l.status.get(&set)).map_or(Status::Missing, |s| s.0)
}

impl App {
    fn load(&mut self, ctx: &egui::Context, force: bool) {
        let (tx, ctx) = (self.net.0.clone(), ctx.clone());
        (self.busy, self.net_error) = (true, None);
        std::thread::spawn(move || {
            let _ = tx.send(Loaded::Pool(web::pool(&Http::new(), force)));
            ctx.request_repaint();
        });
    }
    /// Asks the website for old maps that are no longer installed.
    fn ask_old(&mut self, ctx: &egui::Context) {
        if self.old.asked == Some(self.old.key) || self.set.auth.refresh.is_empty() || self.set.lib.is_none() || self.own == Own::Installed {
            return;
        }
        let key = self.old.key;
        (self.old.asked, self.old.busy, self.old.note) = (Some(key), true, None);
        self.old.web.clear();
        self.rev += 1;
        let (tx, ctx, auth) = (self.net.0.clone(), ctx.clone(), self.set.auth.clone());
        let have: HashSet<i32> = self.set.lib.iter().flat_map(|l| &l.status).filter(|s| s.1.0 == Status::Installed).map(|s| *s.0).collect();
        std::thread::spawn(move || {
            let r = crate::nostalgia::Online::load().away(&mut Api::new(Http::new(), auth), key.0, key.1, 12, |s| have.contains(&s));
            let _ = tx.send(Loaded::Old(key, r));
            ctx.request_repaint();
        });
    }
    fn wish(&self) -> Option<String> {
        if self.own == Own::Installed || self.cats[0] == Cat::Old || self.set.auth.refresh.is_empty() || (self.text.trim().is_empty() && self.pick == (None, 0)) {
            return None;
        }
        let cat = self.cats[0];
        let mut extra = match cat {
            Cat::Fast => "bpm>=180".to_owned(),
            Cat::Short => "length<90".to_owned(),
            Cat::Long => "length>=240".to_owned(),
            Cat::Fit => self.fit.map_or(String::new(), |c| format!("stars>={:.2} stars<={:.2}", c * 0.92, c * 1.06)),
            _ => String::new(),
        };
        if self.range.0 > 0. {
            extra += &format!(" stars>={:.1}", self.range.0);
        }
        if self.range.1 < MAX_STAR {
            extra += &format!(" stars<={:.1}", self.range.1);
        }
        let sort = match cat {
            Cat::New => "ranked_desc",
            Cat::Hot => "plays_desc",
            _ if self.text.trim().is_empty() => "plays_desc",
            _ => "relevance_desc",
        };
        Some(format!("{}&sort={sort}", Find::parse("", self.pick.0, self.pick.1).url(&self.text, &extra)))
    }
    fn ask_site(&mut self, ctx: &egui::Context) {
        let Some(w) = self.wish() else {
            if self.found.take().is_some() {
                self.rev += 1;
            }
            self.ask = (String::new(), Instant::now(), true);
            return;
        };
        if w != self.ask.0 {
            (self.ask, self.cursor) = ((w, Instant::now(), false), None);
        }
        if !self.ask.2 {
            if self.ask.1.elapsed() > Duration::from_millis(500) {
                self.ask.2 = true;
                self.search(ctx, false);
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
    }
    fn search(&mut self, ctx: &egui::Context, more: bool) {
        let (tx, ctx, auth, q) = (self.net.0.clone(), ctx.clone(), self.set.auth.clone(), self.ask.0.clone());
        let cur = if more { self.cursor.take() } else { None };
        (self.busy, self.net_error) = (true, None);
        std::thread::spawn(move || {
            let mut a = Api::new(Http::new(), auth);
            let r = a.find(&q, cur.as_deref()).map(|v| (web::parse(&v), v["cursor_string"].as_str().map(str::to_owned)));
            let _ = tx.send(Loaded::Found(q, more, r));
            ctx.request_repaint();
        });
    }
    fn say(&mut self, t: impl Into<String>) {
        self.toast = Some((t.into(), Instant::now()));
    }
    fn poll(&mut self, ctx: &egui::Context) {
        self.set.poll(ctx);
        self.images.poll(ctx);
        let c = ctx.clone();
        self.set.update.poll(move || c.request_repaint());
        // A video that is being saved would be lost, so the new version waits for it.
        if matches!(self.set.update.state, crate::update::State::Ready(..)) && !export::busy() {
            self.set.update.install();
        }
        let e = self.set.update.error.clone();
        if e != self.update_error {
            // A failed check on start is not worth a message, a failed update is.
            if let Some(e) = e.as_ref().filter(|_| self.set.update.button().is_some()) {
                self.say(e.clone());
            }
            self.update_error = e;
        }
        if std::mem::take(&mut self.set.again) {
            self.wizard = Some(0);
        }
        if let Some(t) = self.note.take() {
            self.say(t);
        }
        if let Some((s, m)) = self.social.found.take() {
            self.show_info(ctx, s, m);
        }
        if let Some(f) = self.social.watch.take() {
            self.open_file(ctx, f);
        }
        self.style_maps(ctx);
        if self.social.genre_count() != self.genres.0 && self.genres.1.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
            self.genres = (self.social.genre_count(), Some(Instant::now()));
            self.rev += 1;
            if self.player.set_genres(&self.social.genres) {
                self.songs.1 = usize::MAX;
            }
        }
        while let Ok(m) = self.net.1.try_recv() {
            self.rev += 1;
            let fail = |e| Some(format!("osu! website is not responding: {e}"));
            match m {
                Loaded::Pool(Ok(v)) => {
                    let now = web::today();
                    self.hot = (0..v.len()).collect();
                    self.hot.sort_by(|a, b| v[*b].heat(now).total_cmp(&v[*a].heat(now)));
                    (self.pool, self.busy) = (v, false);
                }
                Loaded::Pool(Err(e)) => (self.net_error, self.busy) = (fail(e), false),
                Loaded::Found(q, ..) if q != self.ask.0 => {}
                Loaded::Found(_, more, Ok((v, next))) => {
                    (self.cursor, self.busy) = (next, false);
                    match self.found.as_mut().filter(|_| more) {
                        Some(f) => f.extend(v),
                        None => self.found = Some(v),
                    }
                }
                Loaded::Found(_, _, Err(e)) => (self.net_error, self.busy) = (fail(e), false),
                Loaded::Old(k, _) if k != self.old.key => {}
                Loaded::Old(_, r) => {
                    self.old.busy = false;
                    match r {
                        Ok(l) => self.old.web = l,
                        Err(e) => self.old.note = fail(e),
                    }
                }
            }
        }
        let jumps: Vec<(i32, Jump)> = self.jumper.rx.try_iter().collect();
        for (id, r) in jumps {
            self.play(ctx, (r != Jump::Done).then_some(id));
        }
        if self.checked.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            self.checked = Some(Instant::now());
            let was = std::mem::replace(&mut self.playing, win::find_osu().is_some());
            if was && !self.playing {
                self.fit = comfort();
            }
        }
        let done: Vec<i32> = self.waiting.iter().copied().filter(|s| status(self.set.lib.as_ref(), *s) == Status::Installed).collect();
        for s in done {
            self.waiting.remove(&s);
            let n = self.pool.iter().find(|p| p.id == s).map_or(String::new(), |p| format!(": {}", p.title));
            self.say(format!("Map installed{n}"));
        }
        if std::mem::take(&mut self.set.fresh) {
            self.rev += 1;
            self.able.clear();
            // The open map has just been installed: now its page can do everything.
            if let Some(i) = self.info.take_if(|i| i.set.id > 0 && i.set.diffs.iter().all(|d| d.file.is_none()) && status(self.set.lib.as_ref(), i.set.id) == Status::Installed) {
                let id = i.diff().map_or(0, |d| d.id);
                let own = self.own(i.set.id).cloned();
                self.info = Some(if own.is_some() { Info::new(ctx, i.set, own, id).with(i.mods) } else { i });
            }
            let l = self.set.lib.as_ref().unwrap();
            let songs: Vec<Song> = l.sets.iter().map(|s| Song { title: s.set.title.clone(), artist: s.set.artist.clone(), search: s.set.hay.clone(), set: s.set.id, osu: s.file.clone(), length: s.set.diffs.iter().map(|d| d.length).max().unwrap_or(0), genre: s.set.genre }).collect();
            let last = songs.iter().position(|s| s.osu.display().to_string() == self.prefs.last).unwrap_or(0);
            self.social.want_genres(l.sets.iter().map(|s| (s.set.id, s.set.diffs.first().map_or(0, |d| d.id))));
            self.player.set_songs(songs);
            self.player.set_genres(&self.social.genres);
            self.songs.1 = usize::MAX;
            if self.player.current().is_none() {
                self.player.pick(last);
            }
            if let Open::Trainer(f) = std::mem::replace(&mut self.after, Open::Nothing) {
                self.trainer(ctx, &f);
            }
        }
        if let Some((_, s)) = self.player.current() {
            let f = s.osu.display().to_string();
            if self.prefs.last != f {
                self.prefs.last = f;
                self.prefs.save();
            }
        }
        if let Some((id, t)) = self.preview.clone() {
            let (len, done) = t.len();
            let here = match &self.info {
                Some(i) => i.set.id == id,
                None => matches!(self.page, Page::Maps),
            };
            if done && len == 0. {
                self.say("Preview is not available");
            }
            if !here || (done && self.audio.pos(Slot::Preview) > len) {
                self.stop_preview();
            }
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        if let Some(r) = self.opening.as_ref().and_then(|r| r.try_recv().ok()) {
            self.opening = None;
            match r {
                Ok(l) => {
                    self.stop_preview();
                    self.resume |= self.audio.playing(Slot::Player);
                    let pace = self.view.take().filter(|v| v.tour.is_some()).map(|v| v.pace());
                    self.audio.play(Slot::Player, false);
                    let dir = self.osu_dir().unwrap_or_default();
                    let mut v = View::new(ctx, l, self.audio.clone(), dir, &self.prefs);
                    if v.is_auto() {
                        if let Some(a) = self.auto.take() {
                            v.diffs = a.diffs;
                            if let Some((k, speed, on)) = a.from {
                                v.go_part(k);
                                v.carry(speed, on);
                            }
                        }
                    } else if let Some(q) = &self.tour {
                        v.tour = Some((q.title.clone(), q.i, q.list.len()));
                        v.example(q.list[q.i].2, pace);
                    } else if let Some(t) = self.at.take() {
                        v.at(t);
                    }
                    self.view = Some(v);
                }
                Err(e) => {
                    if self.view.is_none() {
                        self.tour = None;
                    }
                    self.say(format!("Could not open it: {e}"));
                }
            }
        }
        if let Some(r) = self.making.as_ref().and_then(|r| r.try_recv().ok()) {
            self.making = None;
            match r {
                Ok(Made::Sent(n)) => self.say(format!("Sent to osu!: {n}")),
                Ok(Made::Watch(f, mods)) => {
                    self.auto = Some(AutoAsk { diffs: vec![], from: None });
                    self.start(ctx, view::Play::Auto(mods), f);
                }
                Err(e) => self.say(format!("Could not make the map: {e:#}")),
            }
        }
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if let Some(f) = files.into_iter().find(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("osr"))) {
            self.open_file(ctx, f);
        }
    }
    fn play(&mut self, ctx: &egui::Context, map: Option<i32>) {
        self.audio.play(Slot::Player, false);
        self.audio.play(Slot::Preview, false);
        let Some(dir) = self.set.lib.as_ref().map(|l| l.dir.clone()) else {
            self.page = Page::Settings;
            return self.say("Set the osu! folder first");
        };
        let link = map.map(|m| format!("osu://b/{m}"));
        if !self.playing || link.is_some() {
            self.set.collections();
            if let Err(e) = win::osu(&dir, link) {
                return self.say(format!("osu! did not start: {e}"));
            }
        }
        if self.set.cfg.no_hud || (self.set.running && self.playing) {
            self.aside(ctx);
        } else if export::busy() {
            // A video is still being written: do not close.
            self.set.overlay();
            self.aside(ctx);
        } else if self.set.overlay() {
            // The launcher gets out of the way to free memory. The overlay brings it back when osu! closes.
            if self.set.cfg.close == config::Close::Exit {
                win::exit();
            } else {
                self.hide(ctx);
            }
        }
    }
    fn aside(&mut self, ctx: &egui::Context) {
        if self.set.cfg.close == config::Close::Exit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        } else {
            self.hide(ctx);
        }
    }
    fn open(&mut self, ctx: &egui::Context, set: i32, map: i32) {
        let known = self.set.lib.as_ref().and_then(|l| l.status.get(&set).cloned());
        match known {
            Some((Status::Installed, _)) if self.playing && !self.set.cfg.slow_jump => {
                self.say("Switching osu! to this map…");
                return self.jumper.go(map);
            }
            Some((Status::Installed, _)) => return self.play(ctx, Some(map)),
            Some((_, Some(f))) => {
                win::open(f);
                self.say("Opening the .osz in osu!");
            }
            _ => {
                let direct = match self.set.cfg.get {
                    Get::Auto => self.set.lib.as_ref().is_some_and(|l| l.supporter),
                    g => g == Get::Direct,
                };
                win::open(if direct { format!("osu://s/{set}") } else { format!("https://osu.ppy.sh/beatmapsets/{set}#osu/{map}") });
                self.say(if direct { "Sent to osu!direct" } else { "Map page opened in your browser" });
            }
        }
        self.waiting.insert(set);
    }

    fn example(&mut self, ctx: &egui::Context) {
        let Some(q) = &self.tour else { return };
        let (r, m, t) = q.list[q.i].clone();
        match &mut self.view {
            Some(v) if v.holds(&r, &m) => {
                v.tour = Some((q.title.clone(), q.i, q.list.len()));
                v.example(t, Some(v.pace()));
            }
            _ => self.watch(ctx, r, Some(m)),
        }
    }
    fn listen(&mut self, set: i32) {
        if self.preview.as_ref().is_some_and(|p| p.0 == set) {
            return self.stop_preview();
        }
        let t = Track::spawn(move || {
            #[cfg(feature = "demo")]
            if let Some(f) = std::env::var_os("HUD_PREVIEW") {
                return std::fs::read(f).ok();
            }
            Http::new().bytes(&format!("https://b.ppy.sh/preview/{set}.mp3")).ok()
        });
        self.resume |= self.audio.playing(Slot::Player);
        self.audio.play(Slot::Player, false);
        self.audio.load(Slot::Preview, Some(t.clone()));
        self.audio.play(Slot::Preview, true);
        self.preview = Some((set, t));
    }
    fn stop_preview(&mut self) {
        if self.preview.take().is_some() {
            self.audio.load(Slot::Preview, None);
            if std::mem::take(&mut self.resume) {
                self.audio.play(Slot::Player, true);
            }
        }
    }
    fn osu_dir(&self) -> Option<PathBuf> {
        self.set.lib.as_ref().map(|l| l.dir.clone()).or_else(|| self.set.cfg.osu_dir.clone()).or_else(crate::library::detect_dir)
    }
    fn watch(&mut self, ctx: &egui::Context, replay: PathBuf, map: Option<PathBuf>) {
        let Some(map) = map else { return self.say("The map for this replay is not installed") };
        self.start(ctx, view::Play::Replay(replay), map);
    }
    /// Autoplay of an installed map, or of one whose archive is on this computer.
    fn autoplay(&mut self, ctx: &egui::Context, set: &Set, id: i32, mods: u32) {
        let own = self.own(set.id).filter(|s| s.diffs.iter().any(|d| d.id == id)).cloned();
        let set = own.as_ref().unwrap_or(set);
        let file = |d: &web::Diff| d.file.clone().or_else(|| (d.id > 0).then(|| crate::library::cached(d.id)));
        let diffs: Vec<_> = set.diffs.iter().filter_map(|d| Some((d.version.clone(), d.stars, file(d)?))).collect();
        let Some(d) = set.diffs.iter().find(|d| d.id == id).or(set.diffs.last()) else { return };
        let Some(map) = file(d) else { return };
        // Take the difficulties out of the archive, if that is where they are.
        let osz = self.set.lib.as_ref().and_then(|l| l.status.get(&set.id)?.1.clone()).filter(|_| d.file.is_none());
        self.auto = Some(AutoAsk { diffs, from: None });
        self.start_from(ctx, view::Play::Auto(mods), map, osz);
    }
    fn own(&self, set: i32) -> Option<&Set> {
        self.set.lib.iter().flat_map(|l| l.sets.iter()).map(|s| &s.set).find(|s| s.id == set && set > 0)
    }
    /// Are the map and its song on this computer? The answer is kept until the library changes: this reads files.
    fn can_watch(&mut self, s: &Set, d: &web::Diff) -> bool {
        let key = (s.id, d.id);
        if let Some(a) = self.able.get(&key) {
            return *a;
        }
        let Some(l) = &self.set.lib else { return false };
        let file = d.file.clone().or_else(|| self.own(s.id)?.diffs.iter().find(|x| x.id == d.id)?.file.clone());
        let a = file.map_or(d.id > 0 && l.full.contains(&s.id), |f| crate::library::playable(&f));
        self.able.insert(key, a);
        a
    }
    fn start(&mut self, ctx: &egui::Context, play: view::Play, map: PathBuf) {
        self.start_from(ctx, play, map, None);
    }
    fn start_from(&mut self, ctx: &egui::Context, play: view::Play, map: PathBuf, osz: Option<PathBuf>) {
        let Some(osu) = self.osu_dir() else { return };
        let ((tx, rx), ctx, p) = (mpsc::channel(), ctx.clone(), self.prefs.clone());
        std::thread::spawn(move || {
            // Maps that are not installed live in our own folder under their number.
            let id = map.file_stem().and_then(|n| n.to_str()).and_then(|n| n.parse().ok()).filter(|_| !map.exists() && map.starts_with(config::data_dir()));
            if let Some(id) = id
                && osz.and_then(|f| crate::library::auto_file(f, id)).is_none() {
                    crate::pp::PpCalc::fetch(id);
                }
            let r = std::panic::catch_unwind(|| view::load(play, map, osu, p)).unwrap_or_else(|_| Err(anyhow::anyhow!("the file is damaged")));
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.opening = Some(rx);
    }
    fn make(&mut self, ctx: &egui::Context, f: impl FnOnce(PathBuf) -> anyhow::Result<Made> + Send + 'static) {
        let Some(osu) = self.osu_dir() else { return };
        let ((tx, rx), ctx) = (mpsc::channel(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(f(osu));
            ctx.request_repaint();
        });
        self.making = Some(rx);
    }
    fn open_file(&mut self, ctx: &egui::Context, f: PathBuf) {
        match crate::osr::peek(f.clone()) {
            Ok(h) => {
                let map = self.set.lib.iter().flat_map(|l| l.sets.iter()).flat_map(|s| &s.set.diffs).find(|d| d.md5 == h.md5).and_then(|d| d.file.clone());
                if map.is_none() && self.social.online() {
                    self.say("You do not have this map. Looking for it on osu!…");
                    return self.social.lookup(&h.md5);
                }
                self.watch(ctx, f, map);
            }
            Err(e) => self.say(format!("Could not open the replay: {e}")),
        }
    }
    fn show_info(&mut self, ctx: &egui::Context, set: Set, map: i32) {
        self.stop_preview();
        let own = self.own(set.id).cloned();
        self.info = Some(Info::new(ctx, set, own, map));
    }

    fn rail(&mut self, ui: &mut Ui) {
        let id = egui::Id::new("logo");
        let logo = ui.data(|d| d.get_temp::<egui::TextureHandle>(id)).or_else(|| {
            let t = ui.ctx().load_texture("logo", images::decode_alpha(include_bytes!("../icon.png"), 96)?, egui::TextureOptions::LINEAR);
            ui.data_mut(|d| d.insert_temp(id, t.clone()));
            Some(t)
        });
        if let Some(t) = logo {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.), Sense::hover());
            let q = Rect::from_center_size(r.center() - vec2(0., 3.), Vec2::splat(40.));
            ui.painter().image(t.id(), q, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), Color32::WHITE);
        }
        for (p, name) in [(Page::Home, "Home"), (Page::Maps, "Maps"), (Page::Replays, "Replays"), (Page::Friends, "Friends"), (Page::Settings, "Settings")] {
            let (r, e) = ui.allocate_exact_size(vec2(ui.available_width(), 64.), Sense::click());
            let on = self.page == p;
            if on || e.hovered() {
                ui.painter().rect_filled(r.shrink2(vec2(7., 3.)), 8., if on { c::accent().gamma_multiply(0.15) } else { c::hover() });
            }
            let c = if on { c::accent() } else { c::dim() };
            let (o, s, q) = (r.center_top() + vec2(0., 23.), Stroke::new(1.8, c), ui.painter());
            let poly = |v: &[(f32, f32)]| q.add(Shape::closed_line(v.iter().map(|(x, y)| o + vec2(*x, *y)).collect(), s));
            match p {
                Page::Home => {
                    poly(&[(-9., 0.), (0., -9.), (9., 0.), (9., 9.), (-9., 9.)]);
                }
                Page::Maps => {
                    for (x, y) in [(-5., -5.), (5., -5.), (-5., 5.), (5., 5.)] {
                        q.rect_stroke(Rect::from_center_size(o + vec2(x, y), Vec2::splat(7.)), 1.5, s, egui::StrokeKind::Middle);
                    }
                }
                Page::Friends => {
                    poly(&[(-10., -8.), (10., -8.), (10., 5.), (0., 5.), (-5., 10.), (-5., 5.), (-10., 5.)]);
                    for x in [-4.5, 0., 4.5] {
                        q.circle_filled(o + vec2(x, -1.5), 1.4, c);
                    }
                    if self.social.unread() > 0 {
                        q.circle(o + vec2(11., -9.), 5., c::accent(), Stroke::new(2., c::rail()));
                    }
                }
                Page::Replays => {
                    q.circle_stroke(o, 10., s);
                    q.add(Shape::convex_polygon(vec![o + vec2(-3., -5.), o + vec2(5.5, 0.), o + vec2(-3., 5.)], c, Stroke::NONE));
                }
                Page::Settings => {
                    for (i, k) in [-7f32, 0., 7.].into_iter().enumerate() {
                        q.hline(o.x - 9.0..=o.x + 9., o.y + k, s);
                        q.circle(o + vec2([4., -4., 3.][i], k), 2.4, c::ink(), s);
                    }
                }
            }
            q.text(r.center_bottom() - vec2(0., 9.), Align2::CENTER_BOTTOM, name, FontId::proportional(12.), if on { c::text() } else { c::dim() });
            if e.clicked() {
                (self.page, self.info) = (p, None);
                if p != Page::Friends {
                    self.social.leave();
                }
            }
        }
        if let Some((version, part)) = self.set.update.button() {
            let b = Rect::from_min_size(pos2(ui.max_rect().min.x + 9., ui.max_rect().max.y - 54.), vec2(ui.max_rect().width() - 18., 44.));
            let e = ui.interact(b, ui.id().with("update"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Downloads the new version, installs it and restarts the launcher.");
            ui.painter().rect_filled(b, 8., if e.hovered() { c::accent_hi() } else { c::accent() });
            if let Some(k) = part {
                ui.painter().with_clip_rect(Rect::from_min_size(b.min, vec2(b.width() * k, b.height()))).rect_filled(b, 8., c::accent_hi());
            }
            let t = part.map_or("Update".to_owned(), |k| format!("{:.0}%", k * 100.));
            ui.painter().text(b.center() - vec2(0., 8.), Align2::CENTER_CENTER, t, bold(13.5), c::on_accent());
            ui.painter().text(b.center() + vec2(0., 9.), Align2::CENTER_CENTER, version, num(12.), c::on_accent());
            if e.clicked() && part.is_none() {
                let c = ui.ctx().clone();
                self.set.update.download(move || c.request_repaint());
            }
        }
    }
    fn play_button(&mut self, ui: &mut Ui, r: Rect) {
        let e = ui.interact(r, ui.id().with("play"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(r, 10., if e.hovered() { c::accent_hi() } else { c::accent() });
        let t = match (self.playing, self.set.running) {
            (true, true) => "HUD is running",
            (true, false) if !self.set.cfg.no_hud => "Attach HUD",
            (true, _) => "osu! is running",
            _ => "Play",
        };
        ui.painter().text(r.center(), Align2::CENTER_CENTER, t, bold(if self.playing { 19. } else { 25. }), c::on_accent());
        if e.clicked() {
            self.play(ui.ctx(), None);
        }
    }
    fn home(&mut self, ui: &mut Ui) {
        let r = ui.max_rect();
        let cur = self.player.current();
        if let Some((_, s)) = &cur {
            let big = self.images.get(&format!("hero{}", s.osu.display()), || Job::hero(s.set, Some(s.osu.clone())));
            if let Some(t) = big.or_else(|| self.images.get(&card_key(s.set, &s.osu), || Job::card(s.set, Some(s.osu.clone())))) {
                images::paint(ui, &t, r, 0., Color32::WHITE);
            }
        }
        const SIDE: f32 = 336.;
        fade(ui, r, [ink(110), ink(60), ink(60), ink(110)]);
        fade(ui, Rect::from_min_max(pos2(r.min.x, r.center().y - 40.), r.max), [ink(0), ink(0), ink(250), ink(250)]);
        let list = Rect::from_min_max(pos2(r.max.x - SIDE, r.min.y), pos2(r.max.x, r.max.y - 128.));
        ui.painter().rect_filled(list, 0., ink(205));
        ui.scope_builder(egui::UiBuilder::new().max_rect(list.shrink2(vec2(14., 14.))), |ui| self.queue(ui, cur.as_ref().map(|c| c.0)));

        let play = Rect::from_min_size(pos2(r.max.x - 270., r.max.y - 94.), vec2(240., 64.));
        self.play_button(ui, play);
        let t = Rect::from_min_size(play.min - vec2(0., 30.), vec2(240., 26.));
        let mut hud = !self.set.cfg.no_hud;
        ui.scope_builder(egui::UiBuilder::new().max_rect(t).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            if check(ui, &mut hud, "Launch with overlay") {
                self.set.cfg.no_hud = !hud;
                self.set.store();
            }
        });

        let (x, w) = (r.min.x + 30., r.width() - SIDE - 60.);
        let base = r.max.y - 30.;
        match &cur {
            Some((_, s)) => {
                let t = Rect::from_min_size(pos2(x, base - 158.), vec2(w, 62.));
                let e = ui.interact(t, ui.id().with("song"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Open the map page");
                if e.clicked() {
                    self.show_file(&ui.ctx().clone(), &s.osu);
                }
                cut(ui, &s.title, bold(32.), if e.hovered() { c::accent() } else { c::text() }, pos2(x, base - 156.), w);
                cut(ui, &s.artist, FontId::proportional(16.), c::text(), pos2(x, base - 114.), w);
                self.transport(ui, Rect::from_min_size(pos2(x, base - 84.), vec2(w, 84.)));
            }
            None => {
                let t = if self.set.lib.is_some() { "No maps in the osu! folder yet. Find something on the Maps tab." } else { "Reading maps… If the osu! folder is not found, set it in Settings." };
                ui.painter().text(pos2(x, base - 40.), Align2::LEFT_CENTER, t, FontId::proportional(15.), c::dim());
            }
        }
        if self.set.running {
            let b = Rect::from_min_size(r.min + vec2(24., 20.), vec2(160., 32.));
            if ui.put(b, egui::Button::new(RichText::new("Stop HUD").font(bold(14.)).color(c::ink())).fill(c::red())).clicked() {
                win::stop_overlay();
                self.set.running = false;
            }
        }
        let err = self.set.error.clone().or_else(|| self.set.status.as_ref().filter(|s| !s.0).map(|s| s.1.clone()));
        if let Some(e) = err {
            let g = ui.painter().layout(e, FontId::proportional(14.), c::red(), 430.);
            let b = Rect::from_min_size(r.min + vec2(24., 64.), g.size() + vec2(24., 16.));
            ui.painter().rect_filled(b, 7., ink(235));
            ui.painter().galley(b.min + vec2(12., 8.), g, c::red());
        }
        if self.audio.playing(Slot::Player) {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
    }
    fn transport(&mut self, ui: &mut Ui, r: Rect) {
        let (t, len) = self.player.time();
        let bar = Rect::from_min_size(r.min + vec2(0., 8.), vec2(r.width(), 6.));
        let e = ui.interact(bar.expand2(vec2(0., 9.)), ui.id().with("seek"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let mut k = if len > 0. { (t / len) as f32 } else { 0. };
        if let Some(p) = e.interact_pointer_pos().filter(|_| len > 0.) {
            k = ((p.x - bar.min.x) / bar.width()).clamp(0., 1.);
            if e.drag_stopped() || e.clicked() || (e.dragged() && ui.input(|i| i.pointer.delta().x != 0.)) {
                self.player.seek(k as f64 * len);
            }
        }
        let p = ui.painter();
        p.rect_filled(bar, 3., Color32::from_white_alpha(50));
        p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * k, 6.)), 3., c::accent());
        p.circle_filled(pos2(bar.min.x + bar.width() * k, bar.center().y), if e.hovered() || e.dragged() { 8. } else { 6. }, c::text());
        p.text(bar.left_bottom() + vec2(0., 8.), Align2::LEFT_TOP, clock((k as f64 * len) as f32), num(13.), c::dim());
        p.text(bar.right_bottom() + vec2(0., 8.), Align2::RIGHT_TOP, clock(len as f32), num(13.), c::dim());
        let c = pos2(r.min.x + r.width() / 2., r.max.y - 22.);
        let on = self.audio.playing(Slot::Player);
        let items = [(-104., Icon::Shuffle, "Shuffle"), (-54., Icon::Prev, "Previous"), (0., if on { Icon::Pause } else { Icon::Play }, "Pause"), (54., Icon::Next, "Next"), (104., Icon::Repeat, "Repeat song")];
        for (n, (dx, i, tip)) in items.into_iter().enumerate() {
            let (q, big) = (c + vec2(dx, 0.), n == 2);
            let rad = if big { 23. } else { 17. };
            let e = ui.interact(Rect::from_center_size(q, Vec2::splat(rad * 2.)), ui.id().with(("ctl", n)), Sense::click()).on_hover_text(tip);
            let lit = (n == 0 && self.prefs.shuffle) || (n == 4 && self.prefs.repeat);
            let p = ui.painter();
            if big || e.hovered() {
                p.circle_filled(q, rad, if big { c::accent() } else { ink(200) });
            }
            icon(p, q, i, if big { c::on_accent() } else if lit { c::accent() } else { c::text() });
            if e.clicked() {
                match n {
                    0 => self.prefs.shuffle ^= true,
                    1 => self.player.step(-1),
                    2 => self.player.toggle(),
                    3 => self.player.step(1),
                    _ => self.prefs.repeat ^= true,
                }
                self.scroll |= matches!(n, 1 | 3);
                self.player.mode(self.prefs.shuffle, self.prefs.repeat);
                self.prefs.save();
            }
        }
        let v = Rect::from_min_size(pos2(r.max.x - 118., c.y - 16.), vec2(118., 32.));
        if v.min.x > c.x + 130. {
            ui.scope_builder(egui::UiBuilder::new().max_rect(v), |ui| self.volume(ui));
        }
    }
    fn genre_chips(&mut self, ui: &mut Ui, all: &[Song]) {
        let mut n: HashMap<u8, usize> = HashMap::new();
        all.iter().for_each(|s| *n.entry(s.genre).or_default() += 1);
        if n.len() < 2 && self.genre.is_none() {
            return;
        }
        let was = self.genre;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4., 4.);
            ui.spacing_mut().interact_size.y = 24.;
            ui.spacing_mut().button_padding = vec2(9., 3.);
            let mut chip = |ui: &mut Ui, g: Option<u8>, name: &str, n: usize| {
                let on = self.genre == g;
                let t = RichText::new(format!("{name} {n}")).size(12.5).color(if on { c::on_accent() } else { c::text() });
                if ui.add(egui::Button::new(t).fill(if on { c::accent() } else { c::raise() }).corner_radius(12.)).clicked() {
                    self.genre = if on { None } else { g };
                }
            };
            chip(ui, None, "All", all.len());
            for (g, name) in crate::genre::LIST {
                if let Some(n) = n.get(&g) {
                    chip(ui, Some(g), name, *n);
                }
            }
        });
        if self.genre != was {
            self.player.only(self.genre);
            (self.songs.1, self.scroll) = (usize::MAX, true);
        }
    }
    fn queue(&mut self, ui: &mut Ui, cur: Option<usize>) {
        ui.add(egui::TextEdit::singleline(&mut self.find).hint_text("Find a song").desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)));
        let all = self.player.songs();
        self.genre_chips(ui, &all);
        ui.add_space(2.);
        if self.songs.0 != self.find || self.songs.1 != all.len() {
            let q = self.find.trim().to_lowercase();
            self.songs = (self.find.clone(), all.len(), (0..all.len()).filter(|i| all[*i].search.contains(&q) && self.genre.is_none_or(|g| all[*i].genre == g)).collect());
        }
        const H: f32 = 50.;
        let mut area = crate::theme::finger(egui::ScrollArea::vertical()).id_salt("songs").auto_shrink(false);
        if std::mem::take(&mut self.scroll)
            && let Some(i) = cur.and_then(|c| self.songs.2.iter().position(|x| *x == c)) {
                area = area.vertical_scroll_offset((i as f32 * H - ui.available_height() / 2.).max(0.));
            }
        let gap = ui.spacing().item_spacing.y;
        let mut hit = None;
        area.show_rows(ui, H - gap, self.songs.2.len(), |ui, rows| {
            for n in rows {
                let i = self.songs.2[n];
                let s = &all[i];
                let (r, e) = ui.allocate_exact_size(vec2(ui.available_width() - 8., H - gap), Sense::click());
                let on = cur == Some(i);
                if on || e.hovered() {
                    ui.painter().rect_filled(r, 6., if on { c::accent().gamma_multiply(0.18) } else { c::hover() });
                }
                let pic = Rect::from_min_size(r.min + vec2(4., 4.), vec2(58., r.height() - 8.));
                ui.painter().rect_filled(pic, 4., c::raise());
                if let Some(t) = self.images.get(&card_key(s.set, &s.osu), || Job::card(s.set, Some(s.osu.clone()))) {
                    images::paint(ui, &t, pic, 4., Color32::WHITE);
                }
                let w = r.width() - 70. - 46.;
                cut(ui, &s.title, bold(13.5), if on { c::accent() } else { c::text() }, r.min + vec2(70., 4.), w);
                cut(ui, &s.artist, FontId::proportional(12.5), c::dim(), r.min + vec2(70., 23.), w);
                ui.painter().text(r.right_center() - vec2(8., 0.), Align2::RIGHT_CENTER, clock(s.length as f32), num(12.5), c::dim());
                if e.clicked() {
                    hit = Some(i);
                }
            }
        });
        if let Some(i) = hit {
            self.player.open(i, true);
        }
    }
    fn tile(&mut self, ui: &mut Ui, r: Rect, t: &Tile) -> (bool, i32) {
        let s = t.set;
        // Whole pixels, or the shadow and the cover part at the edges.
        let r = Rect::from_min_max(r.min.round(), r.max.round());
        let near: Vec<&web::Diff> = s.diffs.iter().filter(|d| self.in_range(d.stars)).collect();
        let known = t.past.and_then(|p| near.iter().find(|d| d.id == p.id));
        let pick = if known.is_some() { known } else { match self.fit {
            Some(c) => near.iter().min_by(|a, b| (a.stars - c).abs().total_cmp(&(b.stars - c).abs())),
            None => near.last(),
        } };
        let Some(pick) = pick.copied().or(s.diffs.last()) else { return (false, 0) };
        if !ui.is_rect_visible(r) {
            return (false, pick.id);
        }
        let e = ui.interact(r, ui.id().with(("tile", s.id, &s.title)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let e = match &t.past {
            Some(p) => e.on_hover_text(p.story(t.file.is_some())),
            None => e,
        };
        let p = ui.painter().clone();
        let big = r.height() > 170.;
        let key = t.file.map_or_else(|| format!("card{}", s.id), |f| card_key(s.id, f));
        p.rect_filled(r, 10., c::raise());
        let img = self.images.get(&key, || Job::card(s.id, t.file.map(Into::into)));
        let img = if big { self.images.get(&format!("hero{}", s.id), || Job::hero(s.id, t.file.map(Into::into))).or(img) } else { img };
        if let Some(i) = img {
            images::paint(ui, &i, r, 10., Color32::from_gray(if e.hovered() { 255 } else { 225 }));
        }
        let dark = |a: u8| Color32::from_rgba_unmultiplied(16, 13, 23, a);
        let cut_y = r.max.y - 10.;
        fade(ui, Rect::from_min_max(pos2(r.min.x, r.min.y + r.height() * 0.22), pos2(r.max.x, cut_y)), [dark(0), dark(0), dark(238), dark(238)]);
        p.rect_filled(Rect::from_min_max(pos2(r.min.x, cut_y), r.max), CornerRadius { nw: 0, ne: 0, sw: 10, se: 10 }, dark(238));
        if e.hovered() {
            p.rect_stroke(r, 10., Stroke::new(1.5, c::accent()), egui::StrokeKind::Inside);
        }
        star_pill(&p, r.min + vec2(9., 9.), pick.stars, false);
        let mut edge = if s.id > 0 {
            let c = pos2(r.max.x - 23., r.min.y + 23.);
            let e = ui.interact(Rect::from_center_size(c, Vec2::splat(32.)), ui.id().with(("listen", s.id, &s.title)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let on = self.preview.as_ref().filter(|p| p.0 == s.id).map(|p| p.1.len());
            p.circle_filled(c, 14., if e.hovered() || on.is_some() { c::accent() } else { dark(190) });
            view::icon(&p, c, if on.is_some() { view::Icon::Pause } else { view::Icon::Play }, if e.hovered() || on.is_some() { c::on_accent() } else { c::text() });
            if let Some((len, true)) = on {
                let k = (self.audio.pos(Slot::Preview) / len.max(0.1)).clamp(0., 1.) as f32;
                let pts = (0..=32).map(|i| c + Vec2::angled(-std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * k * i as f32 / 32.) * 16.5).collect();
                p.add(Shape::line(pts, Stroke::new(2., c::text())));
            }
            if e.clicked() {
                self.listen(s.id);
            }
            r.max.x - 40.
        } else {
            r.max.x
        };
        if self.can_watch(s, pick) {
            let g = p.layout_no_wrap("Autoplay".into(), bold(12.5), c::text());
            let b = Rect::from_min_max(pos2(edge - g.size().x - 24., r.min.y + 10.), pos2(edge - 4., r.min.y + 36.));
            let e = ui.interact(b, ui.id().with(("auto", s.id, &s.title)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Watch a perfect play");
            p.rect_filled(b, 13., if e.hovered() { c::accent() } else { dark(190) });
            p.galley_with_override_text_color(b.center() - g.size() / 2., g, if e.hovered() { c::on_accent() } else { c::text() });
            if e.clicked() {
                self.autoplay(&ui.ctx().clone(), s, pick.id, 0);
            }
            edge = b.min.x;
        }
        let c = pos2(edge - 15., r.min.y + 23.);
        let label = |t: &str, c: Color32| {
            let g = p.layout_no_wrap(t.to_owned(), FontId::proportional(12.), c::ink());
            let mut b = Rect::from_min_size(pos2(edge - g.size().x - 21., r.min.y + 13.), g.size() + vec2(16., 4.));
            if b.min.x < r.min.x + 66. {
                // No place next to the stars: a row below.
                b = Rect::from_min_size(r.min + vec2(9., 36.), b.size());
            }
            p.rect_filled(b, 9.5, c);
            p.galley(b.min + vec2(8., 2.), g, c::ink());
        };
        match status(self.set.lib.as_ref(), s.id) {
            Status::Installed if self.own != Own::Installed => {
                p.circle_filled(c, 10., c::green());
                p.add(Shape::line(vec![c + vec2(-4.5, 0.5), c + vec2(-1.5, 3.5), c + vec2(4.5, -3.5)], Stroke::new(2., c::ink())));
            }
            Status::Missing if self.waiting.contains(&s.id) => label("Waiting", c::accent()),
            Status::InSongs | Status::Downloaded => label("Downloaded", c::amber()),
            _ => {}
        }
        let (x, w) = (r.min.x + 12., r.width() - 24.);
        let y = r.max.y - if big { 82. } else { 62. };
        cut(ui, &s.title, bold(if big { 24. } else { 15. }), c::text(), pos2(x, y), w);
        cut(ui, &if big { format!("{}, mapped by {}", s.artist, s.creator) } else { s.artist.clone() }, FontId::proportional(if big { 14.5 } else { 12.5 }), c::dim(), pos2(x, y + if big { 31. } else { 19. }), w);
        let y = r.max.y - 15.;
        let n = s.diffs.len().min(12) as f32;
        let seg = (w * 0.42 / n - 2.).clamp(3., 16.);
        for (i, d) in s.diffs.iter().rev().take(12).rev().enumerate() {
            let h = if d.id == pick.id { 9. } else { 5. };
            p.rect_filled(Rect::from_min_size(pos2(x + (seg + 2.) * i as f32, y - h / 2.), vec2(seg, h)), 2., star(d.stars));
        }
        let info = [format!("{:.0} BPM", pick.bpm), clock(pick.length as f32), t.right.clone()];
        let info = info.iter().skip(if t.right.is_empty() || big { 0 } else if t.past.is_some() { 2 } else { 1 }).filter(|t| !t.is_empty()).cloned().collect::<Vec<_>>().join("   ");
        p.text(pos2(r.max.x - 12., y), Align2::RIGHT_CENTER, info, num(12.), c::text());
        (e.clicked(), pick.id)
    }
    fn in_range(&self, v: f32) -> bool {
        v >= self.range.0 && (v <= self.range.1 || self.range.1 >= MAX_STAR)
    }
    /// The handle follows the cursor, but the list changes only when the handle is released or held still.
    fn star_slider(&mut self, ui: &mut Ui) {
        let (r, _) = ui.allocate_exact_size(vec2(390., 32.), Sense::hover());
        let b = Rect::from_min_max(pos2(r.min.x + 52., r.center().y - 4.), pos2(r.max.x - 58., r.center().y + 4.));
        let scale = b.width() / MAX_STAR;
        let now = ui.input(|i| i.time);
        let (e, ends, hold) = Stars::LINE.show(ui, egui::Id::new("stars"), b, self.star.ends);
        let held = e.is_pointer_button_down_on() || (self.star.held && ui.input(|i| i.pointer.primary_down()));
        if ends != self.star.ends || (held && !self.star.held) {
            (self.star.ends, self.star.since) = (ends, now);
        }
        if held {
            if now - self.star.since > 0.3 {
                self.range = self.star.range();
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            }
        } else if self.star.held || self.star.range() != self.range {
            self.range = self.star.range();
            self.star.ends = self.range;
        }
        self.star.held = held;
        let shown = self.star.range();
        let at = |v: f32| b.min.x + scale * v;
        if hold.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        let p = ui.painter();
        let bar = |x0: f32, x1: f32, k: f32| {
            let mut m = Mesh::default();
            let n = 40;
            for i in 0..=n {
                let v = x0 + (x1 - x0) * i as f32 / n as f32;
                let c = star(v).gamma_multiply(k);
                m.colored_vertex(pos2(at(v), b.min.y), c);
                m.colored_vertex(pos2(at(v), b.max.y), c);
                if i > 0 {
                    let k = i * 2;
                    m.add_triangle(k - 2, k - 1, k);
                    m.add_triangle(k - 1, k, k + 1);
                }
            }
            p.add(Shape::mesh(m));
        };
        bar(0., self.star.ends.0, 0.22);
        bar(self.star.ends.0, self.star.ends.1, 1.);
        bar(self.star.ends.1, MAX_STAR, 0.22);
        if let Some(c) = self.fit {
            let q = pos2(at(c.min(MAX_STAR)), b.min.y - 5.);
            p.add(Shape::convex_polygon(vec![q, q + vec2(-4., -6.), q + vec2(4., -6.)], c::text(), Stroke::NONE));
        }
        let ends = [(self.star.ends.0, matches!(hold, Some(Hold::Low(_) | Hold::Any(_)))), (self.star.ends.1, matches!(hold, Some(Hold::High(_) | Hold::Any(_))))];
        for (v, hot) in ends {
            p.circle(pos2(at(v), b.center().y), if hot { 9. } else { 8. }, if held && hot { c::accent() } else { c::ink() }, Stroke::new(2.5, c::text()));
        }
        let label = |v: f32| if v >= MAX_STAR { "any★".to_owned() } else { format!("{v:.1}★") };
        put(p, r.left_center(), Align2::LEFT_CENTER, &label(shown.0), num(13.5), c::text());
        put(p, r.right_center(), Align2::RIGHT_CENTER, &label(shown.1), num(13.5), c::text());
    }
    fn chips(&mut self, ui: &mut Ui, own: bool, l: &[Cat]) {
        ui.spacing_mut().item_spacing.x = 6.;
        for c in l {
            let on = self.cats[own as usize] == *c;
            let g = ui.painter().layout_no_wrap(c.name().into(), bold(13.5), if on { c::ink() } else { c::text() });
            let dot = if *c == Cat::Browse { 0. } else { 14. };
            let (r, e) = ui.allocate_exact_size(vec2(g.size().x + 26. + dot, 32.), Sense::click());
            let p = ui.painter();
            p.rect_filled(r, 16., if on { if *c == Cat::Browse { c::text() } else { c.color() } } else if e.hovered() { c::hover() } else { c::raise() });
            if dot > 0. {
                p.circle_filled(pos2(r.min.x + 17., r.center().y), 4., if on { c::ink() } else { c.color() });
            }
            p.galley(pos2(r.min.x + 13. + dot, r.center().y - g.size().y / 2.), g, c::text());
            if e.on_hover_text(c.about()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.cats[own as usize] = *c;
            }
        }
    }
    fn shelf(&mut self, ui: &mut Ui, src: &Src, own: bool, c: Cat, l: &[Ref], hit: &mut Option<(Set, i32)>) {
        let w = ui.available_width() - 10.;
        let cols = ((w / 240.) as usize).max(1);
        let from = (*self.shelf.get(&(own, c)).unwrap_or(&0)).min(l.len().saturating_sub(cols));
        ui.add_space(12.);
        let (r, _) = ui.allocate_exact_size(vec2(w, 28.), Sense::hover());
        let y = r.center().y;
        ui.painter().rect_filled(Rect::from_min_size(pos2(r.min.x, y - 9.), vec2(4., 18.)), 2., c.color());
        let used = cut(ui, c.name(), bold(18.), c::text(), pos2(r.min.x + 13., y - 12.), 300.);
        ui.interact(Rect::from_min_size(r.min, vec2(used + 20., 28.)), ui.id().with(("about", own, c)), Sense::hover()).on_hover_text(c.about());
        let mut x = r.max.x;
        for (n, dir) in [1i32, -1].into_iter().enumerate() {
            let q = Rect::from_center_size(pos2(x - 14., y), Vec2::splat(28.));
            let live = if dir > 0 { from + cols < l.len() } else { from > 0 };
            let e = ui.interact(q, ui.id().with(("arrow", own, c, n)), Sense::click());
            ui.painter().circle_filled(q.center(), 14., if live && e.hovered() { c::hover() } else { c::raise() });
            let (o, k) = (q.center(), dir as f32);
            ui.painter().add(Shape::line(vec![o + vec2(-2.5 * k, -5.), o + vec2(2.5 * k, 0.), o + vec2(-2.5 * k, 5.)], Stroke::new(2., if live { c::text() } else { c::line() })));
            if live && e.clicked() {
                self.shelf.insert((own, c), if dir > 0 { (from + cols).min(l.len() - cols) } else { from.saturating_sub(cols) });
            }
            x -= 34.;
        }
        let all = Rect::from_min_max(pos2(x - 66., y - 12.), pos2(x - 6., y + 12.));
        let e = ui.interact(all, ui.id().with(("all", own, c)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().text(all.right_center(), Align2::RIGHT_CENTER, "See all", bold(13.5), if e.hovered() { c::text() } else { c::dim() });
        if e.clicked() {
            self.cats[own as usize] = c;
        }
        ui.add_space(3.);
        let gap = 12.;
        let cw = (w - gap * (cols as f32 - 1.)) / cols as f32;
        let (r, _) = ui.allocate_exact_size(vec2(w, 146.), Sense::hover());
        for (i, t) in l.iter().skip(from).take(cols).enumerate() {
            let q = Rect::from_min_size(r.min + vec2((cw + gap) * i as f32, 0.), vec2(cw, 146.));
            // One map can be on several shelves: widget ids must differ.
            let Some(t) = &src.tile(*t, c) else { continue };
            let (yes, m) = ui.push_id((c, own), |ui| self.tile(ui, q, t)).inner;
            if yes {
                *hit = Some((t.set.clone(), m));
            }
        }
    }
    fn grid(&mut self, ui: &mut Ui, src: &Src, cat: Cat, l: &[Ref], hit: &mut Option<(Set, i32)>) {
        let w = ui.available_width() - 10.;
        let cols = ((w / 240.) as usize).max(1);
        let (gap, h) = (12., 146.);
        let cw = (w - gap * (cols as f32 - 1.)) / cols as f32;
        let step = h + gap - ui.spacing().item_spacing.y;
        // Every list keeps its own place. Shuffled maps start from the top.
        let id = ("grid", cat, self.own as u8, if cat == Cat::Old { self.old.key } else { (0, 0) });
        crate::theme::finger(egui::ScrollArea::vertical()).id_salt(id).auto_shrink(false).show_rows(ui, step, l.len().div_ceil(cols), |ui, rows| {
            // The end of the found list: ask the website for the next page.
            if rows.end >= l.len().div_ceil(cols) && self.cursor.is_some() && !self.busy && self.own != Own::Installed {
                self.search(&ui.ctx().clone(), true);
            }
            for row in rows {
                let (r, _) = ui.allocate_exact_size(vec2(w, step), Sense::hover());
                for (c, t) in l.iter().skip(row * cols).take(cols).enumerate() {
                    let Some(t) = &src.tile(*t, cat) else { continue };
                    let (yes, m) = self.tile(ui, Rect::from_min_size(r.min + vec2((cw + gap) * c as f32, 0.), vec2(cw, h)), t);
                    if yes {
                        *hit = Some((t.set.clone(), m));
                    }
                }
            }
        });
    }
    fn catalog(&mut self, ui: &mut Ui, src: &Src, own: bool, l: &Lists) -> Option<(Set, i32)> {
        let mut hit = None;
        if let Some(l) = &l.flat {
            let none = if self.cats[own as usize] == Cat::Old { "No maps from that long ago. Pick a shorter time." } else { "Nothing found" };
            ui.label(RichText::new(if l.is_empty() { none.to_owned() } else { format!("{} sets", spaced(l.len() as i32)) }).color(c::dim()));
            self.grid(ui, src, self.cats[own as usize], l, &mut hit);
            return hit;
        }
        crate::theme::finger(egui::ScrollArea::vertical()).auto_shrink(false).id_salt(("shelves", own)).show(ui, |ui| {
            // The big map on top is the first one of the best shelf.
            if let Some(t) = l.shelves.iter().find_map(|(c, l)| src.tile(*l.first()?, *c)) {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 10., 196.), Sense::hover());
                let (yes, m) = ui.push_id("hero", |ui| self.tile(ui, r, &t)).inner;
                if yes {
                    hit = Some((t.set.clone(), m));
                }
            }
            for (c, l) in l.shelves.iter().filter(|s| s.1.len() >= 2) {
                self.shelf(ui, src, own, *c, l, &mut hit);
            }
            ui.add_space(16.);
        });
        hit
    }
    fn style_maps(&mut self, ctx: &egui::Context) {
        let Some(l) = self.set.lib.as_ref().filter(|l| l.maps != self.styled) else { return };
        self.styled = l.maps;
        let maps = l.sets.iter().flat_map(|s| &s.set.diffs).filter_map(|d| Some((d.md5.clone(), d.file.clone()?))).collect();
        let (s, ctx) = (self.styles.clone(), ctx.clone());
        std::thread::spawn(move || s.fill(maps, || ctx.request_repaint(), crate::setup::rest));
    }
    fn volume(&mut self, ui: &mut Ui) {
        let (r, _) = ui.allocate_exact_size(vec2(118., 32.), Sense::hover());
        icon(ui.painter(), r.left_center() + vec2(8., 0.), if self.prefs.player > 0. { Icon::Volume } else { Icon::Muted }, c::dim());
        let b = Rect::from_min_size(r.left_center() + vec2(24., -2.), vec2(88., 4.));
        let e = ui.interact(b.expand2(vec2(5., 12.)), ui.id().with("volume"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if let Some(q) = e.interact_pointer_pos() {
            self.prefs.player = ((q.x - b.min.x) / b.width()).clamp(0., 1.);
            self.audio.volume(Slot::Player, self.prefs.player, 0.);
            self.audio.volume(Slot::Preview, self.prefs.player, 0.);
        }
        if e.drag_stopped() || e.clicked() {
            self.prefs.save();
        }
        let p = ui.painter();
        p.rect_filled(b, 2., Color32::from_white_alpha(50));
        p.rect_filled(Rect::from_min_size(b.min, vec2(b.width() * self.prefs.player, 4.)), 2., c::text());
        p.circle_filled(pos2(b.min.x + b.width() * self.prefs.player, b.center().y), if e.hovered() || e.dragged() { 7. } else { 5.5 }, c::text());
        e.on_hover_text(format!("Volume of previews and the player: {:.0}%", self.prefs.player * 100.));
    }
    fn trainer(&mut self, ctx: &egui::Context, f: &std::path::Path) {
        self.page = Page::Maps;
        self.show_file(ctx, f);
        match &mut self.info {
            Some(i) => i.open_trainer(ctx),
            None => self.say("The Trainer cannot read this map"),
        }
    }
    fn close_view(&mut self) {
        if let Some(v) = self.view.take() {
            v.close();
        }
        (self.tour, self.opening) = (None, None);
    }
    /// Shows what the overlay or the command line asked for. The launcher may have been open for hours.
    fn go(&mut self, ctx: &egui::Context, o: Open) {
        if !matches!(o, Open::Nothing) {
            self.close_view();
            (self.info, self.asking, self.send) = (None, None, None);
        }
        match o {
            Open::Replay { replay, map, at } => {
                (self.page, self.at) = (Page::Replays, at);
                self.watch(ctx, replay, Some(map));
            }
            Open::Auto(map) => {
                self.page = Page::Maps;
                self.auto = Some(AutoAsk { diffs: if map.starts_with(config::data_dir()) { vec![] } else { near(&map) }, from: None });
                self.start(ctx, view::Play::Auto(0), map);
            }
            // Before the maps are read there is nothing to open.
            Open::Trainer(f) if self.set.lib.is_some() => self.trainer(ctx, &f),
            o => self.after = o,
        }
    }
    /// Into the tray. The process stays, but it draws nothing and gives its memory back.
    fn hide(&mut self, ctx: &egui::Context) {
        self.close_view();
        self.stop_preview();
        // Nobody looks at the open chat any more: its messages must not count as read.
        self.social.leave();
        self.images.reset();
        (self.hidden, self.asking, self.info, self.send) = (true, None, None, None);
        if !win::tray(true) {
            // There is no tray: do not lose the window.
            self.hidden = false;
            return ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        if !std::mem::replace(&mut self.set.cfg.tray_told, true) {
            self.set.store();
            self.notice(ctx, Notice { title: "osu! HUD is in the tray".into(), text: "Click the icon to open it. A right click closes it.".into(), ..Default::default() }, None);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        crate::setup::resting(true);
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(2));
            if crate::setup::is_resting() {
                win::trim();
            }
        });
    }
    /// A card on the screen. A click on it opens the launcher.
    fn notice(&mut self, ctx: &egui::Context, n: Notice, chat: Option<(Room, String)>) {
        self.pinged = chat;
        let (tx, ctx) = (self.calls.0.clone(), ctx.clone());
        notice::show(n, move || {
            let _ = tx.send(win::Call::Note);
            ctx.request_repaint();
        });
    }
    /// osu! is on the screen: it shows chat messages itself, and nothing may cover a map.
    fn in_game() -> bool {
        win::find_osu().is_some_and(|p| p == win::foreground())
    }
    /// Private messages become notifications, whether the window is open or not, one after another.
    fn ping(&mut self, ctx: &egui::Context) {
        let front = !self.hidden && ctx.input(|i| i.viewport().focused != Some(false) && i.viewport().minimized != Some(true));
        let here = front && self.page == Page::Friends && self.view.is_none() && self.info.is_none() && self.asking.is_none();
        let note = self.social.poll(ctx, &self.set.auth, here);
        self.note = note.or(self.note.take());
        if !self.set.cfg.pings {
            let last = self.social.pings.drain(..).last();
            self.note = last.filter(|_| front).map(|p| format!("{}: {}", p.name, p.text.chars().take(80).collect::<String>())).or(self.note.take());
        }
        if self.social.pings.is_empty() {
            return;
        }
        if Self::in_game() {
            return self.social.pings.clear();
        }
        if win::quiet() || notice::busy() {
            return ctx.request_repaint_after(Duration::from_secs(2));
        }
        if let Some(p) = Ping::next(&mut self.social.pings) {
            let chat = Some((p.room, p.name.clone()));
            self.notice(ctx, Notice { title: p.name, text: p.text, from: "osu! chat", pic: p.pic }, chat);
            ctx.request_repaint_after(Duration::from_secs(6));
        }
    }
    fn reveal(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.hidden) {
            win::tray(false);
            notice::clear();
            crate::setup::resting(false);
            self.fit = comfort();
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
        win::front();
    }
    fn answer(&mut self, ctx: &egui::Context, c: win::Call) {
        match c {
            win::Call::Show => self.reveal(ctx),
            win::Call::Note => {
                self.reveal(ctx);
                if let Some((k, name)) = self.pinged.take() {
                    self.close_view();
                    (self.page, self.info, self.asking, self.send) = (Page::Friends, None, None, None);
                    self.social.open_chat(k, &name);
                }
            }
            // A video would be lost: show what is going on.
            win::Call::Exit | win::Call::All if export::busy() => (self.asking, _) = (Some(false), self.reveal(ctx)),
            win::Call::Exit => win::leave(),
            win::Call::All => {
                win::stop_all();
                win::leave()
            }
            win::Call::Args(a) => match a.first().map(String::as_str) {
                Some("--quit") if self.hidden && !export::busy() => win::exit(),
                Some("--quit") => {}
                Some("--back") if !self.hidden => {}
                _ => {
                    self.reveal(ctx);
                    self.go(ctx, Open::parse(&a));
                }
            },
        }
    }
    /// The close button and Alt + F4.
    fn closing(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        match self.set.cfg.close {
            // Everything is saved already. The usual way out cleans up after drivers, and that can hang without a window.
            config::Close::Exit if !export::busy() => win::leave(),
            config::Close::Tray => self.hide(ctx),
            _ => {
                self.asking = Some(self.asking.unwrap_or(false));
                // It can be closed from the taskbar while it is minimized.
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
    }
    fn ask_close(&mut self, ctx: &egui::Context) {
        let Some(mut always) = self.asking else { return };
        let (mut pick, mut all) = (None, false);
        let (hud, wait) = (win::overlay_running(), win::watching());
        let out = window("closing").show(ctx, |ui| {
            ui.set_width(400.);
            ui.label(RichText::new("Close osu! HUD?").font(bold(19.)));
            ui.add_space(4.);
            if export::busy() {
                ui.label(RichText::new("A video is being saved. If you close the program now, it will be lost.").color(c::amber()));
            }
            ui.label(RichText::new("In the tray the launcher stays ready: Trainer and Autoplay from the overlay open in it at once.").color(c::dim()));
            if hud || wait {
                let t = if hud { "The overlay in osu! is running. Close keeps it until osu! is closed." } else { "“Start with osu!” is on, so a small osu-hud process waits for osu!. Close keeps it." };
                ui.add_space(4.);
                ui.label(RichText::new(t).color(c::dim()));
            }
            ui.add_space(10.);
            ui.horizontal(|ui| {
                ui.spacing_mut().interact_size.y = 34.;
                if crate::ui::main_button(ui, "Hide in tray", true) {
                    pick = Some(config::Close::Tray);
                }
                if ui.button("Close").clicked() {
                    pick = Some(config::Close::Exit);
                }
                if (hud || wait) && ui.button("Close everything").clicked() {
                    (pick, all) = (Some(config::Close::Exit), true);
                }
                if ui.button("Cancel").clicked() {
                    pick = Some(config::Close::Ask);
                }
            });
            ui.add_space(8.);
            check(ui, &mut always, "Do not ask again");
        });
        self.asking = Some(always);
        if out.should_close() {
            pick = Some(config::Close::Ask);
        }
        let Some(p) = pick else { return };
        self.asking = None;
        if always && p != config::Close::Ask {
            self.set.cfg.close = p;
            self.set.store();
        }
        match p {
            config::Close::Ask => {}
            config::Close::Tray => self.hide(ctx),
            config::Close::Exit => {
                if all {
                    win::stop_all();
                }
                win::leave()
            }
        }
    }
    /// A window about a new version. The Update button on the left stays in any case.
    fn show_news(&mut self, ctx: &egui::Context) {
        use crate::update::{State, VERSION};
        let today = web::today() as i32;
        if let State::Found(n) = &self.set.update.state {
            let later = &self.set.cfg.later;
            if self.told != n.version {
                self.told = n.version.clone();
                self.news = (self.set.cfg.news && !(later.0 == n.version && later.1 == today)).then_some(false);
            }
        }
        let Some(mut never) = self.news else { return };
        let Some((version, part)) = self.set.update.button().map(|(v, p)| (v.to_owned(), p)) else { return self.news = None };
        let page = if let State::Found(n) = &self.set.update.state { n.page.clone() } else { String::new() };
        let (mut close, mut load) = (false, false);
        let out = window("news").show(ctx, |ui| {
            ui.set_width(380.);
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Version {version} is out")).font(bold(19.)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (r, e) = ui.allocate_exact_size(vec2(28., 28.), Sense::click());
                    let e = e.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Not now");
                    if e.hovered() {
                        ui.painter().rect_filled(r, 6., c::hover());
                    }
                    let s = Stroke::new(1.8, if e.hovered() { c::text() } else { c::dim() });
                    for d in [vec2(5., 5.), vec2(5., -5.)] {
                        ui.painter().line_segment([r.center() - d, r.center() + d], s);
                    }
                    close = e.clicked();
                });
            });
            ui.label(RichText::new(format!("You have {VERSION}. The launcher downloads the new version, installs it and starts again.")).color(c::dim()));
            if let Some(e) = &self.set.update.error {
                ui.label(RichText::new(e).color(c::red()));
            }
            ui.add_space(10.);
            ui.horizontal(|ui| {
                ui.spacing_mut().interact_size.y = 34.;
                match part {
                    Some(k) => _ = ui.add(egui::ProgressBar::new(k).desired_height(12.).fill(c::accent()).text("")),
                    None => {
                        load = crate::ui::main_button(ui, "Update", true);
                        if !page.is_empty() && ui.button("What is new").clicked() {
                            win::open(&page);
                        }
                    }
                }
            });
            ui.add_space(8.);
            check(ui, &mut never, "Do not show this again");
        });
        self.news = Some(never);
        if load {
            let c = ctx.clone();
            self.set.update.download(move || c.request_repaint());
        }
        if close || out.should_close() {
            self.news = None;
            self.set.cfg.later = (version, today);
        }
        if close || out.should_close() || load {
            self.set.cfg.news &= !never;
            self.set.store();
        }
    }
    fn show_file(&mut self, ctx: &egui::Context, f: &std::path::Path) {
        let set = self.set.lib.iter().flat_map(|l| l.sets.iter()).find(|s| s.file.parent() == f.parent()).map(|s| s.set.clone());
        // osu! has not told about this map yet: read its folder.
        let set = set.or_else(|| crate::setup::from_folder(f.parent()?).map(|s| s.set));
        if let Some(s) = set {
            let id = s.diffs.iter().find(|d| d.file.as_deref() == Some(f)).or(s.diffs.last()).map_or(0, |d| d.id);
            self.show_info(ctx, s, id);
        }
    }
    fn maps(&mut self, ui: &mut Ui) {
        ui.spacing_mut().interact_size.y = 32.;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Maps").font(bold(25.)));
            ui.add_space(8.);
            ui.add(egui::TextEdit::singleline(&mut self.text).hint_text("Title, artist, tag, bpm>180…").desired_width((ui.available_width() - 420.).clamp(180., 420.)).margin(egui::Margin::symmetric(10, 6))).on_hover_text(crate::find::HELP);
            crate::ui::seg(ui, &mut self.own, &[(Own::All, "All"), (Own::Installed, "Installed"), (Own::Missing, "Not installed")]);
            let on = self.pick != (None, 0) || self.range != (0., MAX_STAR);
            let e = ui.add(egui::Button::new(RichText::new("Filters").color(if on { c::accent() } else { c::text() })).fill(if self.filters { c::hover() } else { c::raise() }));
            if e.clicked() {
                self.filters ^= true;
            }
        });
        let mine = self.own == Own::Installed;
        let mut cats = match self.own {
            Own::Installed => vec![Cat::Browse, Cat::Fit, Cat::Old, Cat::Unplayed, Cat::New, Cat::Fast, Cat::Short, Cat::Long],
            Own::All => vec![Cat::Browse, Cat::Fit, Cat::Old, Cat::Hot, Cat::New, Cat::Unplayed, Cat::Fast, Cat::Short, Cat::Long],
            Own::Missing => vec![Cat::Browse, Cat::Fit, Cat::Old, Cat::Hot, Cat::New, Cat::Fast, Cat::Short, Cat::Long],
        };
        cats.retain(|c| *c != Cat::Fit || self.fit.is_some());
        if !cats.contains(&self.cats[mine as usize]) {
            self.cats[mine as usize] = Cat::Browse;
        }
        // In a small window the chips take two rows, and there is no place for the volume.
        let small = ui.available_width() < 820.;
        ui.horizontal_wrapped(|ui| {
            self.chips(ui, mine, &cats);
            if small {
                return;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(10.);
                if ui.available_width() > 124. {
                    self.volume(ui);
                }
            });
        });
        if self.filters {
            ui.horizontal_wrapped(|ui| {
                self.star_slider(ui);
                egui::ComboBox::from_id_salt("genre").width(112.).height(420.).selected_text(crate::find::genre_name(self.pick.0)).show_ui(ui, |ui| crate::find::genres(ui, &mut self.pick.0));
                egui::ComboBox::from_id_salt("style").width(124.).height(420.).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).truncate().selected_text(if self.pick.1 == 0 { "Any style".into() } else { Style::names(self.pick.1) }).show_ui(ui, |ui| crate::find::styles(ui, &mut self.pick.1));
                if (self.pick != (None, 0) || self.range != (0., MAX_STAR)) && !self.star.held && ui.button("Reset").clicked() {
                    (self.star, self.range, self.pick) = (Stars::default(), (0., MAX_STAR), (None, 0));
                }
                if !mine && ui.add_enabled(!self.busy, egui::Button::new("Reload")).on_hover_text("Ask the osu! website for new maps").clicked() {
                    self.load(ui.ctx(), true);
                }
            });
        }
        self.ask_site(ui.ctx());
        let old = self.cats[mine as usize] == Cat::Old;
        if old {
            self.ask_old(ui.ctx());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Not played for").color(c::dim()));
                let mut hit = crate::ui::seg(ui, &mut self.old.key.0, &crate::nostalgia::AGES);
                if ui.add(egui::Button::new(RichText::new("Shuffle").font(bold(14.)).color(c::on_accent())).fill(c::accent())).on_hover_text("Other random maps").clicked() {
                    self.old.key.1 = fastrand::u64(..);
                    hit = true;
                }
                if hit {
                    self.rev += 1;
                }
                if self.old.busy {
                    ui.label(RichText::new("Asking the osu! website about maps you no longer have…").color(c::dim()));
                } else if let Some(n) = &self.old.note {
                    ui.label(RichText::new(n).color(c::red()));
                }
            });
        }
        let say = |ui: &mut Ui, t: &str, c: Color32| _ = ui.label(RichText::new(t).color(c));
        if self.pick.1 != 0 && self.styles.left() > 0 {
            say(ui, &format!("Reading the styles of your maps, {} left", spaced(self.styles.left() as i32)), c::dim());
            ui.ctx().request_repaint_after(Duration::from_millis(400));
        }
        if self.busy && !mine && !old {
            say(ui, "Loading…", c::dim());
        }
        if let Some(e) = self.net_error.as_ref().filter(|_| !mine && !old) {
            say(ui, e, c::red());
        }
        if mine && self.set.lib.is_none() {
            return say(ui, "Reading maps… If the osu! folder is not found, set it in Settings.", c::dim());
        }
        if !mine && self.set.auth.refresh.is_empty() && !Find::parse(&self.text, self.pick.0, self.pick.1).is_empty() {
            say(ui, "Without sign-in only recent and installed maps are searched.", c::dim());
        }
        // Drawing needs the whole launcher, so the lists are taken out of it for a moment.
        let src = Src { own: self.set.lib.as_ref().map(|l| l.sets.clone()).unwrap_or_default(), pool: std::mem::take(&mut self.pool), found: self.found.take(), old: std::mem::take(&mut self.old.web) };
        self.sort_maps(&src, &cats);
        let lists = self.lists.clone();
        let hit = self.catalog(ui, &src, mine, &lists);
        (self.pool, self.found, self.old.web) = (src.pool, src.found, src.old);
        if let Some((s, m)) = hit {
            // An old map from the website comes with one difficulty only: ask for the whole set.
            let part = self.old.web.iter().find(|o| o.0.id == s.id).and_then(|o| o.0.diffs.first()).map(|d| d.md5.clone());
            match part.filter(|p| !p.is_empty() && self.social.online()) {
                Some(md5) => self.social.lookup(&md5),
                None => self.show_info(ui.ctx(), s, m),
            }
        }
    }
    /// Fills the lists again, but only when something they depend on has changed: a big library takes a while.
    fn sort_maps(&mut self, src: &Src, cats: &[Cat]) {
        use std::hash::{Hash, Hasher};
        let own = self.own;
        let mine = own == Own::Installed;
        let cat = self.cats[mine as usize];
        let mut h = std::hash::DefaultHasher::new();
        let left = if self.pick.1 != 0 { self.styles.left().div_ceil(200) } else { 0 };
        (&self.text, self.pick.0, self.pick.1, own as u8, cat, self.rev, left).hash(&mut h);
        (self.range.0.to_bits(), self.range.1.to_bits(), self.fit.map(f32::to_bits), cats.len(), web::today() as i32).hash(&mut h);
        let key = h.finish();
        if self.lists.key == key {
            return;
        }
        let q = Find::parse(&self.text, self.pick.0, self.pick.1);
        let fits = |s: &Set| -> bool {
            if q.is_empty() {
                return true;
            }
            let low = |t: &str| if q.names() { t.to_lowercase() } else { String::new() };
            let (ar, ti, cr) = (low(&s.artist), low(&s.title), low(&s.creator));
            let g = self.social.genres.get(&s.id).copied().unwrap_or(s.genre);
            let rows = s.diffs.iter().map(|d| Row { stars: d.stars, ar: d.ar, od: d.od, cs: d.cs, hp: d.hp, bpm: d.bpm, length: d.length, circles: d.circles, sliders: d.sliders, version: &d.version, md5: &d.md5 });
            !q.hits(&Doc { hay: &s.hay, artist: &ar, title: &ti, creator: &cr, genre: crate::genre::known(g) }, rows, Some(&self.styles)).is_empty()
        };
        let stars = |s: &Set| s.diffs.iter().any(|d| self.in_range(d.stars));
        let lib = self.set.lib.as_ref();
        // The search is the slow part and is the same for all categories.
        let own_ok: Vec<usize> = (0..src.own.len()).filter(|i| stars(&src.own[*i].set) && fits(&src.own[*i].set)).collect();
        let web_ok = |s: &Set| stars(s) && (own != Own::Missing || status(lib, s.id) != Status::Installed);
        let new: Vec<Ref> = match &src.found {
            // The website has already searched, and its order is the best one.
            Some(f) => (0..f.len()).filter(|i| web_ok(&f[*i])).map(Ref::Found).collect(),
            None => (0..src.pool.len()).filter(|i| web_ok(&src.pool[*i]) && fits(&src.pool[*i])).map(Ref::Pool).collect(),
        };
        let hot: Vec<Ref> = if src.found.is_some() {
            new.clone()
        } else {
            let ok: HashSet<usize> = new.iter().filter_map(|r| if let Ref::Pool(i) = r { Some(*i) } else { None }).collect();
            self.hot.iter().filter(|i| ok.contains(i)).map(|i| Ref::Pool(*i)).collect()
        };
        let list = |c: Cat| -> Vec<Ref> {
            if c == Cat::Old {
                let ids: HashMap<i32, usize> = if own == Own::Missing { HashMap::new() } else { own_ok.iter().map(|i| (src.own[*i].set.id, *i)).collect() };
                let l = crate::nostalgia::old(ids.values().filter_map(|i| src.own[*i].past).collect(), self.old.key.0, crate::nostalgia::now(), self.old.key.1);
                let web = (0..src.old.len()).filter(|i| own != Own::Installed && stars(&src.old[*i].0) && fits(&src.old[*i].0)).map(Ref::Old);
                return l.iter().take(36).map(|p| Ref::Own(ids[&p.set])).chain(web).collect();
            }
            let local = || own_ok.iter().filter(|i| c.fits(&src.own[**i].set, self.fit, src.own[**i].unplayed)).map(|i| Ref::Own(*i));
            // Without the website "All" still shows what is installed.
            if mine || c == Cat::Unplayed || (own == Own::All && c != Cat::Hot && src.found.is_none() && src.pool.is_empty()) {
                return local().collect();
            }
            let set = |r: &Ref| match r {
                Ref::Found(i) => &src.found.as_ref().unwrap()[*i],
                Ref::Pool(i) => &src.pool[*i],
                Ref::Own(i) => &src.own[*i].set,
                Ref::Old(i) => &src.old[*i].0,
            };
            let mut l: Vec<Ref> = if c == Cat::New { &new } else { &hot }.iter().filter(|r| c.fits(set(r), self.fit, false)).copied().collect();
            // A search over all maps also finds old installed ones that the fresh list does not have.
            if own == Own::All && !q.is_empty() {
                let ids: HashSet<i32> = l.iter().map(|r| set(r).id).collect();
                l.extend(local().filter(|r| !ids.contains(&set(r).id)));
            }
            l
        };
        // Found maps go to a grid: on shelves they would be lost.
        let flat = (cat != Cat::Browse || !q.is_empty() || src.found.is_some()).then(|| list(cat));
        let shelves = if flat.is_some() { vec![] } else { cats[1..].iter().map(|c| (*c, list(*c))).collect() };
        self.lists = Arc::new(Lists { key, flat, shelves });
    }
    fn replays(&mut self, ui: &mut Ui) {
        ui.spacing_mut().interact_size.y = 32.;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Replays").font(bold(25.)));
            ui.add_space(8.);
            crate::ui::seg(ui, &mut self.mistakes, &[(false, "All replays"), (true, "My mistakes")]);
        });
        ui.add_space(2.);
        if self.mistakes {
            let user = self.set.cfg.user.as_deref().map(|u| u.split(',').next().unwrap_or(u).to_owned());
            let old = self.set.cfg.hidden_players.len();
            let t = self.trends.show(ui, self.set.replays.as_deref(), user.as_deref(), &mut self.set.cfg.hidden_players);
            if old != self.set.cfg.hidden_players.len() {
                self.set.store();
            }
            if t.is_some() {
                self.tour = t;
                self.example(&ui.ctx().clone());
            }
            return;
        }
        let mut file = None;
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.rfind).hint_text("Map or player").desired_width(260.).margin(egui::Margin::symmetric(10, 6)));
            if ui.button("Open .osr file").on_hover_text("Or drop it onto the window").clicked() {
                file = crate::setup::pick_replay();
            }
            if self.social.online() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(10.);
                    match self.social.got {
                        Some((_, 0)) => _ = ui.label(RichText::new("Checking osu!…").color(c::dim())),
                        Some((n, all)) => _ = ui.label(RichText::new(format!("Downloading {} of {all}…", n + 1)).color(c::dim())),
                        None => {
                            if ui.button("Get my replays from osu!").on_hover_text("Your top 100, if osu! still keeps them. One every 7 seconds.").clicked() {
                                self.social.fetch_replays();
                            }
                        }
                    }
                });
            }
        });
        ui.add_space(4.);
        if let Some(f) = file {
            self.open_file(ui.ctx(), f);
        }
        let Some(l) = self.set.replays.take() else {
            ui.label(RichText::new("Reading replays…").color(c::dim()));
            return;
        };
        self.year_cards(ui, &l);
        let q = self.rfind.trim().to_lowercase();
        let list: Vec<&Rep> = l.iter().filter(|r| r.search.contains(&q) && self.year.is_none_or(|y| crate::setup::year(r.head.date) == y)).collect();
        if list.is_empty() {
            ui.label(RichText::new(if self.year.is_some() { "No replays from this year on this computer." } else if q.is_empty() { "No replays yet. osu! saves one after every map you pass." } else { "Nothing found." }).color(c::dim()));
        }
        let hit = rows(ui, &mut self.images, &list, true);
        if let Some((i, RowAct::Map)) = hit
            && let Some(f) = list[i].file.clone() {
                // Put the list back before opening the page.
                drop(list);
                self.set.replays = Some(l);
                return self.show_file(&ui.ctx().clone(), &f);
            }
        if let Some((i, RowAct::Save)) = hit {
            let osu = self.osu_dir().unwrap_or_default();
            if list[i].head.path.starts_with(osu.join("Replays")) {
                win::reveal(&list[i].head.path);
            } else {
                match crate::setup::save_replay(&osu, list[i]) {
                    Ok(f) => self.say(format!("Saved to osu!, Replays: {}", f.file_name().unwrap_or_default().to_string_lossy())),
                    Err(e) => self.say(format!("Could not save the replay: {e}")),
                }
            }
        }
        if let Some((i, RowAct::Send)) = hit {
            let (q, ctx) = (list[i], ui.ctx().clone());
            let mods = mods::name(q.head.mods);
            let title = format!("{}{}{}", q.title, if q.version.is_empty() { String::new() } else { format!(" [{}]", q.version) }, if mods.is_empty() { mods } else { format!(" +{mods}") });
            let i = crate::send::Item { file: q.head.path.clone(), title, player: q.head.player.clone(), acc: q.head.acc(), miss: q.head.hits[3] };
            self.send = Some(crate::send::Picker::new(i, move || ctx.request_repaint()));
        }
        if let Some((i, RowAct::Open)) = hit {
            let (r, m, md5) = (list[i].head.path.clone(), list[i].file.clone(), list[i].head.md5.clone());
            if m.is_none() && self.social.online() {
                self.say("Looking for the map on osu!…");
                self.social.lookup(&md5);
            } else {
                self.watch(ui.ctx(), r, m);
            }
        }
        drop(list);
        self.set.replays = Some(l);
    }
    fn year_cards(&mut self, ui: &mut Ui, l: &[Rep]) {
        let mut reps: std::collections::BTreeMap<i32, u32> = Default::default();
        l.iter().filter(|r| r.head.date > 1_167_600_000).for_each(|r| *reps.entry(crate::setup::year(r.head.date)).or_default() += 1);
        let mut all: std::collections::BTreeSet<i32> = reps.keys().copied().collect();
        all.extend(self.set.years.iter().map(|y| y.year));
        all.extend(self.social.years.keys());
        if all.is_empty() {
            return;
        }
        let mut area = crate::theme::finger(egui::ScrollArea::horizontal()).id_salt("years").auto_shrink([false, true]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        if let Some(x) = self.slide.take() {
            area = area.horizontal_scroll_offset(x);
        }
        // The wheel moves the years sideways.
        ui.style_mut().always_scroll_the_only_direction = true;
        let out = area.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.;
                for y in all.into_iter().rev() {
                    let (r, e) = ui.allocate_exact_size(vec2(186., 112.), Sense::click());
                    let on = self.year == Some(y);
                    let p = ui.painter().clone();
                    p.rect_filled(r, 9., if e.hovered() || on { c::hover() } else { c::raise() });
                    if on {
                        p.rect_stroke(r, 9., Stroke::new(1.5, c::accent()), egui::StrokeKind::Inside);
                    }
                    let (x, end) = (r.min.x + 12., r.max.x - 12.);
                    p.text(pos2(x, r.min.y + 8.), Align2::LEFT_TOP, y.to_string(), bold(20.), if on { c::accent() } else { c::text() });
                    let n = reps.get(&y).copied().unwrap_or(0);
                    p.text(pos2(end, r.min.y + 13.), Align2::RIGHT_TOP, format!("{n} replay{}", if n == 1 { "" } else { "s" }), FontId::proportional(12.5), c::dim());
                    let s = self.set.years.iter().find(|s| s.year == y);
                    let plays = self.social.years.get(&y);
                    let row = |i: f32, k: &str, v: String, c: Color32| {
                        let y = r.min.y + 38. + i * 17.;
                        p.text(pos2(x, y), Align2::LEFT_TOP, k, FontId::proportional(12.5), c::dim());
                        put(&p, pos2(end, y), Align2::RIGHT_TOP, &v, num(12.5), c);
                    };
                    match plays {
                        Some(n) => row(0., "Plays", spaced(*n as i32), c::text()),
                        None => row(0., "Local scores", s.map_or("–".into(), |s| spaced(s.count as i32)), c::text()),
                    }
                    row(1., "Accuracy", s.map_or("–".into(), |s| format!("{:.2}%", s.acc)), c::text());
                    let st = s.filter(|s| s.stars > 0.);
                    row(2., "Stars avg / max", st.map_or("–".into(), |s| format!("{:.1} / {:.1}★", s.stars, s.hard)), st.map_or(c::dim(), |s| star(s.hard)));
                    let b = s.and_then(|s| s.best.as_ref());
                    row(3., "Best", b.map_or("–".into(), |b| format!("{:.0} pp", b.0)), c::accent());
                    let tip = b.map_or("Local scores of this year. Maps you deleted are not counted in stars and pp.".to_owned(), |b| format!("Best: {}. Counted from scores saved on this computer.", b.1));
                    if e.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.year = if on { None } else { Some(y) };
                    }
                }
            });
        });
        let (x, view) = (out.state.offset.x, Rect::from_min_size(out.inner_rect.min, vec2(out.inner_rect.width(), 112.)));
        let end = (out.content_size.x - view.width()).max(0.);
        for (dir, on) in [(-1., x > 1.), (1., x < end - 1.)] {
            if !on {
                continue;
            }
            let c = pos2(if dir < 0. { view.min.x + 18. } else { view.max.x - 18. }, view.center().y);
            let e = ui.interact(Rect::from_center_size(c, Vec2::splat(36.)), ui.id().with(("slide", dir as i32)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let (a, b) = if dir < 0. { (view.min.x, view.min.x + 54.) } else { (view.max.x, view.max.x - 54.) };
            let mut m = Mesh::default();
            for (vx, al) in [(a, 235), (b, 0)] {
                m.colored_vertex(pos2(vx, view.min.y), ink(al));
                m.colored_vertex(pos2(vx, view.max.y), ink(al));
            }
            m.add_triangle(0, 1, 2);
            m.add_triangle(1, 2, 3);
            ui.painter().add(Shape::mesh(m));
            ui.painter().circle_filled(c, 15., if e.hovered() { c::accent() } else { c::hover() });
            ui.painter().add(Shape::line(vec![c + vec2(-2.5 * dir, -5.), c + vec2(2.5 * dir, 0.), c + vec2(-2.5 * dir, 5.)], Stroke::new(2., if e.hovered() { c::on_accent() } else { c::text() })));
            if e.clicked() {
                self.slide = Some((x + dir * 194. * 3.).clamp(0., end));
                ui.ctx().request_repaint();
            }
        }
        ui.add_space(4.);
    }
    fn info(&mut self, ui: &mut Ui) {
        let Some(mut i) = self.info.take() else { return };
        let st = status(self.set.lib.as_ref(), i.set.id);
        let sel = i.diff().map(|d| d.md5.clone()).unwrap_or_default();
        let reps: Vec<&Rep> = self.set.replays.iter().flatten().filter(|r| r.head.md5 == sel).collect();
        let direct = match self.set.cfg.get {
            Get::Auto => self.set.lib.as_ref().is_some_and(|l| l.supporter),
            g => g == Get::Direct,
        };
        let full = self.set.lib.as_ref().is_some_and(|l| l.full.contains(&i.set.id));
        let ask = i.show(ui, &mut self.images, st, full, self.waiting.contains(&i.set.id), direct, self.preview.as_ref().is_some_and(|p| p.0 == i.set.id), self.making.is_some(), &mut self.prefs.offset, &reps);
        let (set, map) = (i.set.id, i.diff().map_or(0, |d| d.id));
        let ctx = ui.ctx().clone();
        let watch = if let Some(InfoAsk::Replay(n)) = ask { Some((reps[n].head.path.clone(), reps[n].file.clone())) } else { None };
        let mut keep = true;
        let (file, ms) = (i.diff().and_then(|d| d.file.clone()), -self.prefs.offset as f64);
        match ask {
            Some(InfoAsk::Back) => keep = false,
            Some(InfoAsk::Get) => self.open(&ctx, set, map),
            Some(InfoAsk::Site) => win::open(format!("https://osu.ppy.sh/beatmapsets/{set}#osu/{map}")),
            // An installed map has the whole song, the website only 10 seconds.
            Some(InfoAsk::Listen) => {
                let dir = i.set.diffs.iter().find_map(|d| Some(d.file.as_deref()?.parent()?.to_owned()));
                match dir.and_then(|f| self.player.songs().iter().position(|s| s.osu.parent() == Some(&f))) {
                    Some(n) => {
                        self.stop_preview();
                        self.player.open(n, true);
                        (self.page, self.scroll, keep) = (Page::Home, true, false);
                    }
                    None => self.listen(set),
                }
            }
            Some(InfoAsk::Auto(m)) => self.autoplay(&ctx, &i.set, map, m),
            Some(InfoAsk::Train(w)) => {
                self.prefs.save();
                if let Some(f) = file {
                    self.make(&ctx, move |osu| crate::trainer::send(&osu, &f, &w, ms).map(Made::Sent));
                }
            }
            Some(InfoAsk::TrainAuto(w)) => {
                if let Some(f) = file {
                    self.make(&ctx, move |osu| crate::trainer::preview(&osu, &f, &w, ms).map(|f| Made::Watch(f, w.mods())));
                }
            }
            Some(InfoAsk::Practice) => {
                if let Some(f) = file {
                    self.make(&ctx, move |osu| crate::practice::send(&osu, &f, None).map(Made::Sent));
                }
            }
            Some(InfoAsk::Replay(_)) | None => {}
        }
        if keep {
            self.info = Some(i);
        } else {
            self.stop_preview();
        }
        if let Some((r, m)) = watch {
            self.watch(&ctx, r, m);
        }
    }
}
fn card_key(set: i32, osu: &std::path::Path) -> String {
    if set > 0 { format!("card{set}") } else { osu.display().to_string() }
}
#[derive(Clone, Copy, PartialEq)]
pub enum RowAct {
    Open,
    Map,
    Save,
    Send,
}
pub fn rows(ui: &mut Ui, images: &mut Images, list: &[&Rep], tools: bool) -> Option<(usize, RowAct)> {
    const H: f32 = 58.;
    let (gap, mut hit) = (ui.spacing().item_spacing.y, None);
    crate::theme::finger(egui::ScrollArea::vertical()).id_salt("replays").auto_shrink(false).show_rows(ui, H - gap, list.len(), |ui, range| {
        for i in range {
            let q = list[i];
            let (r, e) = ui.allocate_exact_size(vec2(ui.available_width() - 10., H - gap), Sense::click());
            let ok = q.file.is_some();
            let e = if ok { e } else { e.on_hover_text("The map is not installed. Click to find it on osu!") };
            let e = if ok { e.on_hover_cursor(egui::CursorIcon::PointingHand) } else { e };
            ui.painter().rect_filled(r, 7., if e.hovered() && ok { c::hover() } else { c::raise() });
            let pic = Rect::from_min_size(r.min, vec2(92., r.height()));
            if let Some(f) = &q.file
                && let Some(t) = images.get(&card_key(q.set, f), || Job::card(q.set, q.file.clone())) {
                    images::paint(ui, &t, pic, CornerRadius { nw: 7, sw: 7, ne: 0, se: 0 }, Color32::WHITE);
                }
            let (h, y) = (&q.head, r.center().y);
            let mut right = r.max.x - 14.;
            if tools {
                let saved = h.path.parent().is_some_and(|d| d.ends_with("Replays"));
                for (t, tip, a, on) in [(if saved { "Folder" } else { "Save" }, if saved { "Show the .osr file" } else { "Save as .osr to the osu! Replays folder" }, RowAct::Save, true), ("Map", "Open the map page", RowAct::Map, ok), ("Send", "Send to a friend", RowAct::Send, true)] {
                    let b = Rect::from_min_size(pos2(right - 58., y - 14.), vec2(58., 28.));
                    if on {
                        // Drawn by hand: a normal button would shift the next row.
                        let e = ui.interact(b, ui.id().with((t, i)), Sense::click()).on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(b, 6., if e.hovered() { c::accent() } else { c::line() });
                        ui.painter().text(b.center(), Align2::CENTER_CENTER, t, FontId::proportional(13.), if e.hovered() { c::on_accent() } else { c::text() });
                        if e.clicked() {
                            hit = Some((i, a));
                        }
                    }
                    right -= 64.;
                }
                right -= 8.;
            }
            let p = ui.painter().clone();
            p.text(pos2(right, y), Align2::RIGHT_CENTER, date(h.date), num(13.5), c::dim());
            p.text(pos2(right - 96., y), Align2::RIGHT_CENTER, format!("{}x", h.hits[3]), num(15.), if h.hits[3] > 0 { c::red() } else { c::dim() });
            p.text(pos2(right - 146., y), Align2::RIGHT_CENTER, format!("{}x", h.combo), num(15.), c::text());
            p.text(pos2(right - 214., y), Align2::RIGHT_CENTER, format!("{:.2}%", h.acc()), num(15.), c::text());
            let g = h.grade();
            p.text(pos2(right - 306., y), Align2::CENTER_CENTER, g.replace('H', ""), bold(20.), match g { "X" | "S" => c::amber(), "XH" | "SH" => c::text(), "A" => c::green(), "B" => c::blue(), "C" => c::accent(), _ => c::red() });
            let w = right - 326. - r.min.x - 106.;
            let x = r.min.x + 106.;
            cut(ui, &q.title, bold(14.5), if ok { c::text() } else { c::dim() }, pos2(x, r.min.y + 7.), w);
            let m = mods::name(h.mods);
            let line = format!("{}{}{}", if q.version.is_empty() { String::new() } else { format!("[{}]  ", q.version) }, h.player, if m.is_empty() { m } else { format!("  +{m}") });
            let mut dx = 0.;
            if q.stars > 0. {
                dx = cut(ui, &format!("{:.2}★", q.stars), num(13.), star(q.stars), pos2(x, r.min.y + 28.), w) + 8.;
            }
            cut(ui, &line, FontId::proportional(13.), c::dim(), pos2(x + dx, r.min.y + 28.), w - dx);
            if e.clicked() {
                hit = Some((i, RowAct::Open));
            }
        }
    });
    hit
}
pub fn date(unix: i64) -> String {
    let z = unix.div_euclid(86400) + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{d} {} {}", ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][m as usize - 1], yoe + era * 400 + (m <= 2) as i64)
}

/// How the last video ended.
fn filmed() -> Option<(String, String)> {
    Some(match export::current()?.end.lock().clone()? {
        Ok(f) => ("Video is ready".into(), f.file_name().unwrap_or_default().to_string_lossy().into_owned()),
        Err(e) => ("Video".into(), e),
    })
}
/// A window in the middle that asks something.
fn window(id: &str) -> egui::Modal {
    egui::Modal::new(egui::Id::new(id)).backdrop_color(Color32::from_black_alpha(150)).frame(egui::Frame::new().fill(c::panel()).stroke(Stroke::new(1., c::line())).corner_radius(12.).inner_margin(20.))
}
impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        // For a check: what if this thread hangs while nobody sees the window?
        #[cfg(feature = "demo")]
        while self.hidden && std::env::var_os("HUD_HANG").is_some() {
            std::thread::park();
        }
        while let Ok(c) = self.calls.1.try_recv() {
            let note = matches!(c, win::Call::Note);
            self.answer(ctx, c);
            if !note {
                win::done();
            }
        }
        if self.hidden {
            if export::busy() {
                self.filming = true;
                ctx.request_repaint_after(Duration::from_secs(2));
            } else if self.filming && Self::in_game() {
                // The good news can wait until the map is over.
                ctx.request_repaint_after(Duration::from_secs(5));
            } else if std::mem::take(&mut self.filming)
                && let Some((title, text)) = filmed() {
                    self.notice(ctx, Notice { title, text, ..Default::default() }, None);
                }
        }
        self.ping(ctx);
        self.closing(ctx);
    }
    fn ui(&mut self, ui: &mut Ui, _f: &mut eframe::Frame) {
        if self.hidden {
            return;
        }
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        if self.asking.is_some() {
            self.ask_close(&ctx);
        } else if let Some(mut p) = self.send.take() {
            let mut close = false;
            let out = window("send").show(&ctx, |ui| {
                ui.set_width(430.);
                ui.label(RichText::new("Send to a friend").font(bold(19.)));
                cut(ui, &p.item.title, FontId::proportional(13.5), c::dim(), ui.cursor().min, 430.);
                ui.add_space(24.);
                close = p.show(ui, &mut self.images, 420.);
            });
            if !close && !out.should_close() {
                self.send = Some(p);
            }
        } else if self.view.is_none() && self.opening.is_none() && self.info.is_none() && self.wizard.is_none() && !self.social.offer(&ctx, window) {
            self.show_news(&ctx);
        }
        if export::busy() {
            self.filming = true;
        } else if std::mem::take(&mut self.filming) && self.view.is_none()
            && let Some((a, b)) = filmed() {
                self.say(format!("{a}: {b}"));
            }
        if let Some((map, mods)) = self.view.as_mut().and_then(|v| v.want.take()).filter(|_| self.opening.is_none()) {
            let v = self.view.as_ref().unwrap();
            self.auto = Some(AutoAsk { diffs: v.diffs.clone(), from: Some((v.part(), v.pace(), v.plays())) });
            self.start(&ctx, view::Play::Auto(mods), map);
        }
        let go = self.view.as_mut().map_or(0, |v| std::mem::take(&mut v.go));
        if go != 0 && self.opening.is_none()
            && let Some(t) = &mut self.tour {
                t.i = (t.i as i32 + go).clamp(0, t.list.len() as i32 - 1) as usize;
                self.example(&ctx);
            }
        if let Some(v) = &mut self.view {
            let mut close = false;
            egui::CentralPanel::default().frame(egui::Frame::new().fill(c::ink())).show(ui, |ui| close = v.show(ui, &mut self.prefs));
            if close {
                v.close();
                (self.view, self.tour, self.opening) = (None, None, None);
                if std::mem::take(&mut self.resume) {
                    self.audio.play(Slot::Player, true);
                }
            }
            return;
        }
        if let Some(step) = &mut self.wizard {
            let mut done = false;
            egui::CentralPanel::default().frame(egui::Frame::new().fill(c::ink())).show(ui, |ui| done = self.set.wizard(ui, step));
            if done {
                self.wizard = None;
            }
            return;
        }
        egui::Panel::left("rail").exact_size(92.).resizable(false).show_separator_line(false).frame(egui::Frame::new().fill(c::rail()).inner_margin(egui::Margin::symmetric(0, 10))).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            self.rail(ui);
        });
        let m = if self.page == Page::Home && self.info.is_none() { egui::Margin::ZERO } else { egui::Margin { left: 24, right: 14, top: 18, bottom: 0 } };
        egui::CentralPanel::default().frame(egui::Frame::new().fill(c::ink()).inner_margin(m)).show(ui, |ui| match self.page {
            _ if self.info.is_some() => self.info(ui),
            Page::Home => self.home(ui),
            Page::Maps => self.maps(ui),
            Page::Friends => self.social.show(ui, &mut self.images, &mut self.set),
            Page::Replays => self.replays(ui),
            Page::Settings => self.set.page(ui),
        });
        if self.opening.is_some() || self.making.is_some() {
            self.toast = Some((if self.making.is_some() { "Making the map…" } else { "Opening…" }.into(), Instant::now() - Duration::from_millis(3600)));
        }
        if let Some((t, at)) = self.toast.clone() {
            if at.elapsed() > Duration::from_secs(4) {
                self.toast = None;
            } else {
                egui::Area::new("toast".into()).order(egui::Order::Tooltip).interactable(false).anchor(Align2::CENTER_TOP, vec2(46., 18.)).show(&ctx, |ui| {
                    egui::Frame::new().fill(c::ink()).stroke(Stroke::new(1., c::accent())).corner_radius(7.).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| ui.add(egui::Label::new(t).wrap_mode(egui::TextWrapMode::Extend)));
                });
            }
        }
    }
}
