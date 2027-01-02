//! Parts that all panels of the overlay are made of.
use crate::{
    images::{self, Images, Job},
    signs::{Sign, sign},
    theme::*,
    ui::cut,
};
use egui::{Align2, Color32, CursorIcon, FontId, Margin, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::path::PathBuf;

/// Room for the buttons at the bottom of a panel.
pub const FOOT: f32 = 48.;
const TALL: f32 = 38.;

pub struct But<'a> {
    sign: Sign,
    text: &'a str,
    main: bool,
    on: bool,
    hint: &'a str,
}
pub fn but<'a>(sign: Sign, text: &'a str) -> But<'a> {
    But { sign, text, main: false, on: true, hint: "" }
}
impl<'a> But<'a> {
    pub fn main(mut self) -> Self {
        self.main = true;
        self
    }
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    pub fn hint(mut self, t: &'a str) -> Self {
        self.hint = t;
        self
    }
}
/// One button in the given place. `bare`: only the picture.
fn press(ui: &mut Ui, r: Rect, b: &But, bare: bool) -> bool {
    let e = ui.interact(r, ui.id().with(("but", b.sign as u8, b.text)), if b.on { Sense::click() } else { Sense::hover() });
    let hot = b.on && e.hovered();
    let (fill, col) = match (b.on, b.main) {
        (false, _) => (c::panel(), c::bar()),
        (_, true) => (if hot { c::accent_hi() } else { c::accent() }, c::on_accent()),
        _ => (if hot { c::line() } else { c::hover() }, c::text()),
    };
    let p = ui.painter();
    p.rect_filled(r, 9., fill);
    if bare || b.text.is_empty() {
        sign(p, r.center(), b.sign, col, 0.82);
    } else {
        let g = p.layout_no_wrap(b.text.to_owned(), bold(13.5), col);
        let x = r.center().x - (g.size().x + 25.) / 2.;
        sign(p, pos2(x + 8., r.center().y), b.sign, if b.main || !b.on { col } else { c::dim().lerp_to_gamma(c::text(), if hot { 1. } else { 0.3 }) }, 0.72);
        p.galley(pos2(x + 25., r.center().y - g.size().y / 2.), g, col);
    }
    let hint = if !b.hint.is_empty() { b.hint } else if bare { b.text } else { "" };
    let hit = e.clicked();
    let e = if b.on { e.on_hover_cursor(CursorIcon::PointingHand) } else { e };
    if !hint.is_empty() {
        e.on_hover_text(hint);
    }
    hit
}
/// Buttons over the whole width. The main one is wider. What does not fit becomes a picture.
pub fn foot(ui: &mut Ui, l: &[But]) -> Option<usize> {
    const GAP: f32 = 8.;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), TALL), Sense::hover());
    let text: Vec<f32> = l.iter().map(|b| if b.text.is_empty() { 0. } else { ui.painter().layout_no_wrap(b.text.to_owned(), bold(13.5), c::text()).size().x }).collect();
    let mut bare: Vec<bool> = l.iter().map(|b| b.text.is_empty()).collect();
    let need = |bare: &[bool]| (0..l.len()).map(|i| if bare[i] { TALL + 6. } else { text[i] + 49. }).collect::<Vec<_>>();
    let room = r.width() - GAP * (l.len() as f32 - 1.);
    let mut w = need(&bare);
    for i in (0..l.len()).rev().filter(|i| !l[*i].main) {
        if w.iter().sum::<f32>() <= room {
            break;
        }
        bare[i] = true;
        w = need(&bare);
    }
    let part = |i: usize| if bare[i] { 0. } else if l[i].main { 1.6 } else { 1. };
    let all: f32 = (0..l.len()).map(part).sum();
    let extra = (room - w.iter().sum::<f32>()).max(0.);
    let (mut x, mut out) = (r.min.x, None);
    for (i, b) in l.iter().enumerate() {
        let w = w[i] + if all > 0. { extra * part(i) / all } else { extra / l.len() as f32 };
        if press(ui, Rect::from_min_size(pos2(x, r.min.y), vec2(w, TALL)), b, bare[i]) {
            out = Some(i);
        }
        x += w + GAP;
    }
    out
}
/// A square button with a picture.
pub fn square(ui: &mut Ui, s: Sign, size: f32, on: bool, hint: &str) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    press(ui, r, &But { sign: s, text: "", main: false, on, hint }, true)
}
/// What goes above the buttons. They stay at the bottom, however little there is.
pub fn above<R>(ui: &mut Ui, foot: f32, f: impl FnOnce(&mut Ui) -> R) -> R {
    let h = (ui.available_height() - foot).max(60.);
    let out = ui
        .allocate_ui(vec2(ui.available_width(), h), |ui| {
            ui.set_min_height(h);
            f(ui)
        })
        .inner;
    if foot > 0. {
        ui.add_space(FOOT - TALL - ui.spacing().item_spacing.y);
    }
    out
}
/// Numbers in boxes of the same size.
pub fn tiles(ui: &mut Ui, l: &[(&str, String, Color32)]) {
    const GAP: f32 = 6.;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::hover());
    let w = (r.width() - GAP * (l.len() as f32 - 1.)) / l.len() as f32;
    for (i, (name, v, col)) in l.iter().enumerate() {
        let b = Rect::from_min_size(r.min + vec2((w + GAP) * i as f32, 0.), vec2(w, 52.));
        ui.painter().rect_filled(b, 10., c::raise());
        let size = |s: f32| ui.painter().layout_no_wrap(v.trim_end_matches('★').to_owned(), num(s), *col).size().x + if v.ends_with('★') { s } else { 0. };
        let s = 20. * ((w - 12.) / size(20.)).min(1.);
        put(ui.painter(), pos2(b.center().x, b.min.y + 20.), Align2::CENTER_CENTER, v, num(s), *col);
        ui.painter().text(pos2(b.center().x, b.max.y - 13.), Align2::CENTER_CENTER, *name, FontId::proportional(12.), c::dim());
    }
}
/// A card with a name above its contents.
pub fn group<R>(ui: &mut Ui, name: &str, hint: &str, f: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(c::panel())
        .corner_radius(11.)
        .inner_margin(Margin { left: 13, right: 13, top: 10, bottom: 12 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !name.is_empty() {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
                let e = ui.painter().text(r.left_center() - vec2(0., 1.), Align2::LEFT_CENTER, name, bold(14.5), c::text()).max.x;
                cut(ui, hint, FontId::proportional(12.5), c::dim(), pos2(e + 10., r.min.y + 2.5), r.max.x - e - 10.);
            }
            f(ui)
        })
        .inner
}
/// A heading with a short remark on the right.
pub fn title(ui: &mut Ui, t: &str, right: &str) {
    ui.add_space(6.);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.), Sense::hover());
    ui.painter().text(r.left_center() + vec2(2., 0.), Align2::LEFT_CENTER, t, bold(14.5), c::text());
    ui.painter().text(r.right_center() - vec2(2., 0.), Align2::RIGHT_CENTER, right, FontId::proportional(12.5), c::dim());
}
/// A short colored word. Returns its width.
pub fn chip(ui: &Ui, t: &str, col: Color32, at: egui::Pos2) -> f32 {
    let g = ui.painter().layout_no_wrap(t.to_owned(), bold(11.5), col);
    let r = Rect::from_min_size(at, vec2(g.size().x + 14., 18.));
    ui.painter().rect_filled(r, 9., col.gamma_multiply(0.18));
    ui.painter().galley(r.center() - g.size() / 2., g, col);
    r.width()
}
/// A remark with a picture in front of it.
pub fn tip(ui: &mut Ui, s: Sign, col: Color32, t: &str) {
    let w = ui.available_width();
    let g = ui.painter().layout(t.to_owned(), FontId::proportional(13.5), c::text(), w - 56.);
    let (r, _) = ui.allocate_exact_size(vec2(w, (g.size().y + 18.).max(40.)), Sense::hover());
    ui.painter().rect_filled(r, 10., c::ink().lerp_to_gamma(col, 0.13));
    let q = pos2(r.min.x + 23., r.center().y);
    ui.painter().circle_filled(q, 13., col.gamma_multiply(0.22));
    sign(ui.painter(), q, s, col, 0.66);
    ui.painter().galley(pos2(r.min.x + 46., r.center().y - g.size().y / 2.), g, c::text());
}
/// What a map is called, on its picture.
pub struct Cover<'a> {
    pub set: i32,
    pub path: PathBuf,
    pub title: &'a str,
    pub version: &'a str,
    pub stars: f32,
    pub mods: &'a str,
    pub bad: bool,
    /// A large number on the right and what it is.
    pub right: Option<(String, &'a str)>,
}
pub fn cover(ui: &mut Ui, m: &Cover, images: &mut Images) {
    const H: f32 = 96.;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), H), Sense::hover());
    ui.painter().rect_filled(r, 11., c::raise());
    let key = if m.set > 0 { format!("card{}", m.set) } else { m.path.display().to_string() };
    if let Some(t) = images.get(&key, || Job::card(m.set, Some(m.path.clone()))) {
        images::paint(ui, &t, r, 11., Color32::from_gray(150));
    }
    // Darker below: the text stays readable on any picture.
    let mut mesh = egui::Mesh::default();
    let (top, low) = (r.min.y + H * 0.25, r.max.y - 11.);
    for (y, a) in [(top, 0.), (low, 165.)] {
        for x in [r.min.x, r.max.x] {
            mesh.colored_vertex(pos2(x, y), Color32::from_black_alpha(a as u8));
        }
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    ui.painter().add(mesh);
    ui.painter().rect_filled(Rect::from_min_max(pos2(r.min.x, low), r.max), egui::CornerRadius { nw: 0, ne: 0, sw: 11, se: 11 }, Color32::from_black_alpha(165));
    let mut x = r.min.x + 12.;
    if m.stars > 0. {
        x += star_pill(ui.painter(), pos2(x, r.min.y + 11.), m.stars, false) + 5.;
    }
    for (t, fill) in [(m.mods, c::shade().gamma_multiply(0.85)), (if m.bad { "Failed" } else { "" }, c::red())] {
        if !t.is_empty() {
            let g = ui.painter().layout_no_wrap(t.to_owned(), bold(12.), if m.bad && t == "Failed" { c::ink() } else { c::text() });
            let b = Rect::from_min_size(pos2(x, r.min.y + 11.), vec2(g.size().x + 14., 19.));
            ui.painter().rect_filled(b, 9.5, fill);
            ui.painter().galley(b.center() - g.size() / 2., g, c::text());
            x = b.max.x + 5.;
        }
    }
    let mut end = r.max.x - 12.;
    if let Some((v, name)) = &m.right {
        let b = put(ui.painter(), pos2(end, r.max.y - 38.), Align2::RIGHT_CENTER, v, num(27.), Color32::WHITE);
        ui.painter().text(pos2(end, r.max.y - 15.), Align2::RIGHT_CENTER, *name, FontId::proportional(12.), Color32::from_gray(205));
        end = b.min.x - 14.;
    }
    let w = end - r.min.x - 12.;
    cut(ui, m.title, bold(17.), Color32::WHITE, pos2(r.min.x + 12., r.max.y - 50.), w);
    cut(ui, &format!("[{}]", m.version), FontId::proportional(13.5), Color32::from_gray(222), pos2(r.min.x + 12., r.max.y - 26.), w);
}
/// A text field with a picture inside. Returns: changed, and its answer.
pub fn field(ui: &mut Ui, s: Sign, text: &mut String, hint: &str, h: f32, wide: f32) -> (bool, egui::Response) {
    let (r, _) = ui.allocate_exact_size(vec2(wide, h), Sense::hover());
    let id = ui.id().with(("field", s as u8));
    let on = ui.memory(|m| m.has_focus(id));
    ui.painter().rect(r, h / 3.4, if on { c::shade() } else { c::rail() }, Stroke::new(if on { 1.6 } else { 1. }, if on { c::accent() } else { c::line() }), StrokeKind::Inside);
    sign(ui.painter(), pos2(r.min.x + 21., r.center().y), s, if on { c::accent() } else { c::dim() }, 0.78);
    // While a name is being changed, the cross next to the field means something else.
    let clear = !text.is_empty() && s != Sign::Pen;
    let b = Rect::from_min_max(pos2(r.min.x + 40., r.min.y + 1.), pos2(r.max.x - if clear { 36. } else { 10. }, r.max.y - 1.));
    // In its own corner, or the next widget would stand on top of it.
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(b).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let e = inner.add_sized(b.size(), egui::TextEdit::singleline(text).id(id).hint_text(RichText::new(hint).color(c::bar())).frame(egui::Frame::NONE).font(FontId::proportional(15.)).vertical_align(egui::Align::Center).desired_width(b.width()));
    let mut changed = e.changed();
    if clear {
        let k = Rect::from_center_size(pos2(r.max.x - 20., r.center().y), vec2(26., 26.));
        let q = ui.interact(k, id.with("clear"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Clear");
        if q.hovered() {
            ui.painter().circle_filled(k.center(), 12., c::hover());
        }
        sign(ui.painter(), k.center(), Sign::Close, if q.hovered() { c::text() } else { c::dim() }, 0.6);
        if q.clicked() {
            text.clear();
            changed = true;
        }
    }
    (changed, e)
}
/// Choices with pictures, in equal boxes. Returns the one that was clicked.
pub fn picks<T: Copy>(ui: &mut Ui, per: usize, h: f32, l: &[(T, Sign, &str, bool, Color32)]) -> Option<T> {
    const GAP: f32 = 6.;
    let mut out = None;
    for (n, line) in l.chunks(per).enumerate() {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        let w = (r.width() - GAP * (per as f32 - 1.)) / per as f32;
        for (i, (v, s, t, on, col)) in line.iter().enumerate() {
            let b = Rect::from_min_size(r.min + vec2((w + GAP) * i as f32, 0.), vec2(w, h));
            let e = ui.interact(b, ui.id().with(("pick", n, i, *t)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let (p, hot) = (ui.painter(), e.hovered());
            p.rect_filled(b, 10., if *on { c::ink().lerp_to_gamma(*col, 0.24) } else if hot { c::hover() } else { c::raise() });
            if *on {
                p.rect_stroke(b, 10., Stroke::new(1.5, *col), StrokeKind::Inside);
            }
            let col = if *on || hot { *col } else { c::dim() };
            let text = if *on || hot { c::text() } else { c::dim() };
            if h >= 48. {
                sign(p, pos2(b.center().x, b.min.y + h * 0.36), *s, col, 0.85);
                p.text(pos2(b.center().x, b.max.y - h * 0.24), Align2::CENTER_CENTER, *t, bold(12.5), text);
            } else {
                let g = p.layout_no_wrap((*t).to_owned(), bold(12.5), text);
                let x = b.center().x - (g.size().x + 24.) / 2.;
                sign(p, pos2(x + 8., b.center().y), *s, col, 0.7);
                p.galley(pos2(x + 24., b.center().y - g.size().y / 2.), g, text);
            }
            if e.clicked() {
                out = Some(*v);
            }
        }
    }
    out
}

/// A thin slider. A double click brings the usual value back.
pub fn slim(ui: &mut Ui, v: &mut f32, (a, b): (f32, f32), step: f32, back: Option<f32>, w: f32) -> egui::Response {
    let (r, mut e) = ui.allocate_exact_size(vec2(w, 22.), Sense::click_and_drag());
    let (x0, x1) = (r.min.x + 7., r.max.x - 7.);
    let old = *v;
    if e.is_pointer_button_down_on()
        && let Some(q) = e.interact_pointer_pos() {
            let n = a + (b - a) * ((q.x - x0) / (x1 - x0)).clamp(0., 1.);
            *v = ((n / step).round() * step).clamp(a, b);
        }
    if let Some(n) = back.filter(|_| e.double_clicked()) {
        *v = n;
    }
    if *v != old {
        e.mark_changed();
    }
    let hot = e.hovered() || e.dragged();
    let (p, y) = (ui.painter(), r.center().y);
    let x = x0 + (x1 - x0) * ((*v - a) / (b - a)).clamp(0., 1.);
    let bar = |x0: f32, x1: f32| Rect::from_min_max(pos2(x0 - 2., y - 2.), pos2(x1 + 2., y + 2.));
    p.rect_filled(bar(x0, x1), 2., c::line());
    // From zero, if it is inside.
    let z = if a < 0. && b > 0. { x0 + (x1 - x0) * -a / (b - a) } else { x0 };
    p.rect_filled(bar(z.min(x), z.max(x)), 2., if hot { c::accent_hi() } else { c::accent() });
    p.circle_filled(pos2(x, y), if hot { 7. } else { 6. }, c::text());
    e.on_hover_cursor(CursorIcon::PointingHand)
}
/// One setting in a line: the name, a slider and the value.
pub fn dial(ui: &mut Ui, name: &str, v: &mut f32, range: (f32, f32), step: f32, back: f32, show: impl Fn(f32) -> String) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(w * 0.36, 26.), Sense::hover());
        cut(ui, name, FontId::proportional(13.5), c::text(), pos2(r.min.x, r.center().y - 9.), r.width());
        let e = slim(ui, v, range, step, Some(back), w * 0.64 - 54.).on_hover_text("Double click: back to the usual value");
        let (r, _) = ui.allocate_exact_size(vec2(42., 26.), Sense::hover());
        ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, show(*v), num(13.5), c::dim());
        e.changed()
    })
    .inner
}
/// A small lever.
pub fn lever(p: &egui::Painter, c: egui::Pos2, on: bool, hot: bool) {
    let r = Rect::from_center_size(c, vec2(32., 18.));
    p.rect_filled(r, 9., if on { c::accent() } else if hot { c::line() } else { c::hover() });
    p.circle_filled(pos2(if on { r.max.x - 9. } else { r.min.x + 9. }, c.y), 6.5, if on { c::on_accent() } else { c::dim() });
}
/// One setting that is on or off. The whole line can be clicked.
pub fn flip(ui: &mut Ui, name: &str, hint: &str, on: &mut bool) -> bool {
    let (r, e) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click());
    cut(ui, name, FontId::proportional(13.5), if *on || e.hovered() { c::text() } else { c::dim() }, pos2(r.min.x, r.center().y - 9.), r.width() - 44.);
    lever(ui.painter(), pos2(r.max.x - 17., r.center().y), *on, e.hovered());
    let hit = e.clicked();
    let e = e.on_hover_cursor(CursorIcon::PointingHand);
    if !hint.is_empty() {
        e.on_hover_text(hint);
    }
    *on ^= hit;
    hit
}

/// A mouse pointer that is a part of the picture. Some programs that record the screen take the pointer of Windows away
/// from a fullscreen game, and then the player does not see it either.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn mouse(ctx: &egui::Context) {
    use CursorIcon as I;
    let Some(o) = ctx.pointer_latest_pos() else { return };
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Debug, egui::Id::new("mouse")));
    let line = |l: &[(f32, f32)]| {
        let l: Vec<Pos2> = l.iter().map(|q| o + vec2(q.0, q.1)).collect();
        p.add(egui::Shape::line(l.clone(), Stroke::new(4., Color32::BLACK)));
        p.add(egui::Shape::line(l, Stroke::new(1.8, Color32::WHITE)));
    };
    let turn = match ctx.output(|o| o.cursor_icon) {
        I::Text => return line(&[(-3., -8.), (0., -7.), (3., -8.), (0., -7.), (0., 7.), (-3., 8.), (0., 7.), (3., 8.)]),
        I::ResizeHorizontal | I::ResizeColumn => 0f32,
        I::ResizeNwSe => 45.,
        I::ResizeVertical | I::ResizeRow => 90.,
        I::ResizeNeSw => 135.,
        _ => {
            // The arrow is not convex: its body and its tail are separate shapes on one dark edge.
            let parts = [&[(3.3, 11.4), (6.1, 18.2), (8.6, 17.1), (5.8, 10.6)], &[(0., 0.), (0., 15.5), (4.4, 11.3), (11., 11.3)]];
            for (fill, edge) in [(Color32::BLACK, 2.6), (Color32::WHITE, 0.)] {
                for l in parts {
                    p.add(egui::Shape::convex_polygon(l.iter().map(|q| o + vec2(q.0, q.1)).collect(), fill, Stroke::new(edge, fill)));
                }
            }
            return;
        }
    };
    let rot = egui::emath::Rot2::from_angle(turn.to_radians());
    for (w, fill) in [(5f32, Color32::BLACK), (2., Color32::WHITE)] {
        p.line_segment([o + rot * vec2(-6., 0.), o + rot * vec2(6., 0.)], Stroke::new(w, fill));
        for s in [-1., 1.] {
            let head = [(11. * s, 0.), (5. * s, -4.5), (5. * s, 4.5)].map(|q| o + rot * vec2(q.0, q.1)).to_vec();
            p.add(egui::Shape::convex_polygon(head, fill, Stroke::new((w - 2.) * 0.8, fill)));
        }
    }
}
