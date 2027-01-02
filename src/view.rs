//! Replay viewer and autoplay.
use crate::{
    auto,
    audio::{Audio, Cue, Slot, Track},
    images,
    export::{self, Opts},
    judge::{self, Judged, Kind, Map, Mark, Point, Res},
    kit::{but, dial, flip, foot, group, picks, slim, tiles},
    look::{self, Look, Part, Preset, Scene},
    mods,
    osr::{self, Frame, Head, K1, M1},
    player::Prefs,
    signs::{Sign, sign},
    skin::{self, Skin, Spin},
    theme::*,
    ui::{clock, cut, line, seg, tabs},
};
use anyhow::{Context as _, Result};
use eframe::egui::{self, Align2, Color32, ColorImage, FontId, Key, Mesh, Painter, Pos2, Rect, RichText, Sense, Shape, Stroke, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Arc,
};

pub struct Loaded {
    pub head: Head,
    pub title: String,
    pub version: String,
    file: PathBuf,
    map: Map,
    frames: Vec<Frame>,
    j: Judged,
    skin: Skin,
    track: Arc<Track>,
    bg: Option<ColorImage>,
    pub auto: bool,
    spikes: Vec<auto::Spike>,
    dens: Vec<f32>,
    pp: Vec<(f64, f32)>,
    start: f64,
    end: f64,
    ur: (f32, f32, f32),
}
fn skin_dir(osu: &std::path::Path, p: &Prefs) -> Option<PathBuf> {
    (!p.skin.is_empty()).then(|| osu.join("Skins").join(&p.skin)).filter(|d| d.is_dir())
}
#[derive(Clone)]
pub enum Play {
    Replay(PathBuf),
    Auto(u32),
}
pub fn load(play: Play, map: PathBuf, osu: PathBuf, prefs: Prefs) -> Result<Loaded> {
    let raw = std::fs::read(&map).context("cannot read the map file")?;
    let auto = matches!(play, Play::Auto(_));
    // The play ended before the map did.
    let mut cut = false;
    let (head, frames, m, j) = match play {
        Play::Replay(replay) => {
            let b = std::fs::read(&replay).context("cannot read the replay file")?;
            let head = Head { path: replay, ..osr::head(&b)? };
            if head.mode != 0 {
                anyhow::bail!("the viewer supports osu!standard only");
            }
            let frames = osr::frames(&b, &head)?;
            let mut m = Map::load(&raw, head.mods)?;
            let all = m.objs.len();
            crate::review::fit(&mut m, &frames);
            cut = m.objs.len() < all;
            let j = judge::judge(&m, &frames, head.version);
            (head, frames, m, j)
        }
        Play::Auto(mods) => {
            let m = Map::load(&raw, mods)?;
            let frames = auto::frames(&m);
            let mut j = judge::judge(&m, &frames, auto::VERSION);
            auto::spinners(&m, &mut j);
            let head = Head { player: "Autoplay".into(), version: auto::VERSION, mods, hits: j.marks.last().map_or([0; 4], |k| k.hits), combo: j.max_combo, ..Default::default() };
            (head, frames, m, j)
        }
    };
    let dir = map.parent().map(|p| p.to_owned()).unwrap_or_default();
    // The song may come later: osu! can still be unpacking a new map. It joins at the right moment.
    let (file, home) = (map.clone(), osu.clone());
    let track = Track::spawn(move || crate::song::song(&file, &home, std::time::Duration::from_secs(90)).ok().map(|s| s.1));
    let bg = crate::song::background(&map, &String::from_utf8_lossy(&raw), &osu, &m.background).and_then(|b| images::decode(&b, 1600));
    let last = m.objs.iter().map(|o| o.end()).fold(0., f64::max);
    let end = if cut || frames.last().is_some_and(|f| (f.t as f64) < last - 1000.) { frames.last().unwrap().t as f64 + 300. } else { last + 1500. };
    let start = (m.objs[0].t - m.preempt - 600.).min(0.);
    let (title, version) = names(&raw);
    let e: Vec<f32> = j.errors.iter().map(|e| e.1).collect();
    let mean = |v: Vec<f32>| if v.is_empty() { 0. } else { v.iter().sum::<f32>() / v.len() as f32 };
    let avg = mean(e.clone());
    let ur = (mean(e.iter().map(|x| (x - avg).powi(2)).collect()).sqrt() * 10., mean(e.iter().copied().filter(|x| *x < 0.).collect()), mean(e.iter().copied().filter(|x| *x > 0.).collect()));
    // Peaks need quarter-second steps, the timeline needs only 360.
    let fine = (((end - start) / 250.) as usize).clamp(40, 8000);
    let all = auto::curve(&raw, head.mods, start, end, fine).map(|c| c.both());
    let spikes = all.as_ref().map(|v| auto::spikes(&m, v, start, end)).unwrap_or_default();
    let dens = all.map_or_else(|| density(&m, start, end), |v| squeeze(&v, 360));
    Ok(Loaded { auto, spikes, dens, pp: pp_curve(&raw, &head, &j), skin: Skin::load(skin_dir(&osu, &prefs), Some(dir)), head, title, version, file: map, map: m, frames, j, track, bg, start, end, ur })
}
fn names(raw: &[u8]) -> (String, String) {
    let t = String::from_utf8_lossy(raw);
    let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix(':')).unwrap_or_default().trim().to_owned();
    (get("Title"), get("Version"))
}
fn squeeze(v: &[f32], n: usize) -> Vec<f32> {
    let n = n.min(v.len()).max(2);
    let b: Vec<f32> = (0..n).map(|i| v[i * v.len() / n..((i + 1) * v.len() / n).max(i * v.len() / n + 1)].iter().copied().fold(0., f32::max)).collect();
    let s: Vec<f32> = (0..n).map(|i| (b[i.saturating_sub(1)] + 2. * b[i] + b[(i + 1).min(n - 1)]) / 4.).collect();
    let max = s.iter().fold(1e-6f32, |a, b| a.max(*b));
    s.into_iter().map(|x| x / max).collect()
}
fn density(m: &Map, start: f64, end: f64) -> Vec<f32> {
    const N: usize = 360;
    let mut v = vec![0f32; N];
    for w in m.objs.windows(2) {
        let dt = (w[1].t - w[0].t).max(30.) as f32;
        let hard = (w[1].pos.distance(w[0].pos) + 60.) / dt;
        let i = ((w[1].t - start) / (end - start) * N as f64).clamp(0., N as f64 - 1.) as usize;
        v[i] = v[i].max(hard);
    }
    let s: Vec<f32> = (0..N).map(|i| (-4i32..=4).map(|d| v[(i as i32 + d).clamp(0, N as i32 - 1) as usize] * (5 - d.abs()) as f32).sum()).collect();
    let max = s.iter().fold(1e-6f32, |a, b| a.max(*b));
    s.into_iter().map(|x| x / max).collect()
}
fn pp_curve(raw: &[u8], h: &Head, j: &Judged) -> Vec<(f64, f32)> {
    use rosu_pp::{Beatmap, Difficulty, osu::{OsuGradualPerformance, OsuScoreState}};
    let Ok(m) = Beatmap::from_bytes(raw) else { return vec![] };
    if m.check_suspicion().is_err() || h.mods & (mods::RX | mods::AP) != 0 {
        return vec![];
    }
    let Ok(mut g) = OsuGradualPerformance::new(Difficulty::new().mods(h.mods).lazer(false), &m) else { return vec![] };
    let (mut out, mut max, mut c) = (vec![], 0, 0);
    for k in j.marks.iter().filter(|k| k.res != Res::Break) {
        while c < j.combo.len() && j.combo[c].0 <= k.t {
            max = max.max(j.combo[c].1);
            c += 1;
        }
        let mut s = OsuScoreState::new();
        s.max_combo = max;
        (s.hitresults.n300, s.hitresults.n100, s.hitresults.n50, s.hitresults.misses) = (k.hits[0], k.hits[1], k.hits[2], k.hits[3]);
        let Some(p) = g.next(s) else { break };
        out.push((k.t, p.pp as f32));
    }
    // The final value comes from the file and the score, as on the website.
    if let (Some(l), Ok(d)) = (out.last_mut(), Difficulty::new().mods(h.mods).lazer(false).calculate_for_mode::<rosu_pp::osu::Osu>(&m)) {
        let hit = crate::pp::Hit { combo: h.combo, hits: h.hits, misses: h.hits[3], score: h.score as u32 };
        if let Some(p) = crate::pp::play_pp(&d, h.mods, false, h.acc(), &hit) {
            l.1 = p.pp as f32;
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Errors,
    Stats,
    Look,
    Sound,
    Video,
}
/// Which picture is being set up.
#[derive(Clone, Copy, PartialEq)]
enum Shot {
    Screen,
    Wide,
    Tall,
}
#[derive(Clone, Copy, PartialEq)]
enum Graph {
    Hard,
    Life,
    Acc,
    Pp,
}
pub struct View {
    l: Loaded,
    audio: Audio,
    osu: PathBuf,
    bg: Option<TextureHandle>,
    bodies: HashMap<usize, (TextureHandle, Rect, f32)>,
    speed: f64,
    tab: Tab,
    graph: Graph,
    /// Only mistakes of this kind, see `kind`. 0: all.
    only: usize,
    full: bool,
    holds: [Vec<(f64, f64)>; 4],
    /// H: nothing but the game.
    bare: bool,
    place: Shot,
    /// The picture on the screen is the one of the video: no hints that the file will not have.
    exact: bool,
    hand: look::Hand,
    /// Ctrl + Z: what the counters were before every change, and what was undone.
    undo: (Vec<Look>, Vec<Look>),
    /// The counters as they were before the change that is going on, and when it began to rest.
    calm: (Look, f64),
    /// When the play was over, and until when to show how the result will look.
    over: Option<f64>,
    peek: f64,
    /// When the mouse moved the last time. In full screen the controls go away without it.
    moved: f64,
    ab: (Option<f64>, Option<f64>),
    drag: Option<bool>,
    used: Prefs,
    longest: f64,
    /// Time comes from the video writer, not from the sound.
    clock: Option<f64>,
    /// The moment of the whole frame, when a video draws it several times for the blur. Numbers stand still for it.
    frame: Option<f64>,
    video: Opts,
    skins: Vec<String>,
    focus: Option<usize>,
    reveal: bool,
    auto: bool,
    pub tour: Option<(String, usize, usize)>,
    pub go: i32,
    pub diffs: Vec<(String, f32, PathBuf)>,
    pub want: Option<(PathBuf, u32)>,
    drilled: Option<Arc<parking_lot::Mutex<String>>>,
}
fn alpha(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0., 1.))
}
fn res_color(r: Res) -> Color32 {
    match r {
        Res::R300 => c::blue(),
        Res::R100 => c::green(),
        Res::R50 => c::amber(),
        Res::Miss => c::red(),
        Res::Break => c::violet(),
    }
}

/// Kinds of mistakes, by `View::kind`.
const KINDS: [(Sign, &str); 6] = [(Sign::Target, "All"), (Sign::Aim, "Aim"), (Sign::Clock, "Timing"), (Sign::Stream, "Sliders"), (Sign::Keys, "Taps"), (Sign::Refresh, "Spinners")];
/// How long the result window takes to come.
const RISE: f32 = 0.3;
const SIDE: f32 = 334.;
const DECK: f32 = 118.;

impl View {
    pub fn new(ctx: &egui::Context, l: Loaded, audio: Audio, osu: PathBuf, p: &Prefs) -> Self {
        let longest = l.map.objs.iter().map(|o| o.end() - o.t).fold(0., f64::max) + 1000.;
        audio.load(Slot::Replay, Some(l.track.clone()));
        let mut v = Self { bg: l.bg.clone().map(|b| ctx.load_texture("replay-bg", b, TextureOptions::LINEAR)), skins: skin::list(&osu), l, audio, osu, bodies: HashMap::new(), speed: 1., tab: Tab::Errors, graph: Graph::Hard, only: 0, full: false, holds: Default::default(), bare: false, place: Shot::Screen, exact: false, hand: Default::default(), undo: Default::default(), calm: (p.look.clone(), 0.), over: None, peek: 0., moved: 0., ab: (None, None), drag: None, used: p.clone(), longest, clock: None, frame: None, video: Opts::default(), focus: None, reveal: false, auto: false, tour: None, go: 0, diffs: vec![], want: None, drilled: None };
        v.l.bg = None;
        v.holds = look::holds(&v.l.frames);
        v.sounds(p);
        v.apply_speed();
        v.volume(p);
        v.seek(v.l.start);
        v.audio.play(Slot::Replay, true);
        v
    }
    fn sounds(&mut self, p: &Prefs) {
        let mut c = vec![];
        for q in &self.l.j.cues {
            for s in &q.sounds {
                let sample = self.l.skin.sound(s, !p.no_map_sounds);
                c.push(Cue { t: (q.t + p.offset as f64) / 1000., sample, vol: s.vol });
            }
        }
        self.audio.cues(Slot::Replay, c);
    }
    fn volume(&self, p: &Prefs) {
        let p = Prefs { master: if p.muted { 0. } else { p.master }, ..p.clone() };
        self.audio.volume(Slot::Replay, p.master * p.music, p.master * p.effects * 0.8);
    }
    fn apply_speed(&self) {
        let r = self.l.map.rate();
        // Nightcore raises the pitch, other speeds do not.
        let pitch = if self.l.head.mods & mods::NC != 0 { r } else { 1. };
        self.audio.speed(Slot::Replay, r * self.speed, pitch);
    }
    pub fn now(&self) -> f64 {
        if let Some(t) = self.clock {
            return t;
        }
        self.audio.pos(Slot::Replay) * 1000. - self.used.offset as f64
    }
    fn seek(&mut self, t: f64) {
        self.audio.seek(Slot::Replay, (t.clamp(self.l.start, self.l.end) + self.used.offset as f64) / 1000.);
    }
    pub fn close(&self) {
        self.audio.load(Slot::Replay, None);
    }
    pub fn at(&mut self, t: f64) {
        self.look(t);
        let t = self.spot().map_or(t, |s| s.0);
        self.seek(t - 1500. * self.l.map.rate());
    }
    fn look(&mut self, t: f64) {
        let bad = self.l.j.marks.iter().enumerate().filter(|m| matches!(m.1.res, Res::Miss | Res::Break));
        self.focus = bad.map(|(i, m)| (i, (m.t - t).abs())).filter(|m| m.1 < 60.).min_by(|a, b| a.1.total_cmp(&b.1)).map(|m| m.0);
        self.reveal = true;
    }
    pub fn example(&mut self, t: f64, speed: Option<f64>) {
        self.set_speed(speed.unwrap_or(0.5));
        self.at(t);
        let t = self.spot().map_or(t, |s| s.0);
        let r = self.l.map.rate();
        self.ab = (Some((t - 1500. * r).max(self.l.start)), Some((t + 1100. * r).min(self.l.end)));
        (self.auto, self.tab) = (true, Tab::Errors);
        self.audio.play(Slot::Replay, true);
    }
    pub fn pace(&self) -> f64 {
        self.speed
    }
    pub fn is_auto(&self) -> bool {
        self.l.auto
    }
    pub fn holds(&self, replay: &std::path::Path, map: &std::path::Path) -> bool {
        self.l.head.path == replay && self.l.file == map
    }
    /// The player went elsewhere: stop looping.
    fn free(&mut self) {
        if std::mem::take(&mut self.auto) {
            self.ab = (None, None);
        }
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn bounds(&self) -> (f64, f64) {
        (self.l.start, self.l.end)
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn film(&mut self, speed: f64, from: f64) -> f64 {
        self.set_speed(speed);
        self.seek(from);
        self.l.map.rate() * self.speed
    }
    /// How far the cursor goes between two moments, in points of the picture: 720 of them are its shorter side.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn far(&self, a: f64, b: f64, tall: bool) -> f32 {
        osr::cursor(&self.l.frames, a).0.distance(osr::cursor(&self.l.frames, b).0) * if tall { 720. / 600. } else { 720. / 470. }
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn wait_track(&self, stop: &std::sync::atomic::AtomicBool) {
        while !self.l.track.len().1 && !stop.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    /// `frame`: the middle of the frame that `t` belongs to, `past`: seconds since the play was over.
    pub fn shot(&mut self, ui: &mut Ui, t: f64, frame: f64, past: f32, p: &Prefs) {
        (self.clock, self.frame) = (Some(t), Some(frame));
        let r = ui.ctx().content_rect();
        let scene = if r.height() > r.width() { &p.look.tall } else { &p.look.wide };
        _ = self.field(ui, r, p, scene);
        self.result(ui, r, past / RISE, scene);
    }
    fn result(&mut self, ui: &Ui, r: Rect, a: f32, scene: &Scene) {
        let l = &mut self.l;
        let play = look::Play { head: &l.head, map: &l.map, j: &l.j, pp: &l.pp, holds: &self.holds, title: &l.title, version: &l.version, t: f64::MAX };
        let a = a.clamp(0., 1.);
        let p = ui.painter_at(r);
        look::result(&p, r, &play, l.ur.0, a * (2. - a));
        // The link is for this very moment: it stays bright.
        if a > 0. {
            look::paint(&p, r, scene, &play, &mut l.skin, false, Some(Part::Promo));
        }
    }
    /// The notes are over: only the music goes on.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn hush(&self) {
        self.audio.volume(Slot::Replay, self.used.master * self.used.music, 0.);
    }
    fn record(&mut self, ui: &mut Ui, p: &mut Prefs) {
        use std::sync::atomic::Ordering::Relaxed;
        if let Some(j) = export::current() {
            let end = j.end.lock().clone();
            ui.label(RichText::new(&j.name).font(bold(14.)));
            match end {
                None => {
                    let (n, all) = (j.done.load(Relaxed), j.total.load(Relaxed));
                    let k = n as f32 / all.max(1) as f32;
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 10.), Sense::hover());
                    ui.painter().rect_filled(r, 5., c::raise());
                    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * k, 10.)), 5., c::accent());
                    let s = j.start.elapsed().as_secs_f32();
                    let left = if n > 30 { format!("{} left", clock(s / k * (1. - k))) } else { "starting…".into() };
                    ui.label(format!("{:.0}%,  {left}", k * 100.));
                    ui.label(RichText::new("Keep the launcher open. This replay can be closed.").color(c::dim()));
                    if ui.button("Cancel").clicked() {
                        j.stop.store(true, Relaxed);
                    }
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
                    return;
                }
                Some(Ok(f)) => {
                    ui.label(RichText::new("Video is ready").color(c::green()));
                    ui.horizontal(|ui| {
                        if ui.button("Watch").clicked() {
                            crate::win::open(&f);
                        }
                        if ui.button("Show in folder").clicked() {
                            crate::win::reveal(&f);
                        }
                    });
                }
                Some(Err(e)) => _ = ui.label(RichText::new(e).color(c::red())),
            }
            if ui.button("New video").clicked() {
                export::clear();
            }
            return;
        }
        let o = &mut self.video;
        // One line for each choice: the button below must be in sight without scrolling.
        line(ui, "Shape", 62., &mut o.tall, &[(false, "Wide"), (true, "Vertical")]);
        let s = if o.tall { &mut p.look.tall } else { &mut p.look.wide };
        presets(ui, s, false);
        line(ui, "Size", 62., &mut o.h, &[(720, "720p"), (1080, "1080p"), (1440, "1440p")]);
        line(ui, "Frames", 62., &mut o.fps, &[(30, "30"), (60, "60"), (120, "120")]);
        line(ui, "Quality", 62., &mut o.best, &[(false, "Small file"), (true, "Best")]);
        let ab = self.ab.0.zip(self.ab.1).filter(|(a, b)| b > &(a + 200.));
        let mut part = o.range.is_some() && ab.is_some();
        ui.add_enabled_ui(ab.is_some(), |ui| line(ui, "Part", 62., &mut part, &[(false, "Whole map"), (true, "A–B loop")])).response.on_disabled_hover_text("To cut a clip, set A and B on the timeline");
        o.range = ab.filter(|_| part);
        ui.add_space(4.);
        ui.horizontal(|ui| {
            ui.checkbox(&mut o.sound, "Sound");
            ui.add_space(10.);
            ui.checkbox(&mut o.blur, "Motion blur").on_hover_text("Fast moves look even, as on a screen with more frames per second. Takes longer.");
        });
        let mut slow = o.speed != 1.;
        if (self.speed - 1.).abs() > 0.01 {
            ui.checkbox(&mut slow, format!("Keep {:.0}% speed", self.speed * 100.));
        } else {
            slow = false;
        }
        o.speed = if slow { self.speed } else { 1. };
        // Says why before a minute of waiting, not after it.
        let hint = if o.h == 1440 && (o.tall || o.fps == 120) {
            Some(("Too heavy for many players: Windows may skip frames. 1080p and 60 frames are safe.", c::amber()))
        } else if o.fps == 120 {
            Some(("Needs a 120 Hz screen. TikTok takes at most 60 frames.", c::dim()))
        } else {
            None
        };
        if let Some((t, c)) = hint {
            ui.label(RichText::new(t).font(FontId::proportional(13.)).color(c));
        }
        let (a, b) = o.range.unwrap_or((self.l.start, self.l.end));
        let s = if o.tall { &p.look.tall } else { &p.look.wide };
        let secs = ((b - a) / 1000. / self.l.map.rate() / o.speed) as f32 + if s.result { s.secs } else { 0. };
        ui.add_space(6.);
        ui.label(format!("{}, about {:.0} MB", clock(secs), o.size(secs)));
        ui.label(RichText::new("The picture on the left is the video. Drag the counters to move them, more is in Look.").font(FontId::proportional(13.)).color(c::dim()));
        ui.add_space(6.);
        if foot(ui, &[but(Sign::Save, "Export to MP4").main()]).is_some() {
            let m = mods::name(self.l.head.mods);
            let name = format!("{} - {} [{}]{}", self.l.head.player, self.l.title, self.l.version, if m.is_empty() { m } else { format!(" +{m}") });
            let c = ui.ctx().clone();
            export::start(export::Source { play: if self.l.auto { Play::Auto(self.l.head.mods) } else { Play::Replay(self.l.head.path.clone()) }, map: self.l.file.clone(), osu: self.osu.clone(), prefs: p.clone(), name }, *o, move || c.request_repaint());
        }
    }
    fn errors(&self) -> impl Iterator<Item = &Mark> {
        self.l.j.marks.iter().filter(|m| matches!(m.res, Res::Miss | Res::Break) && (self.only == 0 || self.kind(m) == self.only))
    }
    /// A number in `KINDS`.
    fn kind(&self, m: &Mark) -> usize {
        match judge::why(&self.l.map, &self.l.j, m) {
            judge::Why::Aim(..) => 1,
            judge::Why::Time(_) => 2,
            judge::Why::Drop => 3,
            judge::Why::Taken | judge::Why::Idle => 4,
            judge::Why::Spin => 5,
        }
    }
    fn jump(&mut self, dir: i32) {
        let lead = 1200. * self.speed * self.l.map.rate();
        let t = self.now() + lead;
        if self.l.auto {
            let mut l: Vec<f64> = self.l.spikes.iter().map(|s| s.t).collect();
            l.sort_by(f64::total_cmp);
            let to = if dir > 0 { l.into_iter().find(|x| *x > t + 60.) } else { l.into_iter().rfind(|x| *x < t - 700.) };
            if let Some(x) = to {
                self.free();
                self.seek(x - lead);
            }
            return;
        }
        let to = if dir > 0 { self.errors().map(|m| m.t).find(|x| *x > t + 60.) } else { self.errors().map(|m| m.t).filter(|x| *x < t - 700.).last() };
        if let Some(x) = to {
            self.free();
            self.look(x);
            self.seek(x - lead);
        }
    }
    fn step(&mut self, dir: i32) {
        self.audio.play(Slot::Replay, false);
        let (t, f) = (self.now(), &self.l.frames);
        let i = if dir > 0 { f.partition_point(|f| f.t as f64 <= t + 0.5) } else { f.partition_point(|f| (f.t as f64) < t - 0.5).saturating_sub(1) };
        if let Some(x) = f.get(i).map(|f| f.t as f64) {
            self.seek(x);
        }
    }
    fn toggle(&mut self) {
        let on = !self.audio.playing(Slot::Replay);
        if on && self.now() >= self.l.end - 1. {
            self.seek(self.l.start);
        }
        self.audio.play(Slot::Replay, on);
    }
    fn set_speed(&mut self, s: f64) {
        self.speed = s.clamp(0.1, 2.);
        self.apply_speed();
    }
    fn keys(&mut self, ui: &Ui, p: &mut Prefs) -> bool {
        if ui.ctx().egui_wants_keyboard_input() {
            return false;
        }
        let hit = |k: Key| ui.input(|i| i.key_pressed(k));
        let (ctrl, shift) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));
        if ctrl {
            if hit(Key::Z) && !shift {
                self.back(p, true);
            } else if hit(Key::Y) || hit(Key::Z) {
                self.back(p, false);
            }
            return false;
        }
        if hit(Key::S) {
            p.muted ^= true;
        }
        if hit(Key::Space) {
            self.toggle();
        }
        for (k, d) in [(Key::ArrowLeft, -5000.), (Key::ArrowRight, 5000.)] {
            if hit(k) {
                let d = if ui.input(|i| i.modifiers.shift) { d / 5. } else { d };
                self.free();
                self.seek(self.now() + d);
            }
        }
        if self.tour.is_some() {
            for (k, d) in [(Key::Backspace, -1), (Key::Enter, 1)] {
                if hit(k) {
                    self.go = d;
                }
            }
        }
        for (k, d) in [(Key::Comma, -1), (Key::Period, 1)] {
            if hit(k) {
                self.step(d);
            }
        }
        for (k, d) in [(Key::N, -1), (Key::M, 1)] {
            if hit(k) {
                self.jump(d);
            }
        }
        for (k, d) in [(Key::ArrowDown, -0.05), (Key::ArrowUp, 0.05)] {
            if hit(k) {
                self.set_speed(((self.speed + d) * 20.).round() / 20.);
            }
        }
        if hit(Key::A) {
            (self.ab.0, self.auto) = (Some(self.now()), false);
        }
        if hit(Key::B) {
            (self.ab.1, self.auto) = (Some(self.now()), false);
        }
        if hit(Key::H) {
            self.bare ^= true;
        }
        if hit(Key::F) || hit(Key::F11) {
            self.screen(ui.ctx());
        }
        // The first Escape closes an open list.
        if hit(Key::Escape) && !egui::Popup::is_any_open(ui.ctx()) {
            if self.full {
                self.full = false;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                return false;
            }
            return true;
        }
        false
    }
    /// Undoes the last change of the counters, or does it again.
    fn back(&mut self, p: &mut Prefs, undo: bool) {
        if self.hand.busy() {
            return;
        }
        self.settle(p, f64::MAX);
        let (from, to) = if undo { (&mut self.undo.0, &mut self.undo.1) } else { (&mut self.undo.1, &mut self.undo.0) };
        if let Some(l) = from.pop() {
            to.push(std::mem::replace(&mut p.look, l));
            self.calm = (p.look.clone(), 0.);
        }
    }
    /// One drag or one turn of the wheel is one step back, not hundreds.
    fn settle(&mut self, p: &Prefs, now: f64) {
        if p.look == self.calm.0 {
            self.calm.1 = 0.;
            return;
        }
        if self.calm.1 == 0. {
            self.calm.1 = now;
        }
        if now - self.calm.1 > 0.45 || now == f64::MAX {
            let old = std::mem::replace(&mut self.calm, (p.look.clone(), 0.)).0;
            self.undo.0.push(old);
            self.undo.1.clear();
            if self.undo.0.len() > 100 {
                self.undo.0.remove(0);
            }
        }
    }
    fn sync(&mut self, ui: &Ui, p: &Prefs) {
        if *p == self.used {
            return;
        }
        if p.map_colors != self.used.map_colors {
            self.bodies.clear();
        }
        let (skin, sound) = (p.skin != self.used.skin, p.offset != self.used.offset || p.no_map_sounds != self.used.no_map_sounds);
        let t = self.now();
        self.used = p.clone();
        if skin {
            let map = self.l.skin_map();
            self.l.skin = Skin::load(skin_dir(&self.osu, p), map);
            self.bodies.clear();
        }
        if skin || sound {
            self.sounds(p);
            self.seek(t);
        }
        self.volume(p);
        p.save();
        ui.ctx().request_repaint();
    }

    pub fn show(&mut self, ui: &mut Ui, p: &mut Prefs) -> bool {
        let mut close = self.keys(ui, p);
        if self.audio.playing(Slot::Replay) {
            let t = self.now();
            if let (Some(a), Some(b)) = self.ab
                && t > b && b > a + 100. {
                    self.seek(a);
                }
            if t > self.l.end {
                self.audio.play(Slot::Replay, false);
                self.seek(self.l.end);
                self.over = Some(ui.input(|i| i.time));
            }
            ui.ctx().request_repaint();
        }
        let r = ui.max_rect();
        let side = if self.full { 0. } else { SIDE };
        let bottom = Rect::from_min_max(pos2(r.min.x, r.max.y - DECK), r.max);
        let field = if self.full { r } else { Rect::from_min_max(r.min, pos2(r.max.x - side, bottom.min.y)) };
        let shot = match self.tab {
            _ if self.full => Shot::Screen,
            Tab::Look => self.place,
            Tab::Video if self.video.tall => Shot::Tall,
            Tab::Video => Shot::Wide,
            _ => Shot::Screen,
        };
        self.exact = shot != Shot::Screen;
        // The video is shown in its own shape, exactly as it will be written.
        let ratio = match shot {
            Shot::Screen => None,
            Shot::Wide => Some(16. / 9.),
            Shot::Tall => Some(9. / 16.),
        };
        let stage = ratio.map_or(field, |k: f32| {
            let b = field.shrink(12.);
            let w = b.width().min(b.height() * k);
            Rect::from_center_size(b.center(), vec2(w, w / k))
        });
        if stage != field {
            ui.painter().rect_filled(field, 0., c::ink());
        }
        let mut look = match shot {
            Shot::Screen => p.look.screen.clone(),
            Shot::Wide => p.look.wide.clone(),
            Shot::Tall => p.look.tall.clone(),
        };
        let boxes = if self.bare && shot == Shot::Screen {
            let mut none = look.clone();
            none.preset(Preset::Clean, true);
            self.field(ui, stage, p, &none)
        } else {
            self.field(ui, stage, p, &look)
        };
        if !self.full && matches!(self.tab, Tab::Look | Tab::Video) {
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(stage).id_salt("edit"));
            c.set_clip_rect(stage);
            look::edit(&mut c, stage, &mut look, &boxes, &mut self.hand);
            *match shot {
                Shot::Screen => &mut p.look.screen,
                Shot::Wide => &mut p.look.wide,
                Shot::Tall => &mut p.look.tall,
            } = look.clone();
        } else {
            self.hand.picked = None;
        }
        let now = ui.input(|i| i.time);
        if self.hand.busy() {
            self.calm.1 = 0.;
        } else {
            self.settle(p, now);
        }
        if p.look != self.calm.0 {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
        }
        // The result after the play, as long as it will be in the video.
        if self.now() < self.l.end - 60. {
            self.over = None;
        }
        let since = self.over.filter(|_| look.result).map(|o| now - o).or((now < self.peek).then(|| look.secs as f64 - (self.peek - now)));
        if let Some(s) = since.filter(|s| *s < look.secs as f64 + RISE as f64) {
            let out = ((look.secs as f64 + RISE as f64 - s) / RISE as f64) as f32;
            self.result(ui, stage, (s as f32 / RISE).min(out), &look);
            ui.ctx().request_repaint();
        }
        if self.full {
            close |= self.float(ui, r, bottom, p);
        } else {
            let s = Rect::from_min_max(pos2(field.max.x, r.min.y), pos2(r.max.x, bottom.min.y));
            ui.painter().rect_filled(s, 0., c::rail());
            ui.painter().rect_filled(bottom, 0., c::rail());
            ui.scope_builder(egui::UiBuilder::new().max_rect(s.shrink2(vec2(14., 12.))), |ui| close |= self.side(ui, p));
            self.deck(ui, bottom, p);
        }
        self.banner(ui, field);
        self.sync(ui, p);
        if close && self.full {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        close
    }
    /// The controls in full screen: they come with the mouse and go away after it.
    fn float(&mut self, ui: &mut Ui, r: Rect, bottom: Rect, p: &mut Prefs) -> bool {
        let (now, moves, at) = ui.input(|i| (i.time, i.events.iter().any(|e| matches!(e, egui::Event::PointerMoved(_))) || i.pointer.any_down(), i.pointer.hover_pos()));
        if moves {
            self.moved = now;
        }
        let over = at.is_some_and(|q| bottom.contains(q)) || egui::Popup::is_any_open(ui.ctx());
        let on = over || now - self.moved < 1.6;
        let a = ui.ctx().animate_bool_with_time(ui.id().with("float"), on, 0.18);
        if a <= 0.01 {
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
            return false;
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        let mut close = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
            ui.multiply_opacity(a);
            let mut m = Mesh::default();
            for (x, y, k) in [(r.min.x, bottom.min.y - 46., 0.), (r.max.x, bottom.min.y - 46., 0.), (r.max.x, bottom.min.y, 0.96), (r.min.x, bottom.min.y, 0.96)] {
                m.colored_vertex(pos2(x, y), alpha(c::ink(), k * a));
            }
            m.add_triangle(0, 1, 2);
            m.add_triangle(0, 2, 3);
            ui.painter().add(Shape::mesh(m));
            // Counters under the buttons would be a mess.
            ui.painter().rect_filled(bottom, 0., alpha(c::rail(), 0.96));
            // A click between the buttons must not pause the replay.
            ui.interact(bottom, ui.id().with("deck"), Sense::click());
            self.deck(ui, bottom, p);
            if self.tour.is_none() {
                let b = Rect::from_min_size(r.min + vec2(16., 14.), vec2(38., 38.));
                ui.painter().rect_filled(b, 10., alpha(c::ink(), 0.8));
                close = tool(ui, b, Icon::Leave, c::text(), "Back (Esc)");
            }
        });
        close
    }

    fn banner(&mut self, ui: &mut Ui, field: Rect) {
        let Some((title, i, n)) = self.tour.clone() else { return };
        let r = Rect::from_min_max(field.min + vec2(14., 10.), pos2(field.max.x - 168., field.min.y + 62.));
        ui.interact(r, ui.id().with("banner"), Sense::click());
        ui.painter().rect_filled(r, 9., alpha(c::panel(), 0.96));
        let w = r.width() - 214.;
        cut(ui, &title, bold(15.), c::text(), r.min + vec2(14., 7.), w);
        let mark = self.focus.map(|f| &self.l.j.marks[f]);
        let what = mark.map_or(String::new(), |m| format!("at {}: {}", self.stamp(self.spot().map_or(m.t, |s| s.0)), judge::reason(&self.l.map, &self.l.j, m)));
        cut(ui, &what, FontId::proportional(13.5), c::accent(), r.min + vec2(14., 28.), w);
        ui.painter().text(pos2(r.max.x - 154., r.center().y), Align2::RIGHT_CENTER, format!("{} / {n}", i + 1), num(14.), c::dim());
        for (k, (t, tip, x, wd)) in [("‹", "Previous example (Backspace)", 146., 36.), ("Next  ›", "Next example (Enter)", 104., 94.)].into_iter().enumerate() {
            let q = Rect::from_min_size(pos2(r.max.x - x, r.center().y - 16.), vec2(wd, 32.));
            let b = egui::Button::new(RichText::new(t).font(bold(14.)).color(if k == 1 { c::on_accent() } else { c::text() })).fill(if k == 1 { c::accent() } else { c::hover() });
            let on = if k == 0 { i > 0 } else { i + 1 < n };
            if ui.add_enabled_ui(on, |ui| ui.put(q, b)).inner.on_hover_text(tip).clicked() {
                self.go = if k == 0 { -1 } else { 1 };
            }
        }
    }
    fn spot(&self) -> Option<(f64, Pos2)> {
        Some(self.place_of(&self.l.j.marks[self.focus?]))
    }
    fn place_of(&self, m: &Mark) -> (f64, Pos2) {
        let o = &self.l.map.objs[m.obj];
        if matches!(judge::why(&self.l.map, &self.l.j, m), judge::Why::Drop | judge::Why::Spin) { (m.t, m.pos) } else { (o.t, o.pos) }
    }
    fn point(&self, p: &Painter, r: Rect, t: f64, k: f32, every: bool, at: impl Fn(Pos2) -> Pos2) {
        let chosen = self.focus.filter(|_| self.clock.is_none() && !self.exact).map(|i| &self.l.j.marks[i]);
        // The last mistake that has just happened.
        let near = || {
            let n = self.l.j.marks.partition_point(|m| m.t <= t);
            self.l.j.marks[..n].iter().rev().take_while(|m| t - m.t < 2500.).find(|m| matches!(m.res, Res::Miss | Res::Break))
        };
        let Some(m) = chosen.or_else(|| near().filter(|_| every)) else { return };
        let (mt, pos) = self.place_of(m);
        let rate = self.l.map.rate();
        let left = (mt - t) / rate;
        if !(-1800.0..2500.).contains(&left) {
            return;
        }
        let f = (((1800. + left) / 400.) as f32).clamp(0., 1.);
        let o = &self.l.map.objs[m.obj];
        let rad = self.l.map.radius * k;
        let c = at(pos);
        let spin = matches!(o.kind, Kind::Spinner { .. });
        let ring = if spin { 60. * k } else { rad * 1.3 + 5. };
        p.circle_stroke(c, ring, Stroke::new(3., alpha(c::accent(), f)));
        if left > 0. {
            p.circle_stroke(c, ring + left as f32 * 0.05 * k, Stroke::new(1.5, alpha(c::accent(), 0.5)));
        }
        let w = self.l.map.win[2] as f64;
        let txt = if left > 0. { format!("Mistake in {:.1} s", left / 1000.) } else { upper(&judge::reason(&self.l.map, &self.l.j, m)) };
        let mut click = None;
        if left <= 0. {
            let near = self.l.j.presses.iter().filter(|x| (x.0 - o.t).abs() < w * 1.6 + 30. && x.2.distance(o.pos) <= self.l.map.radius * 4.).min_by(|a, b| (a.0 - o.t).abs().total_cmp(&(b.0 - o.t).abs()));
            if let Some(x) = near.filter(|_| matches!(judge::why(&self.l.map, &self.l.j, m), judge::Why::Aim(..) | judge::Why::Time(_))) {
                let q = at(x.2);
                click = Some(q);
                p.line_segment([q, c], Stroke::new(2., alpha(c::amber(), f)));
                p.circle(q, 6., alpha(c::amber(), f), Stroke::new(2., alpha(c::ink(), f)));
                let g = p.layout_no_wrap("You clicked here".into(), bold(12.5), c::amber());
                // On the far side from the note, but inside the picture.
                let up = q.y < c.y || q.y + 36. > r.max.y;
                let z = g.size() + vec2(14., 6.);
                let at = pos2((q.x - z.x / 2.).clamp(r.min.x + 4., r.max.x - z.x - 4.), if up { q.y - 12. - z.y } else { q.y + 12. });
                p.rect_filled(Rect::from_min_size(at, z), 6., alpha(c::ink(), 0.9 * f));
                p.galley_with_override_text_color(at + vec2(7., 3.), g, alpha(c::amber(), f));
            }
        }
        let g = p.layout_no_wrap(txt, bold(14.), alpha(c::text(), f));
        let z = g.size() + vec2(18., 9.);
        // The note about the click is on the other side of the ring.
        let (over, under) = (c.y - ring - z.y - 8., c.y + ring + 8.);
        let y = match click {
            Some(q) if q.y < c.y && under + z.y < r.max.y => under,
            _ if over > r.min.y + 8. => over,
            _ => under + 18.,
        };
        let b = Rect::from_min_size(pos2((c.x - z.x / 2.).clamp(r.min.x + 8., r.max.x - z.x - 8.), y), z);
        p.rect_filled(b, 7., alpha(c::panel(), 0.95 * f));
        p.rect_stroke(b, 7., Stroke::new(1., alpha(c::accent(), f)), egui::StrokeKind::Inside);
        p.galley(b.min + vec2(9., 4.5), g, c::text());
    }

    fn field(&mut self, ui: &mut Ui, r: Rect, p: &Prefs, scene: &Scene) -> Vec<(Part, Rect)> {
        let t = self.now();
        let painter = ui.painter_at(r);
        painter.rect_filled(r, 0., Color32::BLACK);
        if let Some(b) = &self.bg {
            let v = ((1. - p.dim) * 255.) as u8;
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r));
            c.set_clip_rect(r);
            images::paint(&c, b, r, 0., Color32::from_gray(v));
        }
        let k = (r.height() / 470.).min(r.width() / 600.);
        let o = r.center() - vec2(256., 184.) * k;
        let at = |q: Pos2| o + q.to_vec2() * k;
        let ctx = ui.ctx().clone();
        let e = ui.interact(r, ui.id().with("field"), Sense::click());
        if e.double_clicked() {
            self.screen(ui.ctx());
        }
        if e.clicked() {
            // The first click beside a chosen counter only lets it go.
            if self.hand.picked.take().is_none() {
                self.toggle();
            }
        }
        let colors = if p.map_colors && !self.l.map.colors.is_empty() { self.l.map.colors.clone() } else { self.l.skin.combo.clone() };
        let l = &mut self.l;
        let hd = l.head.mods & mods::HD != 0;
        let (pre, rad) = (l.map.preempt, l.map.radius);
        let from = l.map.objs.partition_point(|o| o.t < t - self.longest);
        let to = l.map.objs.partition_point(|o| o.t - pre <= t);
        let mut made = 0;
        let soon = l.map.objs.partition_point(|o| o.t - pre <= t + 1500.);
        for i in from..soon {
            let ob = &l.map.objs[i];
            let Kind::Slider(s) = &ob.kind else { continue };
            let fits = self.bodies.get(&i).is_some_and(|b| (b.2 / k - 1.).abs() < 0.25);
            if fits || ob.end() + 300. < t || (i >= to && made > 0) {
                continue;
            }
            made += 1;
            let c = l.skin.track.unwrap_or(colors[ob.color % colors.len()]);
            let (img, rect) = skin::slider(&s.path, rad, k * ctx.pixels_per_point(), c, l.skin.border);
            self.bodies.insert(i, (ctx.load_texture(format!("body{i}"), img, TextureOptions::LINEAR), rect, k));
        }
        if self.bodies.len() > 60 {
            self.bodies.retain(|i, _| *i >= from && *i < soon);
        }
        let size = |s: Vec2| s * (rad / 64.) * k;
        let quad = |tex: &TextureHandle, c: Pos2, s: Vec2, tint: Color32| {
            painter.image(tex.id(), Rect::from_center_size(c, s), Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), tint);
        };
        for i in (from..to).rev() {
            let ob = &l.map.objs[i];
            let st = &l.j.states[i];
            let rgb = colors[ob.color % colors.len()];
            let col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            let born = ob.t - pre;
            let fade_in = if hd { pre * 0.4 } else { l.map.fade };
            let mut a = ((t - born) / fade_in).clamp(0., 1.) as f32;
            if hd && t > born + fade_in && !matches!(ob.kind, Kind::Spinner { .. }) {
                a = 1. - ((t - born - fade_in) / (pre * 0.3)).clamp(0., 1.) as f32;
            }
            let gone = st.done.map_or(ob.end() + l.map.win[2] as f64, |d| d.0);
            match &ob.kind {
                Kind::Spinner { end } => {
                    let show = l.map.fade / 2.;
                    let f = ((t - ob.t + show) / show).clamp(0., 1.) * (1. - ((t - end) / 240.).clamp(0., 1.));
                    if f > 0. {
                        let w = Wheel { start: ob.t, end: *end, t, turn: turned(&st.spin, st.need, t), count: turned(&st.spin, st.need, self.frame.unwrap_or(t)).sum, need: st.need, hd, f: f as f32 };
                        wheel(&painter, &ctx, &mut l.skin, &w, k, &at);
                    }
                }
                _ => {
                    let head = st.head.or(st.done.map(|d| (d.0, d.1 != Res::Miss)));
                    if let Kind::Slider(s) = &ob.kind {
                        if t > s.end + 250. {
                            continue;
                        }
                        let out = 1. - ((t - s.end) / 200.).clamp(0., 1.) as f32;
                        let ba = if hd { 1. - ((t - born - fade_in) / (s.end - born - fade_in).max(1.)).clamp(0., 1.) as f32 } else { 1. } * ((t - born) / fade_in).clamp(0., 1.) as f32 * out;
                        if let Some((tex, rect, _)) = self.bodies.get(&i) {
                            painter.image(tex.id(), Rect::from_min_max(at(rect.min), at(rect.max)), Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), alpha(Color32::WHITE, ba));
                        }
                        let show = ((t - born) / fade_in).clamp(0., 1.) as f32 * out;
                        let mut left = [0; 2];
                        let mut n = 0;
                        for (pt, kind) in &s.points {
                            match kind {
                                Point::Tick if t < *pt as f64 => _ = painter.circle_filled(at(s.ball(ob.t, *pt as f64).0), 5. * k, alpha(c::text(), show * 0.85)),
                                Point::Repeat => {
                                    if t < *pt as f64 {
                                        left[(n % 2) as usize] += 1;
                                    }
                                    n += 1;
                                }
                                _ => {}
                            }
                        }
                        let ends = [(left[0], s.path.len() - 1, s.path.len().saturating_sub(2)), (left[1], 0, 1.min(s.path.len() - 1))];
                        for (n, e, q) in ends {
                            if n > 0 {
                                let v = s.path[q] - s.path[e];
                                arrow(&painter, l.skin.tex(&ctx, "reversearrow"), at(s.path[e]), v.angle(), size(vec2(128., 128.)), alpha(Color32::WHITE, show));
                            }
                        }
                        if t >= ob.t && t <= s.end {
                            let (b, _) = s.ball(ob.t, t);
                            if let Some((x, z)) = l.skin.tex(&ctx, "sliderb") {
                                quad(&x, at(b), size(z), alpha(col.lerp_to_gamma(Color32::WHITE, 0.4), out));
                            }
                            if st.track.iter().any(|s| t >= s.0 && t < s.1)
                                && let Some((x, z)) = l.skin.tex(&ctx, "sliderfollowcircle") {
                                    quad(&x, at(b), size(z), alpha(Color32::WHITE, out));
                                }
                        }
                    }
                    let (mut z, mut ca) = (1., a);
                    match head.filter(|h| t >= h.0) {
                        Some((h, true)) => {
                            let q = ((t - h) / 220.) as f32;
                            if q >= 1. {
                                ca = 0.;
                            } else {
                                (z, ca) = (1. + 0.38 * q, if hd { 0. } else { 1. - q });
                            }
                        }
                        Some((h, false)) => ca *= 1. - ((t - h) / 90.).clamp(0., 1.) as f32,
                        None if t > gone => ca = 0.,
                        None => {}
                    }
                    if ca > 0.01 {
                        let c = at(ob.pos);
                        let slider = matches!(ob.kind, Kind::Slider(_));
                        let base = if slider && l.skin.tex(&ctx, "sliderstartcircle").is_some() { ["sliderstartcircle", "sliderstartcircleoverlay"] } else { ["hitcircle", "hitcircleoverlay"] };
                        if let Some((x, s)) = l.skin.tex(&ctx, base[0]) {
                            quad(&x, c, size(s) * z, alpha(col, ca));
                        }
                        let over = l.skin.tex(&ctx, base[1]);
                        let put = |above: bool, skin: &mut Skin| {
                            if above {
                                if let Some((x, s)) = &over {
                                    quad(x, c, size(*s) * z, alpha(Color32::WHITE, ca));
                                }
                            } else if head.is_none_or(|h| t < h.0) {
                                number(&painter, &ctx, skin, ob.number, c, (rad / 64.) * k, alpha(Color32::WHITE, ca));
                            }
                        };
                        let up = l.skin.overlay_above;
                        put(!up, &mut l.skin);
                        put(up, &mut l.skin);
                    }
                    if !hd && t < ob.t && head.is_none_or(|h| t < h.0)
                        && let Some((x, s)) = l.skin.tex(&ctx, "approachcircle") {
                            let q = ((ob.t - t) / pre) as f32;
                            quad(&x, at(ob.pos), size(s) * (1. + 3. * q), alpha(col, a * 0.95));
                        }
                }
            }
        }
        let a = l.j.marks.partition_point(|m| m.t < t - 700.);
        for m in l.j.marks[a..].iter().take_while(|m| m.t <= t).filter(|m| m.res != Res::R300 && scene.marks) {
            let q = ((t - m.t) / 700.) as f32;
            let f = (1. - q) * 1.6;
            let name = ["", "hit100", "hit50", "hit0", ""][m.res as usize];
            let c = at(m.pos) + vec2(0., if m.res == Res::Miss { q * 14. * k } else { 0. });
            match l.skin.tex(&ctx, name).filter(|_| !name.is_empty()) {
                Some((x, s)) => quad(&x, c, size(s), alpha(Color32::WHITE, f)),
                None => {
                    let txt = ["", "100", "50", "", ""][m.res as usize];
                    let cc = alpha(res_color(m.res), f);
                    if txt.is_empty() {
                        let e = if m.res == Res::Miss { 13. } else { 7. } * k;
                        painter.line_segment([c - vec2(e, e), c + vec2(e, e)], Stroke::new(4. * k, cc));
                        painter.line_segment([c + vec2(-e, e), c + vec2(e, -e)], Stroke::new(4. * k, cc));
                    } else {
                        painter.text(c, Align2::CENTER_CENTER, txt, num(24. * k), cc);
                    }
                }
            }
        }
        self.cursor(&painter, &ctx, t, at, k, p);
        if scene.progress {
            let k = ((t - self.l.start) / (self.l.end - self.l.start)).clamp(0., 1.) as f32;
            painter.rect_filled(Rect::from_min_max(pos2(r.min.x, r.max.y - 3.), r.max), 0., alpha(c::text(), 0.14));
            painter.rect_filled(Rect::from_min_max(pos2(r.min.x, r.max.y - 3.), pos2(r.min.x + r.width() * k, r.max.y)), 0., c::accent());
        }
        let l = &mut self.l;
        let play = look::Play { head: &l.head, map: &l.map, j: &l.j, pp: &l.pp, holds: &self.holds, title: &l.title, version: &l.version, t: self.frame.unwrap_or(t) };
        let boxes = look::paint(&painter, r, scene, &play, &mut l.skin, p.look.skin, None);
        self.point(&painter, r, t, k, scene.explain, at);
        boxes
    }
    fn screen(&mut self, ctx: &egui::Context) {
        self.full = !self.full;
        self.moved = f64::MIN;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.full));
    }
    fn cursor(&mut self, painter: &Painter, ctx: &egui::Context, t: f64, at: impl Fn(Pos2) -> Pos2, k: f32, p: &Prefs) {
        let l = &mut self.l;
        if p.path {
            let pts: Vec<Pos2> = (0..=180).map(|n| at(osr::cursor(&l.frames, t - 900. + 5. * n as f64).0)).collect();
            for (n, w) in pts.windows(2).enumerate() {
                painter.line_segment([w[0], w[1]], Stroke::new(2., alpha(c::text(), 0.15 + 0.6 * n as f32 / pts.len() as f32)));
            }
            let j = l.j.presses.partition_point(|x| x.0 < t - 900.);
            for x in l.j.presses[j..].iter().take_while(|x| x.0 <= t) {
                let c = if x.1 == K1 || x.1 == M1 { c::blue() } else { c::amber() };
                painter.circle_filled(at(x.2), 4.5, c);
                if !x.3 {
                    painter.circle_stroke(at(x.2), 8., Stroke::new(1.5, c::red()));
                }
            }
        }
        let u = 0.625 * k * p.cursor;
        let full = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
        if p.trail
            && let Some((x, s)) = l.skin.tex(ctx, "cursortrail") {
                for (q, age) in trail(&l.frames, t, (s.x * 0.625 * p.cursor / 2.5).max(2.)) {
                    painter.image(x.id(), Rect::from_center_size(at(q), s * u), full, alpha(Color32::WHITE, 1. - age));
                }
            }
        let (q, _) = osr::cursor(&l.frames, t);
        for n in ["cursor", "cursormiddle"] {
            if let Some((x, s)) = l.skin.tex(ctx, n) {
                painter.image(x.id(), Rect::from_center_size(at(q), s * u), full, Color32::WHITE);
            }
        }
    }
    fn hits(&self, t: f64) -> [u32; 4] {
        look::hits(&self.l.j, t)
    }

    fn timeline(&mut self, ui: &mut Ui, r: Rect) {
        let e = ui.interact(r, ui.id().with("line"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let (s, d) = (self.l.start, self.l.end - self.l.start);
        let x = |t: f64| r.min.x + (((t - s) / d) as f32).clamp(0., 1.) * r.width();
        let time = |x: f32| s + ((x - r.min.x) / r.width()).clamp(0., 1.) as f64 * d;
        // The flags of the loop can be moved.
        let flag = ui.id().with("flag");
        let near = |t: Option<f64>, q: Pos2| t.is_some_and(|t| (x(t) - q.x).abs() < 9. && q.y < r.min.y + 18.);
        let held = ui.data(|d| d.get_temp::<usize>(flag));
        if let Some(q) = e.hover_pos().filter(|_| !e.is_pointer_button_down_on())
            && (near(self.ab.0, q) || near(self.ab.1, q)) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
        if let (true, Some(q)) = (e.drag_started(), ui.input(|i| i.pointer.press_origin())) {
            let n = if near(self.ab.0, q) { Some(0) } else { near(self.ab.1, q).then_some(1) };
            if let Some(n) = n {
                ui.data_mut(|d| d.insert_temp(flag, n));
            }
        }
        if let (Some(n), Some(q)) = (held, e.interact_pointer_pos()) {
            let t = Some(time(q.x));
            self.auto = false;
            if n == 0 { self.ab.0 = t } else { self.ab.1 = t }
        } else if let Some(q) = e.interact_pointer_pos() {
            if e.drag_started() || (e.is_pointer_button_down_on() && self.drag.is_none()) {
                self.drag = Some(self.audio.playing(Slot::Replay));
                self.audio.play(Slot::Replay, false);
            }
            self.free();
            self.seek(time(q.x));
        }
        if !e.is_pointer_button_down_on() {
            ui.data_mut(|d| d.remove_temp::<usize>(flag));
        }
        if !e.is_pointer_button_down_on()
            && let Some(on) = self.drag.take() {
                self.audio.play(Slot::Replay, on);
            }
        let p = ui.painter();
        // The graph is above, the mistakes have their own strip below.
        let strip = Rect::from_min_max(pos2(r.min.x, r.max.y - 13.), r.max);
        p.rect_filled(r, 8., c::raise());
        if let (Some(a), Some(b)) = self.ab {
            p.rect_filled(Rect::from_min_max(pos2(x(a), r.min.y), pos2(x(b).max(x(a)), r.max.y)), 0., alpha(c::accent(), 0.16));
        }
        let now = x(self.now());
        let base = strip.min.y;
        let hgt = base - r.min.y - 5.;
        let line: Vec<(f32, f32)> = match self.graph {
            Graph::Hard => self.l.dens.iter().enumerate().map(|(i, v)| (r.min.x + r.width() * i as f32 / (self.l.dens.len() - 1) as f32, *v)).collect(),
            Graph::Life => self.l.head.life.iter().map(|(t, v)| (x(*t as f64), *v)).collect(),
            Graph::Acc => self.l.j.marks.iter().filter(|m| m.res != Res::Break).map(|m| (x(m.t), ((osr::accuracy(m.hits) - 85.) / 15.).clamp(0., 1.))).collect(),
            Graph::Pp => {
                let max = self.l.pp.iter().fold(1f32, |a, b| a.max(b.1));
                self.l.pp.iter().map(|(t, v)| (x(*t), v / max)).collect()
            }
        };
        let c = [c::accent(), c::green(), c::blue(), c::accent()][self.graph as usize];
        let mut m = Mesh::default();
        let mut prev: Option<(f32, f32)> = None;
        for (px, v) in line.iter().copied() {
            // There can be thousands of points: no more than one per pixel.
            if prev.is_some_and(|q| px - q.0 < 1.) {
                continue;
            }
            if let Some(q) = prev {
                let col = if q.0 < now { alpha(c, 0.62) } else { alpha(c::bar(), 0.42) };
                let i = m.vertices.len() as u32;
                for (vx, vy) in [(q.0, base), (px, base), (px, base - v * hgt), (q.0, base - q.1 * hgt)] {
                    m.colored_vertex(pos2(vx, vy), col);
                }
                m.add_triangle(i, i + 1, i + 2);
                m.add_triangle(i, i + 2, i + 3);
            }
            prev = Some((px, v));
        }
        p.add(Shape::mesh(m));
        p.rect_filled(strip, egui::CornerRadius { nw: 0, ne: 0, sw: 8, se: 8 }, c::ink().lerp_to_gamma(c::raise(), 0.45));
        for k in self.l.j.marks.iter().filter(|k| k.res != Res::R300) {
            let (w, h, a) = match k.res {
                Res::R100 => (1., 3., 0.5),
                Res::R50 => (1.5, 5., 0.8),
                _ => (2.5, 9., 1.),
            };
            let bad = matches!(k.res, Res::Miss | Res::Break);
            let a = if bad && self.only != 0 && self.kind(k) != self.only { 0.18 } else { a };
            p.rect_filled(Rect::from_center_size(pos2(x(k.t), strip.center().y), vec2(w, h)), w / 2., alpha(res_color(k.res), a));
        }
        for (t, n, side) in [(self.ab.0, "A", 1.), (self.ab.1, "B", -1.)] {
            if let Some(t) = t {
                p.vline(x(t), r.y_range(), Stroke::new(1.5, c::accent()));
                let b = Rect::from_center_size(pos2(x(t) + side * 7.5, r.min.y + 8.), vec2(15., 16.));
                p.rect_filled(b, 3., c::accent());
                p.text(b.center(), Align2::CENTER_CENTER, n, bold(11.), c::on_accent());
            }
        }
        for k in self.l.spikes.iter().filter(|_| self.l.auto) {
            let q = pos2(x(k.t), r.min.y + 9.);
            p.vline(q.x, r.min.y..=r.max.y, Stroke::new(1., alpha(c::amber(), 0.4)));
            p.add(Shape::convex_polygon(vec![q, q + vec2(-5., -8.), q + vec2(5., -8.)], alpha(c::amber(), k.power * k.power), Stroke::NONE));
        }
        if let Some(m) = self.focus.map(|i| &self.l.j.marks[i]) {
            let q = pos2(x(self.spot().map_or(m.t, |s| s.0)), r.min.y + 9.);
            p.vline(q.x, r.y_range(), Stroke::new(2., c::accent()));
            p.add(Shape::convex_polygon(vec![q, q + vec2(-7., -11.), q + vec2(7., -11.)], c::accent(), Stroke::NONE));
        }
        p.vline(now, r.min.y - 2.0..=r.max.y + 2., Stroke::new(2., c::text()));
        p.circle_filled(pos2(now, r.min.y - 2.), 4.5, c::text());
        if let Some(q) = e.hover_pos() {
            let t = time(q.x);
            let near = self.errors().map(|m| (m, (x(m.t) - q.x).abs())).filter(|m| m.1 < 6.).min_by(|a, b| a.1.total_cmp(&b.1));
            let txt = match near {
                Some((m, _)) => format!("{}  {}", self.stamp(m.t), judge::reason(&self.l.map, &self.l.j, m)),
                None => self.stamp(t),
            };
            let g = p.layout_no_wrap(txt, FontId::proportional(13.), c::text());
            let b = Rect::from_min_size(pos2((q.x - g.size().x / 2.).clamp(r.min.x, r.max.x - g.size().x - 14.), r.min.y - 34.), g.size() + vec2(14., 8.));
            let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, "replay-tip".into()));
            p.rect_filled(b, 5., c::ink());
            p.galley(b.min + vec2(7., 4.), g, c::text());
        }
    }
    fn stamp(&self, t: f64) -> String {
        clock((t.max(0.) / 1000. / self.l.map.rate()) as f32)
    }
    /// The time line with the buttons under it.
    fn deck(&mut self, ui: &mut Ui, r: Rect, p: &mut Prefs) {
        self.timeline(ui, Rect::from_min_max(r.min + vec2(16., 10.), pos2(r.max.x - 16., r.min.y + 60.)));
        let r = Rect::from_min_max(pos2(r.min.x + 16., r.min.y + 68.), pos2(r.max.x - 16., r.min.y + 110.));
        let y = r.center().y;
        let at = |x: f32, w: f32| Rect::from_center_size(pos2(x + w / 2., y), vec2(w, 34.));
        let playing = self.audio.playing(Slot::Replay);
        // The middle: moving through the play.
        let wide = r.width() > 1000.;
        let m = r.center().x - if wide { 0. } else { 30. };
        let names = if self.l.auto { ["Previous hard part (N)", "Next hard part (M)"] } else { ["Previous mistake (N)", "Next mistake (M)"] };
        if tool(ui, at(m - 112., 38.), Icon::PrevErr, c::text(), names[0]) {
            self.jump(-1);
        }
        if tool(ui, at(m - 70., 38.), Icon::Back, c::text(), "Previous frame (,)") {
            self.step(-1);
        }
        let q = pos2(m, y);
        let e = ui.interact(Rect::from_center_size(q, vec2(44., 44.)), ui.id().with("play"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().circle_filled(q, 21., if e.hovered() { c::accent_hi() } else { c::accent() });
        icon(ui.painter(), q, if playing { Icon::Pause } else { Icon::Play }, c::on_accent());
        if e.on_hover_text(if playing { "Pause (Space)" } else { "Play (Space)" }).clicked() {
            self.toggle();
        }
        if tool(ui, at(m + 32., 38.), Icon::Fwd, c::text(), "Next frame (.)") {
            self.step(1);
        }
        if tool(ui, at(m + 74., 38.), Icon::NextErr, c::text(), names[1]) {
            self.jump(1);
        }
        // The left: where we are and how fast.
        let t = ui.painter().text(pos2(r.min.x + 2., y), Align2::LEFT_CENTER, self.stamp(self.now()), num(17.), c::text());
        ui.painter().text(pos2(t.max.x + 6., y), Align2::LEFT_CENTER, format!("/ {}", self.stamp(self.l.end)), num(14.), c::dim());
        let e = drop(ui, at(r.min.x + 104., 66.), "speed", &format!("{:.0}%", self.speed * 100.), (self.speed - 1.).abs() > 0.001, "Speed (up and down arrows)");
        egui::Popup::menu(&e).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_width(228.);
            let mut s = self.speed as f32;
            if slim(ui, &mut s, (0.1, 2.), 0.05, Some(1.), 228.).changed() {
                self.set_speed(s as f64);
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                for v in [25, 50, 75, 100, 150] {
                    let on = (self.speed * 100.).round() as i32 == v;
                    let b = egui::Button::new(RichText::new(v.to_string()).font(num(13.5)).color(if on { c::on_accent() } else { c::text() })).fill(if on { c::accent() } else { c::hover() });
                    if ui.add_sized(vec2(42.4, 28.), b).clicked() {
                        self.set_speed(v as f64 / 100.);
                    }
                }
            });
        });
        // The right, from the edge: screen, counters, sound, graph, loop.
        let mut x = r.max.x;
        let mut next = |w: f32| {
            x -= w + 4.;
            at(x + 4., w)
        };
        if tool(ui, next(36.), if self.full { Icon::Window } else { Icon::Full }, c::text(), if self.full { "Leave full screen (F)" } else { "Full screen (F). The controls go away by themselves" }) {
            self.screen(ui.ctx());
        }
        if tool(ui, next(36.), if self.bare { Icon::Hidden } else { Icon::Eye }, if self.bare { c::accent() } else { c::text() }, if self.bare { "Show the counters (H)" } else { "Hide all counters (H)" }) {
            self.bare ^= true;
        }
        if wide {
            let mut v = if p.muted { 0. } else { p.master };
            let b = next(84.);
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(b).layout(egui::Layout::left_to_right(egui::Align::Center)));
            if slim(&mut c, &mut v, (0., 1.), 0.01, None, 84.).on_hover_text(format!("Volume: {:.0}%", v * 100.)).changed() {
                (p.master, p.muted) = (v, v <= 0.);
            }
        }
        if tool(ui, next(36.), if p.muted { Icon::Muted } else { Icon::Volume }, if p.muted { c::red() } else { c::text() }, if p.muted { "The sound is off. Click to turn it on (S)" } else { "Mute (S)" }) {
            p.muted ^= true;
        }
        next(6.);
        let all = [(Graph::Hard, "Difficulty"), (Graph::Life, "Health"), (Graph::Acc, "Accuracy"), (Graph::Pp, "pp")];
        let name = all.iter().find(|g| g.0 == self.graph).map_or("", |g| g.1);
        let e = drop(ui, next(106.), "graph", name, false, "What the time line shows");
        egui::Popup::menu(&e).show(|ui| {
            ui.set_width(120.);
            ui.spacing_mut().interact_size.y = 27.;
            for (g, t) in all.iter().filter(|g| !self.l.auto || matches!(g.0, Graph::Hard | Graph::Pp)) {
                if ui.selectable_label(self.graph == *g, *t).clicked() {
                    self.graph = *g;
                }
            }
        });
        let has = self.ab.0.is_some() || self.ab.1.is_some();
        let b = next(if has { 90. } else { 64. });
        ui.painter().rect_filled(b.shrink2(vec2(0., 2.)), 8., c::raise());
        for (i, (n, tip)) in [("A", "The loop starts here (A)"), ("B", "The loop ends here (B)"), ("×", "Remove the loop")].into_iter().enumerate().take(if has { 3 } else { 2 }) {
            let q = Rect::from_min_size(b.min + vec2(2. + 30. * i as f32, 4.), vec2(28., 26.));
            let e = ui.interact(q, ui.id().with(("loop", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let on = [self.ab.0.is_some(), self.ab.1.is_some(), false][i];
            if on || e.hovered() {
                ui.painter().rect_filled(q, 6., if on { alpha(c::accent(), 0.28) } else { c::line() });
            }
            ui.painter().text(q.center(), Align2::CENTER_CENTER, n, bold(13.5), if on { c::accent() } else { c::text() });
            if e.on_hover_text(tip).clicked() {
                let t = Some(self.now());
                self.auto = false;
                match i {
                    0 => self.ab.0 = t,
                    1 => self.ab.1 = t,
                    _ => self.ab = (None, None),
                }
            }
        }
    }

    fn side(&mut self, ui: &mut Ui, p: &mut Prefs) -> bool {
        let h = &self.l.head;
        let w = ui.available_width();
        let o = ui.cursor().min;
        let b = Rect::from_min_size(o + vec2(0., 2.), vec2(36., 36.));
        ui.painter().rect_filled(b, 10., c::raise());
        let close = tool(ui, b, Icon::Leave, c::text(), "Back (Esc)");
        cut(ui, &self.l.title, bold(16.), c::text(), o + vec2(48., 0.), w - 48.);
        cut(ui, &format!("[{}]", self.l.version), FontId::proportional(13.5), c::dim(), o + vec2(48., 21.), w - 48.);
        let m = mods::name(h.mods);
        let mut top = 50.;
        if !self.l.auto {
            let q = o + vec2(0., 48.);
            let e = cut(ui, &h.player, bold(13.5), c::text(), q, w - 120.);
            let x = q.x + e + 8.;
            let x = if m.is_empty() { x } else { x + crate::kit::chip(ui, &format!("+{m}"), c::accent(), pos2(x, q.y)) + 8. };
            ui.painter().text(pos2(x, q.y + 9.), Align2::LEFT_CENTER, format!("{:.2}%   {}x", h.acc(), h.combo), num(13.5), c::dim());
            top = 76.;
        }
        ui.add_space(top);
        if self.l.auto {
            self.choose(ui);
            tabs(ui, &mut self.tab, &[(Tab::Errors, "Hard parts"), (Tab::Look, "Look"), (Tab::Sound, "Sound"), (Tab::Video, "Video")]);
        } else {
            tabs(ui, &mut self.tab, &[(Tab::Errors, "Mistakes"), (Tab::Stats, "Stats"), (Tab::Look, "Look"), (Tab::Sound, "Sound"), (Tab::Video, "Video")]);
        }
        let mut to = None;
        if self.tab == Tab::Errors && !self.l.auto {
            self.sorts(ui);
        }
        crate::theme::finger(egui::ScrollArea::vertical()).auto_shrink(false).id_salt(self.tab as u8).show(ui, |ui| {
            ui.set_max_width(w - 8.);
            match self.tab {
                Tab::Errors if self.l.auto => self.hard(ui),
                Tab::Errors => to = self.mistakes(ui),
                Tab::Stats => self.stats(ui),
                Tab::Look => self.looks(ui, p),
                Tab::Sound => self.sound(ui, p),
                Tab::Video => self.record(ui, p),
            }
        });
        if let Some(t) = to {
            self.free();
            self.look(t);
            self.reveal = false;
            self.seek(t - 1200. * self.speed * self.l.map.rate());
        }
        close
    }
    /// How many mistakes of every kind. A click leaves only that kind.
    fn sorts(&mut self, ui: &mut Ui) {
        let mut n = [0; 6];
        for m in self.l.j.marks.iter().filter(|m| matches!(m.res, Res::Miss | Res::Break)) {
            n[0] += 1;
            n[self.kind(m)] += 1;
        }
        if n[0] == 0 || n[1..].iter().filter(|n| **n > 0).count() < 2 {
            self.only = 0;
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5., 5.);
            for (i, (_, name)) in KINDS.iter().enumerate().filter(|k| n[k.0] > 0) {
                let on = self.only == i;
                let g = ui.painter().layout_no_wrap(format!("{name} {}", n[i]), bold(12.5), if on { c::on_accent() } else { c::text() });
                let (r, e) = ui.allocate_exact_size(vec2(g.size().x + 18., 25.), Sense::click());
                ui.painter().rect_filled(r, 12.5, if on { c::accent() } else if e.hovered() { c::hover() } else { c::raise() });
                ui.painter().galley(r.center() - g.size() / 2., g, c::text());
                if e.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.only = if on { 0 } else { i };
                }
            }
        });
        ui.add_space(3.);
    }
    fn mistakes(&mut self, ui: &mut Ui) -> Option<f64> {
        let target = self.focus.map(|i| self.l.j.marks[i].t);
        let list: Vec<Mark> = self.errors().copied().collect();
        if list.is_empty() {
            ui.add_space(30.);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("No mistakes").font(bold(16.)));
                ui.label(RichText::new("Not a single miss or slider break.").color(c::dim()));
            });
            return None;
        }
        let (mut to, mut drill, mut shown) = (None, None, false);
        for m in &list {
            let (r, e) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::click());
            let e = e.on_hover_cursor(egui::CursorIcon::PointingHand);
            let this = target == Some(m.t);
            if this && self.reveal {
                e.scroll_to_me(Some(egui::Align::Center));
                shown = true;
            }
            if !ui.is_rect_visible(r) {
                continue;
            }
            let past = (self.now() - m.t).abs() < 700.;
            let over = ui.rect_contains_pointer(r);
            let why = judge::reason(&self.l.map, &self.l.j, m);
            let col = res_color(m.res);
            ui.painter().rect_filled(r, 10., if over || past { c::hover() } else { c::raise() });
            if this {
                ui.painter().rect_stroke(r, 10., Stroke::new(1.5, c::accent()), egui::StrokeKind::Inside);
            }
            let q = pos2(r.min.x + 23., r.center().y);
            ui.painter().circle_filled(q, 14., col.gamma_multiply(0.18));
            sign(ui.painter(), q, KINDS[self.kind(m)].0, col, 0.66);
            let room = r.width() - 54. - if over { 82. } else { 0. };
            cut(ui, &upper(&why), bold(13.), c::text(), r.min + vec2(46., 6.), room);
            cut(ui, &format!("{}   {}", self.stamp(m.t), if m.res == Res::Miss { "miss" } else { "slider break" }), FontId::proportional(12.5), c::dim(), r.min + vec2(46., 25.), room);
            let b = Rect::from_center_size(pos2(r.max.x - 44., r.center().y), vec2(72., 26.));
            let mut hit = false;
            if over {
                let q = ui.interact(b, ui.id().with(("drill", m.t.to_bits())), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                ui.painter().rect_filled(b, 8., if q.hovered() { c::accent() } else { c::line() });
                ui.painter().text(b.center(), Align2::CENTER_CENTER, "Practice", bold(12.5), if q.hovered() { c::on_accent() } else { c::text() });
                hit = q.on_hover_text("This part as a short looped map at 75, 90 and 100% speed").clicked();
            }
            if hit {
                drill = Some(m.t);
            } else if e.on_hover_text(why).clicked() {
                to = Some(m.t);
            }
        }
        if shown {
            self.reveal = false;
        }
        if let Some(t) = drill {
            self.drill(ui.ctx(), t);
        }
        if let Some(t) = &self.drilled {
            let t = t.lock().clone();
            ui.label(RichText::new(t).color(c::dim()));
        }
        to
    }
    fn choose(&mut self, ui: &mut Ui) {
        let mods = self.l.head.mods;
        let now = self.diffs.iter().find(|d| d.2 == self.l.file).map_or(self.l.version.clone(), |d| format!("{:.2}  {}", d.1, d.0));
        let mut to = None;
        egui::ComboBox::from_id_salt("diff").width(ui.available_width() - 8.).selected_text(now).truncate().show_ui(ui, |ui| {
            for (n, s, f) in &self.diffs {
                if ui.selectable_label(*f == self.l.file, RichText::new(format!("{s:.2}  {n}")).color(star(*s))).clicked() {
                    to = Some((f.clone(), mods));
                }
            }
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            for (m, n) in [(mods::HD, "HD"), (mods::HR, "HR"), (mods::DT, "DT"), (mods::EZ, "EZ")] {
                let on = mods & m != 0;
                if ui.add(egui::Button::new(RichText::new(n).font(bold(13.)).color(if on { c::on_accent() } else { c::dim() })).fill(if on { c::accent() } else { c::raise() }).min_size(vec2(44., 28.))).clicked() {
                    let mut v = mods ^ m;
                    if v & (mods::HR | mods::EZ) == mods::HR | mods::EZ {
                        v ^= (mods::HR | mods::EZ) & !m;
                    }
                    to = Some((self.l.file.clone(), v));
                }
            }
        });
        ui.add_space(4.);
        if to.is_some() {
            self.want = to;
        }
    }
    fn drill(&mut self, ctx: &egui::Context, t: f64) {
        let note = Arc::new(parking_lot::Mutex::new("Preparing the practice map…".to_owned()));
        self.drilled = Some(note.clone());
        let (dir, map, ctx) = (self.osu.clone(), self.l.file.clone(), ctx.clone());
        std::thread::spawn(move || {
            *note.lock() = match crate::practice::send(&dir, &map, Some(t)) {
                Ok(n) => format!("Sent to osu!: {n}"),
                Err(e) => format!("Practice map: {e:#}"),
            };
            ctx.request_repaint();
        });
    }
    fn hard(&mut self, ui: &mut Ui) {
        if self.l.spikes.is_empty() {
            ui.label(RichText::new("Could not calculate the difficulty of this map.").color(c::dim()));
            return;
        }
        ui.label(RichText::new("Hardest first. Click to loop that part.").color(c::dim()));
        let mut to = None;
        let mut drill = None;
        for (i, k) in self.l.spikes.iter().enumerate() {
            let (r, e) = ui.allocate_exact_size(vec2(ui.available_width(), 50.), Sense::click());
            let near = (self.now() - k.t).abs() < 2500. * self.l.map.rate();
            let p = ui.painter();
            p.rect_filled(r, 6., if e.hovered() || near { c::hover() } else { c::raise() });
            p.text(r.min + vec2(12., 7.), Align2::LEFT_TOP, format!("{}", i + 1), num(14.), c::dim());
            p.text(pos2(r.max.x - 12., r.min.y + 7.), Align2::RIGHT_TOP, format!("{:.0}%", k.power * 100.), num(14.), c::amber());
            p.text(r.min + vec2(32., 7.), Align2::LEFT_TOP, self.stamp(k.t), num(14.), c::text());
            cut(ui, &k.what, FontId::proportional(13.), c::text(), r.min + vec2(76., 7.), r.width() - 124.);
            let b = Rect::from_min_size(pos2(r.min.x + 32., r.max.y - 15.), vec2(r.width() - 130., 5.));
            let p = ui.painter();
            p.rect_filled(b, 2.5, c::line());
            p.rect_filled(Rect::from_min_size(b.min, vec2(b.width() * k.power, 5.)), 2.5, c::amber());
            let b = Rect::from_min_size(pos2(r.max.x - 84., r.max.y - 25.), vec2(76., 20.));
            let q = ui.interact(b, ui.id().with(("drill", i)), Sense::click()).on_hover_text("This part as a short looped map at 75, 90 and 100% speed");
            ui.painter().rect_filled(b, 5., if q.hovered() { c::accent() } else { c::line() });
            ui.painter().text(b.center(), Align2::CENTER_CENTER, "Practice", bold(12.), if q.hovered() { c::on_accent() } else { c::text() });
            if q.clicked() {
                drill = Some(k.t);
            } else if e.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                to = Some(k.t);
            }
        }
        if let Some(t) = drill {
            self.drill(ui.ctx(), t);
        }
        if let Some(t) = &self.drilled {
            let t = t.lock().clone();
            ui.label(RichText::new(t).color(c::dim()));
        }
        if let Some(t) = to {
            let r = self.l.map.rate();
            self.free();
            self.ab = (Some((t - 2600. * r).max(self.l.start)), Some((t + 900. * r).min(self.l.end)));
            self.auto = true;
            self.seek(t - 2600. * r);
            self.audio.play(Slot::Replay, true);
        }
    }
    pub fn part(&self) -> f64 {
        (self.now() - self.l.start) / (self.l.end - self.l.start)
    }
    pub fn go_part(&mut self, k: f64) {
        self.seek(self.l.start + (self.l.end - self.l.start) * k);
    }
    pub fn carry(&mut self, speed: f64, play: bool) {
        self.set_speed(speed);
        self.audio.play(Slot::Replay, play);
    }
    pub fn plays(&self) -> bool {
        self.audio.playing(Slot::Replay)
    }
    fn stats(&self, ui: &mut Ui) {
        let (h, j) = (&self.l.head, &self.l.j);
        let v = |x: u32| x.to_string();
        tiles(ui, &[("Accuracy", format!("{:.2}%", h.acc()), c::text()), ("Combo", format!("{}x", h.combo), c::text()), ("pp", self.l.pp.last().map_or("–".into(), |p| format!("{:.0}", p.1)), c::accent())]);
        tiles(ui, &[("300", v(h.hits[0]), c::blue()), ("100", v(h.hits[1]), c::green()), ("50", v(h.hits[2]), c::amber()), ("Misses", v(h.hits[3]), c::red())]);
        tiles(ui, &[("UR", format!("{:.0}", self.l.ur.0), c::text()), ("Early", format!("{:.1} ms", self.l.ur.1), c::text()), ("Late", format!("+{:.1} ms", self.l.ur.2), c::text())]);
        group(ui, "Hit timing", "", |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 92.), Sense::hover());
            let w = self.l.map.win[2] as f32;
            const N: usize = 41;
            let mut b = [0u32; N];
            for e in &j.errors {
                b[(((e.1 + w) / (2. * w) * N as f32) as usize).min(N - 1)] += 1;
            }
            let max = *b.iter().max().unwrap_or(&1).max(&1) as f32;
            let bw = r.width() / N as f32;
            let foot = r.max.y - 18.;
            ui.painter().hline(r.x_range(), foot, Stroke::new(1., c::line()));
            for (i, n) in b.iter().enumerate().filter(|b| *b.1 > 0) {
                let x = r.min.x + i as f32 * bw;
                let ms = ((i as f32 + 0.5) / N as f32 * 2. - 1.) * w;
                let c = if ms.abs() < self.l.map.win[0] as f32 { c::blue() } else if ms.abs() < self.l.map.win[1] as f32 { c::green() } else { c::amber() };
                ui.painter().rect_filled(Rect::from_min_max(pos2(x + 1., foot - (70. * *n as f32 / max).max(2.)), pos2(x + bw - 1., foot)), 1.5, c);
            }
            ui.painter().vline(r.center().x, r.min.y..=foot, Stroke::new(1., alpha(c::text(), 0.55)));
            for (a, x, t) in [(Align2::LEFT_BOTTOM, r.min.x, format!("−{w:.0} early")), (Align2::CENTER_BOTTOM, r.center().x, "0".into()), (Align2::RIGHT_BOTTOM, r.max.x, format!("late +{w:.0} ms"))] {
                ui.painter().text(pos2(x, r.max.y + 1.), a, t, FontId::proportional(12.), c::dim());
            }
        });
        group(ui, "By map section", "", |ui| {
            let q = (self.l.end - self.l.start) / 4.;
            for i in 0..4 {
                let (a, b) = (self.l.start + q * i as f64, self.l.start + q * (i + 1) as f64);
                let (x, y) = (self.hits(a), self.hits(b));
                let d = [0, 1, 2, 3].map(|k| y[k] - x[k]);
                let e: Vec<f32> = j.errors.iter().filter(|e| e.0 >= a && e.0 < b).map(|e| e.1).collect();
                let m = e.iter().sum::<f32>() / e.len().max(1) as f32;
                let ur = (e.iter().map(|x| (x - m).powi(2)).sum::<f32>() / e.len().max(1) as f32).sqrt() * 10.;
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 23.), Sense::hover());
                let p = ui.painter();
                let x = |k: f32| pos2(r.min.x + r.width() * k, r.center().y);
                p.text(x(0.), Align2::LEFT_CENTER, format!("{}–{}", self.stamp(a), self.stamp(b)), num(13.5), c::dim());
                p.text(x(0.51), Align2::RIGHT_CENTER, format!("{:.1}%", osr::accuracy(d)), num(13.5), c::text());
                p.text(x(0.73), Align2::RIGHT_CENTER, format!("UR {ur:.0}"), num(13.5), c::text());
                p.text(x(1.), Align2::RIGHT_CENTER, if d[3] == 1 { "1 miss".into() } else { format!("{} misses", d[3]) }, num(13.5), if d[3] > 0 { c::red() } else { c::dim() });
            }
        });
        let mine = self.hits(f64::MAX);
        if mine != h.hits {
            ui.label(RichText::new(format!("Recalculated {}/{}/{}/{}, the file says {}/{}/{}/{}. Some notes may be judged differently.", mine[0], mine[1], mine[2], mine[3], h.hits[0], h.hits[1], h.hits[2], h.hits[3])).font(FontId::proportional(13.)).color(c::dim()));
        }
    }
    /// What is on the picture and how it looks.
    fn looks(&mut self, ui: &mut Ui, p: &mut Prefs) {
        seg(ui, &mut self.place, &[(Shot::Screen, "Screen"), (Shot::Wide, "Video 16:9"), (Shot::Tall, "Video 9:16")]);
        if self.place != Shot::Screen {
            self.video.tall = self.place == Shot::Tall;
        }
        let tall = self.place == Shot::Tall;
        let s = match self.place {
            Shot::Screen => &mut p.look.screen,
            Shot::Wide => &mut p.look.wide,
            Shot::Tall => &mut p.look.tall,
        };
        ui.add_space(2.);
        presets(ui, s, self.place == Shot::Screen);
        group(ui, "Counters", "Drag, pull a corner, R turns", |ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            for i in &mut s.items {
                let y = ui.cursor().min.y;
                let x = ui.max_rect().max.x;
                flip(ui, i.part.name(), "", &mut i.on);
                if i.on && (i.size - 1.).abs() > 0.005 {
                    ui.painter().text(pos2(x - 44., y + 14.), Align2::RIGHT_CENTER, format!("{:.0}%", i.size * 100.), num(12.5), c::dim());
                }
            }
            if s.items[Part::Promo as usize].on {
                ui.horizontal(|ui| {
                    ui.add_space(12.);
                    if seg(ui, &mut s.qr, &[(false, "Link"), (true, "QR code")]) && tall {
                        // The code is higher than the link: above the name there is room for it only at the very top.
                        let i = &mut s.items[Part::Promo as usize];
                        let (from, to) = if s.qr { ((104., 1.5), (12., 1.)) } else { ((12., 1.), (104., 1.5)) };
                        if i.side == [1, 0] && (i.off, i.size) == ([0., from.0], from.1) {
                            (i.off[1], i.size) = to;
                        }
                    }
                });
            }
            flip(ui, "Trails of key presses", "Every press runs away from its key: you see its rhythm and length", &mut s.trace);
            flip(ui, "100, 50 and misses on the field", "", &mut s.marks);
            flip(ui, "Explain every mistake", "Shows where you clicked and how late. In the video too", &mut s.explain);
            flip(ui, "Progress line", "", &mut s.progress);
            ui.add_space(5.);
            if ui.button("Put everything back in place").clicked() {
                s.home(tall);
            }
        });
        let now = ui.input(|i| i.time);
        group(ui, "After the replay", "", |ui| {
            let on = flip(ui, "Result window", "Grade, accuracy, combo, pp and hits when the replay is over", &mut s.result) && s.result;
            if s.result && dial(ui, "Seconds", &mut s.secs, (1., 5.), 0.5, 3., |v| format!("{v:.1} s")) || on {
                self.peek = now + s.secs as f64;
            }
        });
        group(ui, "Skin", "", |ui| {
            let shown = if p.skin.is_empty() { "Built-in".to_owned() } else { p.skin.clone() };
            egui::ComboBox::from_id_salt("skin").width(ui.available_width() - 8.).truncate().selected_text(shown).show_ui(ui, |ui| {
                ui.selectable_value(&mut p.skin, String::new(), "Built-in");
                for s in &self.skins {
                    ui.selectable_value(&mut p.skin, s.clone(), s);
                }
            });
            flip(ui, "Numbers of the skin", "Accuracy, combo and pp with the digits of the skin, if it has them", &mut p.look.skin);
            flip(ui, "Combo colors of the map", "", &mut p.map_colors);
        });
        group(ui, "Picture", "", |ui| {
            let pc = |v: f32| format!("{:.0}%", v * 100.);
            dial(ui, "Dim", &mut p.dim, (0., 1.), 0.01, 0.8, pc);
            dial(ui, "Cursor size", &mut p.cursor, (0.3, 3.), 0.05, 1., pc);
            flip(ui, "Cursor trail", "", &mut p.trail);
            flip(ui, "Cursor path and presses", "The line of the last second, with a dot for every press", &mut p.path);
        });
        self.import(ui, p);
    }
    fn sound(&mut self, ui: &mut Ui, p: &mut Prefs) {
        let pc = |v: f32| format!("{:.0}%", v * 100.);
        group(ui, "Volume", "", |ui| {
            let mut on = !p.muted;
            if flip(ui, "Sound of the replay", "S", &mut on) {
                p.muted = !on;
            }
            dial(ui, "All", &mut p.master, (0., 1.), 0.01, 0.3, pc);
            dial(ui, "Music", &mut p.music, (0., 1.), 0.01, 1., pc);
            dial(ui, "Hits", &mut p.effects, (0., 1.), 0.01, 1., pc);
        });
        group(ui, "Hits", "", |ui| {
            flip(ui, "Ignore map hitsounds", "Play the sounds of the skin instead of the map's own files", &mut p.no_map_sounds);
            dial(ui, "Offset", &mut p.offset, (-150., 150.), 1., 0., |v| format!("{v:.0} ms"));
        });
        self.import(ui, p);
    }
    fn import(&self, ui: &mut Ui, p: &mut Prefs) {
        ui.add_space(2.);
        if ui.button("Take the settings of osu!").on_hover_text("Skin, volume, dim and cursor size").clicked() {
            let got = p.import(&self.osu);
            ui.ctx().data_mut(|d| d.insert_temp("import".into(), if got.is_empty() { "osu! settings not found".to_owned() } else { format!("Taken: {}", got.join(", ")) }));
        }
        if let Some(t) = ui.ctx().data(|d| d.get_temp::<String>("import".into())) {
            ui.label(RichText::new(t).color(c::dim()));
        }
    }
}
impl Loaded {
    fn skin_map(&self) -> Option<PathBuf> {
        self.skin.map_dir()
    }
}
/// Places for the marks of the cursor trail, the oldest first: an even line without gaps, however fast the cursor is.
/// The second number is the age, from 0 to 1. `step` is in the units of the play field.
fn trail(f: &[Frame], t: f64, step: f32) -> Vec<(Pos2, f32)> {
    const LIFE: f64 = 126.;
    let mut out = vec![];
    let (mut p, mut at) = (osr::cursor(f, t).0, t);
    let mut left = step;
    // Every millisecond would be too much for a slow cursor and too little for a fast one.
    for n in 1..=63 {
        let u = t - LIFE * n as f64 / 63.;
        let q = osr::cursor(f, u).0;
        let d = p.distance(q);
        let mut done = 0.;
        while d - done >= left && out.len() < 400 {
            done += left;
            left = step;
            let k = done / d;
            out.push((p + (q - p) * k, ((t - (at + (u - at) * k as f64)) / LIFE) as f32));
        }
        left -= d - done;
        (p, at) = (q, u);
    }
    out.reverse();
    out
}
fn number(p: &Painter, ctx: &egui::Context, s: &mut Skin, n: u32, c: Pos2, k: f32, tint: Color32) {
    let d: Vec<_> = n.to_string().chars().filter_map(|x| s.tex(ctx, &format!("n{x}"))).collect();
    if d.len() != n.to_string().len() {
        p.text(c, Align2::CENTER_CENTER, n.to_string(), num(46. * k), tint);
        return;
    }
    let k = k * 0.8;
    let w = d.iter().map(|x| x.1.x).sum::<f32>() - s.overlap * (d.len() as f32 - 1.);
    let mut x = c.x - w * k / 2.;
    for (t, z) in d {
        p.image(t.id(), Rect::from_min_size(pos2(x, c.y - z.y * k / 2.), z * k), Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), tint);
        x += (z.x - s.overlap) * k;
    }
}
/// How far a spinner is at some moment.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Turn {
    angle: f32,
    /// Full turns in any direction.
    sum: f32,
    /// When there were enough of them.
    full: Option<f64>,
}
fn turned(spin: &[(f64, f32)], need: f32, t: f64) -> Turn {
    let n = spin.partition_point(|s| s.0 <= t);
    let mut o = Turn { full: spin.first().filter(|_| n > 0 && need <= 0.).map(|s| s.0), ..Default::default() };
    for w in spin[..n].windows(2) {
        o.sum += (w[1].1 - w[0].1).abs() / std::f32::consts::TAU;
        if o.full.is_none() && o.sum >= need {
            o.full = Some(w[1].0);
        }
    }
    if let Some(a) = spin[..n].last() {
        // Replays have 60 steps a second, the screen can have more.
        let b = spin.get(n).unwrap_or(a);
        o.angle = a.1 + (b.1 - a.1) * ((t - a.0) / (b.0 - a.0).max(1.)).clamp(0., 1.) as f32;
    }
    o
}
struct Wheel {
    start: f64,
    end: f64,
    t: f64,
    turn: Turn,
    /// The number under it.
    count: f32,
    need: f32,
    hd: bool,
    /// How visible it is.
    f: f32,
}
/// A spinner from the skin, laid out like in the game: a screen of 640x480 with the centre at 320, 248 and pictures made for 1024x768.
fn wheel(p: &Painter, ctx: &egui::Context, skin: &mut Skin, w: &Wheel, k: f32, at: &dyn Fn(Pos2) -> Pos2) {
    const PX: f32 = 0.625;
    let (f, t) = (w.f, w.t);
    let place = |x: f32, y: f32| at(pos2(x - 64., y - 56.));
    let c = place(320., 248.);
    let far = if w.need > 0. { (w.turn.sum / w.need).min(1.) } else { 1. };
    let past = ((t - w.start) / (w.end - w.start).max(1.)).clamp(0., 1.) as f32;
    let put = |skin: &mut Skin, name: &str, c: Pos2, z: f32, a: f32, tint: Color32| {
        let Some((x, s)) = skin.tex(ctx, name) else { return };
        let mut m = Mesh::with_texture(x.id());
        m.add_rect_with_uv(Rect::from_center_size(c, s * PX * k * z), Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), tint);
        m.rotate(egui::emath::Rot2::from_angle(a), c);
        p.add(Shape::mesh(m));
    };
    let white = alpha(Color32::WHITE, f);
    let ang = w.turn.angle;
    match skin.spin {
        Spin::Own => {
            let r = 120. * k;
            p.circle(c, r, alpha(c::ink(), f * 0.6), Stroke::new(2. * k, alpha(c::text(), f * 0.35)));
            for n in 0..24 {
                let v = Vec2::angled(ang + n as f32 * std::f32::consts::TAU / 24.);
                let (z, q) = if n % 6 == 0 { (0.86, 0.9) } else { (0.92, 0.35) };
                p.line_segment([c + v * r * z, c + v * r * 0.97], Stroke::new(2. * k, alpha(c::text(), f * q)));
            }
            p.circle_filled(c, 4. * k, alpha(c::text(), f));
            if !w.hd {
                p.circle_stroke(c, r * (1. - past).max(0.05), Stroke::new(2. * k, alpha(c::accent(), f)));
            }
        }
        Spin::New => {
            let z = 0.8 + 0.2 * (1. - (1. - far) * (1. - far));
            let top = if skin.tex(ctx, "spinner-middle2").is_some() { ang / 2. } else { ang };
            // Light is added to what is below: no opacity of its own.
            let light = |v: f32| (v * far * f) as u8;
            put(skin, "spinner-glow", c, z, 0., Color32::from_rgba_premultiplied(light(3.), light(151.), light(255.), 0));
            put(skin, "spinner-bottom", c, z, top / 3., white);
            put(skin, "spinner-top", c, z, top, white);
            put(skin, "spinner-middle2", c, z, ang, white);
            let red = ((1. - past) * 255.) as u8;
            put(skin, "spinner-middle", c, z, 0., alpha(Color32::from_rgb(255, red, red), f));
        }
        Spin::Old => {
            let [r, g, b] = skin.spin_back;
            put(skin, "spinner-background", c, 1., 0., alpha(Color32::from_rgb(r, g, b), f));
            put(skin, "spinner-circle", c, 1., ang, white);
            if let Some((x, s)) = skin.tex(ctx, "spinner-metre") {
                // Ten bars. The next one blinks, the more often the closer it is.
                let n = if skin.spin_calm { far * 100. } else { (far * 100.).min(99.) };
                let luck = ((t / 17.) as i64 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 54;
                let bars = (n / 10.).floor() + (!skin.spin_calm && (luck as f32) < (n % 10.) * 102.4) as i32 as f32;
                const TALL: f32 = 692. * PX;
                let (hide, tall) = (TALL * (1. - bars / 10.), s.y * PX);
                if hide < tall {
                    let b = Rect::from_min_max(place(0., 29. + hide), place(s.x * PX, 29. + tall));
                    p.image(x.id(), b, Rect::from_min_max(pos2(0., hide / tall), pos2(1., 1.)), white);
                }
            }
        }
    }
    if skin.spin != Spin::Own {
        if !w.hd && t < w.end {
            put(skin, "spinner-approachcircle", c, 1.86 + (0.1 - 1.86) * past, 0., white);
        }
        let hide = w.turn.full.map_or(w.end - 400f64.min(w.end - w.start), |x| x.min(w.end));
        put(skin, "spinner-spin", place(320., 364.), 1., 0., alpha(Color32::WHITE, f * (1. - ((t - hide) / 200.).clamp(0., 1.) as f32)));
        if let Some(q) = w.turn.full.map(|x| (t - x) as f32) {
            let out = |x: f32| 1. - (1. - x.clamp(0., 1.)).powi(2);
            let z = if q < 240. { 2. - 1.2 * out(q / 240.) } else { 0.8 + 0.2 * ((q - 240.) / 160.).min(1.) };
            put(skin, "spinner-clear", place(320., 144.), z, 0., alpha(Color32::WHITE, f * out(q / 200.)));
        }
    }
    let y = if skin.spin == Spin::Own { 248. + 138. } else { 438. };
    p.text(place(320., y), Align2::CENTER_CENTER, format!("{:.1} / {:.1} spins", w.count, w.need), num(17. * k), alpha(c::text(), f));
}
fn arrow(p: &Painter, tex: Option<(TextureHandle, Vec2)>, c: Pos2, a: f32, size: Vec2, tint: Color32) {
    if let Some((t, z)) = tex {
        let mut m = Mesh::with_texture(t.id());
        m.add_rect_with_uv(Rect::from_center_size(c, size * z / 128.), Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), tint);
        m.rotate(egui::emath::Rot2::from_angle(a), c);
        p.add(Shape::mesh(m));
        return;
    }
    let (v, u) = (Vec2::angled(a) * size.x * 0.16, Vec2::angled(a + std::f32::consts::FRAC_PI_2) * size.x * 0.17);
    p.line_segment([c - v * 0.5 + u, c + v * 0.7], Stroke::new(size.x * 0.06, tint));
    p.line_segment([c - v * 0.5 - u, c + v * 0.7], Stroke::new(size.x * 0.06, tint));
}

fn upper(t: &str) -> String {
    let mut c = t.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// A button with a picture only.
fn tool(ui: &mut Ui, r: Rect, i: Icon, col: Color32, hint: &str) -> bool {
    let e = ui.interact(r, ui.id().with(("tool", i as u8)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if e.hovered() {
        ui.painter().rect_filled(r, 9., c::hover());
    }
    icon(ui.painter(), r.center(), i, if e.hovered() && col == c::dim() { c::text() } else { col });
    let hit = e.clicked();
    e.on_hover_text(hint);
    hit
}
/// A button that opens a list: the value and a small arrow.
fn drop(ui: &mut Ui, r: Rect, id: &str, t: &str, lit: bool, hint: &str) -> egui::Response {
    let e = ui.interact(r, ui.id().with(id), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let r = r.shrink2(vec2(0., 2.));
    ui.painter().rect_filled(r, 8., if e.hovered() { c::hover() } else { c::raise() });
    ui.painter().text(pos2(r.min.x + 11., r.center().y), Align2::LEFT_CENTER, t, bold(13.), if lit { c::accent() } else { c::text() });
    let q = pos2(r.max.x - 13., r.center().y + 1.);
    ui.painter().add(Shape::line(vec![q + vec2(-3.5, -2.), q + vec2(0., 1.8), q + vec2(3.5, -2.)], Stroke::new(1.5, c::dim())));
    e.on_hover_text(hint)
}
/// Three ready sets of counters.
fn presets(ui: &mut Ui, s: &mut Scene, screen: bool) {
    let l = [(Preset::All, Sign::Gauge, "All"), (Preset::Few, Sign::Star, "Main"), (Preset::Clean, Sign::Close, "Nothing")];
    if let Some(p) = picks(ui, 3, 32., &l.map(|(p, g, t)| (p, g, t, s.is(p, screen), c::accent()))) {
        s.preset(p, screen);
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Play,
    Pause,
    Prev,
    Next,
    Back,
    Fwd,
    PrevErr,
    NextErr,
    Shuffle,
    Repeat,
    Volume,
    Muted,
    Eye,
    Hidden,
    Full,
    Window,
    Leave,
}
pub fn icon(p: &Painter, c: Pos2, i: Icon, col: Color32) {
    let tri = |x: f32, w: f32, h: f32| {
        p.add(Shape::convex_polygon(vec![c + vec2(x, -h), c + vec2(x + w, 0.), c + vec2(x, h)], col, Stroke::NONE));
    };
    let bar = |x: f32, h: f32| _ = p.rect_filled(Rect::from_center_size(c + vec2(x, 0.), vec2(3., h)), 1., col);
    let s = Stroke::new(1.8, col);
    match i {
        Icon::Play => tri(-5., 12., 8.),
        Icon::Pause => {
            bar(-4., 15.);
            bar(4., 15.);
        }
        Icon::Prev => {
            tri(6., -10., 7.);
            bar(-6., 14.);
        }
        Icon::Next => {
            tri(-6., 10., 7.);
            bar(6., 14.);
        }
        Icon::Back => tri(4., -8., 6.),
        Icon::Fwd => tri(-4., 8., 6.),
        Icon::PrevErr | Icon::NextErr => {
            let d = if i == Icon::NextErr { 1. } else { -1. };
            tri(-7. * d, 10. * d, 7.);
            p.rect_filled(Rect::from_center_size(c + vec2(6.5 * d, 0.), vec2(3.4, 15.)), 1.7, c::red());
        }
        Icon::Eye | Icon::Hidden => {
            sign(p, c, Sign::Eye, col, 0.95);
            if i == Icon::Hidden {
                p.line_segment([c + vec2(-7., 7.), c + vec2(7., -7.)], Stroke::new(2., col));
            }
        }
        Icon::Full | Icon::Window => {
            let (a, b) = if i == Icon::Full { (7., 2.5) } else { (2.5, 7.) };
            for (x, y) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
                p.add(Shape::line(vec![c + vec2(x * a, y * b), c + vec2(x * a, y * a), c + vec2(x * b, y * a)], s));
            }
        }
        Icon::Leave => sign(p, c, Sign::Back, col, 1.1),
        Icon::Shuffle => {
            for d in [-1., 1.] {
                p.add(Shape::line(vec![c + vec2(-8., -5. * d), c + vec2(-3., -5. * d), c + vec2(3., 5. * d), c + vec2(8., 5. * d)], s));
                p.add(Shape::line(vec![c + vec2(5., 5. * d - 3.), c + vec2(8., 5. * d), c + vec2(5., 5. * d + 3.)], s));
            }
        }
        Icon::Repeat => {
            p.rect_stroke(Rect::from_center_size(c, vec2(16., 11.)), 4., s, egui::StrokeKind::Middle);
            p.add(Shape::convex_polygon(vec![c + vec2(-2., -9.5), c + vec2(3.5, -5.5), c + vec2(-2., -1.5)], col, Stroke::NONE));
        }
        Icon::Volume | Icon::Muted => {
            p.add(Shape::convex_polygon(vec![c + vec2(-8., -3.), c + vec2(-4., -3.), c + vec2(1., -7.), c + vec2(1., 7.), c + vec2(-4., 3.), c + vec2(-8., 3.)], col, Stroke::NONE));
            if i == Icon::Muted {
                p.line_segment([c + vec2(4., -3.), c + vec2(10., 3.)], s);
                p.line_segment([c + vec2(10., -3.), c + vec2(4., 3.)], s);
            } else {
                p.add(Shape::line(vec![c + vec2(4., -4.), c + vec2(6., 0.), c + vec2(4., 4.)], s));
            }
        }
    }
}

/// The trail has no gaps at any speed, and a cursor that stands still leaves none.
#[cfg(test)]
#[test]
fn even_trail() {
    let f = |k: f32| -> Vec<Frame> { (0..40).map(|i| Frame { t: i * 16, x: i as f32 * k, y: (i % 2) as f32, keys: 0 }).collect() };
    for speed in [0.5, 4., 60.] {
        let l = trail(&f(speed), 400., 5.);
        assert!(l.len() as f32 > speed && l.windows(2).all(|w| (w[0].0.distance(w[1].0) - 5.).abs() < 1.5 && w[0].1 > w[1].1), "{speed}: {}", l.len());
        assert!(l.iter().all(|p| (0.0..=1.).contains(&p.1)));
    }
    assert!(trail(&[Frame { t: 0, x: 9., y: 9., keys: 0 }; 2], 400., 5.).is_empty());
}
#[cfg(test)]
#[test]
fn spinner_turns() {
    use std::f32::consts::TAU;
    // Two turns forward, one back, a step every 100 ms.
    let s: Vec<(f64, f32)> = [0., 0.5, 1., 1.5, 2., 1.5, 1.].iter().enumerate().map(|(i, a)| (1000. + i as f64 * 100., a * TAU)).collect();
    assert_eq!(turned(&s, 2., 900.), Turn::default());
    let o = turned(&s, 2., 1150.);
    assert!((o.angle - 0.75 * TAU).abs() < 1e-4 && (o.sum - 0.5).abs() < 1e-4 && o.full.is_none());
    let o = turned(&s, 2., 5000.);
    assert!((o.angle - TAU).abs() < 1e-4 && (o.sum - 3.).abs() < 1e-4);
    assert_eq!((o.full, turned(&s, 0., 1000.).full, turned(&[], 1., 5.)), (Some(1400.), Some(1000.), Turn::default()));
}
