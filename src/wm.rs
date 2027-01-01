//! Windows inside the overlay: move, resize, collapse, maximize, pin, snap.
use crate::{
    config::{Counter, Layout, WinLayout},
    theme::*,
};
use egui::{Area, Color32, Context, CursorIcon, Id, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};

pub const HEAD: f32 = 32.;
/// Room for the buttons at the bottom of the screen.
pub const DOCK: f32 = 96.;
const ROUND: f32 = 10.;
const SNAP: f32 = 12.;
const EDGE: f32 = 6.;
const BTN: f32 = 28.;
const ZOOM: (f32, f32) = (0.7, 2.);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pin {
    Off,
    Menus,
    Always,
}
pub const PINS: [(Pin, &str); 3] = [(Pin::Off, "Overlay only"), (Pin::Menus, "Hide in play"), (Pin::Always, "Always")];

pub struct Win {
    pub id: &'static str,
    pub title: &'static str,
    pub rect: Rect,
    min: Vec2,
    pub open: bool,
    pub pin: Pin,
    pub rolled: bool,
    pub bg: Option<f32>,
    pub zoom: f32,
    old: Option<Rect>,
    grab: Option<(Rect, Pos2)>,
}
impl Win {
    pub fn new(id: &'static str, title: &'static str, rect: Rect, min: Vec2) -> Self {
        Self { id, title, rect, min, open: true, pin: Pin::Off, rolled: false, bg: None, zoom: 1., old: None, grab: None }
    }
    /// The pp counter grows with its window, so it has no text size of its own.
    fn zooms(&self) -> bool {
        self.id != "pp"
    }
    /// Large text needs a larger window, or the content would not fit.
    fn least(&self) -> Vec2 {
        if self.zoom > 1. { self.min * self.zoom } else { self.min }
    }
    fn shown(&self) -> Rect {
        if self.rolled { Rect::from_min_size(self.rect.min, vec2(self.rect.width(), HEAD)) } else { self.rect }
    }
}
pub struct Wm {
    pub wins: Vec<Win>,
    pub screen: Vec2,
    pub dirty: bool,
    pub playing: bool,
    pub counter: Counter,
}
pub fn full(screen: Vec2) -> Rect {
    Rect::from_min_size(Pos2::ZERO, screen - vec2(0., DOCK))
}
fn clamp(r: Rect, min: Vec2, screen: Vec2) -> Rect {
    let size = r.size().max(min).min(screen.max(min));
    let p = pos2(r.min.x.clamp(60. - size.x, (screen.x - 60.).max(60. - size.x)), r.min.y.clamp(0., (screen.y - HEAD).max(0.)));
    Rect::from_min_size(p, size)
}
fn snap(v: f32, size: f32, lines: &[f32]) -> f32 {
    for l in lines {
        if (v - l).abs() < SNAP {
            return *l;
        }
        if (v + size - l).abs() < SNAP {
            return l - size;
        }
    }
    v
}

/// What the mouse does over the panel that is being drawn.
#[derive(Clone, Copy, Default)]
struct Over {
    /// The wheel, only for a panel with another text size: egui does not see that such a layer is under the pointer.
    wheel: f32,
    here: bool,
}
/// A list in a panel: scrolls with the wheel, by holding the left button, and with the keys.
pub fn list<R>(ui: &mut Ui, area: egui::ScrollArea, f: impl FnOnce(&mut Ui) -> R) -> R {
    let ctx = ui.ctx().clone();
    let z = ctx.layer_transform_to_global(ui.layer_id()).map_or(1., |t| t.scaling);
    let mut out = finger(area).show(ui, f);
    let over: Over = ctx.data_mut(|d| d.remove_temp(Id::new("over"))).unwrap_or_default();
    let (view, was) = (out.inner_rect.height(), out.state.offset.y);
    let mut y = was - over.wheel / z;
    // Counted from the place where the button went down: egui adds up single moves and loses some of them.
    let (id, held) = (out.id.with("held"), ctx.is_being_dragged(out.id.with("area")));
    if let (true, Some(to)) = (held, ctx.pointer_interact_pos()) {
        let (from, start) = ctx.data(|d| d.get_temp::<(f32, f32)>(id)).unwrap_or_else(|| {
            let from = ctx.input(|i| i.pointer.press_origin()).unwrap_or(to).y;
            let start = was + ctx.input(|i| i.pointer.delta().y);
            (from, start)
        });
        ctx.data_mut(|d| d.insert_temp(id, (from, start)));
        y = start - (to.y - from) / z;
    } else {
        ctx.data_mut(|d| d.remove_temp::<(f32, f32)>(id));
    }
    if over.here && ctx.memory(|m| m.focused().is_none()) {
        use egui::Key::*;
        y += ctx.input(|i| [(ArrowDown, 60.), (ArrowUp, -60.), (PageDown, view * 0.85), (PageUp, -view * 0.85), (Home, f32::MIN), (End, f32::MAX)].iter().filter(|k| !i.modifiers.any() && i.key_pressed(k.0)).map(|k| k.1).sum::<f32>());
    }
    let y = y.clamp(0., (out.content_size.y - view).max(0.));
    if y != was {
        out.state.offset.y = y;
        out.state.store(&ctx, out.id);
        ctx.request_repaint();
    }
    out.inner
}

impl Wm {
    pub fn new(wins: Vec<Win>, screen: Vec2, saved: &Layout) -> Self {
        let mut wm = Self { wins, screen, dirty: false, playing: false, counter: saved.counter };
        for w in &mut wm.wins {
            if let Some(l) = saved.wins.get(w.id) {
                let size = vec2(l.w, l.h);
                let free = (screen - size).max(vec2(1., 1.));
                w.rect = Rect::from_min_size(pos2(l.fx * free.x, l.fy * free.y), size);
                (w.open, w.rolled, w.bg) = (l.open, l.rolled, l.bg);
                w.zoom = if w.zooms() { l.zoom.clamp(ZOOM.0, ZOOM.1) } else { 1. };
                w.pin = if !l.pin { Pin::Off } else if l.calm { Pin::Menus } else { Pin::Always };
            }
            w.rect = clamp(w.rect, w.least(), screen);
        }
        wm
    }
    pub fn layout(&self) -> std::collections::BTreeMap<String, WinLayout> {
        self.wins
            .iter()
            .map(|w| {
                let r = w.old.unwrap_or(w.rect);
                let free = (self.screen - r.size()).max(vec2(1., 1.));
                (w.id.to_owned(), WinLayout { fx: r.min.x / free.x, fy: r.min.y / free.y, w: r.width(), h: r.height(), open: w.open, pin: w.pin != Pin::Off, calm: w.pin == Pin::Menus, rolled: w.rolled, bg: w.bg, zoom: w.zoom })
            })
            .collect()
    }
    pub fn resize(&mut self, screen: Vec2) {
        if screen == self.screen || screen.x < 100. || screen.y < 100. {
            return;
        }
        let was = self.screen;
        self.screen = screen;
        for w in &mut self.wins {
            let (min, fit) = (w.least(), |r: Rect| {
                let (a, b) = ((was - r.size()).max(vec2(1., 1.)), (screen - r.size()).max(vec2(1., 1.)));
                Rect::from_min_size(pos2(r.min.x / a.x * b.x, r.min.y / a.y * b.y), r.size())
            });
            if let Some(o) = w.old {
                w.old = Some(clamp(fit(o), min, screen));
                w.rect = full(screen);
            } else {
                w.rect = clamp(fit(w.rect), min, screen);
            }
        }
    }
    fn toggle_max(&mut self, i: usize) {
        let s = self.screen;
        let w = &mut self.wins[i];
        w.rect = match w.old.take() {
            Some(o) => clamp(o, w.least(), s),
            None => {
                w.old = Some(w.rect);
                w.rolled = false;
                full(s)
            }
        };
        self.dirty = true;
    }
    pub fn drag(&mut self, i: usize, to: Pos2, free: bool) {
        let mut lines = (vec![0., self.screen.x], vec![0., self.screen.y]);
        for (k, o) in self.wins.iter().enumerate() {
            if k != i && o.open {
                let r = o.shown();
                lines.0.extend([r.min.x, r.max.x]);
                lines.1.extend([r.min.y, r.max.y]);
            }
        }
        let w = &mut self.wins[i];
        let Some((start, from)) = w.grab else { return };
        if let Some(o) = w.old {
            if (to - from).length() < 5. {
                return;
            }
            // A maximized window gets its size back right under the cursor.
            let k = (from.x - start.min.x) / start.width();
            w.grab = Some((Rect::from_min_size(pos2(from.x - o.width() * k, from.y - HEAD / 2.), o.size()), from));
            w.old = None;
            return self.drag(i, to, free);
        }
        let mut r = Rect::from_min_size(start.min + (to - from), start.size());
        if !free {
            let h = if w.rolled { HEAD } else { r.height() };
            r = Rect::from_min_size(pos2(snap(r.min.x, r.width(), &lines.0), snap(r.min.y, h, &lines.1)), r.size());
        }
        w.rect = clamp(r, w.least(), self.screen);
    }
    fn zoom(&mut self, i: usize, z: f32) {
        let w = &mut self.wins[i];
        w.zoom = z.clamp(ZOOM.0, ZOOM.1);
        if w.old.is_none() {
            let r = clamp(w.rect, w.least(), self.screen);
            // It grows to the right and down: do not let it leave the screen.
            let over = (r.max.to_vec2() - self.screen).max(Vec2::ZERO);
            w.rect = r.translate(-over.min(r.min.to_vec2().max(Vec2::ZERO)));
        }
        self.dirty = true;
    }
    fn sizes(&mut self, ui: &mut Ui, i: usize) {
        ui.set_width(236.);
        if self.wins[i].zooms() {
            ui.label(egui::RichText::new("Text size").font(bold(13.)));
            let z = self.wins[i].zoom;
            ui.horizontal(|ui| {
                for (t, d) in [("A −", -0.1), ("A +", 0.1)] {
                    if ui.add_sized(vec2(58., 28.), egui::Button::new(egui::RichText::new(t).font(bold(14.))).fill(c::raise())).clicked() {
                        self.zoom(i, ((z + d) * 10.).round() / 10.);
                    }
                }
                if ui.add_sized(vec2(64., 28.), egui::Button::new(format!("{:.0}%", z * 100.)).fill(c::raise())).on_hover_text("Back to 100%").clicked() {
                    self.zoom(i, 1.);
                }
            });
            ui.label(egui::RichText::new("Or Ctrl + mouse wheel over the panel").size(12.).color(c::dim()));
            ui.add_space(4.);
        } else {
            self.dirty |= crate::ui::counter(ui, &mut self.counter);
            ui.add_space(4.);
        }
        ui.label(egui::RichText::new("Background").font(bold(13.)));
        let mut bg = self.wins[i].bg;
        ui.scope(|ui| {
            ui.spacing_mut().button_padding = vec2(5., 2.);
            crate::ui::seg(ui, &mut bg, &[(None, "Auto"), (Some(0.), "0"), (Some(0.25), "25"), (Some(0.5), "50"), (Some(0.75), "75"), (Some(1.), "100%")]);
        });
        if bg != self.wins[i].bg {
            (self.wins[i].bg, self.dirty) = (bg, true);
        }
    }

    pub fn show(&mut self, ctx: &Context, i: usize, menu: bool, opacity: f32, body: impl FnOnce(&mut Ui)) {
        if !self.wins[i].open || !(menu || self.wins[i].pin == Pin::Always || (self.wins[i].pin == Pin::Menus && !self.playing)) {
            return;
        }
        let (id, title, mut rect) = (Id::new(self.wins[i].id), self.wins[i].title, self.wins[i].rect);
        let rolled = self.wins[i].rolled;
        if !menu {
            // In game the title bar is cut off from above: the content stays in place.
            rect.min.y += HEAD;
        } else if rolled {
            rect = self.wins[i].shown();
        }
        let top = ctx.memory(|m| m.areas().top_layer_id(Order::Middle)).is_some_and(|l| l.id == id);
        Area::new(id).order(Order::Middle).fixed_pos(rect.min).constrain(false).fade_in(false).show(ctx, |ui| {
            ui.set_clip_rect(rect.expand(1.));
            // The background catches clicks, so that the window comes to the top.
            ui.allocate_rect(rect, if menu { Sense::click() } else { Sense::hover() });
            // A pinned window looks in the menu as it does in game. Others are solid, because they overlap.
            let own = self.wins[i].bg.unwrap_or(opacity);
            let opacity = if menu && self.wins[i].pin == Pin::Off { 1. } else { own };
            let bg = Color32::from_rgba_unmultiplied(c::ink().r(), c::ink().g(), c::ink().b(), (opacity * 255.) as u8);
            let line = if !menu { Color32::TRANSPARENT } else if top { c::accent() } else { c::line() };
            ui.painter().rect(rect, ROUND, bg, Stroke::new(1., line), StrokeKind::Inside);
            if menu {
                self.head(ui, i, rect, title);
            }
            if !rolled || !menu {
                let inner = Rect::from_min_max(rect.min + vec2(12., 9. + if menu { HEAD } else { 0. }), rect.max - vec2(if self.wins[i].id == "pp" { 12. } else { 8. }, 9.));
                if menu && self.wins[i].zooms() && ui.rect_contains_pointer(rect) {
                    let d = ui.input(|i| i.zoom_delta());
                    if d != 1. {
                        self.zoom(i, self.wins[i].zoom * d.powf(0.4));
                    }
                }
                let z = self.wins[i].zoom;
                let here = menu && ui.rect_contains_pointer(rect);
                let wheel = if z != 1. && here { ui.input(|i| i.smooth_scroll_delta().y) } else { 0. };
                ctx.data_mut(|d| d.insert_temp(Id::new("over"), Over { wheel, here }));
                let clip = inner.intersect(ui.clip_rect());
                let mut c = if z == 1. {
                    ui.new_child(UiBuilder::new().max_rect(inner).id_salt(title))
                } else {
                    // The body gets its own layer with a transform, like egui's Scene: fixed sizes inside do not need to know about the zoom.
                    let layer = egui::LayerId::new(Order::Middle, id.with("zoom"));
                    let to = egui::emath::TSTransform::new(inner.min.to_vec2(), z);
                    ctx.set_sublayer(ui.layer_id(), layer);
                    ctx.set_transform_layer(layer, to);
                    let mut c = ui.new_child(UiBuilder::new().layer_id(layer).max_rect(Rect::from_min_size(Pos2::ZERO, inner.size() / z)).id_salt(title));
                    c.set_clip_rect(to.inverse() * clip);
                    c
                };
                if z == 1. {
                    c.set_clip_rect(clip);
                }
                if !menu {
                    // Nothing to drag here without the overlay.
                    let s = &mut c.spacing_mut().scroll;
                    (s.floating_allocated_width, s.dormant_handle_opacity, s.dormant_background_opacity) = (0., 0., 0.);
                }
                let spot = c.painter().add(egui::Shape::Noop);
                body(&mut c);
                if z != 1. {
                    crisp(&c, z);
                }
                if opacity < 0.7 {
                    outline(&c, spot, opacity);
                }
                if menu {
                    self.edges(ui, i, rect);
                }
            }
        });
    }
    fn head(&mut self, ui: &mut Ui, i: usize, rect: Rect, title: &str) {
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD));
        let p = ui.painter().clone();
        let low = if self.wins[i].rolled { 9 } else { 0 };
        let round = egui::CornerRadius { nw: 9, ne: 9, sw: low, se: low };
        p.rect_filled(bar.shrink(1.), round, c::raise());
        let drag = ui.interact(Rect::from_min_max(bar.min, bar.max - vec2(BTN * 5., 0.)), ui.id().with("head"), Sense::click_and_drag());
        p.with_clip_rect(drag.rect).text(bar.left_center() + vec2(12., 0.), egui::Align2::LEFT_CENTER, title, bold(13.5), c::text());
        if drag.drag_started() {
            let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(bar.min);
            self.wins[i].grab = Some((rect_of(&self.wins[i]), from));
        }
        if drag.dragged()
            && let Some(to) = ui.ctx().pointer_interact_pos() {
                self.drag(i, to, ui.input(|i| i.modifiers.alt));
            }
        if drag.drag_stopped() {
            self.wins[i].grab = None;
            self.dirty = true;
        }
        if drag.double_clicked() {
            self.toggle_max(i);
        }
        for k in 0..5 {
            let r = Rect::from_min_size(bar.right_top() - vec2(BTN * (5 - k) as f32, 0.), vec2(BTN, HEAD));
            let resp = ui.interact(r, ui.id().with(("btn", k)), Sense::click());
            let hot = resp.hovered();
            if hot {
                p.rect_filled(r.shrink2(vec2(1., 3.)), if k == 4 { 8. } else { 5. }, if k == 4 { c::red() } else { c::hover() });
            }
            let c = if k == 1 && self.wins[i].pin != Pin::Off { c::accent() } else if hot && k == 4 { c::ink() } else if hot { c::text() } else { c::dim() };
            let (s, o) = (Stroke::new(1.5, c), r.center());
            let l = |a: (f32, f32), b: (f32, f32)| p.line_segment([o + vec2(a.0, a.1), o + vec2(b.0, b.1)], s);
            match k {
                0 => {
                    p.text(o, egui::Align2::CENTER_CENTER, "Aa", bold(13.), c);
                }
                1 => {
                    l((-3., -6.), (3., -6.));
                    l((-2., -6.), (-2., -1.));
                    l((2., -6.), (2., -1.));
                    l((-4.5, 0.), (4.5, 0.));
                    l((0., 0.), (0., 6.));
                    if self.wins[i].pin == Pin::Menus {
                        l((-7., 6.), (7., -7.));
                    }
                }
                2 => {
                    l((-5., 0.), (5., 0.));
                }
                3 => {
                    p.rect_stroke(Rect::from_center_size(o, vec2(10., 10.)), 1., s, StrokeKind::Middle);
                }
                _ => {
                    l((-4., -4.), (4., 4.));
                    l((4., -4.), (-4., 4.));
                }
            }
            if k == 0 {
                let e = resp.on_hover_text(if self.wins[i].zooms() { "Text size and background" } else { "What to show, and background" });
                egui::Popup::menu(&e).gap(4.).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| self.sizes(ui, i));
                continue;
            }
            if k == 1 {
                let mut pin = self.wins[i].pin;
                let e = resp.on_hover_text("When to show this panel");
                egui::Popup::menu(&e).gap(4.).show(|ui| {
                    ui.set_width(236.);
                    for (v, name, hint) in [(Pin::Off, "Overlay only", "Shown while the overlay is open"), (Pin::Menus, "Hide in play", "Stays in menus, hides during a map"), (Pin::Always, "Always", "Stays on screen, even during a map")] {
                        let (r, q) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::click());
                        let on = pin == v;
                        if on || q.hovered() {
                            ui.painter().rect_filled(r, 5., if on { c::raise() } else { c::hover() });
                        }
                        let c = r.left_center() + vec2(14., 0.);
                        ui.painter().circle_stroke(c, 5.5, Stroke::new(1.5, if on { c::accent() } else { c::dim() }));
                        if on {
                            ui.painter().circle_filled(c, 3., c::accent());
                        }
                        ui.painter().text(r.min + vec2(30., 4.), egui::Align2::LEFT_TOP, name, bold(13.5), c::text());
                        ui.painter().text(r.min + vec2(30., 22.), egui::Align2::LEFT_TOP, hint, egui::FontId::proportional(12.), c::dim());
                        if q.clicked() {
                            pin = v;
                            ui.close();
                        }
                    }
                });
                if pin != self.wins[i].pin {
                    self.wins[i].pin = pin;
                    self.dirty = true;
                }
                continue;
            }
            let name = ["", "", "Collapse", "Maximize", "Close"][k];
            if resp.on_hover_text(name).clicked() {
                self.dirty = true;
                let w = &mut self.wins[i];
                match k {
                    2 => w.rolled = !w.rolled,
                    3 => self.toggle_max(i),
                    _ => w.open = false,
                }
            }
        }
    }
    fn edges(&mut self, ui: &mut Ui, i: usize, r: Rect) {
        let c = 14.;
        let zones = [
            (Rect::from_min_max(pos2(r.max.x - EDGE, r.min.y + HEAD), r.max - vec2(0., c)), (1, 0), CursorIcon::ResizeHorizontal),
            (Rect::from_min_max(pos2(r.min.x, r.min.y + HEAD), pos2(r.min.x + EDGE, r.max.y - c)), (-1, 0), CursorIcon::ResizeHorizontal),
            (Rect::from_min_max(pos2(r.min.x + c, r.max.y - EDGE), pos2(r.max.x - c, r.max.y)), (0, 1), CursorIcon::ResizeVertical),
            (Rect::from_min_max(r.max - vec2(c, c), r.max), (1, 1), CursorIcon::ResizeNwSe),
            (Rect::from_min_max(pos2(r.min.x, r.max.y - c), pos2(r.min.x + c, r.max.y)), (-1, 1), CursorIcon::ResizeNeSw),
        ];
        for (k, (z, (dx, dy), icon)) in zones.into_iter().enumerate() {
            let e = ui.interact(z, ui.id().with(("edge", k)), Sense::drag()).on_hover_and_drag_cursor(icon);
            if e.drag_started() {
                let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(z.min);
                self.wins[i].grab = Some((r, from));
            }
            if let (true, Some((s, from)), Some(to)) = (e.dragged(), self.wins[i].grab, ui.ctx().pointer_interact_pos()) {
                let (d, w) = (to - from, &mut self.wins[i]);
                let min = w.least();
                w.old = None;
                let mut n = s;
                match dx {
                    1 => n.max.x = (s.max.x + d.x).max(s.min.x + min.x),
                    -1 => n.min.x = (s.min.x + d.x).min(s.max.x - min.x),
                    _ => {}
                }
                if dy == 1 {
                    n.max.y = (s.max.y + d.y).max(s.min.y + min.y);
                }
                w.rect = clamp(n, min, self.screen);
            }
            if e.drag_stopped() {
                self.wins[i].grab = None;
                self.dirty = true;
            }
        }
    }
}
/// A see-through window: boxes inside fade too, and text gets a dark outline to stay readable on any map.
fn outline(ui: &Ui, spot: egui::layers::ShapeIdx, opacity: f32) {
    use egui::{Shape, layers::ShapeIdx};
    let dark = Color32::from_rgba_unmultiplied(0, 0, 0, (230. * (1. - opacity * 0.6)) as u8);
    ui.ctx().graphics_mut(|g| {
        let l = g.entry(ui.layer_id());
        let mut under = vec![];
        let (mut fade, mut pale, clip) = (vec![], vec![], ui.clip_rect());
        for (k, s) in l.all_entries().enumerate().skip(spot.0 + 1) {
            match &s.shape {
                Shape::Text(t) => {
                    let b = t.visual_bounding_rect();
                    // Lines cut by scrolling are left alone: their outline would stick out.
                    if !s.clip_rect.expand(2.).contains_rect(b) {
                        continue;
                    }
                    // Grey text gets lost on a bright background: make it white.
                    if t.fallback_color == c::dim() || t.galley.job.sections.iter().all(|s| s.format.color == c::dim()) {
                        pale.push(k);
                    }
                    let small = t.galley.size().y < 26.;
                    let d = (t.galley.size().y * 0.035).clamp(0.75, 2.5);
                    let around = [(-1., 0.), (1., 0.), (0., -1.), (0., 1.), (-0.7, -0.7), (0.7, 0.7), (-0.7, 0.7), (0.7, -0.7)];
                    for (x, y) in around.into_iter().take(if small { 4 } else { 8 }) {
                        let mut c = t.clone();
                        c.pos += vec2(x, y) * d;
                        c.override_text_color = Some(dark);
                        under.push(Shape::Text(c));
                    }
                }
                Shape::Rect(r) if [c::raise(), c::hover(), c::line(), c::panel()].contains(&r.fill) => fade.push(k),
                _ => {}
            }
        }
        for k in fade {
            l.mutate_shape(ShapeIdx(k), |s| {
                if let Shape::Rect(r) = &mut s.shape {
                    r.fill = r.fill.gamma_multiply(opacity.max(0.12));
                }
            });
        }
        for k in pale {
            l.mutate_shape(ShapeIdx(k), |s| {
                if let Shape::Text(t) = &mut s.shape {
                    t.override_text_color = Some(c::text());
                }
            });
        }
        l.set(spot, clip, Shape::Vec(under));
    });
}
/// A transform stretches ready letters and blurs them. Lay the text out again at its final size and shrink it back: on screen it is sharp.
fn crisp(ui: &Ui, z: f32) {
    use egui::{Shape, layers::ShapeIdx};
    let ctx = ui.ctx();
    let jobs: Vec<_> = ctx.graphics(|g| {
        let l = g.get(ui.layer_id()).into_iter().flat_map(|l| l.all_entries().enumerate());
        l.filter_map(|(k, s)| if let Shape::Text(t) = &s.shape { Some((k, t.galley.job.clone(), t.galley.rows.len() < 2 && !t.galley.elided)) } else { None }).collect()
    });
    let ready: Vec<_> = ctx.fonts_mut(|f| {
        jobs.into_iter().map(|(k, j, one)| {
            let mut j = egui::text::LayoutJob::clone(&j);
            j.wrap.max_width = if one { f32::INFINITY } else { j.wrap.max_width * z };
            j.first_row_min_height *= z;
            for s in &mut j.sections {
                s.leading_space *= z;
                s.format.font_id.size *= z;
                s.format.extra_letter_spacing *= z;
                s.format.line_height = s.format.line_height.map(|h| h * z);
            }
            (k, f.layout_job(j))
        }).collect()
    });
    ctx.graphics_mut(|g| {
        let l = g.entry(ui.layer_id());
        for (k, galley) in ready {
            l.mutate_shape(ShapeIdx(k), |s| {
                if let Shape::Text(t) = &mut s.shape {
                    let at = t.pos;
                    t.galley = galley;
                    t.transform(egui::emath::TSTransform::from_scaling(1. / z));
                    t.pos = at;
                }
            });
        }
    });
}
fn rect_of(w: &Win) -> Rect {
    w.rect
}
/// Wheel and drag in a panel, with normal and with bigger text.
#[cfg(test)]
#[test]
fn panels_scroll() {
    use egui::{Event, MouseWheelUnit, PointerButton, RawInput, TouchPhase};
    for zoom in [1.3, 1.] {
        let ctx = Context::default();
        crate::theme::apply(&ctx);
        let screen = vec2(800., 600.);
        let mut wm = Wm::new(vec![Win::new("main", "Player", Rect::from_min_size(pos2(50., 50.), vec2(400., 400.)), vec2(200., 100.))], screen, &Layout::default());
        wm.wins[0].zoom = zoom;
        let (mut time, mut top, mut clicks) = (0., 0., 0);
        let mut frame = |events: Vec<Event>, top: &mut f32, clicks: &mut u32| {
            time += 1. / 60.;
            let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)), time: Some(time), events, focused: true, ..Default::default() };
            let _ = ctx.run_ui(raw, |ui| {
                let ctx = ui.ctx().clone();
                wm.show(&ctx, 0, true, 1., |ui| {
                    list(ui, egui::ScrollArea::vertical().auto_shrink(false), |ui| {
                        *top = ui.min_rect().min.y;
                        for _ in 0..100 {
                            *clicks += ui.allocate_exact_size(vec2(200., 30.), Sense::click()).1.clicked() as u32;
                        }
                    });
                })
            });
        };
        let at = pos2(200., 300.);
        for _ in 0..3 {
            frame(vec![Event::PointerMoved(at)], &mut top, &mut clicks);
        }
        let start = top;
        frame(vec![Event::MouseWheel { unit: MouseWheelUnit::Line, delta: vec2(0., -3.), phase: TouchPhase::Move, modifiers: Default::default() }], &mut top, &mut clicks);
        for _ in 0..40 {
            frame(vec![], &mut top, &mut clicks);
        }
        assert!(top < start - 50., "zoom {zoom}: the wheel moved the list from {start} to {top}");
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        // A click still works.
        frame(vec![button(at, true)], &mut top, &mut clicks);
        frame(vec![button(at, false)], &mut top, &mut clicks);
        frame(vec![], &mut top, &mut clicks);
        assert_eq!(clicks, 1);
        let key = |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
        let start = top;
        frame(vec![key(egui::Key::PageDown)], &mut top, &mut clicks);
        frame(vec![], &mut top, &mut clicks);
        assert!(start - top > 200. / zoom, "zoom {zoom}: PageDown moved the list by {}", start - top);
        frame(vec![key(egui::Key::PageUp)], &mut top, &mut clicks);
        frame(vec![], &mut top, &mut clicks);
        assert!((top - start).abs() < 1.);
        // Some systems say after every move that the mouse has left the window.
        for gone in [false, true] {
        // The list goes along with the hand, and nothing is clicked.
        let start = top;
        frame(vec![button(at, true)], &mut top, &mut clicks);
        for k in 1..=20 {
            let mut e = vec![Event::PointerMoved(at - vec2(0., 5. * k as f32))];
            e.extend(gone.then_some(Event::PointerGone));
            frame(e, &mut top, &mut clicks);
        }
        for _ in 0..3 {
            frame(vec![], &mut top, &mut clicks);
        }
        assert!(((start - top) * zoom - 100.).abs() < 6., "zoom {zoom}: moved by {}", (start - top) * zoom);
        frame(vec![button(at - vec2(0., 100.), false)], &mut top, &mut clicks);
        for _ in 0..60 {
            frame(vec![], &mut top, &mut clicks);
        }
        assert_eq!(clicks, 1);
        }
    }
}
