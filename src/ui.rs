//! Contents of the overlay windows.
use crate::{
    form::{self, MAPS, Mood, PARTS},
    analyzer::{Aim, Analysis, HighAr, LowAr, Skill, Speed, Stamina},
    config::{self, Get, Layout},
    find::Style,
    engine::{Hub, Io, Kind, State, Work},
    library::Status,
    mods::{self, Class},
    recommend::{Goal, Item, Pool, Query, Rec, STEPS, minutes, plan},
    images::{self, Images, Job},
    session::{End, Session},
    training::Training,
    pools::Entry,
    theme::*,
    wm::{PINS, Pin, Win, Wm, list},
};
use egui::{Align2, Area, Color32, Context, FontId, Id, Order, Rect, RichText, ScrollArea, Sense, Stroke, Ui, Vec2, pos2, vec2};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Skills,
    Loss,
    Retry,
}
enum Act {
    Weak,
    Today,
    Rec,
    Save,
    AddCurrent,
    PoolEdit(PoolEdit),
    Step(i32),
    Go(usize),
    Restart,
    Analyze,
    ResetSession,
    Click(i32, i32, String, Option<Get>),
    Find(String, Option<u8>, Option<Style>),
    More,
    Old,
    Start,
    Practice(String, Option<f64>),
    Look(Preset),
    /// Open the launcher with these arguments.
    Launcher(Vec<String>),
    Send(crate::send::Item),
}
#[derive(Clone, Copy)]
enum Preset {
    Play,
    Train,
    Stream,
    Reset,
}
#[derive(Clone, Copy, PartialEq, Default)]
enum MapTab {
    #[default]
    You,
    Search,
    Old,
    Pools,
}
#[derive(Clone, Copy, PartialEq, Default)]
enum PlayTab {
    #[default]
    Session,
    Last,
    Progress,
}
enum PoolEdit {
    Pick(usize),
    New,
    Delete,
    Remove(usize),
}
#[derive(Default)]
struct Search {
    text: String,
    genre: Option<u8>,
    style: Option<Style>,
    asked: (String, Option<u8>, Option<Style>),
    at: Option<Instant>,
    wide: bool,
}
pub struct Hud {
    pub hub: Arc<Hub>,
    pub images: Images,
    wm: Wm,
    layout: Layout,
    q: Query,
    asked: bool,
    detail: Option<Part>,
    find: Search,
    /// Age and seed of the Nostalgia tab.
    old: (usize, u64),
    tab: MapTab,
    adjust: bool,
    play_tab: PlayTab,
    seen: usize,
    toasts: Vec<(String, Kind, Instant)>,
    save_at: Option<Instant>,
    was_menu: bool,
    /// The list of friends for the last replay is open.
    send: Option<crate::send::Picker>,
}
fn signed(v: f32) -> String {
    format!("{}{v:.0}", if v > 0. { "+" } else { "" })
}
pub fn clock(s: f32) -> String {
    let s = s.max(0.).round() as u32;
    if s >= 3600 { format!("{}h {:02}m", s / 3600, s / 60 % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}
pub fn spaced(v: i32) -> String {
    let s = v.to_string();
    s.chars().enumerate().flat_map(|(i, c)| (i > 0 && (s.len() - i).is_multiple_of(3)).then_some(',').into_iter().chain([c])).collect()
}
fn head(ui: &mut Ui, t: &str) {
    ui.add_space(8.);
    ui.label(RichText::new(t).font(bold(13.5)));
}
fn dim(ui: &mut Ui, t: impl Into<String>) {
    ui.label(RichText::new(t).color(c::dim()));
}
fn note(ui: &mut Ui, title: Option<&str>, t: &str) {
    egui::Frame::new().fill(c::raise()).corner_radius(6.).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let mut j = egui::text::LayoutJob::default();
        if let Some(h) = title {
            j.append(&format!("{h}. "), 0., egui::TextFormat::simple(bold(14.), c::text()));
        }
        j.append(t, 0., egui::TextFormat::simple(FontId::proportional(14.), c::text()));
        ui.label(j);
    });
}
pub fn main_button(ui: &mut Ui, t: &str, on: bool) -> bool {
    ui.add_enabled(on, egui::Button::new(RichText::new(t).font(bold(14.)).color(c::on_accent())).fill(c::accent())).clicked()
}
pub fn seg<T: PartialEq + Copy>(ui: &mut Ui, v: &mut T, items: &[(T, &str)]) -> bool {
    let mut hit = false;
    egui::Frame::new().fill(c::raise()).corner_radius(6.).inner_margin(2.).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            for (k, t) in items {
                let on = *v == *k;
                let text = if on { RichText::new(*t).font(bold(14.)).color(c::on_accent()) } else { RichText::new(*t).color(c::dim()) };
                if ui.add(egui::Button::new(text).fill(if on { c::accent() } else { Color32::TRANSPARENT })).clicked() && !on {
                    *v = *k;
                    hit = true;
                }
            }
        });
    });
    hit
}
pub fn stats(ui: &mut Ui, items: &[(&str, String, Color32)]) {
    let w = ui.available_width();
    let n = ((w / 104.) as usize).clamp(1, items.len());
    for row in items.chunks(n) {
        let (r, _) = ui.allocate_exact_size(vec2(w, 42.), Sense::hover());
        for (i, (k, v, c)) in row.iter().enumerate() {
            let p = r.min + vec2(w / n as f32 * i as f32, 0.);
            ui.painter().text(p, Align2::LEFT_TOP, k, FontId::proportional(12.5), c::dim());
            put(ui.painter(), p + vec2(0., 16.), Align2::LEFT_TOP, v, num(20.), *c);
        }
    }
}
pub fn cut(ui: &Ui, t: &str, font: FontId, c: Color32, at: egui::Pos2, w: f32) -> f32 {
    if t.ends_with('★') {
        return put(ui.painter(), at, Align2::LEFT_TOP, t, font, c).width();
    }
    let mut j = egui::text::LayoutJob::simple_singleline(t.to_owned(), font, c);
    j.wrap = egui::text::TextWrapping::truncate_at_width(w.max(10.));
    let g = ui.painter().layout_job(j);
    let used = g.size().x;
    ui.painter().galley(at, g, c);
    used
}
fn type_name(s: Skill) -> &'static str {
    match s {
        Aim => "aim",
        Speed => "speed",
        Stamina => "stamina",
        HighAr => "high AR",
        LowAr => "low AR",
        Skill::Accuracy => "accuracy",
        Skill::Consistency => "consistency",
    }
}

fn windows(s: Vec2) -> Vec<Win> {
    let r = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pos2(x, y), vec2(w, h));
    let wide = s.x >= 1500.;
    let mut w = vec![
        Win::new("pp", "pp counter", r(24., s.y - 220., 250., 150.), vec2(170., 92.)),
        Win::new("main", "Player", r(24., 24., 400., (s.y - 260.).clamp(200., 512.)), vec2(330., 200.)),
        Win::new("maps", "Maps", r((s.x - 584.).max(24.), 24., 560., (s.y - 130.).clamp(300., 820.)), vec2(496., 300.)),
        Win::new("session", "Session", r(460., 24., 400., (s.y - 400.).clamp(300., 640.)), vec2(340., 240.)),
        Win::new("map", "Current map", r(460., 40. + (s.y - 400.).clamp(300., 640.), 400., 300.), vec2(300., 160.)),
        Win::new("look", "Panels", r(s.x / 2. - 215., (s.y / 2. - 300.).max(10.), 430., (s.y - 120.).clamp(300., 620.)), vec2(400., 200.)),
    ];
    (w[3].open, w[4].open, w[5].open) = (wide, wide, false);
    w[0].pin = Pin::Always;
    w
}

impl Hud {
    pub fn new(hub: Arc<Hub>, screen: Vec2) -> Self {
        let layout: Layout = config::load("layout.json");
        let s = screen / layout.scale;
        let wins = windows(s);
        let wm = Wm::new(wins, s, &layout);
        let hot = hub.cfg.hotkey.text();
        let toasts = vec![(format!("Overlay ready. Press {hot}"), Kind::Ok, Instant::now())];
        let h = hub.clone();
        let images = Images::new(Arc::new(move || h.wake()));
        Self { hub, images, wm, layout, q: Query { goal: Goal::Today, class: None, pool: Pool::All, round: 0, shift: None, focus: None }, asked: false, detail: None, find: Search::default(), old: (1, fastrand::u64(..)), tab: MapTab::You, adjust: false, play_tab: PlayTab::Session, seen: 0, toasts, save_at: None, was_menu: false, send: None }
    }
    pub fn scale(&self) -> f32 {
        self.layout.scale
    }

    pub fn frame(&mut self, ctx: &Context, screen: Vec2) {
        self.wm.resize(screen);
        self.images.poll(ctx);
        let images = &mut self.images;
        let hub = self.hub.clone();
        let mut acts = vec![];
        {
            let mut st = hub.state.lock();
            let now = Instant::now();
            self.toasts.extend(st.toasts.drain(..).map(|(t, k)| (t, k, now)));
            let menu = st.menu;
            if menu && !std::mem::replace(&mut self.was_menu, menu) {
                refresh(ctx);
            }
            self.was_menu = menu;
            if menu && !self.asked && st.analysis.is_some() && !st.loading {
                self.asked = true;
                acts.push(Act::Rec);
            }
            if menu {
                ctx.layer_painter(egui::LayerId::background()).rect_filled(Rect::from_min_size(Default::default(), screen), 0., Color32::from_rgba_unmultiplied(9, 7, 14, 115));
            }
            #[cfg(feature = "demo")]
            if std::env::var_os("HUD_BG").is_some() {
                let p = ctx.layer_painter(egui::LayerId::background());
                for i in 0..40 {
                    p.rect_filled(Rect::from_min_size(pos2(i as f32 * 50., 0.), vec2(50., screen.y)), 0., crate::theme::star(i as f32 / 4.));
                }
            }
            let time = hub.now();
            (self.wm.playing, self.wm.pop) = (st.tick.play, self.layout.pop && st.last.is_some() && st.tick.live && !st.tick.play);
            let op = self.layout.opacity;
            let s = &*st;
            if s.session.plays.len() != self.seen {
                self.seen = s.session.plays.len();
                if s.last.is_some() && !menu {
                    self.play_tab = PlayTab::Last;
                }
            }
            self.wm.show(ctx, 0, menu, op, |ui| pp(ui, s));
            let det = &mut self.detail;
            self.wm.show(ctx, 1, menu, op, |ui| scroll(ui, |ui| player(ui, s, det, menu, &mut acts)));
            let (q, find, tab, adjust, age) = (&mut self.q, &mut self.find, &mut self.tab, &mut self.adjust, &mut self.old);
            self.wm.show(ctx, 2, menu, op, |ui| {
                ui.set_max_width(ui.available_width());
                if menu {
                    tabs(ui, tab, &[(MapTab::You, "For you"), (MapTab::Search, "Search"), (MapTab::Old, "Nostalgia"), (MapTab::Pools, "Pools")]);
                }
                // Every tab keeps its own place in the list.
                ui.push_id(*tab as u8, |ui| match tab {
                    MapTab::You => for_you(ui, s, q, adjust, images, &mut acts),
                    MapTab::Search => search(ui, s, find, images, &mut acts),
                    MapTab::Old => old(ui, s, age, images, &mut acts),
                    MapTab::Pools => pools(ui, s, menu, &mut acts),
                });
            });
            let hot = hub.cfg.hotkey.text();
            let (tab, pop, send) = (&mut self.play_tab, self.wm.pop, &mut self.send);
            self.wm.show(ctx, 3, menu, op, |ui| {
                if menu {
                    tabs(ui, tab, &[(PlayTab::Session, "Session"), (PlayTab::Last, "Last play"), (PlayTab::Progress, "Progress")]);
                }
                let tab = if pop && !menu { PlayTab::Last } else { *tab };
                ui.push_id(tab as u8, |ui| match tab {
                    PlayTab::Session => scroll(ui, |ui| session(ui, s, time, &mut acts)),
                    PlayTab::Last => match send {
                        Some(p) if menu => {
                            let at = ui.cursor().min;
                            cut(ui, &format!("Send: {}", p.item.title), bold(15.), c::text(), at, ui.available_width() - 4.);
                            ui.add_space(26.);
                            let h = ui.available_height();
                            if p.show(ui, images, h) {
                                *send = None;
                            }
                        }
                        _ => last(ui, s, menu, &hot, &mut acts),
                    },
                    PlayTab::Progress => scroll(ui, |ui| progress(ui, &s.training)),
                });
            });
            self.wm.show(ctx, 4, menu, op, |ui| scroll(ui, |ui| map(ui, s, menu, images, &mut acts)));
            let (mut o, mut z) = (op, self.layout.scale);
            let mut pop = self.layout.pop;
            let mut pins: Vec<_> = self.wm.wins.iter().filter(|w| w.id != "look").map(|w| (w.title, w.open, w.pin)).collect();
            self.wm.show(ctx, 5, menu, op, |ui| scroll(ui, |ui| look(ui, &mut o, &mut z, &mut pop, &mut pins, &hot, &mut acts)));
            for (w, (_, open, pin)) in self.wm.wins.iter_mut().filter(|w| w.id != "look").zip(pins) {
                if (w.open, w.pin) != (open, pin) {
                    (w.open, w.pin, self.wm.dirty) = (open, pin, true);
                }
            }
            if (o, z, pop) != (op, self.layout.scale, self.layout.pop) {
                (self.layout.opacity, self.layout.scale, self.layout.pop) = (o, z, pop);
                self.wm.dirty = true;
            }
            if menu {
                match self.bar(ctx) {
                    Some(true) => st.menu = false,
                    Some(false) => st.quit = true,
                    None => {}
                }
                ctx.request_repaint_after(Duration::from_secs(1));
            }
        }
        self.show_toasts(ctx);
        for a in acts {
            match a {
                Act::Rec => hub.recommend(self.q),
                Act::Weak | Act::Today => {
                    self.tab = MapTab::You;
                    self.q.goal = if matches!(a, Act::Today) { Goal::Today } else { Goal::Weak };
                    self.wm.wins[2].open = true;
                    ctx.move_to_top(egui::LayerId::new(Order::Middle, Id::new(self.wm.wins[2].id)));
                    self.wm.dirty = true;
                    hub.recommend(self.q);
                }
                Act::Find(q, g, s) => hub.find((q, g, s)),
                Act::More => hub.find_more(),
                Act::Old => hub.old(self.old.0, self.old.1),
                Act::Practice(map, at) => hub.practice(map.into(), at),
                Act::Send(i) => {
                    let hub = hub.clone();
                    self.send = Some(crate::send::Picker::new(i, move || hub.wake()));
                }
                Act::Look(p) => self.preset(p, screen),
                Act::Save | Act::Start => {
                    let name = hub.update(|s| {
                        let (name, maps, fresh) = s.rec.as_ref()?.pool(&self.q)?;
                        let n = s.pools.add(&name, maps, fresh);
                        s.toasts.push((if n > 0 { format!("{n} maps added to \"{name}\"") } else { format!("These maps are already in \"{name}\"") }, Kind::Ok));
                        Some(name)
                    });
                    if name.is_some() {
                        hub.io(Io::Pools(name));
                        self.tab = MapTab::Pools;
                        if matches!(a, Act::Start) {
                            hub.update(|s| {
                                let i = s.pools.now;
                                s.pools.list.get_mut(i).map(|p| p.at = None)
                            });
                            hub.io(Io::Step(1));
                        }
                    }
                }
                Act::AddCurrent => {
                    let name = hub.update(|s| {
                        let t = &s.tick;
                        let e = Entry { id: t.id, set: t.set, md5: t.md5.clone(), title: t.title.clone(), version: t.version.clone(), stars: t.stars, mods: 0 };
                        let name = s.pools.current().map_or("HUD Pool 1".into(), |p| p.name.clone());
                        let n = s.pools.add(&name, vec![e], false);
                        s.toasts.push((if n > 0 { format!("Added to \"{name}\"") } else { "This map is already in the pool".into() }, Kind::Ok));
                        name
                    });
                    hub.io(Io::Pools(Some(name)));
                }
                Act::PoolEdit(e) => {
                    hub.update(|s| match e {
                        PoolEdit::Pick(i) => s.pools.now = i,
                        PoolEdit::New => s.pools.create(),
                        PoolEdit::Delete => s.pools.delete(),
                        PoolEdit::Remove(i) => s.pools.remove(i),
                    });
                    hub.io(Io::Pools(None));
                }
                Act::Step(d) => hub.io(Io::Step(d)),
                Act::Go(i) => hub.io(Io::Go(i)),
                Act::Restart => {
                    hub.update(|s| s.menu = false);
                    hub.restart.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                Act::Analyze => hub.work(Work::Analyze),
                Act::ResetSession => hub.update(|s| s.session = Session::new(hub.now())),
                Act::Click(set, id, name, how) => hub.io(Io::Click { set, id, name, how }),
                Act::Launcher(args) => {
                    hub.update(|s| s.menu = false);
                    // The launcher may be waiting in the tray.
                    if !crate::win::tell(&args) && let Err(e) = std::env::current_exe().and_then(|e| std::process::Command::new(e).args(args).spawn()) {
                        hub.toast(format!("The launcher did not start: {e}"), Kind::Bad);
                    }
                }
            }
        }
        if std::mem::take(&mut self.wm.dirty) {
            self.save_at = Some(Instant::now() + Duration::from_millis(500));
        }
        if let Some(t) = self.save_at {
            if t <= Instant::now() {
                self.save_at = None;
                self.layout.wins = self.wm.layout();
                config::save("layout.json", &self.layout);
            } else {
                ctx.request_repaint_after(t - Instant::now());
            }
        }
    }
    fn preset(&mut self, p: Preset, screen: Vec2) {
        // Order: pp, player, maps, session, current map, panels.
        let set: [(bool, Pin); 6] = match p {
            Preset::Play => [(true, Pin::Always), (true, Pin::Off), (true, Pin::Off), (true, Pin::Off), (true, Pin::Off), (false, Pin::Off)],
            Preset::Train => [(true, Pin::Always), (true, Pin::Off), (true, Pin::Menus), (true, Pin::Menus), (false, Pin::Off), (false, Pin::Off)],
            Preset::Stream => [(true, Pin::Always), (true, Pin::Menus), (true, Pin::Off), (true, Pin::Off), (true, Pin::Always), (false, Pin::Off)],
            Preset::Reset => {
                self.wm.wins = windows(screen);
                self.wm.dirty = true;
                return;
            }
        };
        for (w, (open, pin)) in self.wm.wins.iter_mut().zip(set) {
            (w.open, w.pin, w.bg) = (open, pin, None);
        }
        // The panel with settings stays: the click came from it.
        self.wm.wins[5].open = true;
        self.layout.opacity = if matches!(p, Preset::Stream) { 0.25 } else { 0.75 };
        self.wm.dirty = true;
    }
    fn bar(&mut self, ctx: &Context) -> Option<bool> {
        let mut out = None;
        Area::new(Id::new("bar")).order(Order::Foreground).anchor(Align2::CENTER_BOTTOM, vec2(0., -14.)).fade_in(false).show(ctx, |ui| {
            egui::Frame::new().fill(c::ink()).stroke(Stroke::new(1., c::line())).corner_radius(9.).inner_margin(5.).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    let top = ui.memory(|m| m.areas().top_layer_id(Order::Middle)).map(|l| l.id);
                    for w in &mut self.wm.wins {
                        let id = Id::new(w.id);
                        let b = ui.add(egui::Button::new(RichText::new(w.title).color(if w.open { c::text() } else { c::dim() })).fill(if w.open { c::raise() } else { Color32::TRANSPARENT }));
                        if w.open {
                            ui.painter().hline(b.rect.shrink(4.).x_range(), b.rect.max.y - 1., Stroke::new(2., c::accent()));
                        }
                        if b.clicked() {
                            w.open = !w.open || top != Some(id);
                            if w.open {
                                ui.ctx().move_to_top(egui::LayerId::new(Order::Middle, id));
                            }
                            self.wm.dirty = true;
                        }
                    }
                    ui.separator();
                    if ui.button("Close").clicked() {
                        out = Some(true);
                    }
                    if ui.add(egui::Button::new(RichText::new("Stop HUD").font(bold(14.)).color(c::ink())).fill(c::red())).on_hover_text("Shut the program down completely").clicked() {
                        out = Some(false);
                    }
                });
            });
        });
        out
    }
    fn show_toasts(&mut self, ctx: &Context) {
        let life = Duration::from_secs(4);
        self.toasts.retain(|t| t.2.elapsed() < life);
        let extra = self.toasts.len().saturating_sub(3);
        self.toasts.drain(..extra);
        let Some(next) = self.toasts.iter().map(|t| life.saturating_sub(t.2.elapsed())).min() else { return };
        ctx.request_repaint_after(next + Duration::from_millis(10));
        for (i, (t, k, _)) in self.toasts.iter().enumerate() {
            let line = match k {
                Kind::Info => c::line(),
                Kind::Ok => c::green(),
                Kind::Bad => c::red(),
            };
            Area::new(Id::new(("toast", i))).order(Order::Tooltip).interactable(false).anchor(Align2::CENTER_TOP, vec2(0., 18. + 42. * i as f32)).fade_in(false).show(ctx, |ui| {
                egui::Frame::new().fill(c::ink()).stroke(Stroke::new(1., line)).corner_radius(7.).inner_margin(egui::Margin::symmetric(14, 7)).show(ui, |ui| {
                    ui.add(egui::Label::new(t).wrap_mode(egui::TextWrapMode::Extend));
                });
            });
        }
    }
}
fn scroll(ui: &mut Ui, f: impl FnOnce(&mut Ui)) {
    list(ui, ScrollArea::vertical().auto_shrink(false), |ui| {
        ui.set_max_width(ui.available_width() - 8.);
        f(ui);
        ui.add_space(4.);
    });
}

fn row(ui: &Ui, cx: f32, top: f32, gap: f32, runs: &[(String, FontId, Color32)]) -> f32 {
    let g: Vec<_> = runs.iter().map(|(t, f, c)| ui.painter().layout_no_wrap(t.clone(), f.clone(), *c)).collect();
    let base = |g: &egui::Galley| g.rows.first().map_or(0., |r| r.pos.y + r.row.glyphs.first().map_or(0., |c| c.pos.y));
    let line = g.iter().map(|g| base(g)).fold(0., f32::max);
    let mut x = cx - (g.iter().map(|g| g.size().x).sum::<f32>() + gap * (g.len() as f32 - 1.)) / 2.;
    let h = g.iter().map(|g| line - base(g) + g.size().y).fold(0., f32::max);
    for (g, r) in g.into_iter().zip(runs) {
        let (w, y) = (g.size().x, top + line - base(&g));
        ui.painter().galley(pos2(x, y), g, r.2);
        x += w + gap;
    }
    h
}
/// The counter fills the window: its text grows with it.
fn pp(ui: &mut Ui, s: &State) {
    let (t, r) = (&s.tick, ui.max_rect());
    let c = r.center();
    let v = |v: f32| if v > 0. { format!("{v:.0}") } else { "–".into() };
    if !s.game {
        let k = (r.width() / 190.).min(r.height() / 30.).clamp(0.5, 2.);
        ui.painter().text(c, Align2::CENTER_CENTER, "Connecting to osu!…", FontId::proportional(16. * k), c::dim());
        return;
    }
    let label = |t: &str, k: f32| (t.to_owned(), FontId::proportional(14. * k), c::dim());
    if !t.live {
        let k = (r.width() / 262.).min(r.height() / 74.).clamp(0.4, 4.);
        for (i, (name, pp)) in [("95%", t.pp_at[0]), ("SS", t.pp_at[3])].into_iter().enumerate() {
            let x = c.x + r.width() * (i as f32 * 0.5 - 0.25);
            let y = c.y - 37. * k;
            let h = row(ui, x, y, 0., &[label(name, k)]);
            row(ui, x, y + h, 4. * k, &[(v(pp), num(42. * k), c::text()), ("pp".into(), num(15. * k), c::accent())]);
        }
        return;
    }
    let k = (r.width() / 210.).min(r.height() / 104.).clamp(0.45, 4.);
    let mut y = c.y - 52. * k;
    y += row(ui, c.x, y, 6. * k, &[(format!("{:.0}", t.pp), num(48. * k), c::text()), ("pp".into(), num(18. * k), c::accent())]);
    let n = |t: String, c| (t, num(16. * k), c);
    y += row(ui, c.x, y, 6. * k, &[label("FC", k), n(v(t.fc), c::text()), label(" SS", k), n(v(t.ss), c::text()), label(" UR", k), n(v(t.ur), c::text())]);
    row(ui, c.x, y + 2. * k, 12. * k, &[n(format!("{:.2}%", t.acc), c::text()), n(t.n100.to_string(), c::green()), n(t.n50.to_string(), c::amber()), n(format!("{}x", t.miss), c::red())]);
}

fn pools(ui: &mut Ui, s: &State, menu: bool, acts: &mut Vec<Act>) {
    let p = &s.pools;
    let edit = |acts: &mut Vec<Act>, e| acts.push(Act::PoolEdit(e));
    if menu {
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 28.;
            if let Some(c) = p.current() {
                egui::ComboBox::from_id_salt("pool").width(170.).height(420.).selected_text(&c.name).show_ui(ui, |ui| {
                    for (i, x) in p.list.iter().enumerate() {
                        if ui.selectable_label(i == p.now, format!("{}  ({})", x.name, x.maps.len())).clicked() {
                            edit(acts, PoolEdit::Pick(i));
                        }
                    }
                });
            }
            if ui.button("New").on_hover_text("Create an empty pool").clicked() {
                edit(acts, PoolEdit::New);
            }
            if p.current().is_some() && ui.button("Delete").on_hover_text("Delete this pool here. Maps and osu! collections stay.").clicked() {
                edit(acts, PoolEdit::Delete);
            }
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 28.;
            let any = p.current().is_some_and(|c| c.maps.iter().any(|m| p.have.contains(&m.set)));
            if ui.add_enabled(any, egui::Button::new("‹  Previous")).clicked() {
                acts.push(Act::Step(-1));
            }
            if main_button(ui, "Next map  ›", any) {
                acts.push(Act::Step(1));
            }
            if ui.add_enabled(s.tick.id > 0, egui::Button::new("Add current map")).on_hover_text("The map selected in osu! right now").clicked() {
                acts.push(Act::AddCurrent);
            }
        });
        dim(ui, "Or Ctrl + PageDown and PageUp in song select");
    }
    let Some(c) = p.current().filter(|c| !c.maps.is_empty()) else {
        return note(ui, None, "Empty. Save a list from For you, or add the current map.");
    };
    let foot = if menu && p.waiting { 62. } else { 0. };
    let h = (ui.available_height() - foot).max(60.);
    list(ui, ScrollArea::vertical().auto_shrink(false).max_height(h), |ui| {
        ui.spacing_mut().item_spacing.y = 4.;
        for (i, m) in c.maps.iter().enumerate() {
            let (r, e) = ui.allocate_exact_size(vec2(ui.available_width() - 8., 42.), Sense::click());
            if !ui.is_rect_visible(r) {
                continue;
            }
            let (have, here) = (p.have.contains(&m.set), !m.md5.is_empty() && m.md5 == s.tick.md5);
            let done = s.session.plays.iter().any(|x| x.md5 == m.md5 && x.end == End::Pass);
            let e = e.on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.painter().rect_filled(r, 7., if menu && e.contains_pointer() { c::hover() } else { c::raise() });
            if here {
                ui.painter().rect_stroke(r, 7., Stroke::new(1.5, c::accent()), egui::StrokeKind::Inside);
            }
            star_pill(ui.painter(), pos2(r.min.x + 8., r.center().y - 10.), m.stars, false);
            let x = r.min.x + 74.;
            let w = r.max.x - x - 100.;
            cut(ui, &m.title, bold(14.), if have { c::text() } else { c::dim() }, pos2(x, r.min.y + 4.), w);
            let mm = mods::name(m.mods);
            cut(ui, &format!("[{}]{}", m.version, if mm.is_empty() { mm } else { format!(" +{mm}") }), FontId::proportional(12.5), c::dim(), pos2(x, r.min.y + 22.), w);
            let mut gone = false;
            if menu {
                let b = Rect::from_center_size(pos2(r.max.x - 18., r.center().y), Vec2::splat(26.));
                let q = ui.interact(b, ui.id().with(("out", i)), Sense::click()).on_hover_text("Remove from the pool");
                let st = Stroke::new(1.8, if q.hovered() { c::red() } else { c::dim() });
                let k = b.center();
                ui.painter().line_segment([k + vec2(-4., -4.), k + vec2(4., 4.)], st);
                ui.painter().line_segment([k + vec2(-4., 4.), k + vec2(4., -4.)], st);
                gone = q.clicked();
            }
            let (t, c) = if !have { ("Download", c::amber()) } else if done { ("Passed", c::green()) } else { ("", c::dim()) };
            ui.painter().text(pos2(r.max.x - if menu { 36. } else { 12. }, r.center().y), Align2::RIGHT_CENTER, t, FontId::proportional(12.5), c);
            if gone {
                edit(acts, PoolEdit::Remove(i));
            } else if e.clicked() {
                acts.push(Act::Go(i));
            }
        }
    });
    if foot > 0. {
        ui.add_space(2.);
        dim(ui, "Goes to osu! collections when you close osu!");
        if ui.add_enabled(s.game && !s.tick.play, egui::Button::new("Restart osu! now")).on_hover_text("osu! closes, the collections are saved, and osu! opens again on this map").clicked() {
            acts.push(Act::Restart);
        }
    }
}
fn progress(ui: &mut Ui, t: &Training) {
    let day = crate::training::today();
    ui.label(RichText::new("Last 7 days").font(bold(16.)));
    dim(ui, "100 is your usual level. The line is 4 weeks.");
    ui.add_space(4.);
    let mut any = false;
    for (i, name) in PARTS.iter().enumerate() {
        let (now, old) = (t.mean(i, day - 6, day + 1), t.mean(i, day - 13, day - 6));
        any |= now.is_some();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
        ui.painter().rect_filled(r, 7., c::panel());
        ui.painter().text(r.left_center() + vec2(12., 0.), Align2::LEFT_CENTER, name, FontId::proportional(14.), c::text());
        let g = Rect::from_min_max(pos2(r.min.x + 96., r.min.y + 8.), pos2(r.max.x - 124., r.max.y - 8.));
        let pts: Vec<egui::Pos2> = t.days.range(day - 27..=day).filter(|d| d.1[i].1 >= 1.).map(|(d, v)| pos2(g.min.x + g.width() * (d - day + 27) as f32 / 27., g.max.y - g.height() * ((v[i].0 / v[i].1 - 60.) / 55.).clamp(0., 1.))).collect();
        ui.painter().hline(g.x_range(), g.max.y - g.height() * 40. / 55., Stroke::new(1., c::line()));
        if pts.len() > 1 {
            ui.painter().add(egui::Shape::line(pts.clone(), Stroke::new(2., c::accent())));
        }
        if let Some(p) = pts.last() {
            ui.painter().circle_filled(*p, 3., c::accent());
        }
        ui.painter().text(pos2(r.max.x - 66., r.center().y), Align2::RIGHT_CENTER, now.map_or("–".into(), |v| format!("{v:.0}")), num(18.), now.map_or(c::dim(), score_color));
        let d = now.zip(old).map(|(a, b)| a - b);
        let (text, c) = match d {
            Some(d) if d >= 0.5 => (format!("+{d:.0}"), c::green()),
            Some(d) if d <= -0.5 => (format!("{d:.0}"), c::red()),
            Some(_) => ("same".into(), c::dim()),
            None => ("new".into(), c::dim()),
        };
        ui.painter().text(pos2(r.max.x - 12., r.center().y), Align2::RIGHT_CENTER, text, num(14.), c);
        ui.add_space(-3.);
    }
    if !any {
        ui.add_space(6.);
        note(ui, None, "Every map you finish adds to this page.");
    }
    head(ui, "Check maps");
    dim(ui, "The same map for 4 weeks: your first and latest result");
    ui.add_space(4.);
    for c in &t.checks {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
        ui.painter().rect_filled(r, 7., c::panel());
        cut(ui, &c.skill, bold(14.), c::text(), r.min + vec2(12., 5.), 100.);
        cut(ui, &format!("{} [{}]", c.map.title, c.map.version), FontId::proportional(12.5), c::dim(), r.min + vec2(12., 24.), r.width() - 170.);
        let first = t.done.iter().find(|d| d.md5 == c.map.md5);
        let (a, b, col) = match (t.growth(&c.skill), first) {
            (Some((a, b)), _) => (format!("{:.2}% → {:.2}%", a.acc, b.acc), format!("{} → {} misses", a.miss, b.miss), if b.acc >= a.acc { c::green() } else { c::amber() }),
            (None, Some(a)) => (format!("{:.2}%", a.acc), format!("{} misses", a.miss), c::text()),
            _ => ("not played yet".into(), String::new(), c::dim()),
        };
        ui.painter().text(r.right_top() + vec2(-12., 6.), Align2::RIGHT_TOP, a, num(14.), col);
        ui.painter().text(r.right_top() + vec2(-12., 25.), Align2::RIGHT_TOP, b, FontId::proportional(12.5), c::dim());
        ui.add_space(-2.);
    }
    if t.checks.is_empty() {
        dim(ui, "The first one comes with your Training list.");
    }
}
fn player(ui: &mut Ui, s: &State, det: &mut Option<Part>, menu: bool, acts: &mut Vec<Act>) {
    let Some(a) = &s.analysis else {
        ui.label(RichText::new(s.player.as_deref().unwrap_or("Player not detected")).font(bold(18.)));
        if s.loading {
            dim(ui, "Calculating scores… up to a minute the first time");
        } else {
            note(ui, None, &format!("{} of 5 scores needed. Sign in to osu! in the launcher or play a few ranked maps.", s.scores));
            if main_button(ui, "Open launcher", true) {
                acts.push(Act::Launcher(vec![]));
            }
        }
        return;
    };
    if let (true, Some(part)) = (menu, det.as_mut()) {
        let mut back = false;
        ui.spacing_mut().interact_size.y = 31.;
        ui.horizontal(|ui| {
            back = ui.button("‹  Overview").clicked();
            seg(ui, part, &[(Part::Skills, "Skills"), (Part::Loss, "Lost pp"), (Part::Retry, "Retry")]);
        });
        ui.add_space(12.);
        match part {
            Part::Skills => part_skills(ui, a, s.source),
            Part::Loss => part_loss(ui, a),
            Part::Retry => part_retry(ui, a),
        }
        if back {
            *det = None;
        }
        return;
    }

    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover());
    cut(ui, s.player.as_deref().unwrap_or("Player not detected"), bold(22.), c::text(), r.min, r.width() - 130.);
    let mut line = if s.rank > 0 { format!("#{}", spaced(s.rank)) } else { s.source.to_owned() };
    if s.loading {
        line = "Updating…".into();
    }
    cut(ui, &line, FontId::proportional(13.5), c::dim(), r.min + vec2(0., 28.), r.width() - 130.);
    if s.pp > 0. {
        let g = ui.painter().text(r.right_top() + vec2(0., 6.), Align2::RIGHT_TOP, "pp", num(15.), c::accent());
        ui.painter().text(pos2(g.min.x - 5., r.min.y - 3.), Align2::RIGHT_TOP, spaced(s.pp as i32), num(27.), c::text());
    }
    ui.add_space(6.);

    radar(ui, a);
    ui.add_space(10.);

    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.), Sense::hover());
    let w = (r.width() - 8.) / 2.;
    for (i, (t, k, c)) in [("Best at", a.strong.first(), c::green()), ("Work on", a.weak.first(), c::amber())].into_iter().enumerate() {
        let b = Rect::from_min_size(r.min + vec2((w + 8.) * i as f32, 0.), vec2(w, 50.));
        let p = ui.painter();
        p.rect_filled(b, 8., c.gamma_multiply(0.13));
        p.text(b.min + vec2(12., 7.), Align2::LEFT_TOP, t, FontId::proportional(12.), c::dim());
        p.text(b.min + vec2(12., 23.), Align2::LEFT_TOP, k.map_or("Not clear yet", |k| k.name()), bold(15.), c);
        if let Some(v) = k.and_then(|k| a.skills.iter().find(|s| s.skill == *k)).and_then(|s| s.value) {
            p.text(b.right_center() - vec2(12., 0.), Align2::RIGHT_CENTER, v.to_string(), num(22.), c::text());
        }
    }
    ui.add_space(10.);
    triple(ui, &[("Comfort", format!("{:.2}★", a.comfort)), ("Accuracy", format!("{:.2}%", a.acc)), ("Top 5", format!("{:.0} pp", a.level))]);
    if let Some(n) = &s.note {
        ui.add_space(6.);
        note(ui, None, n);
    }
    if menu {
        ui.add_space(12.);
        ui.horizontal(|ui| {
            if main_button(ui, "Details", true) {
                *det = Some(Part::Skills);
            }
            if ui.button("Train weak spots").on_hover_text("Find maps for your weakest skill").clicked() {
                acts.push(Act::Weak);
            }
            if ui.add_enabled(!s.loading, egui::Button::new("Refresh")).clicked() {
                acts.push(Act::Analyze);
            }
        });
    }
}
fn triple(ui: &mut Ui, items: &[(&str, String)]) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::hover());
    let w = r.width() / items.len() as f32;
    for (i, (k, v)) in items.iter().enumerate() {
        let x = r.min.x + w * (i as f32 + 0.5);
        put(ui.painter(), pos2(x, r.min.y), Align2::CENTER_TOP, v, num(20.), c::text());
        ui.painter().text(pos2(x, r.min.y + 25.), Align2::CENTER_TOP, *k, FontId::proportional(12.), c::dim());
        if i > 0 {
            ui.painter().vline(r.min.x + w * i as f32, r.min.y + 4.0..=r.max.y - 6., Stroke::new(1., c::line()));
        }
    }
}
fn radar(ui: &mut Ui, a: &Analysis) {
    use crate::analyzer::{Accuracy, Consistency};
    let order = [Aim, HighAr, Speed, Stamina, Consistency, Accuracy, LowAr];
    let axes: Vec<(Skill, f32)> = order.iter().filter_map(|k| Some((*k, a.skills.iter().find(|s| s.skill == *k)?.value? as f32))).collect();
    if axes.len() < 3 {
        return skills(ui, a);
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 218.), Sense::hover());
    let (c, rad) = (r.center() + vec2(0., 5.), 78.);
    let n = axes.len();
    let at = |i: usize, k: f32| c + Vec2::angled(std::f32::consts::TAU * (i % n) as f32 / n as f32 - std::f32::consts::FRAC_PI_2) * rad * k;
    // Skills usually lie between 60 and 100, so the centre is not zero.
    let low = (axes.iter().map(|x| x.1).fold(100., f32::min) - 25.).max(0.);
    let k = |v: f32| (v - low) / (100. - low);
    let p = ui.painter();
    for g in 1..=4 {
        let pts = (0..n).map(|i| at(i, g as f32 / 4.)).collect();
        p.add(egui::Shape::closed_line(pts, Stroke::new(1., if g == 4 { c::line() } else { c::line().gamma_multiply(0.55) })));
    }
    for i in 0..n {
        p.line_segment([c, at(i, 1.)], Stroke::new(1., c::line().gamma_multiply(0.55)));
    }
    let mut m = egui::Mesh::default();
    m.colored_vertex(c, c::accent().gamma_multiply(0.18));
    for (i, (_, v)) in axes.iter().enumerate() {
        m.colored_vertex(at(i, k(*v)), c::accent().gamma_multiply(0.42));
        m.add_triangle(0, 1 + i as u32, 1 + ((i + 1) % n) as u32);
    }
    p.add(egui::Shape::mesh(m));
    p.add(egui::Shape::closed_line(axes.iter().enumerate().map(|(i, x)| at(i, k(x.1))).collect(), Stroke::new(2., c::accent())));
    for (i, (s, v)) in axes.iter().enumerate() {
        let col = if a.strong.contains(s) { c::green() } else if a.weak.contains(s) { c::amber() } else { c::text() };
        p.circle_filled(at(i, k(*v)), 4., if col == c::text() { c::accent() } else { col });
        let q = at(i, 1.);
        let d = (q - c) / rad;
        let al = if d.x > 0.2 { egui::Align::Min } else if d.x < -0.2 { egui::Align::Max } else { egui::Align::Center };
        let top = q.y + d.y * 20. - 16. + if d.y.abs() > 0.95 { -2. } else { 0. };
        let x = q.x + d.x * 12.;
        p.text(pos2(x, top), Align2([al, egui::Align::Min]), s.name(), FontId::proportional(12.), c::dim());
        p.text(pos2(x, top + 14.), Align2([al, egui::Align::Min]), format!("{v:.0}"), num(16.), col);
    }
}
fn part_skills(ui: &mut Ui, a: &Analysis, source: &str) {
    skills(ui, a);
    ui.add_space(6.);
    dim(ui, format!("100: as good as your overall top 5. Based on {} plays {source}.", a.count));
    ui.add_space(12.);
    ui.label(RichText::new("What to work on").font(bold(15.)));
    ui.add_space(4.);
    for k in &a.weak {
        tip(ui, k.name(), k.tip());
        ui.add_space(4.);
    }
    let by: Vec<_> = [Class::NM, Class::HR, Class::DT].into_iter().filter_map(|c| Some((c.name(), format!("{:.2}★", a.comfort_by[c as usize]?)))).collect();
    if !by.is_empty() {
        ui.add_space(10.);
        ui.label(RichText::new("Comfort by mod").font(bold(15.)));
        ui.add_space(6.);
        triple(ui, &by);
    }
}
fn tip(ui: &mut Ui, title: &str, t: &str) {
    let w = ui.available_width();
    let g = ui.painter().layout(t.to_owned(), FontId::proportional(13.5), c::text(), w - 28.);
    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y + 38.), Sense::hover());
    ui.painter().rect_filled(r, 8., c::raise());
    ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(0., 8.), vec2(3., r.height() - 16.)), 1.5, c::amber());
    ui.painter().text(r.min + vec2(14., 8.), Align2::LEFT_TOP, title, bold(14.), c::amber());
    ui.painter().galley(r.min + vec2(14., 28.), g, c::text());
}
fn part_loss(ui: &mut Ui, a: &Analysis) {
    let Some((acc, miss)) = a.loss else {
        return dim(ui, "Not enough maps with a full calculation yet.");
    };
    ui.label(RichText::new("An average top play").font(bold(15.)));
    dim(ui, "100% is what the map gives for an SS.");
    ui.add_space(8.);
    let kept = (100. - acc - miss).max(0.);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
    let parts = [("You keep", kept, c::green()), ("Lost to accuracy", acc, c::blue()), ("Lost to misses and breaks", miss, c::red())];
    let mut x = r.min.x;
    for (_, v, c) in parts {
        let w = (r.width() * v / 100.).max(2.);
        ui.painter().rect_filled(Rect::from_min_size(pos2(x, r.min.y), vec2((w - 2.).max(1.), 26.)), 4., c);
        x += w;
    }
    ui.add_space(8.);
    for (n, v, c) in parts {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 27.), Sense::hover());
        let y = r.center().y;
        ui.painter().rect_filled(Rect::from_center_size(pos2(r.min.x + 6., y), vec2(10., 10.)), 3., c);
        ui.painter().text(pos2(r.min.x + 20., y), Align2::LEFT_CENTER, n, FontId::proportional(14.), c::text());
        ui.painter().text(pos2(r.max.x, y), Align2::RIGHT_CENTER, format!("{v:.0}%"), num(17.), c::text());
    }
    ui.add_space(10.);
    let k = if miss > acc { Skill::Consistency } else { Skill::Accuracy };
    tip(ui, if miss > acc { "Misses cost you more" } else { "Accuracy costs you more" }, k.tip());
}
fn part_retry(ui: &mut Ui, a: &Analysis) {
    if a.chokes.is_empty() {
        return dim(ui, "No plays with 1–3 misses that would add pp. Nice and clean.");
    }
    ui.label(RichText::new("Close to an FC").font(bold(15.)));
    dim(ui, "What an FC would add to your total pp");
    ui.add_space(8.);
    let top = a.chokes[0].gain;
    for c in &a.chokes {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::hover());
        ui.painter().rect_filled(r, 8., c::raise());
        let g = ui.painter().text(r.right_top() + vec2(-12., 8.), Align2::RIGHT_TOP, format!("+{:.1}", c.gain), num(18.), c::green());
        cut(ui, &c.name, bold(14.), c::text(), r.min + vec2(12., 8.), g.min.x - r.min.x - 24.);
        ui.painter().text(r.min + vec2(12., 29.), Align2::LEFT_TOP, format!("{:.0} pp now, {:.0} pp for an FC", c.pp, c.fc), FontId::proportional(13.), c::dim());
        ui.painter().rect_filled(Rect::from_min_size(pos2(r.min.x + 12., r.max.y - 5.), vec2((r.width() - 24.) * c.gain / top, 2.)), 1., c::green());
    }
}
fn skills(ui: &mut Ui, a: &Analysis) {
    for k in &a.skills {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
        let (p, y) = (ui.painter(), r.center().y);
        p.text(pos2(r.min.x, y), Align2::LEFT_CENTER, k.skill.name(), FontId::proportional(14.), c::text());
        let track = Rect::from_min_max(pos2(r.min.x + 118., y - 4.), pos2(r.max.x - 42., y + 4.));
        match k.value {
            Some(v) => {
                p.rect_filled(track, 4., c::raise());
                let c = if a.strong.contains(&k.skill) { c::green() } else if a.weak.contains(&k.skill) { c::amber() } else { c::bar() };
                p.rect_filled(Rect::from_min_size(track.min, vec2(track.width() * v as f32 / 100., 8.)), 4., c);
                p.text(pos2(r.max.x, y), Align2::RIGHT_CENTER, v.to_string(), num(16.), c::text());
            }
            None => {
                p.text(track.left_center(), Align2::LEFT_CENTER, format!("too few maps: {}", k.count), FontId::proportional(13.), c::dim());
            }
        }
    }
}

const GOALS: [(Goal, &str, fn() -> Color32, &str); 5] = [
    (Goal::Today, "Training", c::accent, "Half an hour for your weakest skill: warm up, work, check."),
    (Goal::Weak, "Weak spots", c::amber, "Maps that train what your top plays lack."),
    (Goal::Farm, "Farm pp", c::green, "Maps that suit you and add the most pp."),
    (Goal::Warm, "Warm-up", c::blue, "Short and easy, to get your hands going."),
    (Goal::Push, "Challenge", c::red, "A step above your comfort."),
];
fn goal_icon(p: &egui::Painter, c: egui::Pos2, g: Goal, col: Color32) {
    let s = Stroke::new(1.8, col);
    let line = |v: &[(f32, f32)]| _ = p.add(egui::Shape::line(v.iter().map(|(x, y)| c + vec2(*x, *y)).collect(), s));
    match g {
        Goal::Today => {
            for (x, h) in [(-6., 5.), (0., 9.), (6., 13.)] {
                p.rect_filled(Rect::from_min_max(c + vec2(x - 2., 6.5 - h), c + vec2(x + 2., 6.5)), 1., col);
            }
        }
        Goal::Weak => {
            p.circle_stroke(c, 7., s);
            p.circle_filled(c, 2.5, col);
        }
        Goal::Farm => {
            line(&[(-8., 5.), (-2., -1.), (2., 3.), (8., -5.)]);
            line(&[(3., -5.), (8., -5.), (8., 0.)]);
        }
        Goal::Warm => {
            p.circle_stroke(c, 4., s);
            for i in 0..8 {
                let v = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4);
                p.line_segment([c + v * 6.5, c + v * 9.], s);
            }
        }
        Goal::Push => line(&[(-9., 6.), (-2., -6.), (2., 0.), (4., -3.), (9., 6.), (-9., 6.)]),
    }
}
fn tabs<T: PartialEq + Copy>(ui: &mut Ui, v: &mut T, l: &[(T, &str)]) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
    let w = (r.width() / l.len() as f32).min(150.);
    ui.painter().hline(r.x_range(), r.max.y, Stroke::new(1., c::line()));
    for (i, (k, t)) in l.iter().enumerate() {
        let b = Rect::from_min_size(r.min + vec2(w * i as f32, 0.), vec2(w, 30.));
        let e = ui.interact(b, ui.id().with(("tab", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = *v == *k;
        ui.painter().text(b.center(), Align2::CENTER_CENTER, t, bold(14.), if on || e.hovered() { c::text() } else { c::dim() });
        if on {
            ui.painter().hline(b.shrink2(vec2(10., 0.)).x_range(), r.max.y - 1., Stroke::new(3., c::accent()));
        }
        if e.clicked() {
            *v = *k;
        }
    }
    ui.add_space(4.);
}
fn chips<T: PartialEq + Copy>(ui: &mut Ui, name: &str, v: &mut Option<T>, l: impl Iterator<Item = (T, &'static str)>) -> bool {
    let was = *v;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(5., 5.);
        ui.spacing_mut().button_padding = vec2(9., 3.);
        ui.spacing_mut().interact_size.y = 25.;
        ui.add_sized(vec2(44., 25.), egui::Label::new(RichText::new(name).color(c::dim())));
        for (k, t) in l {
            let on = *v == Some(k);
            let t = if on { RichText::new(t).font(bold(13.)).color(c::on_accent()) } else { RichText::new(t).size(13.) };
            if ui.add(egui::Button::new(t).fill(if on { c::accent() } else { c::raise() }).corner_radius(12.)).clicked() {
                *v = if on { None } else { Some(k) };
            }
        }
    });
    *v != was
}
fn search(ui: &mut Ui, s: &State, f: &mut Search, images: &mut Images, acts: &mut Vec<Act>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 32.;
        let clear = !f.text.is_empty() || f.genre.is_some() || f.style.is_some();
        let w = ui.available_width() - if clear { 62. } else { 8. };
        let e = ui.add(egui::TextEdit::singleline(&mut f.text).hint_text("Title, artist, tag, stars>5, bpm>180").desired_width(w).margin(egui::Margin::symmetric(10, 7))).on_hover_text(crate::find::HELP);
        if e.changed() {
            f.at = Some(Instant::now());
        }
        if clear && ui.button("Clear").clicked() {
            (f.text, f.genre, f.style, f.at) = (String::new(), None, None, None);
        }
    });
    let a = chips(ui, "Style", &mut f.style, Style::ALL.into_iter().map(|s| (s, s.name())));
    let b = chips(ui, "Genre", &mut f.genre, crate::genre::LIST.into_iter());
    if a || b {
        f.at = None;
    }
    let now = (f.text.trim().to_owned(), f.genre, f.style);
    if now != f.asked {
        // Wait until the player stops typing.
        if f.at.is_none_or(|t| t.elapsed() > Duration::from_millis(400)) {
            f.asked = now.clone();
            f.wide = false;
            if now != Default::default() {
                acts.push(Act::Find(now.0.clone(), now.1, now.2));
            }
        } else {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
    }
    ui.add_space(3.);
    if now == Default::default() {
        return note(ui, None, "Type a name, or pick a style or genre.");
    }
    let Some(r) = s.found.as_ref().filter(|r| r.key == now) else { return dim(ui, "Searching…") };
    scroll(ui, |ui| {
        ui.set_max_width(ui.available_width() - 4.);
        ui.spacing_mut().item_spacing.y = 4.;
        if !r.own.is_empty() {
            let t = if r.all > r.own.len() { format!("Installed: {}, closest to your level first", spaced(r.all as i32)) } else { format!("Installed: {}", r.all) };
            head(ui, &t);
            let few = if f.wide || r.site.is_empty() { r.own.len() } else { 5 };
            r.own.iter().take(few).for_each(|i| card(ui, i, None, images, acts));
            if r.own.len() > few && ui.button(format!("Show {} more installed", r.own.len() - few)).clicked() {
                f.wide = true;
            }
        }
        if !r.site.is_empty() {
            head(ui, "On the osu! website");
            r.site.iter().for_each(|i| card(ui, i, None, images, acts));
        }
        ui.add_space(4.);
        r.notes.iter().for_each(|n| dim(ui, n));
        if r.busy {
            dim(ui, "Searching the osu! website…");
        } else if r.more {
            if ui.button("Show more").clicked() {
                acts.push(Act::More);
            }
        } else if r.own.is_empty() && r.site.is_empty() {
            dim(ui, "Nothing found.");
        }
    });
}
/// Maps the player knew well and forgot.
fn old(ui: &mut Ui, s: &State, q: &mut (usize, u64), images: &mut Images, acts: &mut Vec<Act>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 33.;
        ui.spacing_mut().button_padding.x = 9.;
        ui.label(RichText::new("Not played for").color(c::dim()));
        seg(ui, &mut q.0, &crate::nostalgia::AGES);
    });
    ui.add_space(2.);
    let foot = 44.;
    let h = (ui.available_height() - foot).max(80.);
    let now = s.old.as_ref().filter(|o| o.key == *q);
    if now.is_none() {
        acts.push(Act::Old);
    }
    ui.allocate_ui(vec2(ui.available_width(), h), |ui| {
        ui.set_min_height(h);
        let Some(o) = now else { return dim(ui, "Finding maps…") };
        scroll(ui, |ui| {
            ui.set_max_width(ui.available_width() - 4.);
            ui.spacing_mut().item_spacing.y = 4.;
            if !o.own.is_empty() {
                head(ui, &format!("Installed: {} of {}", o.own.len(), spaced(o.all as i32)));
                o.own.iter().for_each(|i| card(ui, i, None, images, acts));
            }
            if !o.site.is_empty() {
                head(ui, "Not installed any more");
                o.site.iter().for_each(|i| card(ui, i, None, images, acts));
            }
            ui.add_space(4.);
            if let Some(n) = &o.note {
                dim(ui, n);
            }
            if o.busy {
                dim(ui, if o.own.is_empty() { "Finding maps…" } else { "Asking the osu! website about your old maps…" });
            } else if o.own.is_empty() && o.site.is_empty() {
                note(ui, None, "No maps from that long ago. Pick a shorter time.");
            }
        });
    });
    ui.add_space(4.);
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 32.;
        ui.spacing_mut().button_padding.x = 14.;
        let ready = now.is_some_and(|o| !o.own.is_empty() || !o.busy);
        if ui.add_enabled(ready, egui::Button::new(RichText::new("Shuffle").font(bold(14.5)).color(c::on_accent())).fill(c::accent())).on_hover_text("Other random maps").clicked() {
            q.1 = fastrand::u64(..);
        }
    });
}
fn for_you(ui: &mut Ui, s: &State, q: &mut Query, adjust: &mut bool, images: &mut Images, acts: &mut Vec<Act>) {
    let was = *q;
    let form = s.analysis.as_ref().and_then(|a| form::check(&s.session.plays, a));
    let gap = 5.;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 4., 36.), Sense::hover());
    let font = bold(13.);
    let need: Vec<f32> = GOALS.iter().map(|g| ui.painter().layout_no_wrap(g.1.into(), font.clone(), c::text()).size().x + 40.).collect();
    let more = ((r.width() - gap * 4. - need.iter().sum::<f32>()) / 5.).max(-12.);
    let mut x = r.min.x;
    for (i, (g, name, col, about)) in GOALS.into_iter().enumerate() {
        let col = col();
        let b = Rect::from_min_size(pos2(x, r.min.y), vec2(need[i] + more, 36.));
        x = b.max.x + gap;
        let e = ui.interact(b, ui.id().with(("goal", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(about);
        let on = q.goal == g;
        let p = ui.painter();
        p.rect_filled(b, 9., if on { c::ink().lerp_to_gamma(col, 0.24) } else if e.hovered() { c::hover() } else { c::raise() });
        if on {
            p.rect_stroke(b, 9., Stroke::new(1.5, col), egui::StrokeKind::Inside);
        }
        let w = need[i] - 14.;
        goal_icon(p, pos2(b.center().x - w / 2. + 9., b.center().y), g, if on || e.hovered() { col } else { c::dim() });
        p.text(pos2(b.center().x - w / 2. + 26., b.center().y), Align2::LEFT_CENTER, name, font.clone(), if on { c::text() } else { c::dim() });
        if e.clicked() {
            q.goal = g;
        }
    }
    ui.add_space(4.);
    let rec = s.rec.as_ref();
    let fresh = rec.filter(|r| !s.rec_busy && r.plan.is_some_and(|p| p.goal == q.goal));
    let p = s.analysis.as_ref().map(|a| plan(a, form.as_ref(), q));
    let mut about = GOALS[q.goal as usize].3.to_owned();
    if let Some(p) = p {
        about = match (q.goal, p.focus) {
            (Goal::Today, Some(f)) => format!("Trains {}", type_name(f)),
            (Goal::Weak, Some(f)) => format!("Your weak spot: {}", type_name(f)),
            (_, Some(f)) if q.focus.is_some() => format!("Trains {}", type_name(f)),
            (Goal::Farm, _) => "Most pp for you".into(),
            (Goal::Warm, _) => "Short and easy".into(),
            (Goal::Push, _) => "Above your comfort".into(),
            _ => "At your level".into(),
        };
        about += &format!(",  {:.1}–{:.1}★", p.lo, p.hi);
        if let Some(r) = fresh.filter(|r| !r.items.is_empty()) {
            about += &format!(",  about {:.0} min", minutes(&r.items));
        }
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 4., 28.), Sense::hover());
    put(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &about, bold(14.5), c::text());
    let b = Rect::from_min_max(pos2(r.max.x - 78., r.min.y), r.max);
    if ui.put(b, egui::Button::new(if *adjust { "Done" } else { "Adjust" }).fill(if *adjust { c::hover() } else { c::raise() })).clicked() {
        *adjust = !*adjust;
    }
    if *adjust {
        egui::Frame::new().fill(c::panel()).corner_radius(8.).inner_margin(10.).show(ui, |ui| {
            ui.set_width(ui.available_width() - 4.);
            ui.spacing_mut().item_spacing.y = 7.;
            ui.spacing_mut().interact_size.y = 27.;
            let name = |ui: &mut Ui, t: &str| {
                let (r, _) = ui.allocate_exact_size(vec2(68., 27.), Sense::hover());
                ui.painter().text(r.left_center(), Align2::LEFT_CENTER, t, FontId::proportional(14.), c::dim());
            };
            ui.horizontal(|ui| {
                name(ui, "Difficulty");
                let mut v = q.shift.unwrap_or(0);
                ui.spacing_mut().slider_width = (ui.available_width() - 190.).clamp(90., 220.);
                ui.label(RichText::new("easier").color(c::dim()).size(12.5));
                let e = ui.add(egui::Slider::new(&mut v, -7..=18).show_value(false)).on_hover_text("Stars below or above your comfort level");
                ui.label(RichText::new("harder").color(c::dim()).size(12.5));
                if e.changed() {
                    q.shift = Some(v);
                }
                if let Some(v) = q.shift
                    && ui.button(format!("{:+.1}  ×", v as f32 / 10.)).on_hover_text("Back to automatic").clicked() {
                        q.shift = None;
                    }
                // The list is not rebuilt while the slider moves.
                if e.dragged() {
                    ui.data_mut(|d| d.insert_temp(Id::new("hold"), true));
                } else if e.drag_stopped() {
                    ui.data_mut(|d| d.insert_temp(Id::new("hold"), false));
                    acts.push(Act::Rec);
                }
            });
            ui.horizontal_top(|ui| {
                name(ui, "Skill");
                let l = [Aim, Speed, Stamina, Skill::Accuracy, Skill::Consistency, HighAr, LowAr];
                ui.vertical(|ui| {
                    let mut f = q.focus;
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(5., 5.);
                        ui.spacing_mut().button_padding = vec2(9., 3.);
                        for (k, t) in std::iter::once((None, "Auto")).chain(l.into_iter().map(|s| (Some(s), s.name()))) {
                            let on = f == k;
                            if ui.add(egui::Button::new(if on { RichText::new(t).font(bold(13.)).color(c::on_accent()) } else { RichText::new(t).size(13.) }).fill(if on { c::accent() } else { c::raise() }).corner_radius(12.)).clicked() {
                                f = k;
                            }
                        }
                    });
                    q.focus = f;
                });
            });
            ui.horizontal(|ui| {
                name(ui, "Mods");
                seg(ui, &mut q.class, &[(None, "Usual"), (Some(Class::NM), "No mod"), (Some(Class::HR), "HR"), (Some(Class::DT), "DT")]);
            });
            ui.horizontal(|ui| {
                name(ui, "Maps");
                seg(ui, &mut q.pool, &[(Pool::All, "All"), (Pool::Have, "Installed"), (Pool::Missing, "Not installed")]);
            });
        });
    }
    let hold = ui.data(|d| d.get_temp::<bool>(Id::new("hold")).unwrap_or(false));
    if *q != was && !hold {
        acts.push(Act::Rec);
    }
    ui.add_space(2.);
    let foot = 44.;
    let h = (ui.available_height() - foot).max(80.);
    ui.allocate_ui(vec2(ui.available_width(), h), |ui| {
        ui.set_min_height(h);
        let Some(rec) = rec.filter(|r| !s.rec_busy || r.plan.is_some_and(|p| p.goal == q.goal)) else {
            if s.analysis.is_none() && !s.loading {
                return note(ui, None, "The HUD needs 5 scores to know your level. Sign in to osu! in the launcher or play a few ranked maps.");
            }
            return dim(ui, if s.rec_busy { "Finding maps…" } else if s.loading { "Reading your scores…" } else { "" });
        };
        scroll(ui, |ui| {
            ui.set_max_width(ui.available_width() - 4.);
            rec.notes.iter().for_each(|n| note(ui, None, n));
            ui.spacing_mut().item_spacing.y = 4.;
            if rec.plan.is_some_and(|p| p.goal == Goal::Today) {
                ladder(ui, s, rec, images, acts);
            } else {
                rec.items.iter().for_each(|i| card(ui, i, None, images, acts));
            }
            if rec.items.iter().any(|i| i.pp.is_some()) {
                ui.add_space(4.);
                dim(ui, "pp for an FC. Green: what it adds to your total.");
            }
        });
    });
    ui.add_space(4.);
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 32.;
        ui.spacing_mut().button_padding.x = 14.;
        let any = !s.rec_busy && rec.is_some_and(|r| !r.items.is_empty());
        let ready = any && rec.is_some_and(|r| r.items.iter().any(|i| i.status == Status::Installed));
        if ui.add_enabled(ready, egui::Button::new(RichText::new("Start").font(bold(14.5)).color(c::on_accent())).fill(c::accent())).on_hover_text("Opens the first map in osu!. Ctrl + PageDown in song select: the next one.").clicked() {
            acts.push(Act::Start);
        }
        if ui.add_enabled(any, egui::Button::new("Save as pool")).on_hover_text("Keep this list on the Pools tab").clicked() {
            acts.push(Act::Save);
        }
        if ui.add_enabled(!s.rec_busy, egui::Button::new("Other maps")).on_hover_text("Pick a different set").clicked() {
            q.round += 1;
            acts.push(Act::Rec);
        }
        if s.rec_busy {
            dim(ui, "Finding maps…");
        }
    });
}
fn ladder(ui: &mut Ui, s: &State, rec: &Rec, images: &mut Images, acts: &mut Vec<Act>) {
    let base = rec.plan.map_or(1., |p| p.hi / STEPS[2].2);
    let col = [c::blue(), c::amber(), c::accent()];
    let mut last = None;
    for (n, i) in rec.items.iter().enumerate() {
        let k = i.step.unwrap_or(0) as usize;
        if last != Some(k) {
            if last.is_some() {
                ui.add_space(5.);
            }
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 21.), Sense::hover());
            ui.painter().text(r.left_center() + vec2(34., 0.), Align2::LEFT_CENTER, STEPS[k].0, bold(14.), col[k]);
            put(ui.painter(), r.right_center(), Align2::RIGHT_CENTER, &format!("{:.1}–{:.1}★", base * STEPS[k].1, base * STEPS[k].2), num(12.5), c::dim());
            last = Some(k);
        }
        let done = s.session.plays.iter().any(|p| p.md5 == i.md5 && p.end == End::Pass);
        card(ui, i, Some((n + 1, done, col[k])), images, acts);
    }
}
fn state_text(i: &Item) -> Option<(&'static str, Color32)> {
    match i.status {
        Status::Installed => None,
        Status::InSongs => Some(("Press F5 in osu!", c::amber())),
        Status::Downloaded => Some(("Downloaded, import", c::amber())),
        Status::Missing if i.waiting => Some(("Waiting for install", c::accent())),
        Status::Missing => Some(("Not installed", c::dim())),
    }
}
fn facts(i: &Item) -> String {
    if !i.why.is_empty() {
        let len = if i.why.contains(" long") { String::new() } else { format!("{}   ", clock(i.eff.length)) };
        return format!("{:.0} BPM   {len}{}", i.eff.bpm, i.why);
    }
    format!("{:.0} BPM   {}   AR {:.1}   OD {:.1}", i.eff.bpm, clock(i.eff.length), i.eff.ar, i.eff.od)
}
fn click(i: &Item) -> Act {
    Act::Click(i.set, i.id, format!("{} [{}]", i.title, i.version), None)
}
fn card(ui: &mut Ui, i: &Item, step: Option<(usize, bool, Color32)>, images: &mut Images, acts: &mut Vec<Act>) {
    let (full, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 62.), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let mut r = full;
    if let Some((n, done, c)) = step {
        r.min.x += 34.;
        let q = pos2(full.min.x + 14., r.center().y);
        ui.painter().vline(q.x, full.y_range(), Stroke::new(2., c::line()));
        ui.painter().circle(q, 11., if done { c::green() } else { c::ink() }, Stroke::new(2., if done { c::green() } else { c }));
        if done {
            ui.painter().add(egui::Shape::line(vec![q + vec2(-4.5, 0.5), q + vec2(-1.5, 3.5), q + vec2(5., -3.5)], Stroke::new(2.2, c::ink())));
        } else {
            ui.painter().text(q, Align2::CENTER_CENTER, n.to_string(), num(13.), c::text());
        }
    }
    ui.painter().rect_filled(r, 8., if resp.hovered() || resp.contains_pointer() { c::hover() } else { c::panel() });
    let pic = Rect::from_min_size(r.min, vec2(104., r.height()));
    if ui.is_rect_visible(r) {
        let round = egui::CornerRadius { nw: 8, sw: 8, ne: 0, se: 0 };
        ui.painter().rect_filled(pic, round, c::raise());
        if let Some(t) = images.get(&format!("card{}", i.set), || Job::card(i.set, i.file.clone())) {
            images::paint(ui, &t, pic, round, Color32::WHITE);
        }
    }
    star_pill(ui.painter(), pos2(pic.min.x + 6., pic.max.y - 25.), i.stars, i.estimated);
    let eye = pos2(pic.max.x - 17., pic.min.y + 17.);
    let auto = ui.interact(Rect::from_center_size(eye, Vec2::splat(28.)), ui.id().with(("auto", i.id, i.set)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Watch autoplay in the launcher");
    if resp.contains_pointer() || auto.hovered() {
        ui.painter().circle_filled(eye, 11., if auto.hovered() { c::accent() } else { c::shade().gamma_multiply(0.8) });
        crate::view::icon(ui.painter(), eye, crate::view::Icon::Play, if auto.hovered() { c::on_accent() } else { c::text() });
    }
    if auto.clicked() {
        let f = i.file.clone().unwrap_or_else(|| config::data_dir().join("maps").join(format!("{}.osu", i.id)));
        acts.push(Act::Launcher(vec!["--auto".into(), f.display().to_string()]));
    }
    let missing = i.status == Status::Missing;
    let (x, y) = (pic.max.x + 12., r.min.y + 6.);
    let right = r.max.x - 12.;
    let w = right - x - 118.;
    cut(ui, &i.title, bold(14.5), c::text(), pos2(x, y), w);
    let m = mods::name(i.mods);
    cut(ui, &format!("[{}]{}", i.version, if m.is_empty() { m } else { format!(" +{m}") }), FontId::proportional(13.), c::dim(), pos2(x, y + 18.), w);
    cut(ui, &facts(i), num(12.), c::dim(), pos2(x, y + 36.), w);
    if let Some(v) = i.pp {
        let mut e = right;
        if i.gain >= 0.5 {
            e = ui.painter().text(pos2(right, y), Align2::RIGHT_TOP, format!("+{:.1}", i.gain), num(15.), c::green()).min.x - 7.;
        }
        ui.painter().text(pos2(e, y), Align2::RIGHT_TOP, format!("{v:.0} pp"), num(15.), c::text());
    }
    let hot = resp.hovered() || resp.contains_pointer();
    let (t, c) = match state_text(i) {
        None => ("Play", if hot { c::accent() } else { c::line() }),
        Some(_) if missing && !i.waiting => ("Download", if hot { c::amber() } else { c::line() }),
        Some((t, _)) => (t, Color32::TRANSPARENT),
    };
    let b = Rect::from_min_max(pos2(right - 82., y + 24.), pos2(right, y + 49.));
    if c == Color32::TRANSPARENT {
        ui.painter().text(pos2(right, b.center().y), Align2::RIGHT_CENTER, t, FontId::proportional(12.5), state_text(i).map_or(c::dim(), |s| s.1));
    } else {
        ui.painter().rect_filled(b, 6., c);
        ui.painter().text(b.center(), Align2::CENTER_CENTER, t, bold(13.), if hot { c::ink() } else { c::text() });
    }
    if resp.clicked() {
        acts.push(click(i));
    }
}

fn score_color(v: f32) -> Color32 {
    if v >= 95. { c::green() } else if v >= 84. { c::amber() } else { c::red() }
}
fn form_block(ui: &mut Ui, s: &State, acts: &mut Vec<Act>) {
    let Some(a) = &s.analysis else {
        return dim(ui, "Your form shows up here once your scores are analysed.");
    };
    let f = form::check(&s.session.plays, a);
    let n = f.as_ref().map_or(0, |f| f.maps.len());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 124.), Sense::hover());
    let (c, rad) = (r.min + vec2(62., 64.), 50.);
    let part = std::f32::consts::PI * 1.5 / MAPS as f32;
    for i in 0..MAPS {
        let from = std::f32::consts::PI * 0.75 + part * i as f32 + 0.05;
        let pts: Vec<_> = (0..=10).map(|k| c + Vec2::angled(from + (part - 0.1) * k as f32 / 10.) * rad).collect();
        let m = f.as_ref().and_then(|f| f.maps.get(i));
        ui.painter().add(egui::Shape::line(pts, Stroke::new(9., m.map_or(c::raise(), |m| score_color(m.score)))));
        if let Some(m) = m {
            let q = c + Vec2::angled(from + part / 2. - 0.05) * rad;
            let end = if m.end == End::Pass { "" } else { ", not finished" };
            ui.interact(Rect::from_center_size(q, Vec2::splat(26.)), ui.id().with(("seg", i)), Sense::hover()).on_hover_text(format!("{} {:.2}★: {:.0}{end}", m.title, m.stars, m.score));
        }
    }
    let p = ui.painter();
    p.text(c + vec2(0., -4.), Align2::CENTER_CENTER, f.as_ref().filter(|_| n >= 3).map_or("–".into(), |f| format!("{:.0}", f.score)), num(33.), c::text());
    p.text(c + vec2(0., 20.), Align2::CENTER_CENTER, "form", FontId::proportional(12.5), c::dim());
    p.text(c + vec2(0., 46.), Align2::CENTER_CENTER, format!("{n} of {MAPS} maps"), FontId::proportional(12.), c::dim());

    let (title, text) = match f.as_ref().map_or(Mood::Few, |f| f.mood) {
        Mood::Few => ("Not enough maps yet".to_owned(), format!("Play {} more to see your form. Start easy.", 3 - n.min(2))),
        Mood::Easy => ("Warming up".into(), "Clean so far, but the maps were easy. Try one at your level.".into()),
        Mood::Cold => ("Still cold".into(), "Below your usual. Do not chase pp yet.".into()),
        Mood::Close => ("Almost there".into(), "A couple more maps and you are ready.".into()),
        Mood::Ready => ("In form".into(), "You play at your usual level. Go for it.".into()),
        Mood::Tired => ("Getting tired".into(), "The last three maps were worse than the first three. Take a break.".into()),
    };
    let x = r.min.x + 134.;
    let w = r.max.x - x;
    let level = f.as_ref().filter(|_| n >= 3).map_or(a.comfort, |f| f.level);
    ui.painter().text(pos2(x, r.min.y + 4.), Align2::LEFT_TOP, if n >= 3 { "Your level today" } else { "Your usual level" }, FontId::proportional(12.5), c::dim());
    put(ui.painter(), pos2(x, r.min.y + 36.), Align2::LEFT_CENTER, &format!("{level:.2}★"), num(27.), c::text());
    if n >= 3 {
        put(ui.painter(), pos2(x + 92., r.min.y + 39.), Align2::LEFT_CENTER, &format!("usual {:.2}★", f.as_ref().unwrap().usual), num(12.5), c::dim());
    }
    ui.painter().text(pos2(x, r.min.y + 57.), Align2::LEFT_TOP, title, bold(15.), c::text());
    let g = ui.painter().layout(text, FontId::proportional(13.), c::dim(), w);
    ui.painter().galley(pos2(x, r.min.y + 77.), g, c::dim());

    let Some(f) = f.filter(|_| n >= 3) else { return };
    ui.add_space(8.);
    for (name, v) in PARTS.iter().zip(f.parts) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
        let (p, y) = (ui.painter(), r.center().y);
        p.text(pos2(r.min.x, y), Align2::LEFT_CENTER, *name, FontId::proportional(13.5), if v.is_some() { c::text() } else { c::dim() });
        let b = Rect::from_min_max(pos2(r.min.x + 82., y - 4.), pos2(r.max.x - 40., y + 4.));
        let k = |v: f32| b.min.x + b.width() * ((v - 40.) / 75.).clamp(0.02, 1.);
        p.rect_filled(b, 4., c::raise());
        if let Some(v) = v {
            p.rect_filled(Rect::from_min_max(b.min, pos2(k(v), b.max.y)), 4., score_color(v));
        }
        p.vline(k(100.), b.min.y - 3.0..=b.max.y + 3., Stroke::new(1.5, c::text()));
        p.text(pos2(r.max.x, y), Align2::RIGHT_CENTER, v.map_or("–".into(), |v| format!("{v:.0}")), num(14.5), if v.is_some() { c::text() } else { c::dim() });
    }
    dim(ui, "The line is your usual level.");
    ui.add_space(4.);
    let t = f.focus.map_or("Maps for today".to_owned(), |k| format!("Warm-up pool: {}", type_name(k)));
    if main_button(ui, &t, true) {
        acts.push(Act::Today);
    }
}
fn session(ui: &mut Ui, st: &State, now: f64, acts: &mut Vec<Act>) {
    let s = &st.session;
    form_block(ui, st, acts);
    let tips = s.tips(now);
    if !tips.is_empty() {
        ui.add_space(6.);
        tips.iter().for_each(|t| note(ui, None, t));
    }
    let (pg, rg) = (s.pp_gain(), s.rank_gain());
    head(ui, "This session");
    ui.add_space(4.);
    triple(ui, &[("Total pp", pg.map_or("–".into(), signed)), ("Rank", rg.map_or("–".into(), |r| signed(r as f32))), ("Passed", format!("{} / {}", s.passes().count(), s.plays.len())), ("Time", clock((now - s.start) as f32))]);
    if s.plays.is_empty() {
        return;
    }
    head(ui, "Plays");
    let form = st.analysis.as_ref();
    for p in s.plays.iter().rev().take(10) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
        let v = form.and_then(|a| form::check(std::slice::from_ref(p), a)).map(|f| f.score);
        ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(0., 6.), vec2(3., 26.)), 1.5, v.map_or(c::line(), score_color));
        let right = r.max.x;
        ui.painter().text(pos2(right, r.min.y + 3.), Align2::RIGHT_TOP, format!("{:.0} pp", p.pp), num(15.), c::text());
        ui.painter().text(pos2(right, r.min.y + 21.), Align2::RIGHT_TOP, format!("{:.2}%", p.acc), num(12.5), c::dim());
        let w = r.width() - 90.;
        cut(ui, &p.title, bold(13.5), c::text(), r.min + vec2(11., 3.), w);
        let end = match p.end {
            End::Pass => "passed",
            End::Fail => "failed",
            End::Retry => "restarted",
            End::Quit => "left",
        };
        let used = cut(ui, &format!("{:.2}★", p.stars), num(12.5), star(p.stars), r.min + vec2(11., 21.), w);
        cut(ui, &format!("{end}   [{}]", p.version), FontId::proportional(12.5), c::dim(), r.min + vec2(19. + used, 20.), w - used - 8.);
    }
    ui.add_space(8.);
    if ui.button("Start over").on_hover_text("Clear this session").clicked() {
        acts.push(Act::ResetSession);
    }
}

fn last(ui: &mut Ui, s: &State, menu: bool, hot: &str, acts: &mut Vec<Act>) {
    use crate::judge::Res;
    let Some(l) = &s.last else {
        return dim(ui, "Finish a map, and its mistakes will show up here.");
    };
    let w = ui.available_width() - 4.;
    let at = ui.cursor().min;
    cut(ui, &l.title, bold(16.), c::text(), at, w);
    ui.add_space(26.);
    triple(ui, &[("Accuracy", format!("{:.2}%", l.acc)), ("UR", format!("{:.0}", l.ur)), ("Average hit", format!("{:+.0} ms", l.mean.round() + 0.))]);
    ui.add_space(4.);
    let (r, _) = ui.allocate_exact_size(vec2(w, 26.), Sense::hover());
    ui.painter().rect_filled(r, 5., c::raise());
    for (k, res) in &l.strip {
        let (h, c) = match res {
            Res::Miss => (26., c::red()),
            Res::Break => (18., c::violet()),
            Res::R50 => (11., c::amber()),
            _ => (7., c::green()),
        };
        ui.painter().vline(r.min.x + 3. + (w - 6.) * k, r.max.y - h..=r.max.y, Stroke::new(if h > 12. { 2. } else { 1. }, c));
    }
    ui.add_space(6.);
    ui.label(RichText::new(&l.advice).font(bold(14.)));
    ui.add_space(4.);
    let foot = 36.;
    let h = (ui.available_height() - foot).max(40.);
    list(ui, ScrollArea::vertical().auto_shrink(false).max_height(h), |ui| {
        ui.spacing_mut().item_spacing.y = 4.;
        for (t, sec, miss, why) in &l.list {
            let (r, e) = ui.allocate_exact_size(vec2(ui.available_width() - 8., 38.), Sense::click());
            let e = e.on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.painter().rect_filled(r, 6., if menu && e.hovered() { c::hover() } else { c::raise() });
            let c = if *miss { c::red() } else { c::violet() };
            ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(0., 6.), vec2(3., 26.)), 1.5, c);
            ui.painter().text(pos2(r.min.x + 12., r.center().y), Align2::LEFT_CENTER, clock(*sec), num(15.), c::text());
            cut(ui, if *miss { "miss" } else { "slider break" }, bold(13.), c, r.min + vec2(58., 3.), r.width() - 66.);
            cut(ui, if l.replay.is_some() { why } else { "osu! has not saved a replay, the cause is unknown" }, FontId::proportional(12.5), c::dim(), r.min + vec2(58., 19.), r.width() - if menu { 148. } else { 66. });
            let mut busy = false;
            if menu {
                let b = Rect::from_min_size(pos2(r.max.x - 84., r.min.y + 7.), vec2(76., 24.));
                let q = ui.interact(b, ui.id().with(("practice", t.to_bits())), Sense::click()).on_hover_text("This part as a short looped map at 75, 90 and 100% speed");
                ui.painter().rect_filled(b, 6., if q.hovered() { c::accent() } else { c::line() });
                ui.painter().text(b.center(), Align2::CENTER_CENTER, "Practice", bold(12.5), if q.hovered() { c::on_accent() } else { c::text() });
                if q.clicked() {
                    acts.push(Act::Practice(l.map.display().to_string(), Some(*t)));
                    busy = true;
                }
            }
            if !busy && l.replay.is_some() && e.on_hover_text("Open this moment in the replay viewer").clicked() {
                acts.extend(watch(l, Some(*t)));
            }
        }
    });
    let Some(file) = &l.replay else {
        return dim(ui, if l.failed { "To keep the replay, press F2 on the fail screen" } else { "No replay yet, so only live data" });
    };
    if menu {
        ui.horizontal(|ui| {
            if main_button(ui, "Watch replay", true) {
                acts.extend(watch(l, None));
            }
            if ui.add(egui::Button::new(RichText::new("Send to friend").font(bold(14.))).min_size(vec2(0., 30.))).clicked() {
                let player = crate::osr::peek(file.clone()).map(|h| h.player).unwrap_or_default();
                acts.push(Act::Send(crate::send::Item { file: file.clone(), title: l.title.clone(), player, acc: l.acc, miss: l.misses }));
            }
        });
    } else {
        dim(ui, format!("{hot}, then click a mistake to watch it"));
    }
}
fn watch(l: &crate::review::Last, at: Option<f64>) -> Option<Act> {
    let mut a = vec!["--replay".into(), l.replay.as_ref()?.display().to_string(), "--map".into(), l.map.display().to_string()];
    a.extend(at.map(|t| ["--at".to_owned(), format!("{t:.0}")]).into_iter().flatten());
    Some(Act::Launcher(a))
}
fn map(ui: &mut Ui, s: &State, menu: bool, images: &mut Images, acts: &mut Vec<Act>) {
    let t = &s.tick;
    if t.title.is_empty() {
        return dim(ui, if s.game { "Select a map in osu!" } else { "Connecting to osu!…" });
    }
    let key = if t.set > 0 { format!("card{}", t.set) } else { t.path.clone() };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.), Sense::hover());
    ui.painter().rect_filled(r, 6., c::raise());
    if let Some(p) = images.get(&key, || Job::card(t.set, Some(t.path.clone().into()))) {
        images::paint(ui, &p, r, 6., Color32::from_gray(150));
    }
    cut(ui, &t.title, bold(16.), c::text(), r.min + vec2(11., 34.), r.width() - 22.);
    cut(ui, &format!("{:.2}★  [{}]", t.stars, t.version), FontId::proportional(14.), c::text(), r.min + vec2(11., 56.), r.width() - 22.);
    ui.add_space(4.);
    triple(ui, &["95%", "97%", "99%", "SS"].iter().zip(t.pp_at).map(|(k, v)| (*k, format!("{v:.0}"))).collect::<Vec<_>>());
    dim(ui, format!("AR {:.1}  OD {:.1}  CS {:.1}  {:.0} BPM  {}", t.ar, t.od, t.cs, t.bpm, clock(t.length)));
    if let Some(a) = &s.analysis {
        let d = t.stars - a.comfort;
        let v = if d > 0.6 {
            format!("{d:.1}★ above comfort. Play it for practice, not for an FC.")
        } else if d > 0.15 {
            "Slightly above comfort. Good for improving.".into()
        } else if d > -0.4 {
            "Your level. A good FC target.".into()
        } else if d > -1.2 {
            "Below comfort. Good for accuracy and warming up.".into()
        } else {
            "Far below comfort. Warm-up only.".into()
        };
        note(ui, None, &v);
    }
    if menu && !t.live {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Watch autoplay").clicked() {
                acts.push(Act::Launcher(vec!["--auto".into(), t.path.clone()]));
            }
            if ui.button("Trainer").on_hover_text("Change speed, AR, OD, CS and HP").clicked() {
                acts.push(Act::Launcher(vec!["--trainer".into(), t.path.clone()]));
            }
            if ui.button("Practice").on_hover_text("The hardest 10 seconds as a looped map at 75, 90 and 100% speed").clicked() {
                acts.push(Act::Practice(t.path.clone(), None));
            }
        });
    }
}

fn look(ui: &mut Ui, op: &mut f32, scale: &mut f32, pop: &mut bool, pins: &mut [(&str, bool, Pin)], hot: &str, acts: &mut Vec<Act>) {
    ui.label(RichText::new("Presets").font(bold(15.)));
    ui.horizontal(|ui| {
        for (p, t, h) in [(Preset::Play, "Play", "Only the pp counter during a map"), (Preset::Train, "Training", "Maps and session stay in song select"), (Preset::Stream, "Stream", "pp and current map are always visible"), (Preset::Reset, "Reset all", "Default places and settings of all panels")] {
            if ui.button(t).on_hover_text(h).clicked() {
                acts.push(Act::Look(p));
            }
        }
    });
    ui.add_space(8.);
    ui.label(RichText::new("When to show each panel").font(bold(15.)));
    ui.add_space(4.);
    let was = std::mem::replace(&mut ui.spacing_mut().interact_size.y, 31.);
    for (name, open, pin) in pins {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(104., 31.), Sense::hover());
            cut(ui, name, FontId::proportional(14.), if *open { c::text() } else { c::dim() }, pos2(r.min.x, r.center().y - 9.), 104.);
            // A pinned panel must be open, or there is nothing to show.
            ui.push_id(*name, |ui| {
                if seg(ui, pin, &PINS) && *pin != Pin::Off {
                    *open = true;
                }
            });
        });
    }
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(200., 31.), Sense::hover());
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, "Mistakes after each map", FontId::proportional(14.), c::text());
        seg(ui, pop, &[(true, "Show"), (false, "Hide")]);
    });
    ui.spacing_mut().interact_size.y = was;
    ui.add_space(10.);
    ui.label(RichText::new("Background opacity").font(bold(15.)));
    seg(ui, op, &[(0., "0%"), (0.25, "25%"), (0.5, "50%"), (0.75, "75%"), (1., "100%")]);
    ui.add_space(6.);
    ui.label(RichText::new("Size of everything").font(bold(15.)));
    seg(ui, scale, &[(0.85, "85%"), (1., "100%"), (1.25, "125%"), (1.5, "150%")]);
    dim(ui, "Aa on a panel changes only that panel.");
    ui.add_space(6.);
    ui.label(RichText::new("Theme").font(bold(15.)));
    picker(ui);
    ui.add_space(8.);
    dim(ui, format!("{hot} opens and closes the overlay. Alt while dragging: no snapping."));
    ui.add_space(4.);
    if ui.button("Open launcher").clicked() {
        acts.push(Act::Launcher(vec![]));
    }
}
