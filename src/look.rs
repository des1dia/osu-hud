//! What a replay shows over the play field: counters, keys, bars. The player picks them, drags them and changes their size.
//! Sizes are in units: 720 of them are the shorter side of the picture, so a video looks like the preview.
use crate::{
    judge::{Judged, Map},
    mods,
    osr::{self, Frame, Head, K1, K2, M1, M2},
    skin::Skin,
    theme::*,
};
use egui::{Align2, Color32, CursorIcon, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Part {
    #[default]
    Title,
    Accuracy,
    Pp,
    Hits,
    Combo,
    Ur,
    Keys,
    Timing,
    Health,
    Promo,
}
impl Part {
    pub const ALL: [Self; 10] = [Self::Title, Self::Accuracy, Self::Pp, Self::Hits, Self::Combo, Self::Ur, Self::Keys, Self::Timing, Self::Health, Self::Promo];
    pub fn name(self) -> &'static str {
        ["Map and player", "Accuracy", "pp", "100, 50 and misses", "Combo", "UR", "Keys", "Hit timing", "Health", "osu! HUD logo and link"][self as usize]
    }
    /// The side it stands at (0, 1 or 2, across and down), how far from there, and the size.
    fn home(self, tall: bool) -> ([u8; 2], [f32; 2], f32) {
        match (self, tall) {
            (Self::Title, false) => ([0, 0], [20., 16.], 1.),
            (Self::Accuracy, false) => ([2, 0], [-20., 14.], 1.),
            (Self::Pp, false) => ([2, 0], [-20., 54.], 1.),
            (Self::Hits, false) => ([2, 0], [-20., 92.], 1.),
            (Self::Combo, false) => ([0, 2], [20., -16.], 1.),
            (Self::Ur, false) => ([1, 2], [0., -42.], 1.),
            (Self::Keys, false) => ([2, 1], [-16., 0.], 1.),
            (Self::Timing, false) => ([1, 2], [0., -14.], 1.),
            (Self::Health, false) => ([0, 0], [20., 76.], 1.),
            (Self::Promo, false) => ([2, 2], [-18., -16.], 1.),
            // Phones show their own buttons over the top, the bottom and the right side: everything stays next to the play field.
            (Self::Title, true) => ([1, 0], [0., 176.], 1.3),
            (Self::Accuracy, true) => ([0, 0], [52., 316.], 1.4),
            (Self::Pp, true) => ([2, 0], [-52., 322.], 1.4),
            (Self::Hits, true) => ([1, 2], [0., -322.], 1.3),
            (Self::Combo, true) => ([0, 2], [52., -290.], 1.3),
            (Self::Ur, true) => ([1, 2], [0., -284.], 1.2),
            (Self::Keys, true) => ([2, 2], [-52., -280.], 1.2),
            (Self::Timing, true) => ([1, 2], [0., -252.], 1.3),
            (Self::Health, true) => ([1, 0], [0., 272.], 1.4),
            (Self::Promo, true) => ([1, 0], [0., 104.], 1.5),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub part: Part,
    pub on: bool,
    pub side: [u8; 2],
    pub off: [f32; 2],
    pub size: f32,
    /// Quarters of a turn to the right.
    #[serde(default)]
    pub turn: u8,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    All,
    Few,
    Clean,
}
/// Everything over one kind of picture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scene {
    pub items: Vec<Item>,
    /// A thin line at the bottom: how much of the map is over.
    pub progress: bool,
    /// 100, 50 and crosses where the notes were.
    pub marks: bool,
    /// Says what went wrong right after every mistake.
    pub explain: bool,
    /// Bars that run away from the keys.
    pub trace: bool,
    /// The link to the program as a picture for a phone camera.
    pub qr: bool,
    /// What came out, after the play, and for how many seconds.
    pub result: bool,
    pub secs: f32,
}
impl Default for Scene {
    fn default() -> Self {
        Self::new(false, Preset::All)
    }
}
impl Scene {
    fn new(tall: bool, p: Preset) -> Self {
        let mut s = Self { items: Part::ALL.iter().map(|p| Self::fresh(*p, tall)).collect(), progress: false, marks: true, explain: false, trace: false, qr: false, result: false, secs: 3. };
        s.preset(p, false);
        s
    }
    fn fresh(part: Part, tall: bool) -> Item {
        let (side, off, size) = part.home(tall);
        Item { part, on: false, side, off, size, turn: 0 }
    }
    /// `screen`: the name and the time are next to the picture already.
    pub fn preset(&mut self, p: Preset, screen: bool) {
        // The link is not a counter: only "Nothing" takes it away.
        for i in self.items.iter_mut().filter(|i| i.part != Part::Promo || p == Preset::Clean) {
            i.on = match p {
                Preset::All => i.part != Part::Health,
                Preset::Few => matches!(i.part, Part::Title | Part::Accuracy | Part::Pp | Part::Combo | Part::Keys),
                Preset::Clean => false,
            } && !(screen && i.part == Part::Title);
        }
        (self.marks, self.progress) = (p != Preset::Clean, p != Preset::Clean && !screen);
        if p == Preset::Clean {
            (self.explain, self.result) = (false, false);
        }
    }
    pub fn is(&self, p: Preset, screen: bool) -> bool {
        let mut s = self.clone();
        s.preset(p, screen);
        (s.explain, s.trace, s.result) = (self.explain, self.trace, self.result);
        s == *self && (p != Preset::Clean || !(self.explain || self.result))
    }
    /// Every part is there once, whatever the file says.
    fn fix(&mut self, tall: bool) {
        let old = std::mem::take(&mut self.items);
        self.items = Part::ALL.iter().map(|p| old.iter().find(|i| i.part == *p).copied().unwrap_or_else(|| Self::fresh(*p, tall))).collect();
        for i in &mut self.items {
            i.side = i.side.map(|s| s.min(2));
            let ok = i.off.iter().all(|v| v.is_finite() && v.abs() < 3000.) && i.size.is_finite();
            if !ok {
                (i.side, i.off, i.size) = i.part.home(tall);
            }
            i.size = i.size.clamp(SIZE.0, SIZE.1);
            i.turn %= 4;
        }
        self.secs = if self.secs.is_finite() { self.secs.clamp(1., 5.) } else { 3. };
    }
    pub fn home(&mut self, tall: bool) {
        for i in &mut self.items {
            (i.side, i.off, i.size) = i.part.home(tall);
            i.turn = 0;
        }
    }
}
const SIZE: (f32, f32) = (0.4, 3.);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub screen: Scene,
    pub wide: Scene,
    pub tall: Scene,
    /// Numbers of the skin instead of ours.
    pub skin: bool,
}
impl Default for Look {
    fn default() -> Self {
        let mut screen = Scene::new(false, Preset::All);
        screen.preset(Preset::All, true);
        Self { screen, wide: Scene::new(false, Preset::Few), tall: Scene::new(true, Preset::Few), skin: false }
    }
}
impl Look {
    pub fn fix(&mut self) {
        self.screen.fix(false);
        self.wide.fix(false);
        self.tall.fix(true);
    }
    /// Settings of 8.6 and older had two switches.
    pub fn old(&mut self, keys: bool, bar: bool) {
        for s in [&mut self.screen, &mut self.wide, &mut self.tall] {
            s.items[Part::Keys as usize].on &= keys;
            s.items[Part::Timing as usize].on &= bar;
        }
    }
}

/// One play and the moment that is shown.
pub struct Play<'a> {
    pub head: &'a Head,
    pub map: &'a Map,
    pub j: &'a Judged,
    pub pp: &'a [(f64, f32)],
    pub holds: &'a [Vec<(f64, f64)>; 4],
    pub title: &'a str,
    pub version: &'a str,
    pub t: f64,
}
pub const KEYS: [(u8, &str); 4] = [(K1, "K1"), (K2, "K2"), (M1, "M1"), (M2, "M2")];
/// When every key was held. A keyboard key is stored together with the mouse button of its side.
pub fn holds(f: &[Frame]) -> [Vec<(f64, f64)>; 4] {
    KEYS.map(|(bit, _)| {
        let on = |k: u8| k & bit != 0 && !(bit == M1 && k & K1 != 0) && !(bit == M2 && k & K2 != 0);
        let (mut out, mut from) = (vec![], None);
        for f in f {
            match (on(f.keys), from) {
                (true, None) => from = Some(f.t as f64),
                (false, Some(a)) => {
                    out.push((a, f.t as f64));
                    from = None;
                }
                _ => {}
            }
        }
        if let Some(a) = from {
            out.push((a, f64::MAX));
        }
        out
    })
}
fn unit(r: Rect) -> f32 {
    r.width().min(r.height()) / 720.
}

/// Collects the shapes of one part around the point 0, 0, so that its size is known before it gets its place.
struct Pen<'a> {
    p: &'a Painter,
    u: f32,
    out: Vec<Shape>,
    area: Rect,
}
impl Pen<'_> {
    /// Text with a soft shadow: it must be readable over any picture.
    fn text(&mut self, at: Pos2, a: Align2, t: &str, font: FontId, c: Color32) -> Rect {
        let g = self.p.layout_no_wrap(t.to_owned(), font, c);
        let r = a.anchor_size(at, g.size());
        for (d, k) in [(2.2, 0.28), (1., 0.5)] {
            self.out.push(Shape::galley_with_override_text_color(r.min + vec2(0., d * self.u), g.clone(), Color32::from_black_alpha((k * 255.) as u8)));
        }
        self.out.push(Shape::galley(r.min, g, c));
        self.area |= r;
        r
    }
    fn rect(&mut self, r: Rect, round: f32, c: Color32) {
        self.out.push(Shape::rect_filled(r, round, c));
        self.area |= r;
    }
    /// A number. `tail` is smaller and has its own color.
    fn number(&mut self, n: &str, size: f32, tail: &str, tint: Color32) {
        let base = self.text(pos2(0., 0.), Align2::LEFT_TOP, n, num(size * self.u), c::text());
        if !tail.is_empty() {
            let small = bold(size * 0.56 * self.u);
            let (_, foot) = ink(self.p, &num(size * self.u));
            let (_, mine) = ink(self.p, &small);
            self.text(pos2(base.max.x + size * if tail.len() == 1 { 0.03 } else { 0.14 } * self.u, base.min.y + foot - mine), Align2::LEFT_TOP, tail, small, tint);
        }
    }
    /// The same with pictures of the skin. False: the skin has no such pictures.
    fn skin(&mut self, skin: &mut Skin, kind: char, t: &str, size: f32) -> bool {
        let Some(l) = skin.digits(self.p.ctx(), kind, t) else { return false };
        // A digit of the built-in set is about 42 points high in the game.
        let tall = l.iter().map(|x| x.1.y).fold(1., f32::max);
        let k = size * 1.05 * self.u / tall.min(90.);
        let tight = skin.tight[(kind == 'c') as usize];
        let mut x = 0.;
        for (i, z) in l {
            let r = Rect::from_min_size(pos2(x, (tall - z.y) * k), z * k);
            self.out.push(Shape::image(i.id(), r, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), Color32::WHITE));
            self.area |= r;
            x += (z.x - tight) * k;
        }
        true
    }
}
fn fade(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0., 1.))
}

/// Shapes of one part and the place it takes. None: nothing to show.
fn build(p: &Painter, i: &Item, y: &Play, skin: &mut Skin, own: bool, s: &Scene, unit: f32) -> Option<(Vec<Shape>, Rect)> {
    let u = unit * i.size;
    let mut pen = Pen { p, u, out: vec![], area: Rect::NOTHING };
    let (t, j) = (y.t, y.j);
    let last = |n: usize| n.checked_sub(1);
    match i.part {
        Part::Title => {
            let m = mods::name(y.head.mods);
            let a = [Align2::LEFT_TOP, Align2::CENTER_TOP, Align2::RIGHT_TOP][i.side[0] as usize];
            let short = |s: &str, n: usize| if s.chars().count() > n { s.chars().take(n - 1).collect::<String>() + "…" } else { s.to_owned() };
            pen.text(pos2(0., 0.), a, &short(y.title, 46), bold(20. * u), c::text());
            let by = if y.head.player.is_empty() { String::new() } else { format!("   {}", y.head.player) };
            pen.text(pos2(0., 27. * u), a, &format!("{}{by}{}", short(y.version, 40), if m.is_empty() { m } else { format!("   +{m}") }), FontId::proportional(14.5 * u), c::text().gamma_multiply(0.78));
        }
        Part::Accuracy => {
            let v = format!("{:.2}%", osr::accuracy(hits(j, t)));
            if !own || !pen.skin(skin, 's', &v, 34.) {
                pen.number(v.trim_end_matches('%'), 34., "%", c::text().gamma_multiply(0.7));
            }
        }
        Part::Pp => {
            let n = y.pp.partition_point(|c| c.0 <= t);
            if y.pp.is_empty() {
                return None;
            }
            let v = format!("{:.0}", last(n).map_or(0., |n| y.pp[n].1));
            if own && pen.skin(skin, 's', &v, 30.) {
                let r = pen.area;
                pen.text(r.right_bottom() + vec2(5. * u, -1. * u), Align2::LEFT_BOTTOM, "pp", bold(17. * u), c::accent());
            } else {
                pen.number(&v, 30., "pp", c::accent());
            }
        }
        Part::Hits => {
            let h = hits(j, t);
            let mut x = 0.;
            for (n, col) in [(h[1], c::green()), (h[2], c::amber()), (h[3], c::red())] {
                pen.rect(Rect::from_min_size(pos2(x, 2. * u), vec2(4., 17.) * u), 2. * u, col);
                x = pen.text(pos2(x + 10. * u, -1. * u), Align2::LEFT_TOP, &n.to_string(), num(18. * u), c::text()).max.x + 15. * u;
            }
        }
        Part::Combo => {
            let n = last(j.combo.partition_point(|c| c.0 <= t));
            let (at, v) = n.map_or((f64::MIN, 0), |n| j.combo[n]);
            // A short push on every hit, in steps: each size of a letter has to be drawn once.
            let push = if v > 1 { 1. - ((t - at) / 110.).clamp(0., 1.) as f32 } else { 0. };
            let big = 46. * (1. + (push * 3.).ceil() * 0.025);
            if !own || !pen.skin(skin, 'c', &format!("{v}x"), big) {
                pen.number(&v.to_string(), big, "x", c::text().gamma_multiply(0.7));
            }
        }
        Part::Ur => {
            let e = &j.errors[..j.errors.partition_point(|e| e.0 <= t)];
            let n = e.len().max(1) as f32;
            let m = e.iter().map(|x| x.1).sum::<f32>() / n;
            let ur = (e.iter().map(|x| (x.1 - m).powi(2)).sum::<f32>() / n).sqrt() * 10.;
            pen.number(&format!("{ur:.0}"), 19., "UR", c::text().gamma_multiply(0.7));
        }
        Part::Keys => {
            let (cap, gap) = (38. * u, 6. * u);
            let used: Vec<usize> = (0..4).filter(|k| *k < 2 || !y.holds[*k].is_empty()).collect();
            // Somebody who plays with the mouse has no use for empty keys of the keyboard.
            let used: Vec<usize> = if y.holds[..2].iter().all(Vec::is_empty) && used.len() > 2 { used.into_iter().filter(|k| *k > 1).collect() } else { used };
            // A turn puts the keys in a row, the numbers stay upright. The trails run away from the nearest side.
            let row = i.turn % 2 == 1;
            let near = i.side[row as usize] == 0;
            let dir = if near ^ (i.turn > 1) { 1. } else { -1. };
            for (n, k) in used.iter().enumerate() {
                let step = n as f32 * (cap + gap);
                let b = Rect::from_min_size(if row { pos2(step, 0.) } else { pos2(0., step) }, vec2(cap, cap));
                let l = &y.holds[*k];
                let count = l.partition_point(|h| h.0 <= t);
                let col = if k % 2 == 0 { c::accent() } else { c::blue() };
                // 1 while the key is down, then it goes out quickly.
                let down = last(count).map_or(0., |n| 1. - ((t - l[n].1) / 110.).clamp(0., 1.)) as f32;
                if s.trace {
                    const SPAN: f64 = 1500.;
                    let long = 250. * u;
                    let (lo, hi) = if row { (b.min.y, b.max.y) } else { (b.min.x, b.max.x) };
                    let from = if dir < 0. { lo } else { hi } + dir * 5. * u;
                    let wide = if row { b.x_range() } else { b.y_range() };
                    let wide = wide.min + cap * 0.22..=wide.max - cap * 0.22;
                    let first = l.partition_point(|h| h.1 < t - SPAN);
                    for h in &l[first..count] {
                        let at = |v: f64| ((t - v.min(t)) / SPAN).clamp(0., 1.) as f32;
                        let (a, z) = (at(h.0), at(h.1));
                        // The far end melts away.
                        const PARTS: i32 = 8;
                        for s in 0..PARTS {
                            let (p0, p1) = (s as f32 / PARTS as f32, (s + 1) as f32 / PARTS as f32);
                            let (v0, v1) = (p0.max(z), p1.min(a));
                            if v1 > v0 {
                                let x = [from + dir * v0 * long, from + dir * v1 * long];
                                let run = x[0].min(x[1])..=x[0].max(x[1]);
                                let r = if row { Rect::from_x_y_ranges(wide.clone(), run) } else { Rect::from_x_y_ranges(run, wide.clone()) };
                                pen.out.push(Shape::rect_filled(r, 0., fade(col, 0.85 * (1. - (p0 + p1) / 2.))));
                            }
                        }
                    }
                }
                let q = b.shrink(1.6 * u * down);
                pen.out.push(Shape::rect_filled(q, 9. * u, Color32::from_black_alpha(120)));
                pen.out.push(Shape::rect_filled(q, 9. * u, fade(col, down)));
                pen.out.push(Shape::rect_stroke(q, 9. * u, Stroke::new(1.4 * u, fade(c::text(), 0.22 * (1. - down))), StrokeKind::Inside));
                let txt = if count > 0 { count.to_string() } else { KEYS[*k].1.into() };
                let font = num(if txt.len() > 3 { 12.5 } else { 15. } * u);
                let col = if down > 0.5 { c::on_accent() } else { c::text() };
                let g = p.layout_no_wrap(txt, font, col);
                pen.out.push(Shape::galley(q.center() - g.size() / 2., g, col));
                pen.area |= b;
            }
        }
        Part::Timing => {
            let w = y.map.win.map(|w| w as f32);
            // Every map gets the same width: the zones show how strict it is.
            let half = 128. * u;
            let k = half / w[2].max(1.);
            let mid = pos2(half, 12. * u);
            pen.area = Rect::from_min_size(pos2(0., 0.), vec2(half * 2., 24. * u));
            pen.out.push(Shape::rect_filled(Rect::from_center_size(mid, vec2(half * 2. + 6. * u, 10. * u)), 5. * u, Color32::from_black_alpha(90)));
            for (n, col) in [(w[2], c::amber()), (w[1], c::green()), (w[0], c::blue())] {
                pen.out.push(Shape::rect_filled(Rect::from_center_size(mid, vec2(n * 2. * k, 4. * u)), 2. * u, col.lerp_to_gamma(Color32::BLACK, 0.35)));
            }
            let n = j.errors.partition_point(|e| e.0 <= t);
            let near = &j.errors[n.saturating_sub(40)..n];
            for e in near {
                let age = ((t - e.0) / 4500.).clamp(0., 1.) as f32;
                let fresh = 1. - ((t - e.0) / 160.).clamp(0., 1.) as f32;
                let col = if e.1.abs() < w[0] { c::blue() } else if e.1.abs() < w[1] { c::green() } else { c::amber() };
                let x = mid.x + (e.1 * k).clamp(-half, half);
                pen.out.push(Shape::rect_filled(Rect::from_center_size(pos2(x, mid.y), vec2(2.4, 15. + 5. * fresh) * u), 1.2 * u, fade(col, (1. - age) * 0.95)));
            }
            pen.out.push(Shape::rect_filled(Rect::from_center_size(mid, vec2(2., 22.) * u), 1. * u, c::text()));
            if !near.is_empty() {
                // Where the last hits are on average.
                let m = near.iter().rev().take(20).map(|e| e.1).sum::<f32>() / near.len().min(20) as f32;
                let q = pos2(mid.x + (m * k).clamp(-half, half), mid.y - 11. * u);
                pen.out.push(Shape::convex_polygon(vec![q + vec2(0., 5.) * u, q + vec2(-4.5, -2.) * u, q + vec2(4.5, -2.) * u], c::text(), Stroke::NONE));
            }
        }
        Part::Promo => {
            let logo = crate::images::logo(p.ctx());
            let full = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
            if s.qr {
                let (n, l) = code();
                // Whole pixels: a camera does not like blurred squares.
                let px = p.pixels_per_point();
                let m = ((108. * u / *n as f32 * px).round() / px).max(1. / px);
                let side = m * (*n as f32 + 6.);
                let head = 34. * u;
                pen.rect(Rect::from_min_size(pos2(0., 0.), vec2(side, side + head - 4. * u)), 10. * u, Color32::WHITE);
                let mut mesh = egui::Mesh::default();
                for (k, _) in l.iter().enumerate().filter(|x| *x.1) {
                    let at = pos2(m * (3. + (k % n) as f32), m * (3. + (k / n) as f32));
                    mesh.add_colored_rect(Rect::from_min_size(at, vec2(m, m)), Color32::from_rgb(16, 14, 24));
                }
                pen.out.push(Shape::mesh(mesh));
                let g = p.layout_no_wrap("osu! HUD".into(), bold(16. * u), Color32::from_rgb(16, 14, 24));
                let w = 22. * u + 6. * u + g.size().x;
                let (x, mid) = ((side - w) / 2., side + head / 2. - 8. * u);
                if let Some(t) = logo {
                    pen.out.push(Shape::image(t.id(), Rect::from_center_size(pos2(x + 11. * u, mid), vec2(22., 22.) * u), full, Color32::WHITE));
                }
                pen.out.push(Shape::galley(pos2(x + 28. * u, mid - g.size().y / 2.), g, Color32::from_rgb(16, 14, 24)));
            } else {
                let b = Rect::from_min_size(pos2(0., 0.), vec2(38., 38.) * u);
                if let Some(t) = logo {
                    pen.out.push(Shape::image(t.id(), b, full, Color32::WHITE));
                }
                pen.area |= b;
                pen.text(pos2(b.max.x + 10. * u, 0.), Align2::LEFT_TOP, "osu! HUD", bold(17. * u), c::text());
                pen.text(pos2(b.max.x + 10. * u, 21. * u), Align2::LEFT_TOP, &link(), FontId::proportional(13. * u), c::text().gamma_multiply(0.78));
            }
        }
        Part::Health => {
            let l = &y.head.life;
            if l.is_empty() {
                return None;
            }
            let n = l.partition_point(|x| x.0 as f64 <= t);
            let v = match (last(n).map(|n| l[n]), l.get(n)) {
                (Some(a), Some(b)) if b.0 > a.0 => a.1 + (b.1 - a.1) * ((t as f32 - a.0) / (b.0 - a.0)),
                (Some(a), _) => a.1,
                _ => 1.,
            }
            .clamp(0., 1.);
            let b = Rect::from_min_size(pos2(0., 0.), vec2(280., 9.) * u);
            pen.rect(b, 4.5 * u, Color32::from_black_alpha(130));
            let col = if v > 0.5 { c::green() } else if v > 0.22 { c::amber() } else { c::red() };
            if v > 0.03 {
                pen.rect(Rect::from_min_size(b.min, vec2(b.width() * v, b.height())), 4.5 * u, col);
            }
        }
    }
    if i.turn > 0 && i.part != Part::Keys {
        for _ in 0..i.turn {
            pen.out.iter_mut().for_each(quarter);
            pen.area = Rect::from_two_pos(spin(pen.area.min), spin(pen.area.max));
        }
    }
    pen.area.is_positive().then_some((pen.out, pen.area))
}
fn spin(p: Pos2) -> Pos2 {
    pos2(-p.y, p.x)
}
/// A quarter of a turn to the right around 0, 0.
fn quarter(s: &mut Shape) {
    match s {
        Shape::Vec(l) => l.iter_mut().for_each(quarter),
        Shape::Text(t) => (t.pos, t.angle) = (spin(t.pos), t.angle + std::f32::consts::FRAC_PI_2),
        Shape::Rect(r) => r.rect = Rect::from_two_pos(spin(r.rect.min), spin(r.rect.max)),
        Shape::Circle(c) => c.center = spin(c.center),
        Shape::LineSegment { points, .. } => points.iter_mut().for_each(|p| *p = spin(*p)),
        Shape::Path(l) => l.points.iter_mut().for_each(|p| *p = spin(*p)),
        Shape::Mesh(m) => std::sync::Arc::make_mut(m).vertices.iter_mut().for_each(|v| v.pos = spin(v.pos)),
        _ => {}
    }
}
/// Where the program lives.
pub fn link() -> String {
    format!("github.com/{}", include_str!("repo.txt").trim())
}
/// Dark squares of the code with the link, row by row.
fn code() -> &'static (usize, Vec<bool>) {
    static CODE: std::sync::OnceLock<(usize, Vec<bool>)> = std::sync::OnceLock::new();
    CODE.get_or_init(|| {
        let q = qrcodegen::QrCode::encode_text(&format!("https://{}", link()), qrcodegen::QrCodeEcc::Medium);
        q.map_or((0, vec![]), |q| (q.size() as usize, (0..q.size().pow(2)).map(|i| q.get_module(i % q.size(), i / q.size())).collect()))
    })
}
pub fn hits(j: &Judged, t: f64) -> [u32; 4] {
    let m = &j.marks;
    m.partition_point(|m| m.t <= t).checked_sub(1).map_or([0; 4], |i| m[i].hits)
}
/// Where a part of this size stands.
fn spot(i: &Item, r: Rect, size: Vec2) -> Pos2 {
    let u = unit(r);
    let x = |k: usize, a: f32, all: f32, mine: f32| a + (all - mine) * i.side[k] as f32 / 2. + i.off[k] * u;
    pos2(x(0, r.min.x, r.width(), size.x), x(1, r.min.y, r.height(), size.y))
}
/// Writes down a new place. The side is the nearest one, so that the part stays there in a picture of another shape.
fn settle(i: &mut Item, r: Rect, b: Rect) {
    let u = unit(r);
    let near = |c: f32, a: f32, all: f32| match (c - a) / all {
        k if k < 0.36 => 0,
        k if k > 0.64 => 2,
        _ => 1,
    };
    i.side = [near(b.center().x, r.min.x, r.width()), near(b.center().y, r.min.y, r.height())];
    i.off = [0.; 2];
    let home = spot(i, r, b.size());
    i.off = [(b.min.x - home.x) / u, (b.min.y - home.y) / u];
}

/// Draws all parts, or only one of them. Returns where they are, for `edit`.
pub fn paint(p: &Painter, r: Rect, s: &Scene, y: &Play, skin: &mut Skin, own: bool, only: Option<Part>) -> Vec<(Part, Rect)> {
    let mut out = vec![];
    for i in s.items.iter().filter(|i| i.on && only.is_none_or(|o| o == i.part)) {
        let Some((shapes, area)) = build(p, i, y, skin, own, s, unit(r)) else { continue };
        let to = spot(i, r, area.size());
        let to = (to * p.pixels_per_point()).round() / p.pixels_per_point();
        for mut s in shapes {
            s.translate(to - area.min);
            p.add(s);
        }
        out.push((i.part, Rect::from_min_size(to, area.size())));
    }
    out
}

/// What the mouse holds.
#[derive(Clone, Copy, PartialEq)]
enum Grip {
    /// The part itself. The number is the place of the mouse inside it.
    Body(Vec2),
    /// A corner: the opposite one stays, the size was this when the distance was that.
    Corner(Pos2, f32, f32),
}
#[derive(Default)]
pub struct Hand {
    pub picked: Option<Part>,
    grip: Option<Grip>,
}
impl Hand {
    pub fn busy(&self) -> bool {
        self.grip.is_some()
    }
}
/// Dragging, sizing and turning on the picture itself.
pub fn edit(ui: &mut Ui, r: Rect, s: &mut Scene, boxes: &[(Part, Rect)], hand: &mut Hand) {
    let u = unit(r);
    let id = ui.id().with("look");
    if !ui.input(|i| i.pointer.any_down()) {
        hand.grip = None;
    }
    // The chosen one goes last: its squares are above the others.
    let mut order: Vec<&(Part, Rect)> = boxes.iter().collect();
    order.sort_by_key(|b| Some(b.0) == hand.picked);
    let mut hot = None;
    for (part, b) in order {
        let e = ui.interact(b.expand(5.), id.with(*part), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Grab);
        let Some(i) = s.items.iter_mut().find(|i| i.part == *part) else { continue };
        if e.clicked() || e.drag_started() {
            hand.picked = Some(*part);
        }
        if e.drag_started()
            // The mouse has moved a little before this counts as a drag.
            && let Some(q) = ui.input(|i| i.pointer.press_origin()) {
                hand.grip = Some(Grip::Body(q - b.min));
            }
        if let (true, Some(q), Some(Grip::Body(grab))) = (e.dragged(), e.interact_pointer_pos(), hand.grip) {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            let others: Vec<Rect> = boxes.iter().filter(|x| x.0 != *part).map(|x| x.1).collect();
            let (at, lines) = snap(Rect::from_min_size(q - grab, b.size()), r, &others, 16. * u);
            settle(i, r, at);
            let line = Stroke::new(1., c::accent());
            if let Some(x) = lines[0] {
                ui.painter().vline(x, r.y_range(), line);
            }
            if let Some(y) = lines[1] {
                ui.painter().hline(r.x_range(), y, line);
            }
        }
        if e.contains_pointer() && hand.grip.is_none() {
            hot = Some(*part);
        }
        if Some(*part) != hand.picked && ui.rect_contains_pointer(r) {
            ui.painter().rect_stroke(b.expand(5.), 4., Stroke::new(1., if hot == Some(*part) { c::accent() } else { fade(c::text(), 0.22) }), StrokeKind::Outside);
        }
    }
    let Some((part, b)) = boxes.iter().find(|b| Some(b.0) == hand.picked).copied() else { return };
    let Some(i) = s.items.iter_mut().find(|i| i.part == part) else { return };
    let inner = b;
    let b = b.expand(5.);
    ui.painter().rect_stroke(b, 0., Stroke::new(1.6, c::accent()), StrokeKind::Middle);
    // Squares at the corners, like in OBS. The opposite corner stays where it is.
    for (n, q) in [b.left_top(), b.right_top(), b.right_bottom(), b.left_bottom()].into_iter().enumerate() {
        let far = [inner.right_bottom(), inner.left_bottom(), inner.left_top(), inner.right_top()][n];
        let near = [inner.left_top(), inner.right_top(), inner.right_bottom(), inner.left_bottom()][n];
        let e = ui.interact(Rect::from_center_size(q, vec2(20., 20.)), id.with(("corner", n)), Sense::drag()).on_hover_cursor(if n % 2 == 0 { CursorIcon::ResizeNwSe } else { CursorIcon::ResizeNeSw });
        if e.drag_started()
            && let Some(q) = ui.input(|i| i.pointer.press_origin()) {
                hand.grip = Some(Grip::Corner(far, (q - far).dot((near - far).normalized()), i.size));
            }
        if let (true, Some(q), Some(Grip::Corner(far, was, size))) = (e.dragged(), e.interact_pointer_pos(), hand.grip) {
            let old = i.size;
            let long = (q - far).dot((near - far).normalized());
            i.size = (size * long / was.max(8.)).clamp(SIZE.0, SIZE.1);
            let v = (near - far) * (i.size / old);
            settle(i, r, Rect::from_two_pos(far, far + v));
        }
        let k = Rect::from_center_size(q, vec2(9., 9.));
        ui.painter().rect_filled(k, 0., if e.hovered() || e.dragged() { c::text() } else { c::accent() });
        ui.painter().rect_stroke(k, 0., Stroke::new(1., c::ink()), StrokeKind::Outside);
    }
    let p = ui.painter();
    let tag = p.layout_no_wrap(format!("{}   {:.0}%", part.name(), i.size * 100.), bold(12.), c::on_accent());
    let w = tag.size().x + 16. + 50.;
    let y = if b.min.y - 34. > r.min.y { b.min.y - 32. } else { b.max.y + 11. };
    let t = Rect::from_min_size(pos2((b.center().x - w / 2.).min(r.max.x - w - 4.).max(r.min.x + 4.), y), vec2(w, 22.));
    p.rect_filled(t, 6., c::accent());
    p.galley(t.min + vec2(8., 11. - tag.size().y / 2.), tag, c::on_accent());
    let spot = |n: f32| Rect::from_min_size(pos2(t.max.x - 25. * n, t.min.y), vec2(25., 22.));
    let small = |n: f32, s: crate::signs::Sign, name: &str, hint: &str| {
        let e = ui.interact(spot(n), id.with(name), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if e.hovered() {
            ui.painter().rect_filled(spot(n), 6., c::accent_hi());
        }
        crate::signs::sign(ui.painter(), spot(n).center(), s, c::on_accent(), 0.56);
        e.on_hover_text(hint).clicked()
    };
    let free = hand.grip.is_none();
    if small(2., crate::signs::Sign::Refresh, "turn", "Turn by 90° (R)") || free && ui.input(|i| i.key_pressed(egui::Key::R) && i.modifiers.is_none()) {
        i.turn = (i.turn + 1) % 4;
        settle(i, r, Rect::from_center_size(inner.center(), vec2(inner.height(), inner.width())));
    }
    let drop = small(1., crate::signs::Sign::Close, "hide", "Hide (Delete)");
    let wheel = ui.input(|i| i.smooth_scroll_delta().y);
    if wheel != 0. && free && ui.rect_contains_pointer(b) {
        let old = i.size;
        i.size = (i.size * (wheel * 0.0012).exp()).clamp(SIZE.0, SIZE.1);
        // It grows from its own middle.
        settle(i, r, Rect::from_center_size(inner.center(), inner.size() * (i.size / old)));
    }
    if drop || ui.input(|i| i.key_pressed(egui::Key::Delete)) {
        i.on = false;
        hand.picked = None;
    }
}
/// What the player can be happy or sad about, after the play. `a`: how visible it is.
pub fn result(p: &Painter, r: Rect, y: &Play, ur: f32, a: f32) {
    if a <= 0. {
        return;
    }
    // A phone is small: there the card takes almost the whole width.
    let u = unit(r) * if r.height() > r.width() { 1.1 } else { 1. };
    let h = y.head;
    p.rect_filled(r, 0., Color32::from_black_alpha((a * 150.) as u8));
    // Autoplay has no score in its file.
    let more = if h.score > 0 { 82. } else { 0. };
    let size = vec2(600., 372. + more) * u;
    let b = Rect::from_center_size(r.center() + vec2(0., (1. - a) * 18. * u), size);
    p.rect_filled(b, 20. * u, fade(c::ink(), a * 0.94));
    p.rect_stroke(b, 20. * u, Stroke::new(1.5 * u, fade(c::text(), a * 0.1)), StrokeKind::Inside);
    let say = |at: Pos2, al: Align2, t: &str, f: FontId, col: Color32| p.text(at, al, t, f, fade(col, a));
    let short = |s: &str, n: usize| if s.chars().count() > n { s.chars().take(n - 1).collect::<String>() + "…" } else { s.to_owned() };
    let grade = h.grade();
    let (letter, col) = (grade.trim_end_matches('H'), grade_color(grade));
    let letter = if letter == "X" { "SS" } else { letter };
    // The grade on the left, the name next to it.
    let g = Rect::from_min_size(b.min + vec2(28., 28.) * u, vec2(112., 112.) * u);
    p.rect_filled(g, 18. * u, fade(col, a * 0.16));
    say(g.center(), Align2::CENTER_CENTER, letter, bold(if letter.len() > 1 { 56. } else { 72. } * u), col);
    let x = g.max.x + 22. * u;
    let m = mods::name(h.mods);
    say(pos2(x, g.min.y + 6. * u), Align2::LEFT_TOP, &short(y.title, 27), bold(25. * u), c::text());
    say(pos2(x, g.min.y + 41. * u), Align2::LEFT_TOP, &short(y.version, 36), FontId::proportional(18. * u), c::dim());
    let who = say(pos2(x, g.min.y + 74. * u), Align2::LEFT_TOP, &short(&h.player, 24), bold(18. * u), c::text());
    if !m.is_empty() {
        say(pos2(who.max.x + 12. * u, who.center().y), Align2::LEFT_CENTER, &format!("+{m}"), bold(16. * u), c::accent());
    }
    // Two rows of numbers in boxes.
    let row = |y0: f32, tall: f32, big: f32, l: &[(&str, String, Color32)]| {
        let gap = 10. * u;
        let w = (b.width() - 56. * u - gap * (l.len() as f32 - 1.)) / l.len() as f32;
        for (n, (name, v, col)) in l.iter().enumerate() {
            let q = Rect::from_min_size(pos2(b.min.x + 28. * u + (w + gap) * n as f32, b.min.y + y0 * u), vec2(w, tall * u));
            p.rect_filled(q, 12. * u, fade(c::raise(), a));
            say(q.center() - vec2(0., 9. * u), Align2::CENTER_CENTER, v, num(big * u), *col);
            say(pos2(q.center().x, q.max.y - 15. * u), Align2::CENTER_CENTER, name, FontId::proportional(15. * u), c::dim());
        }
    };
    let pp = y.pp.last().map_or("–".into(), |p| format!("{:.0}", p.1));
    if more > 0. {
        let q = Rect::from_min_size(b.min + vec2(28., 162.) * u, vec2(b.width() - 56. * u, 72. * u));
        p.rect_filled(q, 12. * u, fade(c::raise(), a));
        say(q.left_center() + vec2(20. * u, 0.), Align2::LEFT_CENTER, "Score", FontId::proportional(16. * u), c::dim());
        say(q.right_center() - vec2(20. * u, 0.), Align2::RIGHT_CENTER, &crate::ui::spaced(h.score as i32), num(38. * u), c::text());
    }
    row(162. + more, 84., 31., &[("Accuracy", format!("{:.2}%", h.acc()), c::text()), ("Combo", format!("{}x", h.combo), c::text()), ("pp", pp, c::accent())]);
    row(258. + more, 84., 25., &[("300", h.hits[0].to_string(), c::blue()), ("100", h.hits[1].to_string(), c::green()), ("50", h.hits[2].to_string(), c::amber()), ("Misses", h.hits[3].to_string(), c::red()), ("UR", format!("{ur:.0}"), c::text())]);
}
pub fn grade_color(g: &str) -> Color32 {
    match g {
        "XH" | "SH" => Color32::from_rgb(214, 224, 238),
        "X" | "S" => Color32::from_rgb(255, 205, 92),
        "A" => c::green(),
        "B" => c::blue(),
        "C" => c::violet(),
        _ => c::red(),
    }
}
/// Sticks to the margins, the middle and the edges of other parts.
fn snap(b: Rect, r: Rect, others: &[Rect], margin: f32) -> (Rect, [Option<f32>; 2]) {
    const NEAR: f32 = 6.;
    let b = b.translate(vec2((r.min.x - b.min.x).max(0.) + (r.max.x - b.max.x).min(0.), (r.min.y - b.min.y).max(0.) + (r.max.y - b.max.y).min(0.)));
    let mut out = (b, [None; 2]);
    for k in 0..2 {
        let v = |p: Pos2| if k == 0 { p.x } else { p.y };
        let mut to: Vec<(f32, [bool; 3])> = vec![(v(r.min) + margin, [true, false, false]), (v(r.center()), [false, true, false]), (v(r.max) - margin, [false, false, true])];
        to.extend(others.iter().flat_map(|o| [v(o.min), v(o.center()), v(o.max)]).map(|x| (x, [true; 3])));
        let mine = [v(b.min), v(b.center()), v(b.max)];
        let best = to.iter().flat_map(|(x, l)| mine.iter().zip(l).filter(|m| *m.1).map(move |m| (*x, x - m.0))).filter(|d| d.1.abs() < NEAR).min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()));
        if let Some((x, d)) = best {
            out.0 = out.0.translate(if k == 0 { vec2(d, 0.) } else { vec2(0., d) });
            out.1[k] = Some(x);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn places() {
        let (a, b) = (Rect::from_min_size(pos2(0., 0.), vec2(1280., 720.)), Rect::from_min_size(pos2(50., 20.), vec2(858., 582.)));
        for tall in [false, true] {
            for p in Part::ALL {
                let mut i = Scene::fresh(p, tall);
                let (old, size) = (i, vec2(100., 40.));
                let at = Rect::from_min_size(spot(&i, a, size), size);
                settle(&mut i, a, at);
                let now = spot(&i, a, size);
                assert!((now - at.min).length() < 0.01, "{p:?} {old:?} {i:?}");
            }
        }
        // A part at the right edge stays there in a picture of another shape.
        let mut i = Scene::fresh(Part::Pp, false);
        settle(&mut i, a, Rect::from_min_size(pos2(1160., 600.), vec2(100., 40.)));
        assert_eq!(i.side, [2, 2]);
        let q = spot(&i, b, vec2(100., 40.) * unit(b));
        assert!((b.max.x - q.x - 120. * unit(b)).abs() < 0.1 && (b.max.y - q.y - 120. * unit(b)).abs() < 0.1, "{q:?}");
    }
    #[test]
    fn sticks() {
        let r = Rect::from_min_size(pos2(0., 0.), vec2(1000., 600.));
        let size = vec2(100., 50.);
        let (b, l) = snap(Rect::from_min_size(pos2(13., 300.), size), r, &[], 16.);
        assert_eq!((b.min.x, l[0]), (16., Some(16.)));
        let (b, l) = snap(Rect::from_min_size(pos2(452., 273.), size), r, &[], 16.);
        assert_eq!((b.center(), l), (r.center(), [Some(500.), Some(300.)]));
        let (b, _) = snap(Rect::from_min_size(pos2(-50., 900.), size), r, &[], 16.);
        assert!(r.contains_rect(b), "not out of the picture: {b:?}");
        let o = Rect::from_min_size(pos2(700., 100.), vec2(60., 20.));
        let (b, _) = snap(Rect::from_min_size(pos2(663., 200.), size), r, &[o], 16.);
        assert_eq!(b.max.x, 760., "right edges in one line");
    }
    #[test]
    fn saved() {
        let mut l = Look::default();
        assert!(l.wide.is(Preset::Few, false) && l.tall.is(Preset::Few, false) && l.screen.is(Preset::All, true));
        l.old(false, true);
        assert!(!l.screen.items[Part::Keys as usize].on && l.screen.items[Part::Timing as usize].on);
        l.wide.preset(Preset::Clean, false);
        assert!(l.wide.is(Preset::Clean, false) && l.wide.items.iter().all(|i| !i.on));
        let s = serde_json::to_string(&l).unwrap();
        assert_eq!(serde_json::from_str::<Look>(&s).unwrap(), l);
        // A damaged or older file.
        let mut l: Look = serde_json::from_str(r#"{"wide":{"items":[{"part":"Pp","on":true,"side":[9,0],"off":[1e9,0],"size":77}]}}"#).unwrap();
        l.fix();
        assert!(l.wide.items.len() == Part::ALL.len() && l.wide.items[2].on && l.wide.items[2].size <= 3. && l.wide.items[2].off == [-20., 54.], "{:?}", l.wide.items[2]);
    }
    #[test]
    fn keys() {
        let f = |t, keys| Frame { t, x: 0., y: 0., keys };
        let h = holds(&[f(0, 0), f(10, K1 | M1), f(20, K1 | M1 | M2), f(30, M2), f(40, 0), f(50, K2 | M2)]);
        assert_eq!(h, [vec![(10., 30.)], vec![(50., f64::MAX)], vec![], vec![(20., 40.)]]);
    }
}
