//! Contents of the overlay windows.
use crate::{
    form::{self, MAPS, Mood, PARTS},
    analyzer::{Aim, Analysis, HighAr, LowAr, Skill, Speed, Stamina},
    config::{self, Counter, Get, Layout},
    engine::{Hub, Io, Kind, State, Work},
    maps::Maps,
    mods::Class,
    recommend::Goal,
    images::{self, Images, Job},
    session::{Attempt, End, Session},
    kit::{Cover, FOOT, above, but, chip, cover, foot, group, tiles, tip, title},
    signs::{Sign, sign},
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

/// Pages of the Player widget.
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Part {
    #[default]
    All,
    Skills,
    Loss,
    Retry,
    Progress,
}
pub enum Act {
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
    Find(crate::recommend::Key),
    More,
    Old,
    Start,
    Practice(String, Option<f64>),
    Look(Preset),
    Quit,
    /// Open the launcher with these arguments.
    Launcher(Vec<String>),
    Send(crate::send::Item),
}
#[derive(Clone, Copy)]
pub enum Preset {
    Play,
    Train,
    Stream,
    Reset,
}
#[derive(Clone, Copy, PartialEq, Default)]
enum MapTab {
    #[default]
    Map,
    Last,
}
pub enum PoolEdit {
    Pick(usize),
    New,
    Rename(String),
    Delete,
    Remove(usize),
}
pub struct Hud {
    pub hub: Arc<Hub>,
    pub images: Images,
    wm: Wm,
    layout: Layout,
    maps: Maps,
    part: Part,
    map_tab: MapTab,
    /// Plays so far. A new one puts a dot on the Last play tab, and nothing opens by itself.
    seen: usize,
    fresh: bool,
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
pub fn head(ui: &mut Ui, t: &str) {
    ui.add_space(8.);
    ui.label(RichText::new(t).font(bold(13.5)));
}
pub fn dim(ui: &mut Ui, t: impl Into<String>) {
    ui.label(RichText::new(t).color(c::dim()));
}
pub fn note(ui: &mut Ui, title: Option<&str>, t: &str) {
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
/// A name on the left and a choice next to it.
pub fn line<T: PartialEq + Copy>(ui: &mut Ui, name: &str, w: f32, v: &mut T, items: &[(T, &str)]) -> bool {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(w, 20.), Sense::hover());
        let e = ui.scope(|ui| seg(ui, v, items));
        cut(ui, name, FontId::proportional(14.), c::dim(), pos2(r.min.x, e.response.rect.center().y - 9.), w);
        e.inner
    }).inner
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
pub fn type_name(s: Skill) -> &'static str {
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
    let half = ((s.y - crate::wm::DOCK - 40.) / 2.).clamp(300., 560.);
    let mut w = vec![
        Win::new("pp", "pp counter", r(24., s.y - 220., 250., 150.), vec2(170., 92.)),
        Win::new("main", "Player", r(24., 24., 400., (s.y - 260.).clamp(200., 590.)), vec2(330., 200.)),
        Win::new("maps", "Maps", r((s.x - 624.).max(24.), 24., 600., (s.y - 130.).clamp(300., 860.)), vec2(496., 300.)),
        Win::new("session", "Session", r(460., 24., 400., half), vec2(340., 240.)),
        Win::new("map", "Current map", r(460., 40. + half, 400., half), vec2(340., 240.)),
        Win::new("look", "Customize", r(s.x / 2. - 215., (s.y / 2. - 300.).max(10.), 430., (s.y - 120.).clamp(300., 620.)), vec2(400., 200.)),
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
        Self { hub, images, wm, layout, maps: Maps::default(), part: Part::All, map_tab: MapTab::Map, seen: 0, fresh: false, toasts, save_at: None, was_menu: false, send: None }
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
            if menu && self.maps.due(&st) {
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
            self.wm.playing = st.tick.play;
            let op = self.layout.opacity;
            let s = &*st;
            if s.session.plays.len() != self.seen {
                self.fresh = s.session.plays.len() > self.seen && s.last.is_some();
                self.seen = s.session.plays.len();
            }
            // Nothing to show before a map: no empty box either.
            let cnt = self.wm.counter;
            if menu || !s.game || s.tick.live || cnt.before.contains(&true) {
                self.wm.show(ctx, 0, menu, op, |ui| pp(ui, s, &cnt));
            }
            let part = &mut self.part;
            self.wm.show(ctx, 1, menu, op, |ui| player(ui, s, part, menu, &mut acts));
            let maps = &mut self.maps;
            self.wm.show(ctx, 2, menu, op, |ui| maps.show(ui, s, menu, images, &mut acts));
            self.wm.show(ctx, 3, menu, op, |ui| session(ui, s, menu, images, time, &mut acts));
            let hot = hub.cfg.hotkey.text();
            let (tab, send, fresh) = (&mut self.map_tab, &mut self.send, &mut self.fresh);
            self.wm.show(ctx, 4, menu, op, |ui| {
                // It is on the screen already: nothing to point at.
                *fresh &= !(menu && *tab == MapTab::Last);
                if menu {
                    tabs_with(ui, tab, &[(MapTab::Map, "Map"), (MapTab::Last, "Last play")], fresh.then_some(MapTab::Last));
                }
                ui.push_id(*tab as u8, |ui| match tab {
                    MapTab::Map => map(ui, s, menu, images, &mut acts),
                    MapTab::Last => {
                        match send {
                            Some(p) if menu => {
                                let at = ui.cursor().min;
                                cut(ui, &format!("Send: {}", p.item.title), bold(15.), c::text(), at, ui.available_width() - 4.);
                                ui.add_space(26.);
                                let h = ui.available_height();
                                if p.show(ui, images, h) {
                                    *send = None;
                                }
                            }
                            _ => last(ui, s, menu, &hot, images, &mut acts),
                        }
                    }
                });
            });
            let (mut o, mut z) = (op, self.layout.scale);
            // Read again: the small window of the counter may have changed it in this frame.
            let mut cnt = self.wm.counter;
            let mut pins: Vec<_> = self.wm.wins.iter().filter(|w| w.id != "look").map(|w| (w.title, w.open, w.pin)).collect();
            self.wm.show(ctx, 5, menu, op, |ui| scroll(ui, |ui| look(ui, &mut o, &mut z, &mut cnt, &mut pins, &hot, &mut acts)));
            for (w, (_, open, pin)) in self.wm.wins.iter_mut().filter(|w| w.id != "look").zip(pins) {
                if (w.open, w.pin) != (open, pin) {
                    (w.open, w.pin, self.wm.dirty) = (open, pin, true);
                }
            }
            if cnt != self.wm.counter {
                (self.wm.counter, self.wm.dirty) = (cnt, true);
            }
            if (o, z) != (op, self.layout.scale) {
                (self.layout.opacity, self.layout.scale) = (o, z);
                self.wm.dirty = true;
            }
            if menu {
                match self.bar(ctx, screen.x / self.layout.scale) {
                    Some(true) => st.menu = false,
                    Some(false) => acts.push(Act::Launcher(vec![])),
                    None => {}
                }
                ctx.request_repaint_after(Duration::from_secs(1));
            }
        }
        self.show_toasts(ctx);
        for a in acts {
            match a {
                Act::Rec => hub.recommend(self.maps.q),
                Act::Weak | Act::Today => {
                    self.maps.open(if matches!(a, Act::Today) { Goal::Today } else { Goal::Weak });
                    self.wm.wins[2].open = true;
                    ctx.move_to_top(egui::LayerId::new(Order::Middle, Id::new(self.wm.wins[2].id)));
                    self.wm.dirty = true;
                    ctx.request_repaint();
                }
                Act::Find(k) => hub.find(k),
                Act::More => hub.find_more(),
                Act::Old => hub.old(self.maps.old.0, self.maps.old.1),
                Act::Practice(map, at) => hub.practice(map.into(), at),
                Act::Send(i) => {
                    let hub = hub.clone();
                    self.send = Some(crate::send::Picker::new(i, move || hub.wake()));
                }
                Act::Look(p) => self.preset(p, screen),
                Act::Quit => hub.update(|s| s.quit = true),
                Act::Save | Act::Start => {
                    let name = hub.update(|s| {
                        let (name, maps, fresh) = s.rec.as_ref()?.pool(&self.maps.q)?;
                        let n = s.pools.add(&name, maps, fresh);
                        s.toasts.push((if n > 0 { format!("{n} maps added to \"{name}\"") } else { format!("These maps are already in \"{name}\"") }, Kind::Ok));
                        Some(name)
                    });
                    if name.is_some() {
                        hub.io(Io::Pools(name));
                        self.maps.tab = crate::maps::Tab::Pools;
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
                Act::PoolEdit(PoolEdit::Rename(name)) => match hub.update(|s| s.pools.rename(&name)) {
                    Ok(Some((old, new))) => hub.io(Io::Rename(old, new)),
                    Ok(None) => {}
                    Err(e) => {
                        hub.toast(e, Kind::Bad);
                        self.maps.name_it(name);
                    }
                },
                Act::PoolEdit(e) => {
                    let new = matches!(e, PoolEdit::New);
                    hub.update(|s| match e {
                        PoolEdit::Pick(i) => s.pools.now = i,
                        PoolEdit::New => s.pools.create(),
                        PoolEdit::Delete => s.pools.delete(),
                        PoolEdit::Remove(i) => s.pools.remove(i),
                        PoolEdit::Rename(_) => {}
                    });
                    if let Some(n) = hub.state.lock().pools.current().filter(|_| new).map(|p| p.name.clone()) {
                        self.maps.name_it(n);
                    }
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
                (self.layout.wins, self.layout.counter) = (self.wm.layout(), self.wm.counter);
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
                (self.wm.wins, self.wm.counter) = (windows(screen), Counter::default());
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
    /// The buttons at the bottom: windows, widgets, and the rest. Returns: true to close the overlay, false to open the launcher.
    fn bar(&mut self, ctx: &Context, width: f32) -> Option<bool> {
        const H: f32 = 54.;
        const PAD: f32 = 5.;
        /// Room for the names of the groups: they sit on the upper edge.
        const CAP: f32 = 9.;
        // Order of the windows: pp, player, maps, session, current map, customize.
        const PARTS: [(&str, &[(usize, Sign)]); 4] = [("Windows", &[(2, Sign::Maps), (4, Sign::Disc)]), ("Widgets", &[(0, Sign::Gauge), (1, Sign::Person), (3, Sign::Pulse)]), ("", &[(5, Sign::Tune)]), ("", &[(6, Sign::Launcher), (7, Sign::Close)])];
        let mut out = None;
        let w = ((width - 110.) / 8.).clamp(56., 82.);
        let all = PARTS.iter().map(|p| p.1.len() as f32 * w + PAD * 2.).sum::<f32>() + 10. * 3.;
        Area::new(Id::new("bar")).order(Order::Foreground).anchor(Align2::CENTER_BOTTOM, vec2(0., -12.)).fade_in(false).show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(all, H + PAD * 2. + CAP * 1.6), Sense::hover());
            let top = ui.memory(|m| m.areas().top_layer_id(Order::Middle)).map(|l| l.id);
            let mut x = r.min.x;
            for (name, l) in PARTS {
                let b = Rect::from_min_max(pos2(x, r.min.y + CAP), pos2(x + l.len() as f32 * w + PAD * 2., r.max.y));
                ui.painter().rect(b, 14., c::ink(), Stroke::new(1., c::line()), egui::StrokeKind::Inside);
                if !name.is_empty() {
                    let g = ui.painter().layout_no_wrap(name.to_owned(), bold(11.), c::dim());
                    let q = Rect::from_center_size(pos2(b.center().x, b.min.y), vec2(g.size().x + 18., CAP * 2.));
                    ui.painter().rect(q, CAP, c::ink(), Stroke::new(1., c::line()), egui::StrokeKind::Inside);
                    ui.painter().galley(q.center() - g.size() / 2., g, c::dim());
                }
                for (n, (i, s)) in l.iter().enumerate() {
                    let q = Rect::from_min_size(pos2(b.min.x + PAD + w * n as f32, b.max.y - PAD - H), vec2(w, H));
                    let e = ui.interact(q, ui.id().with(("dock", *i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    let (text, open) = match i {
                        6 => ("Launcher", false),
                        7 => ("Close", false),
                        i => (self.wm.wins[*i].title, self.wm.wins[*i].open),
                    };
                    let (hot, p) = (e.hovered(), ui.painter());
                    if open || hot {
                        p.rect_filled(q.shrink2(vec2(1.5, 0.)), 10., if open { c::ink().lerp_to_gamma(c::accent(), if hot { 0.28 } else { 0.18 }) } else { c::hover() });
                    }
                    sign(p, q.center() - vec2(0., 8.), *s, if open { c::accent() } else if hot { c::text() } else { c::dim() }, 0.95);
                    p.text(pos2(q.center().x, q.max.y - 13.), Align2::CENTER_CENTER, text, if open { bold(12.) } else { FontId::proportional(12.) }, if open || hot { c::text() } else { c::dim() });
                    if !e.clicked() {
                        continue;
                    }
                    if *i > 5 {
                        out = Some(*i == 7);
                        continue;
                    }
                    let w = &mut self.wm.wins[*i];
                    let id = Id::new(w.id);
                    w.open = !w.open || top != Some(id);
                    if w.open {
                        ui.ctx().move_to_top(egui::LayerId::new(Order::Middle, id));
                    }
                    self.wm.dirty = true;
                }
                x = b.max.x + 10.;
            }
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
pub fn scroll(ui: &mut Ui, f: impl FnOnce(&mut Ui)) {
    list(ui, ScrollArea::vertical().auto_shrink(false), |ui| {
        f(ui);
        ui.add_space(4.);
    });
}

fn row(ui: &Ui, cx: f32, top: f32, gap: f32, runs: &[(String, FontId, Color32)]) -> f32 {
    let g: Vec<_> = runs.iter().map(|(t, f, c)| ui.painter().layout_no_wrap(t.clone(), f.clone(), *c)).collect();
    // Everything stands on one line of writing.
    let base: Vec<f32> = runs.iter().map(|r| ink(ui.painter(), &r.1).1).collect();
    let line = base.iter().copied().fold(0., f32::max);
    let mut x = cx - (g.iter().map(|g| g.size().x).sum::<f32>() + gap * (g.len() as f32 - 1.)) / 2.;
    let h = g.iter().zip(&base).map(|(g, b)| line - b + g.size().y).fold(0., f32::max);
    for ((g, r), b) in g.into_iter().zip(runs).zip(base) {
        let (w, y) = (g.size().x, top + line - b);
        ui.painter().galley(pos2(x, y), g, r.2);
        x += w + gap;
    }
    h
}
/// The counter fills the window: its text grows with it, more so if there is less of it.
fn pp(ui: &mut Ui, s: &State, show: &Counter) {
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
        const CELL: Vec2 = vec2(131., 74.);
        let l: Vec<_> = [("95%", t.pp_at[0]), ("97%", t.pp_at[1]), ("99%", t.pp_at[2]), ("SS", t.pp_at[3])].into_iter().zip(show.before).filter(|x| x.1).map(|x| x.0).collect();
        // In one row or in two, whichever gives larger text.
        let size = |rows: usize| (r.width() / (CELL.x * l.len().div_ceil(rows).max(1) as f32)).min(r.height() / (CELL.y * rows as f32));
        let rows = if l.len() > 2 && size(2) > size(1) { 2 } else { 1 };
        let k = size(rows).clamp(0.4, 4.);
        let cols = l.len().div_ceil(rows).max(1);
        for (n, line) in l.chunks(cols).enumerate() {
            let y = c.y + CELL.y * k * (n as f32 - rows as f32 / 2.);
            for (i, (name, pp)) in line.iter().enumerate() {
                let x = c.x + r.width() / cols as f32 * (i as f32 + 0.5 - line.len() as f32 / 2.);
                let h = row(ui, x, y, 0., &[label(name, k)]);
                row(ui, x, y + h, 4. * k, &[(v(*pp), num(42. * k), c::text()), ("pp".into(), num(15. * k), c::accent())]);
            }
        }
        return;
    }
    let second: Vec<_> = [("FC", t.fc, show.fc), ("SS", t.ss, show.ss), ("UR", t.ur, show.ur)].into_iter().filter(|x| x.2).collect();
    // Widths are fixed, or the text would change its size with every digit.
    let wide = [130., second.len() as f32 * 70., show.acc as u8 as f32 * 74. + show.hits as u8 as f32 * 76. + show.miss as u8 as f32 * 48.];
    let lines = 1 + (wide[1] > 0.) as usize + (wide[2] > 0.) as usize;
    let h = [60., 82., 104.][lines - 1];
    let k = (r.width() / wide.into_iter().fold(0., f32::max)).min(r.height() / h).clamp(0.45, 5.);
    let mut y = c.y - h / 2. * k;
    y += row(ui, c.x, y, 6. * k, &[(format!("{:.0}", t.pp), num(48. * k), c::text()), ("pp".into(), num(18. * k), c::accent())]);
    let n = |t: String, c| (t, num(16. * k), c);
    if !second.is_empty() {
        let l: Vec<_> = second.iter().enumerate().flat_map(|(i, (name, x, _))| [label(&format!("{}{name}", if i > 0 { " " } else { "" }), k), n(v(*x), c::text())]).collect();
        y += row(ui, c.x, y, 6. * k, &l);
    }
    let mut l = vec![];
    if show.acc {
        l.push(n(format!("{:.2}%", t.acc), c::text()));
    }
    if show.hits {
        l.extend([n(t.n100.to_string(), c::green()), n(t.n50.to_string(), c::amber())]);
    }
    if show.miss {
        l.push(n(format!("{}x", t.miss), c::red()));
    }
    if !l.is_empty() {
        row(ui, c.x, y + 2. * k, 12. * k, &l);
    }
}
/// Switches for the pp counter. True: something was changed.
pub fn counter(ui: &mut Ui, v: &mut Counter) -> bool {
    let was = *v;
    let title = |ui: &mut Ui, t: &str| _ = ui.label(RichText::new(t).font(bold(13.)));
    title(ui, "During a map");
    let mut l = v.level();
    ui.scope(|ui| {
        // A popup has narrow buttons.
        ui.spacing_mut().button_padding = vec2(10., 4.);
        if seg(ui, &mut l, &[0, 1, 2].map(|i| (Some(i), Counter::LEVELS[i].0))) && let Some(i) = l {
            v.set_level(i);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(5., 5.);
        for (t, on) in v.parts() {
            switch(ui, t, on);
        }
    });
    ui.add_space(3.);
    title(ui, "Before a map");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(5., 5.);
        for (t, on) in ["95%", "97%", "99%", "SS"].into_iter().zip(&mut v.before) {
            switch(ui, t, on);
        }
    });
    *v != was
}
/// A small button that is on or off.
fn switch(ui: &mut Ui, t: &str, on: &mut bool) {
    let g = ui.painter().layout_no_wrap(t.to_owned(), bold(13.), if *on { c::on_accent() } else { c::dim() });
    let (r, e) = ui.allocate_exact_size(vec2(g.size().x + 20., 26.), Sense::click());
    ui.painter().rect_filled(r, 13., if *on { c::accent() } else if e.hovered() { c::hover() } else { c::raise() });
    ui.painter().galley(r.center() - g.size() / 2., g, c::text());
    if e.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        *on = !*on;
    }
}

pub fn progress(ui: &mut Ui, t: &Training) {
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
fn player(ui: &mut Ui, s: &State, page: &mut Part, menu: bool, acts: &mut Vec<Act>) {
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
    if menu {
        tabs(ui, page, &[(Part::All, "Overview"), (Part::Skills, "Skills"), (Part::Loss, "Lost pp"), (Part::Retry, "Retry"), (Part::Progress, "Progress")]);
        ui.add_space(4.);
        if *page != Part::All {
            ui.push_id(*page as u8, |ui| {
                scroll(ui, |ui| match page {
                    Part::All => {}
                    Part::Skills => part_skills(ui, a, s.source),
                    Part::Loss => part_loss(ui, a),
                    Part::Retry => {
                        if let Some(c) = part_retry(ui, a, None).map(|i| &a.chokes[i]) {
                            acts.push(Act::Click(c.set, c.id, format!("{} [{}]", c.title, c.version), None));
                        }
                    }
                    Part::Progress => progress(ui, &s.training),
                })
            });
            return;
        }
    }
    above(ui, if menu { FOOT } else { 0. }, |ui| {
        // In a low window the chart gets smaller before the list has to scroll.
        let chart = (ui.available_height() - 210.).clamp(178., 236.);
        scroll(ui, |ui| overview(ui, s, a, chart));
    });
    if menu {
        match foot(ui, &[but(Sign::Target, "Train weak spots").main().hint("Find maps for your weakest skill"), but(Sign::Refresh, "Refresh").on(!s.loading).hint("Read your scores again")]) {
            Some(0) => acts.push(Act::Weak),
            Some(_) => acts.push(Act::Analyze),
            None => {}
        }
    }
}
fn overview(ui: &mut Ui, s: &State, a: &Analysis, chart: f32) {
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

    radar(ui, a, chart);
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
    tiles(ui, &[("Comfort", format!("{:.2}★", a.comfort), c::text()), ("Accuracy", format!("{:.2}%", a.acc), c::text()), ("Top 5", format!("{:.0} pp", a.level), c::text())]);
    if let Some(n) = &s.note {
        ui.add_space(6.);
        note(ui, None, n);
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
pub fn radar(ui: &mut Ui, a: &Analysis, h: f32) {
    use crate::analyzer::{Accuracy, Consistency};
    let order = [Aim, HighAr, Speed, Stamina, Consistency, Accuracy, LowAr];
    let axes: Vec<(Skill, f32)> = order.iter().filter_map(|k| Some((*k, a.skills.iter().find(|s| s.skill == *k)?.value? as f32))).collect();
    if axes.len() < 3 {
        return skills(ui, a);
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    // The names stand outside of the web.
    let (c, rad) = (r.center() + vec2(0., 5.), (h / 2. - 31.).min(r.width() / 2. - 68.));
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
pub fn part_skills(ui: &mut Ui, a: &Analysis, source: &str) {
    skills(ui, a);
    ui.add_space(6.);
    dim(ui, format!("100: as good as your overall top 5. Based on {} plays {source}.", a.count));
    ui.add_space(12.);
    ui.label(RichText::new("What to work on").font(bold(15.)));
    ui.add_space(4.);
    for k in &a.weak {
        work(ui, k.name(), k.tip());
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
pub fn work(ui: &mut Ui, title: &str, t: &str) {
    let w = ui.available_width();
    let g = ui.painter().layout(t.to_owned(), FontId::proportional(13.5), c::text(), w - 28.);
    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y + 38.), Sense::hover());
    ui.painter().rect_filled(r, 8., c::raise());
    ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(0., 8.), vec2(3., r.height() - 16.)), 1.5, c::amber());
    ui.painter().text(r.min + vec2(14., 8.), Align2::LEFT_TOP, title, bold(14.), c::amber());
    ui.painter().galley(r.min + vec2(14., 28.), g, c::text());
}
pub fn part_loss(ui: &mut Ui, a: &Analysis) {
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
    work(ui, if miss > acc { "Misses cost you more" } else { "Accuracy costs you more" }, k.tip());
}
/// Covers for the rows, and where the map of a set is on this computer.
pub type Covers<'a> = (&'a mut crate::images::Images, &'a dyn Fn(i32) -> Option<std::path::PathBuf>);
/// Plays that were close to an FC. Returns the one that was clicked.
pub fn part_retry(ui: &mut Ui, a: &Analysis, images: Option<Covers>) -> Option<usize> {
    if a.chokes.is_empty() {
        dim(ui, "No plays with 1–3 misses that would add pp. Nice and clean.");
        return None;
    }
    ui.label(RichText::new("Close to an FC").font(bold(15.)));
    dim(ui, "What an FC would add to your total pp. Click a play to open its map.");
    ui.add_space(8.);
    chokes(ui, &a.chokes, images)
}
pub fn chokes(ui: &mut Ui, l: &[crate::analyzer::Choke], mut images: Option<Covers>) -> Option<usize> {
    let mut hit = None;
    let top = l.first()?.gain;
    for (i, c) in l.iter().enumerate() {
        let (r, e) = ui.allocate_exact_size(vec2(ui.available_width(), 58.), Sense::click());
        let e = e.on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(r, 8., if e.hovered() { c::hover() } else { c::raise() });
        let mut x = r.min.x + 12.;
        if r.width() > 320. && let Some(t) = images.as_mut().and_then(|(m, file)| m.get(&format!("card{}", c.set), || crate::images::Job::card(c.set, file(c.set)))) {
            crate::images::fade(ui, &t, Rect::from_min_size(r.min, vec2(96., r.height())), 8, 44.);
            x = r.min.x + 104.;
        }
        // The arrow says that the row can be opened.
        let (q, col) = (pos2(r.max.x - 15., r.center().y), if e.hovered() { c::accent() } else { c::dim() });
        ui.painter().add(egui::Shape::line(vec![q + vec2(-3., -5.), q + vec2(2., 0.), q + vec2(-3., 5.)], Stroke::new(2., col)));
        let end = r.max.x - 30.;
        let a = ui.painter().text(pos2(end, r.min.y + 9.), Align2::RIGHT_TOP, format!("+{:.1}", c.gain), num(17.), c::green());
        let b = ui.painter().text(pos2(end, r.min.y + 31.), Align2::RIGHT_TOP, format!("{:.0} → {:.0} pp", c.pp, c.fc), FontId::proportional(13.), c::dim());
        cut(ui, &c.title, bold(14.), c::text(), pos2(x, r.min.y + 9.), a.min.x - x - 12.);
        let w = cut(ui, &format!("{} miss{}", c.misses, if c.misses == 1 { "" } else { "es" }), FontId::proportional(13.), c::red(), pos2(x, r.min.y + 31.), b.min.x - x - 10.) + 8.;
        cut(ui, &c.version, FontId::proportional(13.), c::dim(), pos2(x + w, r.min.y + 31.), b.min.x - x - w - 10.);
        ui.painter().rect_filled(Rect::from_min_size(pos2(x, r.max.y - 4.), vec2((end - x) * c.gain / top, 2.)), 1., c::green());
        if e.clicked() {
            hit = Some(i);
        }
    }
    hit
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

/// True: a tab was clicked, the open one too.
pub fn tabs<T: PartialEq + Copy>(ui: &mut Ui, v: &mut T, l: &[(T, &str)]) -> bool {
    tabs_with(ui, v, l, None)
}
/// The same with a dot on the tab that has something new.
fn tabs_with<T: PartialEq + Copy>(ui: &mut Ui, v: &mut T, l: &[(T, &str)], dot: Option<T>) -> bool {
    let mut hit = false;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
    let w = (r.width() / l.len() as f32).min(150.);
    ui.painter().hline(r.x_range(), r.max.y, Stroke::new(1., c::line()));
    // All names have one size, the one that the longest needs.
    let long = l.iter().map(|(_, t)| ui.painter().layout_no_wrap((*t).to_owned(), bold(14.), c::text()).size().x).fold(1f32, f32::max);
    let size = 14. * ((w - 8.) / long).min(1.);
    for (i, (k, t)) in l.iter().enumerate() {
        let b = Rect::from_min_size(r.min + vec2(w * i as f32, 0.), vec2(w, 30.));
        let e = ui.interact(b, ui.id().with(("tab", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = *v == *k;
        let q = ui.painter().text(b.center(), Align2::CENTER_CENTER, t, bold(size), if on || e.hovered() { c::text() } else { c::dim() });
        if dot == Some(*k) {
            ui.painter().circle_filled(q.right_top() + vec2(5., 4.), 3.5, c::accent());
        }
        if on {
            ui.painter().hline(b.shrink2(vec2(10., 0.)).x_range(), r.max.y - 1., Stroke::new(3., c::accent()));
        }
        if e.clicked() {
            (*v, hit) = (*k, true);
        }
    }
    ui.add_space(4.);
    hit
}
fn score_color(v: f32) -> Color32 {
    if v >= 95. { c::green() } else if v >= 84. { c::amber() } else { c::red() }
}
/// Today's form in one card. Returns what the warm-up should train.
fn form_block(ui: &mut Ui, s: &State, a: &Analysis, f: Option<&form::Form>) {
    let n = f.map_or(0, |f| f.maps.len());
    let few = 3 - n.min(2);
    let (title, text, col) = match f.map_or(Mood::Few, |f| f.mood) {
        Mood::Few => ("Not enough maps yet", format!("Play {few} more map{} to see your form. Start easy.", if few == 1 { "" } else { "s" }), c::bar()),
        Mood::Easy => ("Warming up", "Clean so far, but the maps were easy. Try one at your level.".into(), c::blue()),
        Mood::Cold => ("Still cold", "Below your usual. Do not chase pp yet.".into(), c::blue()),
        Mood::Close => ("Almost there", "A couple more maps and you are ready.".into(), c::amber()),
        Mood::Ready => ("In form", "You play at your usual level. Go for it.".into(), c::green()),
        Mood::Tired => ("Getting tired", "The last three maps were worse than the first three. Take a break.".into(), c::red()),
    };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 132.), Sense::hover());
    ui.painter().rect(r, 12., c::ink().lerp_to_gamma(col, 0.12), Stroke::new(1., c::ink().lerp_to_gamma(col, 0.35)), egui::StrokeKind::Inside);
    let (c, rad) = (r.min + vec2(68., 68.), 48.);
    let part = std::f32::consts::PI * 1.5 / MAPS as f32;
    for i in 0..MAPS {
        let from = std::f32::consts::PI * 0.75 + part * i as f32 + 0.05;
        let pts: Vec<_> = (0..=10).map(|k| c + Vec2::angled(from + (part - 0.1) * k as f32 / 10.) * rad).collect();
        let m = f.and_then(|f| f.maps.get(i));
        ui.painter().add(egui::Shape::line(pts, Stroke::new(8., m.map_or(c::hover(), |m| score_color(m.score)))));
        if let Some(m) = m {
            let q = c + Vec2::angled(from + part / 2. - 0.05) * rad;
            let end = if m.end == End::Pass { "" } else { ", not finished" };
            ui.interact(Rect::from_center_size(q, Vec2::splat(26.)), ui.id().with(("seg", i)), Sense::hover()).on_hover_text(format!("{} {:.2}★: {:.0}{end}", m.title, m.stars, m.score));
        }
    }
    let p = ui.painter();
    p.text(c - vec2(0., 3.), Align2::CENTER_CENTER, f.filter(|_| n >= 3).map_or("–".into(), |f| format!("{:.0}", f.score)), num(33.), c::text());
    p.text(c + vec2(0., 21.), Align2::CENTER_CENTER, "form", FontId::proportional(12.5), c::dim());
    p.text(c + vec2(0., 45.), Align2::CENTER_CENTER, format!("{n} of {MAPS}"), FontId::proportional(12.), c::dim());

    let x = r.min.x + 138.;
    let w = r.max.x - x - 14.;
    cut(ui, title, bold(18.), if col == c::bar() { c::text() } else { col }, pos2(x, r.min.y + 13.), w);
    let g = ui.painter().layout(text, FontId::proportional(13.), c::text(), w);
    ui.painter().galley(pos2(x, r.min.y + 39.), g, c::text());
    let level = f.filter(|_| n >= 3).map_or(a.comfort, |f| f.level);
    let y = r.max.y - 24.;
    let e = put(ui.painter(), pos2(x, y), Align2::LEFT_CENTER, &format!("{level:.2}★"), num(23.), c::text()).max.x;
    let t = if n >= 3 { format!("your level today, usual {:.2}★", a.comfort) } else { "your usual level".into() };
    let t = if e + 8. + 190. > r.max.x && n >= 3 { format!("usual {:.2}★", a.comfort) } else { t };
    put(ui.painter(), pos2(e + 8., y + 2.), Align2::LEFT_CENTER, &t, FontId::proportional(12.5), c::dim());

    let Some(f) = f.filter(|_| n >= 3) else { return };
    let _ = s;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.), Sense::hover());
    ui.painter().rect_filled(r, 10., c::panel());
    let w = (r.width() - 12.) / PARTS.len() as f32;
    for (i, (name, v)) in PARTS.iter().zip(f.parts).enumerate() {
        let b = Rect::from_min_size(r.min + vec2(6. + w * i as f32, 0.), vec2(w, r.height())).shrink2(vec2(7., 0.));
        let p = ui.painter();
        p.text(pos2(b.min.x, b.min.y + 16.), Align2::LEFT_CENTER, *name, FontId::proportional(12.), c::dim());
        p.text(pos2(b.min.x, b.min.y + 33.), Align2::LEFT_CENTER, v.map_or("–".into(), |v| format!("{v:.0}")), num(17.), v.map_or(c::dim(), score_color));
        let t = Rect::from_min_max(pos2(b.min.x, b.max.y - 14.), pos2(b.max.x, b.max.y - 9.));
        let k = |v: f32| t.min.x + t.width() * ((v - 40.) / 75.).clamp(0.03, 1.);
        p.rect_filled(t, 2.5, c::hover());
        if let Some(v) = v {
            p.rect_filled(t.with_max_x(k(v)), 2.5, score_color(v));
        }
        p.vline(k(100.), t.min.y - 2.0..=t.max.y + 2., Stroke::new(1.5, c::text()));
    }
    ui.interact(r, ui.id().with("parts"), Sense::hover()).on_hover_text("100 and the white line: your usual level");
}
fn session(ui: &mut Ui, st: &State, menu: bool, images: &mut Images, now: f64, acts: &mut Vec<Act>) {
    let s = &st.session;
    let f = st.analysis.as_ref().and_then(|a| form::check(&s.plays, a));
    above(ui, if menu { FOOT } else { 0. }, |ui| {
        scroll(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            match &st.analysis {
                Some(a) => form_block(ui, st, a, f.as_ref()),
                None => tip(ui, Sign::Pulse, c::dim(), "Your form shows up here once your scores are analysed."),
            }
            let gain = |v: f32| if v > 0. { c::green() } else if v < 0. { c::red() } else { c::text() };
            let (pg, rg) = (s.pp_gain(), s.rank_gain().map(|r| r as f32));
            let of = |v: Option<f32>| (v.map_or("–".into(), signed), v.map_or(c::dim(), gain));
            let ((pp, pc), (rank, rc)) = (of(pg), of(rg));
            tiles(ui, &[("Total pp", pp, pc), ("Rank", rank, rc), ("Passed", format!("{} / {}", s.passes().count(), s.plays.len()), c::text()), ("Time", clock((now - s.start) as f32), c::text())]);
            s.tips(now).iter().for_each(|t| tip(ui, Sign::Clock, c::amber(), t));
            if s.plays.is_empty() {
                return;
            }
            title(ui, "Plays", &if s.plays.len() > 1 { format!("{} this session", s.plays.len()) } else { String::new() });
            s.plays.iter().enumerate().rev().take(20).for_each(|(n, p)| play(ui, st, n, p, menu, images, acts));
        });
    });
    if menu {
        let t = f.as_ref().and_then(|f| f.focus).map_or("Warm-up".to_owned(), |k| format!("Warm-up: {}", type_name(k)));
        match foot(ui, &[but(Sign::Play, &t).main().on(st.analysis.is_some()).hint("A pool of maps for today"), but(Sign::Refresh, "Start over").on(!s.plays.is_empty()).hint("Clear this session")]) {
            Some(0) => acts.push(Act::Today),
            Some(_) => acts.push(Act::ResetSession),
            None => {}
        }
    }
}
/// One play of the session.
fn play(ui: &mut Ui, st: &State, n: usize, p: &Attempt, menu: bool, images: &mut Images, acts: &mut Vec<Act>) {
    const PIC: f32 = 96.;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::hover());
    if !ui.is_rect_visible(r) {
        return;
    }
    let can = menu && p.id > 0 && p.set > 0;
    let e = ui.interact(r, ui.id().with(("play", n)), if can { Sense::click() } else { Sense::hover() });
    ui.painter().rect_filled(r, 10., if can && e.hovered() { c::hover() } else { c::panel() });
    let key = if p.set > 0 { format!("card{}", p.set) } else { p.path.clone() };
    if let Some(t) = images.get(&key, || Job::card(p.set, Some(p.path.clone().into()))) {
        images::fade(ui, &t, Rect::from_min_size(r.min, vec2(PIC, r.height())), 10, 40.);
    }
    star_pill(ui.painter(), pos2(r.min.x + 7., r.max.y - 26.), p.stars, false);
    let (x, right) = (r.min.x + PIC + 3., r.max.x - 12.);
    let v = st.analysis.as_ref().and_then(|a| form::check(std::slice::from_ref(p), a)).map(|f| f.score);
    let a = ui.painter().text(pos2(right, r.min.y + 17.), Align2::RIGHT_CENTER, format!("{:.2}%", p.acc), num(15.), v.map_or(c::text(), score_color)).min.x;
    let b = ui.painter().text(pos2(right, r.max.y - 16.), Align2::RIGHT_CENTER, format!("{:.0} pp", p.pp), num(13.), c::dim()).min.x;
    cut(ui, &p.title, bold(14.), c::text(), pos2(x, r.min.y + 7.), a - x - 10.);
    let (t, col) = match p.end {
        End::Pass => ("Passed", c::green()),
        End::Fail => ("Failed", c::red()),
        End::Retry => ("Restarted", c::dim()),
        End::Quit => ("Left", c::dim()),
    };
    let w = chip(ui, t, col, pos2(x, r.max.y - 25.));
    cut(ui, &format!("[{}]", p.version), FontId::proportional(12.5), c::dim(), pos2(x + w + 7., r.max.y - 24.5), b - x - w - 17.);
    if can && e.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Open this map in osu!").clicked() {
        acts.push(Act::Click(p.set, p.id, format!("{} [{}]", p.title, p.version), None));
    }
}

/// "Title [Version] +HD" in parts.
fn parts_of(t: &str) -> (&str, &str, &str) {
    let (t, mods) = match t.rsplit_once("] +") {
        Some((a, m)) => (a, m),
        None => (t.strip_suffix(']').unwrap_or(t), ""),
    };
    let (title, version) = t.split_once(" [").unwrap_or((t, ""));
    (title, version, mods)
}
fn last(ui: &mut Ui, s: &State, menu: bool, hot: &str, images: &mut Images, acts: &mut Vec<Act>) {
    let Some(l) = &s.last else {
        return nothing(ui, Sign::Disc, "No plays yet", "Finish a map, and its mistakes will show up here.");
    };
    let file = l.replay.as_ref();
    above(ui, if menu && file.is_some() { FOOT } else { 0. }, |ui| {
        scroll(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            let p = s.session.plays.iter().rev().find(|p| p.md5 == l.md5);
            let (name, version, mods) = parts_of(&l.title);
            cover(ui, &Cover { set: p.map_or(0, |p| p.set), path: l.map.clone(), title: name, version, stars: p.map_or(0., |p| p.stars), mods, bad: l.failed, right: Some((format!("{:.2}%", l.acc), "accuracy")) }, images);
            let breaks = l.list.iter().filter(|x| !x.2).count();
            let bad = |n: usize| if n > 0 { c::red() } else { c::green() };
            tiles(ui, &[("UR", format!("{:.0}", l.ur), c::text()), ("Average hit", format!("{:+.0} ms", l.mean.round() + 0.), if l.mean.abs() >= 5. { c::amber() } else { c::text() }), ("Misses", l.misses.to_string(), bad(l.misses as usize)), ("Slider breaks", if file.is_some() { breaks.to_string() } else { "–".into() }, if file.is_some() { bad(breaks) } else { c::dim() })]);
            strip(ui, l, menu, acts);
            tip(ui, if l.list.is_empty() && !l.failed { Sign::Check } else { Sign::Target }, if l.failed { c::red() } else if l.list.is_empty() { c::green() } else { c::accent() }, &l.advice);
            if file.is_none() {
                tip(ui, Sign::Disc, c::dim(), if l.failed { "To keep the replay, press F2 on the fail screen." } else { "No replay yet, so only live data." });
            }
            if l.list.is_empty() {
                return;
            }
            title(ui, "Mistakes", &if file.is_none() { String::new() } else if menu { "Click one to watch it".to_owned() } else { format!("{hot}, then click one to watch it") });
            l.list.iter().for_each(|x| mistake(ui, l, x, menu, acts));
        });
    });
    if let (true, Some(file)) = (menu, file) {
        match foot(ui, &[but(Sign::Play, "Watch replay").main(), but(Sign::Send, "Send to friend")]) {
            Some(0) => acts.extend(watch(l, None)),
            Some(_) => {
                let player = crate::osr::peek(file.clone()).map(|h| h.player).unwrap_or_default();
                acts.push(Act::Send(crate::send::Item { file: file.clone(), title: l.title.clone(), player, acc: l.acc, miss: l.misses }));
            }
            None => {}
        }
    }
}
/// A page without contents.
fn nothing(ui: &mut Ui, s: Sign, name: &str, text: &str) {
    let r = ui.available_rect_before_wrap();
    let c = pos2(r.center().x, r.min.y + (r.height() * 0.4).clamp(50., 150.));
    ui.painter().circle_filled(c, 30., c::raise());
    sign(ui.painter(), c, s, c::dim(), 1.35);
    ui.painter().text(c + vec2(0., 48.), Align2::CENTER_CENTER, name, bold(16.), c::text());
    let g = ui.painter().layout(text.to_owned(), FontId::proportional(13.5), c::dim(), r.width() - 30.);
    ui.painter().galley(pos2(c.x - g.size().x / 2., c.y + 62.), g, c::dim());
}
/// The whole play on one line. A click on a mistake shows it in the replay.
fn strip(ui: &mut Ui, l: &crate::review::Last, menu: bool, acts: &mut Vec<Act>) {
    use crate::judge::Res;
    let live = menu && l.replay.is_some();
    let (r, e) = ui.allocate_exact_size(vec2(ui.available_width(), 58.), if live { Sense::click() } else { Sense::hover() });
    ui.painter().rect_filled(r, 10., c::panel());
    let (a, b, low) = (r.min.x + 12., r.max.x - 12., r.max.y - 10.);
    for i in 1..4 {
        ui.painter().vline(a + (b - a) * i as f32 / 4., r.min.y + 8.0..=low, Stroke::new(1., c::raise()));
    }
    ui.painter().hline(a..=b, low, Stroke::new(1., c::line()));
    let at = |k: f32| a + (b - a) * k;
    // The same order as in the list.
    let bad: Vec<(f32, &(f64, f32, bool, String))> = l.strip.iter().filter(|x| matches!(x.1, Res::Miss | Res::Break)).map(|x| at(x.0)).zip(&l.list).collect();
    let near = e.hover_pos().and_then(|q| bad.iter().filter(|x| (x.0 - q.x).abs() < 9.).min_by(|x, y| (x.0 - q.x).abs().total_cmp(&(y.0 - q.x).abs())));
    for (k, res) in &l.strip {
        let (h, w, c) = match res {
            Res::Miss => (34., 2.5, c::red()),
            Res::Break => (26., 2.5, c::violet()),
            Res::R50 => (15., 1.5, c::amber()),
            _ => (8., 1.5, c::green().gamma_multiply(0.75)),
        };
        let x = at(*k);
        let on = near.is_some_and(|n| n.0 == x && w > 2.);
        ui.painter().vline(x, low - h..=low, Stroke::new(if on { w + 1.5 } else { w }, c));
        if w > 2. {
            ui.painter().circle_filled(pos2(x, low - h), if on { 5.5 } else { 3.5 }, c);
        }
    }
    if let Some((_, (t, sec, miss, why))) = near {
        let text = format!("{} {}{}", clock(*sec), if *miss { "miss" } else { "slider break" }, if why.is_empty() { String::new() } else { format!(": {why}") });
        if (if live { e.on_hover_cursor(egui::CursorIcon::PointingHand) } else { e }).on_hover_text(text).clicked() {
            acts.extend(watch(l, Some(*t)));
        }
    }
}
fn mistake(ui: &mut Ui, l: &crate::review::Last, (t, sec, miss, why): &(f64, f32, bool, String), menu: bool, acts: &mut Vec<Act>) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover());
    if !ui.is_rect_visible(r) {
        return;
    }
    let live = menu && l.replay.is_some();
    let e = ui.interact(r, ui.id().with(("mistake", t.to_bits())), if live { Sense::click() } else { Sense::hover() });
    let hot = menu && e.contains_pointer();
    ui.painter().rect_filled(r, 10., if hot { c::hover() } else { c::panel() });
    let col = if *miss { c::red() } else { c::violet() };
    let b = Rect::from_min_size(r.min + vec2(8., 9.), vec2(54., 28.));
    ui.painter().rect_filled(b, 8., col.gamma_multiply(0.18));
    ui.painter().text(b.center(), Align2::CENTER_CENTER, clock(*sec), num(15.), col);
    let (x, mut right) = (b.max.x + 11., r.max.x - 10.);
    if menu {
        let b = Rect::from_min_size(pos2(r.max.x - 94., r.min.y + 9.), vec2(86., 28.));
        let q = ui.interact(b, ui.id().with(("practice", t.to_bits())), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = q.hovered();
        ui.painter().rect_filled(b, 8., if on { c::accent() } else if hot { c::line() } else { c::raise() });
        let col = if on { c::on_accent() } else { c::text() };
        sign(ui.painter(), b.left_center() + vec2(15., 0.), Sign::Loop, if on { col } else { c::dim() }, 0.56);
        ui.painter().text(b.left_center() + vec2(26., 0.), Align2::LEFT_CENTER, "Practice", bold(12.5), col);
        if q.on_hover_text("This part as a short looped map at 75, 90 and 100% speed").clicked() {
            return acts.push(Act::Practice(l.map.display().to_string(), Some(*t)));
        }
        right = b.min.x - 8.;
    }
    cut(ui, if *miss { "Miss" } else { "Slider break" }, bold(13.5), c::text(), pos2(x, r.min.y + 5.), right - x);
    cut(ui, if l.replay.is_some() { why } else { "Cause unknown: osu! has not saved a replay" }, FontId::proportional(12.5), c::dim(), pos2(x, r.min.y + 23.), right - x);
    if live && e.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        acts.extend(watch(l, Some(*t)));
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
        return if s.game { nothing(ui, Sign::Disc, "No map", "Select a map in osu!") } else { nothing(ui, Sign::Disc, "Connecting to osu!…", "Start the game, and the HUD finds it.") };
    }
    let can = menu && !t.live;
    above(ui, if can { FOOT } else { 0. }, |ui| {
        scroll(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            about_map(ui, s, images);
        });
    });
    if can {
        match foot(ui, &[but(Sign::Play, "Autoplay").main().hint("Watch autoplay in the launcher"), but(Sign::Tune, "Trainer").hint("Change speed, AR, OD, CS and HP"), but(Sign::Loop, "Practice").hint("The hardest 10 seconds as a looped map at 75, 90 and 100% speed")]) {
            Some(0) => acts.push(Act::Launcher(vec!["--auto".into(), t.path.clone()])),
            Some(1) => acts.push(Act::Launcher(vec!["--trainer".into(), t.path.clone()])),
            Some(_) => acts.push(Act::Practice(t.path.clone(), None)),
            None => {}
        }
    }
}
fn about_map(ui: &mut Ui, s: &State, images: &mut Images) {
    let t = &s.tick;
    cover(ui, &Cover { set: t.set, path: t.path.clone().into(), title: &t.title, version: &t.version, stars: t.stars, mods: "", bad: false, right: None }, images);
    if !s.what.tags.is_empty() {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 21.), Sense::hover());
        crate::maps::labels(ui, &s.what.tags, &|_| false, r.min, r.width());
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.), Sense::hover());
        cut(ui, &s.what.inside, FontId::proportional(13.), c::dim(), r.min, r.width());
    }
    tiles(ui, &["95%", "97%", "99%", "SS"].iter().zip(t.pp_at).map(|(k, v)| (*k, if v > 0. { format!("{v:.0}") } else { "–".into() }, c::text())).collect::<Vec<_>>());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
    crate::maps::numbers(ui, &[("", format!("{:.0}", t.bpm), "BPM"), ("", clock(t.length), ""), ("AR", format!("{:.1}", t.ar), ""), ("OD", format!("{:.1}", t.od), ""), ("CS", format!("{:.1}", t.cs), "")], r.min + vec2(3., 18.), r.width() - 6.);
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
        let part = |l: &[Skill]| l.iter().copied().filter(|k| s.what.tags.iter().any(|t| t.skill == Some(*k))).map(type_name).collect::<Vec<_>>().join(" and ");
        let (weak, strong) = (part(&a.weak), part(&a.strong));
        let v = if !weak.is_empty() { format!("{v} It trains your weak spot: {weak}.") } else if !strong.is_empty() { format!("{v} It suits you: {strong}.") } else { v };
        let col = if d > 0.6 { c::red() } else if d > 0.15 { c::amber() } else if d > -0.4 { c::green() } else { c::blue() };
        tip(ui, Sign::Target, col, &v);
    }
}

/// The Customize panel.
fn look(ui: &mut Ui, op: &mut f32, scale: &mut f32, cnt: &mut Counter, pins: &mut [(&str, bool, Pin)], hot: &str, acts: &mut Vec<Act>) {
    ui.spacing_mut().item_spacing.y = 7.;
    group(ui, "Presets", "", |ui| {
        const L: [(Preset, Sign, &str, &str); 4] = [(Preset::Play, Sign::Gauge, "Play", "Only the pp counter during a map"), (Preset::Train, Sign::Target, "Training", "Maps and session stay in song select"), (Preset::Stream, Sign::Eye, "Stream", "pp and current map are always visible"), (Preset::Reset, Sign::Refresh, "Reset all", "Default places and settings of all panels")];
        if let Some(i) = foot(ui, &L.map(|x| but(x.1, x.2).hint(x.3))) {
            acts.push(Act::Look(L[i].0));
        }
    });
    group(ui, "When to show", "What stays on top of the game", |ui| {
        ui.spacing_mut().interact_size.y = 31.;
        ui.spacing_mut().button_padding.x = 9.;
        for (name, open, pin) in pins {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(84., 35.), Sense::hover());
                cut(ui, name, FontId::proportional(14.), if *open { c::text() } else { c::dim() }, pos2(r.min.x, r.center().y - 9.), 86.);
                // A pinned panel must be open, or there is nothing to show.
                ui.push_id(*name, |ui| {
                    if seg(ui, pin, &PINS) && *pin != Pin::Off {
                        *open = true;
                    }
                });
            });
        }
    });
    group(ui, "pp counter", "", |ui| counter(ui, cnt));
    group(ui, "Look", "", |ui| {
        line(ui, "Opacity", 80., op, &[(0., "0%"), (0.25, "25%"), (0.5, "50%"), (0.75, "75%"), (1., "100%")]);
        line(ui, "Size", 80., scale, &[(0.85, "85%"), (1., "100%"), (1.25, "125%"), (1.5, "150%")]);
        ui.add_space(3.);
        picker(ui);
        dim(ui, "Aa on a panel changes only that panel.");
    });
    group(ui, "HUD", "", |ui| {
        dim(ui, format!("{hot} opens and closes the overlay. Alt while dragging: no snapping."));
        ui.add_space(3.);
        // A second click, so that it does not happen by accident.
        let id = ui.id().with("quit");
        let now = ui.input(|i| i.time);
        let sure = ui.data(|d| d.get_temp::<f64>(id)).is_some_and(|t| now - t < 4.);
        if foot(ui, &[but(Sign::Power, if sure { "Click again to stop" } else { "Stop HUD" }).hint("The overlay closes. Start it again from the launcher.")]).is_some() {
            if sure {
                acts.push(Act::Quit);
            }
            ui.data_mut(|d| d.insert_temp(id, now));
        }
        if sure {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
    });
}

#[cfg(test)]
#[test]
fn names_of_plays() {
    assert_eq!(parts_of("Low Orbit [Another]"), ("Low Orbit", "Another", ""));
    assert_eq!(parts_of("A [TV Size] [Kaito's [HD] Extra] +HDDT"), ("A", "TV Size] [Kaito's [HD] Extra", "HDDT"));
    assert_eq!(parts_of("No version"), ("No version", "", ""));
}
