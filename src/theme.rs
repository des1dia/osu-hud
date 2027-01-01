//! Colors and fonts.
use egui::{Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Visuals};
use serde::{Deserialize, Serialize};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

/// Colors as numbers: the painter reads them thousands of times per frame, a lock would be slow.
static PAL: [AtomicU32; 19] = [const { AtomicU32::new(0) }; 19];
/// Theme colors.
pub mod c {
    use super::{Color32, PAL};
    macro_rules! colors {
        ($($name:ident $i:literal)*) => { $(pub fn $name() -> Color32 {
            let [r, g, b, _] = PAL[$i].load(std::sync::atomic::Ordering::Relaxed).to_le_bytes();
            Color32::from_rgb(r, g, b)
        })* };
    }
    colors! { ink 0 panel 1 raise 2 hover 3 line 4 rail 5 dim 6 bar 7 text 8 accent 9 on_accent 10 accent_hi 11 blue 12 green 13 amber 14 red 15 violet 16 teal 17 shade 18 }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Back {
    #[default]
    Violet,
    Black,
    Grey,
    Navy,
    Forest,
    Wine,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    pub back: Back,
    pub accent: [u8; 3],
}
pub const PINK: [u8; 3] = [255, 122, 184];
const ACCENTS: [(&str, [u8; 3]); 7] = [("Pink", PINK), ("Red", [255, 107, 107]), ("Orange", [255, 164, 92]), ("Lime", [176, 226, 96]), ("Mint", [94, 218, 172]), ("Blue", [104, 182, 255]), ("Violet", [178, 150, 255])];
const BACKS: [(Back, &str); 6] = [(Back::Violet, "Violet"), (Back::Black, "Black"), (Back::Grey, "Grey"), (Back::Navy, "Navy"), (Back::Forest, "Forest"), (Back::Wine, "Wine")];
impl Default for Theme {
    fn default() -> Self {
        Self { back: Back::Violet, accent: PINK }
    }
}
fn hsl(h: f32, s: f32, l: f32) -> [u8; 3] {
    let a = s * l.min(1. - l);
    [0., 8., 4.].map(|n: f32| {
        let k = (n + h / 30.) % 12.;
        ((l - a * (k - 3.).min(9. - k).clamp(-1., 1.)) * 255.).round() as u8
    })
}
impl Theme {
    fn colors(&self) -> [[u8; 3]; 19] {
        // Lightness of ink, panel, raise, hover, line, rail, dim, bar.
        const L: [f32; 8] = [0.106, 0.137, 0.175, 0.224, 0.269, 0.082, 0.704, 0.549];
        let tint = |h, s: f32| std::array::from_fn(|i| hsl(h, if i > 5 { s * 0.8 } else { s }, L[i]));
        let base: [[u8; 3]; 8] = match self.back {
            Back::Violet => tint(255., 0.22),
            Back::Black => [0., 0.06, 0.1, 0.15, 0.21, 0., 0.68, 0.5].map(|l| hsl(0., 0., l)),
            Back::Grey => tint(220., 0.03),
            Back::Navy => tint(216., 0.36),
            Back::Forest => tint(158., 0.24),
            Back::Wine => tint(345., 0.24),
        };
        let a = self.accent;
        let light = 0.3 * a[0] as f32 + 0.59 * a[1] as f32 + 0.11 * a[2] as f32;
        let mix = |k: f32, to: f32| a.map(|v| (v as f32 + (to - v as f32) * k) as u8);
        let mut out = [[0; 3]; 19];
        out[..8].copy_from_slice(&base);
        out[8..].copy_from_slice(&[[243, 240, 250], a, if light > 110. { mix(0.85, 0.) } else { [255; 3] }, mix(0.25, 255.), [108, 200, 255], [139, 224, 106], [255, 194, 77], [255, 107, 120], [196, 146, 255], [94, 214, 200], base[5].map(|v| v / 2)]);
        out
    }
    pub fn load() -> Self {
        let t: Self = crate::config::load("theme.json");
        t.put();
        t
    }
    fn put(&self) {
        for (p, [r, g, b]) in PAL.iter().zip(self.colors()) {
            p.store(u32::from_le_bytes([r, g, b, 255]), Ordering::Relaxed);
        }
    }
}
/// The other program may have changed the theme.
pub fn refresh(ctx: &Context) {
    let t = Theme::load();
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("theme"), t));
    style(ctx);
}
/// Theme chooser for the launcher and the overlay. Applies and saves right away.
pub fn picker(ui: &mut egui::Ui) {
    let id = egui::Id::new("theme");
    let was = ui.data(|d| d.get_temp::<Theme>(id)).unwrap_or_else(|| crate::config::load("theme.json"));
    let mut t = was;
    let row = |ui: &mut egui::Ui, t: &str| {
        ui.spacing_mut().item_spacing.x = 6.;
        let (r, _) = ui.allocate_exact_size(egui::vec2(80., 24.), egui::Sense::hover());
        ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, t, FontId::proportional(14.), c::dim());
    };
    ui.horizontal(|ui| {
        row(ui, "Background");
        for (b, name) in BACKS {
            let p = Theme { back: b, ..t }.colors();
            let [bg, line] = [p[4], p[7]].map(|x| Color32::from_rgb(x[0], x[1], x[2]));
            if swatch(ui, bg, line, t.back == b, name) {
                t.back = b;
            }
        }
    });
    ui.horizontal(|ui| {
        row(ui, "Color");
        for (name, a) in ACCENTS {
            let x = Color32::from_rgb(a[0], a[1], a[2]);
            if swatch(ui, x, x, t.accent == a, name) {
                t.accent = a;
            }
        }
        ui.color_edit_button_srgb(&mut t.accent).on_hover_text("Your own color");
    });
    if t != was {
        t.put();
        style(ui.ctx());
        crate::config::save("theme.json", &t);
    }
    ui.data_mut(|d| d.insert_temp(id, t));
}
fn swatch(ui: &mut egui::Ui, bg: Color32, line: Color32, on: bool, name: &str) -> bool {
    let (r, e) = ui.allocate_exact_size(egui::vec2(24., 24.), egui::Sense::click());
    ui.painter().circle(r.center(), 10., bg, Stroke::new(1., line));
    if on || e.hovered() {
        ui.painter().circle_stroke(r.center(), 12., Stroke::new(2., if on { c::text() } else { c::dim() }));
    }
    e.on_hover_text(name).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

pub fn num(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("num".into()))
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn apply(ctx: &Context) {
    Theme::load();
    let mut f = FontDefinitions::default();
    let base = f.families[&FontFamily::Proportional].clone();
    for (name, file) in [("text", "segoeui.ttf"), ("bold", "seguisb.ttf"), ("num", "bahnschrift.ttf")] {
        let mut list = base.clone();
        let dir = std::env::var("HUD_FONTS").unwrap_or_else(|_| format!("{}\\Fonts\\", std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into())));
        if let Ok(b) = std::fs::read(format!("{dir}{file}")) {
            f.font_data.insert(name.into(), Arc::new(FontData::from_owned(b)));
            list.insert(0, name.into());
        }
        f.families.insert(if name == "text" { FontFamily::Proportional } else { FontFamily::Name(name.into()) }, list);
    }
    ctx.set_fonts(f);
    style(ctx);
}
fn style(ctx: &Context) {
    let mut v = Visuals::dark();
    v.panel_fill = c::ink();
    v.window_fill = c::ink();
    v.override_text_color = Some(c::text());
    v.extreme_bg_color = c::raise();
    v.selection.bg_fill = c::accent().gamma_multiply(0.5);
    v.selection.stroke = Stroke::new(1., c::accent());
    for (w, bg, line) in [(&mut v.widgets.inactive, c::raise(), Color32::TRANSPARENT), (&mut v.widgets.hovered, c::hover(), c::line()), (&mut v.widgets.active, c::line(), c::accent()), (&mut v.widgets.open, c::hover(), c::line())] {
        w.bg_fill = bg;
        w.weak_bg_fill = bg;
        w.bg_stroke = Stroke::new(1., line);
        w.fg_stroke = Stroke::new(1., c::text());
        w.corner_radius = CornerRadius::same(5);
        w.expansion = 0.;
    }
    // Scroll bars and small marks take these colors.
    v.widgets.hovered.fg_stroke.color = c::accent();
    v.widgets.active.fg_stroke.color = c::accent_hi();
    ctx.all_styles_mut(|s| {
        s.visuals = v.clone();
        s.spacing.item_spacing = egui::vec2(8., 5.);
        s.spacing.button_padding = egui::vec2(11., 5.);
        // The bar must stand out before the mouse is over it.
        s.spacing.scroll = egui::style::ScrollStyle { foreground_color: true, bar_width: 12., floating_width: 7., floating_allocated_width: 13., handle_min_length: 44., dormant_handle_opacity: 0.45, active_handle_opacity: 0.6, interact_handle_opacity: 1., interact_background_opacity: 1., ..egui::style::ScrollStyle::thin() };
        s.interaction.selectable_labels = false;
        for (k, z) in [(TextStyle::Body, 14.), (TextStyle::Button, 14.), (TextStyle::Small, 12.5)] {
            s.text_styles.insert(k, FontId::proportional(z));
        }
    });
}
/// A list that also scrolls when the content is dragged with the left button, like on a phone.
pub fn finger(area: egui::ScrollArea) -> egui::ScrollArea {
    area.scroll_source(egui::scroll_area::ScrollSource::ALL).on_drag_cursor(egui::CursorIcon::Grabbing)
}
pub fn star(s: f32) -> Color32 {
    const P: [(f32, [f32; 3]); 9] = [(0., [170., 170., 170.]), (1.5, [79., 192., 255.]), (2.5, [124., 255., 79.]), (3.3, [246., 240., 92.]), (4.2, [255., 150., 104.]), (5., [255., 110., 125.]), (6., [230., 110., 200.]), (7., [160., 150., 250.]), (9., [200., 190., 235.])];
    let i = P.iter().position(|p| p.0 >= s).unwrap_or(P.len() - 1).max(1);
    let (a, b) = (P[i - 1], P[i]);
    let t = ((s - a.0) / (b.0 - a.0)).clamp(0., 1.);
    let c = |k: usize| (a.1[k] + (b.1[k] - a.1[k]) * t) as u8;
    Color32::from_rgb(c(0), c(1), c(2))
}

/// Drawn by hand: the Windows number font has no star, and one from another font sits at the wrong height.
pub fn star_mark(p: &egui::Painter, c: egui::Pos2, r: f32, color: Color32) {
    let mut m = egui::Mesh::default();
    m.colored_vertex(c, color);
    for i in 0..10 {
        let a = std::f32::consts::PI * (i as f32 / 5. - 0.5);
        m.colored_vertex(c + egui::Vec2::angled(a) * if i % 2 == 0 { r } else { r * 0.45 }, color);
    }
    for i in 0..10 {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % 10);
    }
    p.add(egui::Shape::mesh(m));
}
/// Where digits really are in a line of text: their upper and lower edge, from the top.
/// The measures written in a font are not enough: with Bahnschrift they miss by two pixels.
pub fn ink(p: &egui::Painter, font: &FontId) -> (f32, f32) {
    let g = p.layout_no_wrap("1".into(), font.clone(), Color32::WHITE);
    let Some((r, c)) = g.rows.first().and_then(|r| Some((r, r.row.glyphs.first()?))) else { return (0., g.size().y) };
    let top = r.pos.y + c.pos.y + c.uv_rect.offset.y;
    (top, top + c.uv_rect.size.y)
}
/// Text that may end with a star. Returns the space it took.
pub fn put(p: &egui::Painter, pos: egui::Pos2, align: egui::Align2, t: &str, font: FontId, color: Color32) -> egui::Rect {
    let (top, low) = ink(p, &font);
    let (t, r) = t.strip_suffix('★').map_or((t, 0.), |t| (t, font.size * 0.42));
    let g = p.layout_no_wrap(t.to_owned(), font, color);
    let mut rect = align.anchor_size(pos, g.size() + egui::vec2(if r > 0. { r * 2. + 3. } else { 0. }, 0.));
    if align.y() == egui::Align::Center {
        rect = rect.translate(egui::vec2(0., pos.y - (top + low) / 2. - rect.min.y));
    }
    let x = rect.min.x + g.size().x;
    p.galley(rect.min, g, color);
    if r > 0. {
        star_mark(p, egui::pos2(x + 2. + r, rect.min.y + low - r * 0.85), r, color);
    }
    rect
}

pub fn star_pill(p: &egui::Painter, at: egui::Pos2, v: f32, estimated: bool) -> f32 {
    let c = star(v);
    let light = 0.3 * c.r() as f32 + 0.59 * c.g() as f32 + 0.11 * c.b() as f32 > 105.;
    let t = format!("{}{v:.2}★", if estimated { "≈" } else { "" });
    let w = if estimated { 62. } else { 53. };
    p.rect_filled(egui::Rect::from_min_size(at, egui::vec2(w, 19.)), 9.5, c);
    put(p, at + egui::vec2(w / 2., 9.5), egui::Align2::CENTER_CENTER, &t, num(12.5), if light { c::ink() } else { c::text() });
    w
}

#[cfg(test)]
#[test]
fn themes_are_readable() {
    let light = |c: [u8; 3]| 0.3 * c[0] as f32 + 0.59 * c[1] as f32 + 0.11 * c[2] as f32;
    for (back, name) in BACKS {
        for (accent, a) in ACCENTS {
            let c = Theme { back, accent: a }.colors();
            assert!(light(c[8]) - light(c[4]) > 120. && light(c[6]) - light(c[2]) > 90., "{name}");
            assert!((light(c[9]) - light(c[10])).abs() > 90. && light(c[9]) - light(c[0]) > 80., "{name} {accent}");
        }
    }
    // The default theme is the one the program always had.
    let c = Theme::default().colors();
    for (a, b) in [(c[0], [24, 21, 33]), (c[2], [39, 35, 54]), (c[6], [172, 165, 194])] {
        assert!(a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 4), "{a:?} {b:?}");
    }
}
