//! Replay viewer and autoplay.
use crate::{
    auto,
    audio::{Audio, Cue, Slot, Track},
    images,
    export::{self, Opts},
    judge::{self, Judged, Kind, Map, Mark, Point, Res},
    mods,
    osr::{self, Frame, Head, K1, K2, M1, M2},
    player::Prefs,
    skin::{self, Skin, Spin},
    theme::*,
    ui::{clock, cut, seg, stats},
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
    Setup,
    Video,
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
    breaks: bool,
    full: bool,
    ab: (Option<f64>, Option<f64>),
    drag: Option<bool>,
    used: Prefs,
    longest: f64,
    /// Time comes from the video writer, not from the sound.
    clock: Option<f64>,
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

impl View {
    pub fn new(ctx: &egui::Context, l: Loaded, audio: Audio, osu: PathBuf, p: &Prefs) -> Self {
        let longest = l.map.objs.iter().map(|o| o.end() - o.t).fold(0., f64::max) + 1000.;
        audio.load(Slot::Replay, Some(l.track.clone()));
        let mut v = Self { bg: l.bg.clone().map(|b| ctx.load_texture("replay-bg", b, TextureOptions::LINEAR)), skins: skin::list(&osu), l, audio, osu, bodies: HashMap::new(), speed: 1., tab: Tab::Errors, graph: Graph::Hard, breaks: true, full: false, ab: (None, None), drag: None, used: p.clone(), longest, clock: None, video: Opts::default(), focus: None, reveal: false, auto: false, tour: None, go: 0, diffs: vec![], want: None, drilled: None };
        v.l.bg = None;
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
    /// How far the cursor goes between two moments, in points of a 1280×720 picture.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn far(&self, a: f64, b: f64) -> f32 {
        osr::cursor(&self.l.frames, a).0.distance(osr::cursor(&self.l.frames, b).0) * 720. / 470.
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn wait_track(&self, stop: &std::sync::atomic::AtomicBool) {
        while !self.l.track.len().1 && !stop.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn shot(&mut self, ui: &mut Ui, t: f64, p: &Prefs) {
        self.clock = Some(t);
        let r = ui.ctx().content_rect();
        self.field(ui, r, p);
        let q = ui.painter();
        q.text(r.min + vec2(18., 12.), Align2::LEFT_TOP, &self.l.title, bold(19.), c::text());
        let m = mods::name(self.l.head.mods);
        q.text(r.min + vec2(18., 38.), Align2::LEFT_TOP, format!("[{}]  {}{}", self.l.version, self.l.head.player, if m.is_empty() { m } else { format!("  +{m}") }), FontId::proportional(14.), c::dim());
        let k = ((t - self.l.start) / (self.l.end - self.l.start)).clamp(0., 1.) as f32;
        q.rect_filled(Rect::from_min_max(pos2(r.min.x, r.max.y - 3.), pos2(r.min.x + r.width() * k, r.max.y)), 0., c::accent());
    }
    fn record(&mut self, ui: &mut Ui, p: &Prefs) {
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
        crate::ui::line(ui, "Size", 62., &mut o.h, &[(720, "720p"), (1080, "1080p"), (1440, "1440p")]);
        crate::ui::line(ui, "Frames", 62., &mut o.fps, &[(30, "30"), (60, "60"), (120, "120")]);
        crate::ui::line(ui, "Quality", 62., &mut o.best, &[(false, "Small file"), (true, "Best")]);
        let ab = self.ab.0.zip(self.ab.1).filter(|(a, b)| b > &(a + 200.));
        let mut part = o.range.is_some() && ab.is_some();
        ui.add_enabled_ui(ab.is_some(), |ui| crate::ui::line(ui, "Part", 62., &mut part, &[(false, "Whole map"), (true, "A–B loop")])).response.on_disabled_hover_text("To cut a clip, set A and B on the timeline");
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
        let (a, b) = o.range.unwrap_or((self.l.start, self.l.end));
        let secs = ((b - a) / 1000. / self.l.map.rate() / o.speed) as f32;
        ui.add_space(6.);
        ui.label(format!("{}, about {:.0} MB", clock(secs), o.size(secs)));
        ui.label(RichText::new("Skin, cursor, dim and overlays are taken from Settings.").color(c::dim()));
        ui.add_space(6.);
        if crate::ui::main_button(ui, "Export to MP4", true) {
            let m = mods::name(self.l.head.mods);
            let name = format!("{} - {} [{}]{}", self.l.head.player, self.l.title, self.l.version, if m.is_empty() { m } else { format!(" +{m}") });
            let c = ui.ctx().clone();
            export::start(export::Source { play: if self.l.auto { Play::Auto(self.l.head.mods) } else { Play::Replay(self.l.head.path.clone()) }, map: self.l.file.clone(), osu: self.osu.clone(), prefs: p.clone(), name }, *o, move || c.request_repaint());
        }
    }
    fn errors(&self) -> impl Iterator<Item = &Mark> {
        self.l.j.marks.iter().filter(|m| m.res == Res::Miss || (self.breaks && m.res == Res::Break))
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
        if hit(Key::F) || hit(Key::F11) {
            self.full = !self.full;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.full));
        }
        if hit(Key::Escape) {
            if self.full {
                self.full = false;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                return false;
            }
            return true;
        }
        false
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
            }
            ui.ctx().request_repaint();
        }
        let r = ui.max_rect();
        let bottom = Rect::from_min_max(pos2(r.min.x, r.max.y - 138.), r.max);
        let side = if self.full { 0. } else { 322. };
        let field = Rect::from_min_max(r.min, pos2(r.max.x - side, bottom.min.y));
        self.field(ui, field, p);
        if !self.full {
            let s = Rect::from_min_max(pos2(field.max.x, r.min.y), pos2(r.max.x, bottom.min.y));
            ui.painter().rect_filled(s, 0., c::rail());
            ui.scope_builder(egui::UiBuilder::new().max_rect(s.shrink2(vec2(14., 12.))), |ui| self.side(ui, p));
        }
        ui.painter().rect_filled(bottom, 0., c::rail());
        self.timeline(ui, Rect::from_min_max(bottom.min + vec2(16., 8.), pos2(bottom.max.x - 16., bottom.min.y + 78.)));
        ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(bottom.min.x + 16., bottom.min.y + 88.), bottom.max - vec2(16., 8.))), |ui| self.controls(ui, p));
        self.banner(ui, field);
        let b = Rect::from_min_size(field.min + vec2(14., 12.), vec2(84., 30.));
        close |= ui.put(b, egui::Button::new("‹  Back")).clicked();
        self.sync(ui, p);
        if close && self.full {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        close
    }

    fn banner(&mut self, ui: &mut Ui, field: Rect) {
        let Some((title, i, n)) = self.tour.clone() else { return };
        let r = Rect::from_min_max(field.min + vec2(112., 10.), pos2(field.max.x - 118., field.min.y + 62.));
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
        let m = &self.l.j.marks[self.focus?];
        let o = &self.l.map.objs[m.obj];
        Some(if matches!(judge::why(&self.l.map, &self.l.j, m), judge::Why::Drop | judge::Why::Spin) { (m.t, m.pos) } else { (o.t, o.pos) })
    }
    fn point(&self, p: &Painter, r: Rect, t: f64, k: f32, at: impl Fn(Pos2) -> Pos2) {
        let Some(m) = self.focus.map(|i| &self.l.j.marks[i]) else { return };
        let Some((mt, pos)) = self.spot() else { return };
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
        let txt = if left > 0. { format!("Mistake in {:.1} s", left / 1000.) } else { judge::reason(&self.l.map, &self.l.j, m) };
        if left <= 0. {
            let near = self.l.j.presses.iter().filter(|x| (x.0 - o.t).abs() < w * 1.6 + 30. && x.2.distance(o.pos) <= self.l.map.radius * 4.).min_by(|a, b| (a.0 - o.t).abs().total_cmp(&(b.0 - o.t).abs()));
            if let Some(x) = near.filter(|_| matches!(judge::why(&self.l.map, &self.l.j, m), judge::Why::Aim(..) | judge::Why::Time(_))) {
                let q = at(x.2);
                p.line_segment([q, c], Stroke::new(2., alpha(c::amber(), f)));
                p.circle(q, 6., alpha(c::amber(), f), Stroke::new(2., alpha(c::ink(), f)));
                p.text(q + vec2(0., 10.), Align2::CENTER_TOP, "you clicked here", FontId::proportional(13.), alpha(c::amber(), f));
            }
        }
        let g = p.layout_no_wrap(txt, bold(14.), alpha(c::text(), f));
        let z = g.size() + vec2(18., 9.);
        let y = if c.y - ring - z.y - 10. > r.min.y + 70. { c.y - ring - z.y - 8. } else { c.y + ring + 26. };
        let b = Rect::from_min_size(pos2((c.x - z.x / 2.).clamp(r.min.x + 8., r.max.x - z.x - 8.), y), z);
        p.rect_filled(b, 7., alpha(c::panel(), 0.95 * f));
        p.rect_stroke(b, 7., Stroke::new(1., alpha(c::accent(), f)), egui::StrokeKind::Inside);
        p.galley(b.min + vec2(9., 4.5), g, c::text());
    }

    fn field(&mut self, ui: &mut Ui, r: Rect, p: &Prefs) {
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
        if ui.interact(r, ui.id().with("field"), Sense::click()).clicked() {
            self.toggle();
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
                        let w = Wheel { start: ob.t, end: *end, t, turn: turned(&st.spin, st.need, t), need: st.need, hd, f: f as f32 };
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
        for m in l.j.marks[a..].iter().take_while(|m| m.t <= t).filter(|m| m.res != Res::R300) {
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
        if self.clock.is_none() {
            self.point(&painter, r, t, k, at);
        }
        self.hud(&painter, r, t, k, p);
    }
    fn cursor(&mut self, painter: &Painter, ctx: &egui::Context, t: f64, at: impl Fn(Pos2) -> Pos2, k: f32, p: &Prefs) {
        let l = &mut self.l;
        if p.path {
            let i = l.frames.partition_point(|f| (f.t as f64) < t - 900.);
            let mut pts: Vec<Pos2> = l.frames[i..].iter().take_while(|f| f.t as f64 <= t).map(|f| at(pos2(f.x, f.y))).collect();
            pts.push(at(osr::cursor(&l.frames, t).0));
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
        let m = &self.l.j.marks;
        m.partition_point(|m| m.t <= t).checked_sub(1).map_or([0; 4], |i| m[i].hits)
    }
    fn hud(&self, p: &Painter, r: Rect, t: f64, k: f32, prefs: &Prefs) {
        let j = &self.l.j;
        let combo = j.combo.partition_point(|c| c.0 <= t).checked_sub(1).map_or(0, |i| j.combo[i].1);
        let h = self.hits(t);
        p.text(r.left_bottom() + vec2(16., -10.), Align2::LEFT_BOTTOM, format!("{combo}x"), num(34.), c::text());
        let x = r.max.x - 16.;
        p.text(pos2(x, r.min.y + 10.), Align2::RIGHT_TOP, format!("{:.2}%", osr::accuracy(h)), num(26.), c::text());
        let mut y = r.min.y + 42.;
        if let Some(i) = self.l.pp.partition_point(|c| c.0 <= t).checked_sub(1) {
            p.text(pos2(x, y), Align2::RIGHT_TOP, format!("{:.0} pp", self.l.pp[i].1), num(18.), c::accent());
            y += 24.;
        }
        for (v, c) in [(h[1], c::green()), (h[2], c::amber()), (h[3], c::red())] {
            p.text(pos2(x, y), Align2::RIGHT_TOP, v.to_string(), num(15.), c);
            y += 19.;
        }
        if prefs.keys {
            let keys = osr::cursor(&self.l.frames, t).1;
            for (i, (bit, name)) in [(K1, "K1"), (K2, "K2"), (M1, "M1"), (M2, "M2")].into_iter().enumerate() {
                let on = keys & bit != 0 && !(bit == M1 && keys & K1 != 0) && !(bit == M2 && keys & K2 != 0);
                let n = j.presses.iter().take_while(|x| x.0 <= t).filter(|x| x.1 == bit).count();
                let b = Rect::from_min_size(pos2(r.max.x - 50., r.center().y - 82. + i as f32 * 42.), vec2(36., 36.));
                p.rect_filled(b, 5., if on { if i % 2 == 0 { c::blue() } else { c::amber() } } else { alpha(c::raise(), 0.85) });
                p.text(b.center(), Align2::CENTER_CENTER, if n > 0 { n.to_string() } else { name.into() }, num(14.), if on { c::ink() } else { c::text() });
            }
        }
        if prefs.bar {
            let c = pos2(r.center().x, r.max.y - 18.);
            let w = self.l.map.win;
            let u = (0.9 * k).max(0.8);
            for (n, col) in [(w[2], c::amber()), (w[1], c::green()), (w[0], c::blue())] {
                p.rect_filled(Rect::from_center_size(c, vec2(n as f32 * 2. * u, 4.)), 2., alpha(col, 0.8));
            }
            p.vline(c.x, c.y - 9.0..=c.y + 9., Stroke::new(2., c::text()));
            let e = j.errors.partition_point(|e| e.0 <= t);
            for (n, x) in j.errors[e.saturating_sub(24)..e].iter().enumerate() {
                p.vline(c.x + x.1 * u, c.y - 8.0..=c.y + 8., Stroke::new(2., alpha(c::text(), 0.15 + 0.85 * n as f32 / 24.)));
            }
        }
    }

    fn timeline(&mut self, ui: &mut Ui, r: Rect) {
        let e = ui.interact(r, ui.id().with("line"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let (s, d) = (self.l.start, self.l.end - self.l.start);
        let x = |t: f64| r.min.x + (((t - s) / d) as f32).clamp(0., 1.) * r.width();
        let time = |x: f32| s + ((x - r.min.x) / r.width()).clamp(0., 1.) as f64 * d;
        if let Some(q) = e.interact_pointer_pos() {
            if e.drag_started() || (e.is_pointer_button_down_on() && self.drag.is_none()) {
                self.drag = Some(self.audio.playing(Slot::Replay));
                self.audio.play(Slot::Replay, false);
            }
            self.free();
            self.seek(time(q.x));
        }
        if !e.is_pointer_button_down_on()
            && let Some(on) = self.drag.take() {
                self.audio.play(Slot::Replay, on);
            }
        let p = ui.painter();
        p.rect_filled(r, 6., c::raise());
        if let (Some(a), Some(b)) = self.ab {
            p.rect_filled(Rect::from_min_max(pos2(x(a), r.min.y), pos2(x(b).max(x(a)), r.max.y)), 0., alpha(c::accent(), 0.18));
        }
        let now = x(self.now());
        let base = r.max.y - 3.;
        let hgt = r.height() - 14.;
        let line: Vec<(f32, f32)> = match self.graph {
            Graph::Hard => self.l.dens.iter().enumerate().map(|(i, v)| (r.min.x + r.width() * i as f32 / (self.l.dens.len() - 1) as f32, *v)).collect(),
            Graph::Life => self.l.head.life.iter().map(|(t, v)| (x(*t as f64), *v)).collect(),
            Graph::Acc => self.l.j.marks.iter().filter(|m| m.res != Res::Break).map(|m| (x(m.t), ((osr::accuracy(m.hits) - 85.) / 15.).clamp(0., 1.))).collect(),
            Graph::Pp => {
                let max = self.l.pp.iter().fold(1f32, |a, b| a.max(b.1));
                self.l.pp.iter().map(|(t, v)| (x(*t), v / max)).collect()
            }
        };
        let c = [c::bar(), c::green(), c::blue(), c::accent()][self.graph as usize];
        let mut m = Mesh::default();
        let mut prev: Option<(f32, f32)> = None;
        for (px, v) in line.iter().copied() {
            // There can be thousands of points: no more than one per pixel.
            if prev.is_some_and(|q| px - q.0 < 1.) {
                continue;
            }
            if let Some(q) = prev {
                let col = alpha(c, if q.0 < now { 0.75 } else { 0.35 });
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
        for k in &self.l.j.marks {
            let (w, h) = match k.res {
                Res::R300 => continue,
                Res::R100 => (1., 8.),
                Res::R50 => (1.5, 14.),
                Res::Break => (2., 24.),
                Res::Miss => (2., r.height()),
            };
            if k.res == Res::Break && !self.breaks {
                continue;
            }
            p.vline(x(k.t), r.max.y - h..=r.max.y, Stroke::new(w, alpha(res_color(k.res), if k.res == Res::R100 { 0.6 } else { 0.9 })));
        }
        for (t, n) in [(self.ab.0, "A"), (self.ab.1, "B")] {
            if let Some(t) = t {
                p.vline(x(t), r.y_range(), Stroke::new(1.5, c::accent()));
                p.text(pos2(x(t) + 3., r.min.y + 1.), Align2::LEFT_TOP, n, bold(12.), c::accent());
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
        p.vline(now, r.min.y - 3.0..=r.max.y + 3., Stroke::new(2.5, c::text()));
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
    fn controls(&mut self, ui: &mut Ui, p: &mut Prefs) {
        ui.spacing_mut().interact_size.y = 34.;
        ui.horizontal_centered(|ui| {
            for (i, tip) in (if self.l.auto { ["Previous hard part (N)", "Previous frame (,)", "Pause (Space)", "Next frame (.)", "Next hard part (M)"] } else { ["Previous mistake (N)", "Previous frame (,)", "Pause (Space)", "Next frame (.)", "Next mistake (M)"] }).into_iter().enumerate() {
                let main = i == 2;
                let (b, e) = ui.allocate_exact_size(vec2(if main { 46. } else { 34. }, 34.), Sense::click());
                let e = e.on_hover_text(tip);
                ui.painter().rect_filled(b, 6., if main { c::accent() } else if e.hovered() { c::hover() } else { c::raise() });
                icon(ui.painter(), b.center(), [Icon::PrevErr, Icon::Back, if self.audio.playing(Slot::Replay) { Icon::Pause } else { Icon::Play }, Icon::Fwd, Icon::NextErr][i], if main { c::on_accent() } else { c::text() });
                if e.clicked() {
                    match i {
                        0 => self.jump(-1),
                        1 => self.step(-1),
                        2 => self.toggle(),
                        3 => self.step(1),
                        _ => self.jump(1),
                    }
                }
            }
            ui.add_space(4.);
            ui.label(RichText::new(format!("{} / {}", self.stamp(self.now()), self.stamp(self.l.end))).font(num(16.)));
            ui.add_space(8.);
            let mut s = self.speed;
            ui.spacing_mut().slider_width = 86.;
            let e = ui.add(egui::Slider::new(&mut s, 0.1..=2.).step_by(0.05).show_value(false)).on_hover_text("Speed (up and down arrows)");
            if e.changed() {
                self.set_speed(s);
            }
            let label = format!("{:.0}%", self.speed * 100.);
            if ui.add(egui::Button::new(RichText::new(label).font(num(15.))).min_size(vec2(58., 30.))).on_hover_text("Reset speed").clicked() {
                self.set_speed(1.);
            }
            ui.add_space(4.);
            let has = self.ab.0.is_some() || self.ab.1.is_some();
            for (i, n) in ["A", "B"].into_iter().enumerate() {
                if ui.button(n).on_hover_text(["Loop start (A)", "Loop end (B)"][i]).clicked() {
                    let t = Some(self.now());
                    self.auto = false;
                    if i == 0 { self.ab.0 = t } else { self.ab.1 = t }
                }
            }
            if has && ui.button("Clear").on_hover_text("Remove the loop").clicked() {
                self.ab = (None, None);
            }
            ui.add_space(4.);
            let (b, e) = ui.allocate_exact_size(vec2(34., 34.), Sense::click());
            let e = e.on_hover_text(if p.muted { "Replay sound is off. Click to turn it on (S)" } else { "Mute replay (S)" });
            ui.painter().rect_filled(b, 6., if e.hovered() { c::hover() } else { c::raise() });
            icon(ui.painter(), b.center(), if p.muted { Icon::Muted } else { Icon::Volume }, if p.muted { c::red() } else { c::text() });
            if e.clicked() {
                p.muted ^= true;
            }
            ui.spacing_mut().slider_width = 70.;
            let mut v = if p.muted { 0. } else { p.master };
            if ui.add(egui::Slider::new(&mut v, 0.0..=1.).show_value(false)).on_hover_text(format!("Replay volume: {:.0}%", v * 100.)).changed() {
                (p.master, p.muted) = (v, v <= 0.);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(if self.full { "Exit" } else { "Full" }).on_hover_text("Fullscreen (F)").clicked() {
                    self.full = !self.full;
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.full));
                }
                if ui.available_width() > 285. {
                    let all = [(Graph::Pp, "pp"), (Graph::Acc, "Accuracy"), (Graph::Life, "HP"), (Graph::Hard, "Difficulty")];
                    let auto = [all[0], all[3]];
                    seg(ui, &mut self.graph, if self.l.auto { &auto } else { &all });
                }
            });
        });
    }

    fn side(&mut self, ui: &mut Ui, p: &mut Prefs) {
        let h = &self.l.head;
        let w = ui.available_width();
        let at = ui.cursor().min;
        cut(ui, &self.l.title, bold(16.), c::text(), at, w);
        cut(ui, &format!("[{}]", self.l.version), FontId::proportional(13.5), c::dim(), at + vec2(0., 22.), w);
        let m = mods::name(h.mods);
        cut(ui, &format!("{}{}", h.player, if m.is_empty() { m } else { format!("  +{m}") }), FontId::proportional(14.), c::text(), at + vec2(0., 41.), w);
        ui.add_space(66.);
        if self.l.auto {
            self.choose(ui);
            seg(ui, &mut self.tab, &[(Tab::Errors, "Hard parts"), (Tab::Setup, "Settings"), (Tab::Video, "Video")]);
        } else {
            seg(ui, &mut self.tab, &[(Tab::Errors, "Mistakes"), (Tab::Stats, "Stats"), (Tab::Setup, "Settings"), (Tab::Video, "Video")]);
        }
        ui.add_space(4.);
        let (mut to, mut shown) = (None, false);
        crate::theme::finger(egui::ScrollArea::vertical()).auto_shrink(false).id_salt(self.tab as u8).show(ui, |ui| {
            ui.set_max_width(w - 8.);
            match self.tab {
                Tab::Errors if self.l.auto => self.hard(ui),
                Tab::Errors => {
                    ui.checkbox(&mut self.breaks, "Show slider breaks");
                    let target = self.focus.map(|i| self.l.j.marks[i].t);
                    let list: Vec<&Mark> = self.errors().collect();
                    if list.is_empty() {
                        ui.label(RichText::new("No mistakes.").color(c::dim()));
                    }
                    for m in list {
                        let (r, e) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::click());
                        let e = e.on_hover_cursor(egui::CursorIcon::PointingHand);
                        let this = target == Some(m.t);
                        let past = (self.now() - m.t).abs() < 700.;
                        if this && self.reveal {
                            e.scroll_to_me(Some(egui::Align::Center));
                            shown = true;
                        }
                        ui.painter().rect_filled(r, 6., if e.hovered() || past { c::hover() } else { c::raise() });
                        ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(0., 6.), vec2(3., 34.)), 1.5, res_color(m.res));
                        if this {
                            ui.painter().rect_stroke(r, 6., Stroke::new(1.5, c::accent()), egui::StrokeKind::Inside);
                        }
                        cut(ui, &format!("{}   {}", self.stamp(m.t), if m.res == Res::Miss { "miss" } else { "slider break" }), bold(13.5), c::text(), r.min + vec2(12., 5.), r.width() - 20.);
                        cut(ui, &judge::reason(&self.l.map, &self.l.j, m), FontId::proportional(12.5), c::dim(), r.min + vec2(12., 24.), r.width() - 20.);
                        if e.on_hover_text(judge::reason(&self.l.map, &self.l.j, m)).clicked() {
                            to = Some(m.t);
                        }
                    }
                }
                Tab::Stats => self.stats(ui),
                Tab::Setup => self.setup(ui, p),
                Tab::Video => self.record(ui, p),
            }
        });
        if shown {
            self.reveal = false;
        }
        if let Some(t) = to {
            self.free();
            self.look(t);
            self.reveal = false;
            self.seek(t - 1200. * self.speed * self.l.map.rate());
        }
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
        stats(ui, &[
            ("Accuracy", format!("{:.2}%", h.acc()), c::text()),
            ("Combo", format!("{}x", h.combo), c::text()),
            ("300", v(h.hits[0]), c::blue()),
            ("100", v(h.hits[1]), c::green()),
            ("50", v(h.hits[2]), c::amber()),
            ("Misses", v(h.hits[3]), c::red()),
            ("UR", format!("{:.0}", self.l.ur.0), c::text()),
            ("pp", self.l.pp.last().map_or("–".into(), |p| format!("{:.0}", p.1)), c::accent()),
            ("Early", format!("{:.1} ms", self.l.ur.1), c::text()),
            ("Late", format!("+{:.1} ms", self.l.ur.2), c::text()),
        ]);
        ui.label(RichText::new("Hit timing").font(bold(13.5)));
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.), Sense::hover());
        let w = self.l.map.win[2] as f32;
        const N: usize = 41;
        let mut b = [0u32; N];
        for e in &j.errors {
            b[(((e.1 + w) / (2. * w) * N as f32) as usize).min(N - 1)] += 1;
        }
        let max = *b.iter().max().unwrap_or(&1).max(&1) as f32;
        let bw = r.width() / N as f32;
        for (i, n) in b.iter().enumerate() {
            let x = r.min.x + i as f32 * bw;
            let ms = ((i as f32 + 0.5) / N as f32 * 2. - 1.) * w;
            let c = if ms.abs() < self.l.map.win[0] as f32 { c::blue() } else if ms.abs() < self.l.map.win[1] as f32 { c::green() } else { c::amber() };
            ui.painter().rect_filled(Rect::from_min_max(pos2(x + 0.5, r.max.y - 14. - 68. * *n as f32 / max), pos2(x + bw - 0.5, r.max.y - 14.)), 1., c);
        }
        ui.painter().vline(r.center().x, r.min.y..=r.max.y - 14., Stroke::new(1., c::text()));
        for (a, x, t) in [(Align2::LEFT_BOTTOM, r.min.x, format!("−{w:.0}")), (Align2::CENTER_BOTTOM, r.center().x, "0".into()), (Align2::RIGHT_BOTTOM, r.max.x, format!("+{w:.0} ms"))] {
            ui.painter().text(pos2(x, r.max.y + 2.), a, t, num(11.5), c::dim());
        }
        ui.add_space(6.);
        ui.label(RichText::new("By map section").font(bold(13.5)));
        let q = (self.l.end - self.l.start) / 4.;
        for i in 0..4 {
            let (a, b) = (self.l.start + q * i as f64, self.l.start + q * (i + 1) as f64);
            let (x, y) = (self.hits(a), self.hits(b));
            let d = [0, 1, 2, 3].map(|k| y[k] - x[k]);
            let e: Vec<f32> = j.errors.iter().filter(|e| e.0 >= a && e.0 < b).map(|e| e.1).collect();
            let m = e.iter().sum::<f32>() / e.len().max(1) as f32;
            let ur = (e.iter().map(|x| (x - m).powi(2)).sum::<f32>() / e.len().max(1) as f32).sqrt() * 10.;
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
            let p = ui.painter();
            p.text(r.left_center(), Align2::LEFT_CENTER, format!("{}–{}", self.stamp(a), self.stamp(b)), num(13.5), c::dim());
            p.text(pos2(r.min.x + 150., r.center().y), Align2::RIGHT_CENTER, format!("{:.1}%", osr::accuracy(d)), num(13.5), c::text());
            p.text(pos2(r.min.x + 205., r.center().y), Align2::RIGHT_CENTER, format!("UR {ur:.0}"), num(13.5), c::text());
            p.text(r.right_center(), Align2::RIGHT_CENTER, format!("{}x", d[3]), num(13.5), if d[3] > 0 { c::red() } else { c::dim() });
        }
        let mine = self.hits(f64::MAX);
        if mine != h.hits {
            ui.add_space(6.);
            ui.label(RichText::new(format!("Recalculated {}/{}/{}/{}, the file says {}/{}/{}/{}. Some notes may be judged differently.", mine[0], mine[1], mine[2], mine[3], h.hits[0], h.hits[1], h.hits[2], h.hits[3])).color(c::dim()));
        }
    }
    fn setup(&mut self, ui: &mut Ui, p: &mut Prefs) {
        ui.spacing_mut().slider_width = ui.available_width() - 62.;
        let slide = |ui: &mut Ui, n: &str, v: &mut f32, a: f32, b: f32, k: f32, u: &str| {
            ui.label(RichText::new(n).color(c::dim()));
            let mut x = *v * k;
            if ui.add(egui::Slider::new(&mut x, a..=b).step_by(1.).fixed_decimals(0).suffix(u)).changed() {
                *v = x / k;
            }
        };
        ui.checkbox(&mut p.muted, "Mute replay");
        slide(ui, "Master volume", &mut p.master, 0., 100., 100., "%");
        slide(ui, "Music", &mut p.music, 0., 100., 100., "%");
        slide(ui, "Effects", &mut p.effects, 0., 100., 100., "%");
        ui.checkbox(&mut p.no_map_sounds, "Ignore map hitsounds").on_hover_text("Play hitsounds from the skin instead of the map's own files.");
        slide(ui, "Background dim", &mut p.dim, 0., 100., 100., "%");
        slide(ui, "Cursor size", &mut p.cursor, 30., 300., 100., "%");
        slide(ui, "Audio offset", &mut p.offset, -150., 150., 1., " ms");
        for (v, n) in [(&mut p.trail, "Cursor trail"), (&mut p.path, "Cursor path and presses"), (&mut p.keys, "Key presses"), (&mut p.bar, "Hit error bar"), (&mut p.map_colors, "Map combo colours")] {
            ui.checkbox(v, n);
        }
        ui.label(RichText::new("Skin").color(c::dim()));
        let shown = if p.skin.is_empty() { "Built-in".to_owned() } else { p.skin.clone() };
        egui::ComboBox::from_id_salt("skin").width(ui.available_width() - 8.).selected_text(shown).show_ui(ui, |ui| {
            ui.selectable_value(&mut p.skin, String::new(), "Built-in");
            for s in &self.skins {
                ui.selectable_value(&mut p.skin, s.clone(), s);
            }
        });
        ui.add_space(4.);
        if ui.button("Import settings from osu!").clicked() {
            let got = p.import(&self.osu);
            ui.ctx().data_mut(|d| d.insert_temp("import".into(), if got.is_empty() { "osu! settings not found".to_owned() } else { format!("Imported: {}", got.join(", ")) }));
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
    p.text(place(320., y), Align2::CENTER_CENTER, format!("{:.1} / {:.1} spins", w.turn.sum, w.need), num(17. * k), alpha(c::text(), f));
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
            tri(-8. * d, 8. * d, 6.);
            let o = c + vec2(6. * d, 0.);
            p.line_segment([o - vec2(4., 4.), o + vec2(4., 4.)], Stroke::new(2., c::red()));
            p.line_segment([o + vec2(-4., 4.), o + vec2(4., -4.)], Stroke::new(2., c::red()));
        }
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
