//! The list of replays and the numbers of every year.
use crate::{
    images::{self, Images, Job},
    launcher::{card_key, date, ink},
    look::grade_color,
    mods,
    pp::{Ask, Hit, PpCalc},
    setup::{Play, Rep, Year, year},
    theme::*,
    ui::{cut, spaced},
    view::{Icon, icon},
    win,
};
use eframe::egui::{self, Align2, Color32, FontId, Mesh, Painter, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use std::{
    collections::{BTreeMap, HashMap},
    sync::mpsc,
};

#[derive(Clone, Copy, PartialEq)]
pub enum RowAct {
    Open,
    Map,
    Save,
    Show,
    Send,
}
type Key = (String, u32, [u32; 4], u32, i32);
/// pp of replays. Counted in the background, and only for rows that have been on the screen.
pub struct Worth {
    known: HashMap<Key, Option<f32>>,
    ask: mpsc::Sender<(Key, std::path::PathBuf)>,
    got: mpsc::Receiver<(Key, f32)>,
}
impl Worth {
    pub fn new(ctx: &egui::Context) -> Self {
        let ((ask, jobs), (tx, got), ctx) = (mpsc::channel::<(Key, std::path::PathBuf)>(), mpsc::channel(), ctx.clone());
        std::thread::spawn(move || {
            let (mut calc, mut wait) = (PpCalc::new(crate::config::data_dir().join("maps"), None), vec![]);
            loop {
                if wait.is_empty() {
                    let Ok(j) = jobs.recv() else { return };
                    wait.push(j);
                }
                // The last rows first: they are what the player looks at now.
                wait.extend(jobs.try_iter());
                let Some((k, file)) = wait.pop() else { continue };
                if let Some(p) = worth(&mut calc, &k, file) {
                    if tx.send((k, p)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            }
        });
        Self { known: HashMap::new(), ask, got }
    }
    fn get(&mut self, r: &Rep) -> Option<f32> {
        for (k, p) in self.got.try_iter() {
            self.known.insert(k, Some(p));
        }
        let (h, file) = (&r.head, r.file.as_ref()?);
        let k = (h.md5.clone(), h.mods, h.hits, h.combo, h.score);
        if let Some(p) = self.known.get(&k) {
            return *p;
        }
        let _ = self.ask.send((k.clone(), file.clone()));
        self.known.insert(k, None);
        None
    }
}
/// None for a play that was not finished or had the help of the game: osu! gives nothing for it.
fn worth(calc: &mut PpCalc, (md5, mods, hits, combo, score): &Key, file: std::path::PathBuf) -> Option<f32> {
    let play = Hit { combo: *combo, hits: *hits, misses: hits[3], score: (*score).max(0) as u32 };
    let ask = Ask { id: 0, md5, local: Some(file), mods: *mods, lazer: false, acc: crate::osr::accuracy(*hits), play: Some(play) };
    let pp = calc.calc(&ask, false)?.pp;
    (hits.iter().sum::<u32>() >= calc.notes(&ask)?).then_some(pp)
}
const ROW: f32 = 64.;
const GAP: f32 = 6.;
const DAY: f32 = 38.;
fn day(t: i64) -> i64 {
    (t + win::zone()).div_euclid(86400)
}
fn day_name(d: i64, today: i64) -> String {
    match today - d {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ => date(d * 86400),
    }
}
/// Replays, newest first. `full`: with days, covers and buttons. Otherwise all of them are of one map.
pub fn rows(ui: &mut Ui, images: &mut Images, worths: &mut Worth, list: &[&Rep], full: bool, me: Option<&str>) -> Option<(usize, RowAct)> {
    let mut hit = None;
    // Where everything stands: days make the rows uneven.
    let (mut y, mut last) = (0., None);
    let mut days: Vec<(f32, i64, usize)> = vec![];
    let tops: Vec<f32> = list.iter().map(|r| {
        let d = day(r.head.date);
        if full && last.replace(d) != Some(d) {
            days.push((y, d, 0));
            y += DAY;
        }
        if let Some(d) = days.last_mut() {
            d.2 += 1;
        }
        y += ROW + GAP;
        y - ROW - GAP
    }).collect();
    let today = crate::training::today();
    crate::theme::finger(egui::ScrollArea::vertical()).id_salt("replays").auto_shrink(false).show_viewport(ui, |ui, view| {
        ui.set_height(y + 10.);
        ui.set_width(ui.available_width());
        let (o, w) = (ui.max_rect().min, ui.available_width() - 10.);
        for (y, d, n) in days.iter().filter(|d| d.0 + DAY > view.min.y && d.0 < view.max.y) {
            let c = o.y + y + 20.;
            let t = ui.painter().text(pos2(o.x, c), Align2::LEFT_CENTER, day_name(*d, today), bold(14.5), c::text());
            ui.painter().text(pos2(t.max.x + 9., c), Align2::LEFT_CENTER, n.to_string(), num(13.), c::dim());
        }
        let from = tops.partition_point(|t| t + ROW < view.min.y);
        for (i, t) in tops.iter().enumerate().skip(from).take_while(|t| *t.1 < view.max.y) {
            let r = Rect::from_min_size(o + vec2(0., *t), vec2(w, ROW));
            if let Some(a) = one(ui, images, worths.get(list[i]), r, i, list[i], full, me) {
                hit = Some((i, a));
            }
        }
    });
    hit
}
#[allow(clippy::too_many_arguments)]
fn one(ui: &mut Ui, images: &mut Images, pp: Option<f32>, r: Rect, i: usize, q: &Rep, full: bool, me: Option<&str>) -> Option<RowAct> {
    let (h, ok) = (&q.head, q.file.is_some());
    let e = ui.interact(r, ui.id().with(("rep", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    // The pointer may be over a button of this row.
    let over = ui.rect_contains_pointer(r);
    let fill = if over { c::raise() } else { c::panel() };
    ui.painter().rect_filled(r, 10., fill);
    if let Some(f) = q.file.as_ref().filter(|_| full)
        && let Some(t) = images.get(&card_key(q.set, f), || Job::card(q.set, q.file.clone())) {
            let a = Rect::from_min_size(r.min, vec2((r.width() * 0.42).min(400.), r.height()));
            images::fade(ui, &t, a, 10, a.width() * 0.7);
            // Darker, so that the name can be read on any cover.
            let mut m = Mesh::default();
            for (x, k) in [(a.min.x + 10., 120), (a.max.x, 60)] {
                m.colored_vertex(pos2(x, a.min.y), fade(fill, k));
                m.colored_vertex(pos2(x, a.max.y), fade(fill, k));
            }
            m.add_triangle(0, 1, 2);
            m.add_triangle(1, 2, 3);
            ui.painter().add(Shape::mesh(m));
            ui.painter().rect_filled(Rect::from_min_max(a.min, pos2(a.min.x + 10., a.max.y)), egui::CornerRadius { nw: 10, sw: 10, ne: 0, se: 0 }, fade(fill, 120));
        }
    let p = ui.painter().clone();
    let g = Rect::from_min_size(r.min + vec2(12., 11.), Vec2::splat(42.));
    let col = grade_color(h.grade());
    p.rect_filled(g, 10., if over && ok { c::accent() } else { ink(215) });
    if over && ok {
        icon(&p, g.center(), Icon::Play, c::on_accent());
    } else {
        let t = h.grade().trim_end_matches('H').replace('X', "SS");
        p.text(g.center(), Align2::CENTER_CENTER, &t, bold(if t.len() > 1 { 18. } else { 23. }), col);
    }
    // From the right: time, misses, combo, accuracy.
    let (y1, y2) = (r.min.y + 21., r.min.y + 43.);
    let mut right = r.max.x - 16.;
    let mut act = None;
    let when = || {
        let s = (h.date + win::zone()).rem_euclid(86400);
        if full { format!("{}:{:02}", s / 3600, s / 60 % 60) } else { date(h.date + win::zone()) }
    };
    if over && full {
        let saved = h.path.parent().is_some_and(|d| d.ends_with("Replays"));
        for (a, tip, on) in [(RowAct::Show, "Show the file in its folder", true), (RowAct::Save, "Save as .osr to the osu! Replays folder", !saved), (RowAct::Map, "Open the map page", ok), (RowAct::Send, "Send to a friend", true)] {
            if !on {
                continue;
            }
            let b = Rect::from_center_size(pos2(right - 15., r.center().y), Vec2::splat(34.));
            let e = ui.interact(b, ui.id().with(("act", a as u8, i)), Sense::click()).on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
            p.circle_filled(b.center(), 17., if e.hovered() { c::accent() } else { c::hover() });
            sign(&p, b.center(), a, if e.hovered() { c::on_accent() } else { c::text() });
            if e.clicked() {
                act = Some(a);
            }
            right -= 38.;
        }
    } else {
        p.text(pos2(right, r.center().y), Align2::RIGHT_CENTER, when(), num(13.5), c::dim());
    }
    right = r.max.x - if full { 172. } else { 116. };
    let miss = h.hits[3];
    let (t, mc) = match miss {
        0 => ("No misses".to_owned(), c::green()),
        1 => ("1 miss".to_owned(), c::red()),
        n => (format!("{n} misses"), c::red()),
    };
    p.text(pos2(right, y1), Align2::RIGHT_CENTER, format!("{:.2}%", h.acc()), num(17.), c::text());
    if let Some(v) = pp {
        let u = p.text(pos2(right - 74., y1 + 1.5), Align2::RIGHT_CENTER, "pp", num(12.5), c::accent());
        p.text(pos2(u.min.x - 3., y1), Align2::RIGHT_CENTER, spaced(v.round() as i32), num(17.), c::accent());
    }
    let b = p.text(pos2(right, y2), Align2::RIGHT_CENTER, t, FontId::proportional(13.), mc).min.x;
    p.text(pos2(b - 9., y2), Align2::RIGHT_CENTER, format!("{}x", h.combo), num(13.), c::dim());
    let (x, end) = (g.max.x + 14., right - 148.);
    // The mods stand right after the name, so the name gets what they leave.
    let m = mods::name(h.mods);
    let chip = (!m.is_empty()).then(|| p.layout_no_wrap(m, bold(12.), c::accent()));
    let room = end - x - chip.as_ref().map_or(0., |g| g.size().x + 24.);
    let w = cut(ui, &q.title, bold(15.5), if ok { c::text() } else { c::dim() }, pos2(x, r.min.y + 11.), room);
    if let Some(g) = chip {
        let b = Rect::from_min_size(pos2(x + w + 9., y1 - 9.5), vec2(g.size().x + 14., 19.));
        p.rect_filled(b, 9.5, ink(200));
        p.rect_filled(b, 9.5, c::accent().gamma_multiply(0.18));
        p.galley(b.center() - g.size() / 2., g, c::accent());
    }
    let mut dx = 0.;
    if q.stars > 0. {
        dx = cut(ui, &format!("{:.2}★", q.stars), num(13.5), star(q.stars), pos2(x, r.min.y + 34.), end - x) + 9.;
    }
    if !q.version.is_empty() {
        dx += cut(ui, &q.version, FontId::proportional(13.5), c::text().gamma_multiply(0.8), pos2(x + dx, r.min.y + 34.), end - x - dx) + 9.;
    }
    // Your own name on every row says nothing.
    if me.is_none_or(|m| !m.eq_ignore_ascii_case(&h.player)) && end - x - dx > 30. {
        cut(ui, &h.player, FontId::proportional(13.5), c::blue(), pos2(x + dx, r.min.y + 34.), end - x - dx);
    }
    let e = if ok { e } else { e.on_hover_text("The map is not installed. Click to find it on osu!") };
    act.or(e.clicked().then_some(RowAct::Open))
}
fn fade(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}
/// Small drawings for the buttons of a row.
fn sign(p: &Painter, o: Pos2, a: RowAct, col: Color32) {
    let s = Stroke::new(1.7, col);
    let line = |l: &[(f32, f32)]| _ = p.add(Shape::line(l.iter().map(|q| o + vec2(q.0, q.1)).collect(), s));
    match a {
        // A paper plane.
        RowAct::Send => {
            line(&[(-7.5, -1.), (7.5, -7.), (2., 7.5), (-1.2, 1.5), (-7.5, -1.)]);
            line(&[(-1.2, 1.5), (7.5, -7.)]);
        }
        // Four cards, as on the Maps button.
        RowAct::Map => {
            for (x, y) in [(-4., -4.), (4., -4.), (-4., 4.), (4., 4.)] {
                p.rect_stroke(Rect::from_center_size(o + vec2(x, y), Vec2::splat(5.5)), 1.5, s, egui::StrokeKind::Middle);
            }
        }
        RowAct::Show => line(&[(-7.5, 5.5), (-7.5, -6.), (-2.5, -6.), (-0.5, -3.5), (7.5, -3.5), (7.5, 5.5), (-7.5, 5.5)]),
        RowAct::Save => {
            line(&[(0., -7.), (0., 3.)]);
            line(&[(-4., -1.), (0., 3.), (4., -1.)]);
            line(&[(-7., 3.5), (-7., 7.), (7., 7.), (7., 3.5)]);
        }
        RowAct::Open => {}
    }
}
/// One panel: years to choose from and the numbers of the chosen one. Returns a play that was clicked.
pub fn years(ui: &mut Ui, pick: &mut Option<i32>, l: &[Rep], local: &[Year], plays: &HashMap<i32, u32>) -> Option<Play> {
    let mut reps: BTreeMap<i32, u32> = BTreeMap::new();
    l.iter().filter(|r| r.head.date > 1_167_600_000).for_each(|r| *reps.entry(year(r.head.date)).or_default() += 1);
    let mut all: std::collections::BTreeSet<i32> = reps.keys().copied().collect();
    all.extend(local.iter().map(|y| y.year));
    all.extend(plays.keys());
    if all.is_empty() {
        return None;
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 10., 136.), Sense::hover());
    ui.painter().rect_filled(r, 12., c::panel());
    let top = Rect::from_min_size(r.min + vec2(14., 12.), vec2(r.width() - 28., 30.));
    // A child of its own: the place for the panel is already taken.
    let mut line = ui.new_child(egui::UiBuilder::new().max_rect(top));
    {
        let ui = &mut line;
        // The wheel moves the years sideways.
        ui.style_mut().always_scroll_the_only_direction = true;
        crate::theme::finger(egui::ScrollArea::horizontal()).id_salt("years").auto_shrink([false, true]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.;
                ui.spacing_mut().button_padding = vec2(12., 4.);
                ui.spacing_mut().interact_size.y = 28.;
                for y in std::iter::once(None).chain(all.iter().rev().map(|y| Some(*y))) {
                    let on = *pick == y;
                    let t = RichText::new(y.map_or("All years".into(), |y| y.to_string())).font(bold(13.5)).color(if on { c::on_accent() } else { c::text() });
                    if ui.add(egui::Button::new(t).fill(if on { c::accent() } else { c::raise() }).corner_radius(14.)).clicked() {
                        *pick = y;
                    }
                }
            });
        });
    }
    let s = sum(local.iter().filter(|y| pick.is_none_or(|p| p == y.year)));
    let n: u32 = pick.map_or_else(|| reps.values().sum(), |p| reps.get(&p).copied().unwrap_or(0));
    let played: u32 = pick.map_or_else(|| plays.values().sum(), |p| plays.get(&p).copied().unwrap_or(0));
    let none = || "–".to_owned();
    let (count, what) = if played > 0 { (spaced(played as i32), "Plays") } else { (s.as_ref().map_or_else(none, |s| spaced(s.count as i32)), "Local scores") };
    let stars = s.as_ref().filter(|s| s.stars > 0.);
    let hard = s.as_ref().and_then(|s| s.hard.as_ref());
    let best = s.as_ref().and_then(|s| s.best.as_ref());
    let cells = [
        ("Replays", spaced(n as i32), c::text()),
        (what, count, c::text()),
        ("Accuracy", s.as_ref().map_or_else(none, |s| format!("{:.2}%", s.acc)), c::text()),
        ("Average stars", stars.map_or_else(none, |s| format!("{:.1}★", s.stars)), stars.map_or(c::dim(), |s| star(s.stars))),
        ("Hardest", hard.map_or_else(none, |h| format!("{:.1}★", h.0)), hard.map_or(c::dim(), |h| star(h.0))),
        ("Best play", best.map_or_else(none, |b| format!("{:.0} pp", b.0)), c::accent()),
    ];
    // The last two name their map, so they are wider.
    let w = (r.width() - 32.) / (cells.len() as f32 + 1.2);
    let (mut hit, mut x) = (None, r.min.x + 18.);
    for (i, (name, v, col)) in cells.iter().enumerate() {
        let play = [None, None, None, None, hard, best][i].map(|p| &p.1);
        let w = if i < 4 { w } else { w * 1.6 };
        put(ui.painter(), pos2(x, r.min.y + 54.), Align2::LEFT_TOP, v, num(25.), *col);
        ui.painter().text(pos2(x, r.min.y + 90.), Align2::LEFT_TOP, *name, FontId::proportional(13.), c::dim());
        if let Some(q) = play {
            let b = Rect::from_min_max(pos2(x - 8., r.min.y + 48.), pos2(x + w - 12., r.max.y - 5.));
            let e = ui.interact(b, ui.id().with(("play", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if e.hovered() {
                ui.painter().rect_stroke(b, 8., Stroke::new(1.2, c::accent()), egui::StrokeKind::Inside);
            }
            cut(ui, &q.title, FontId::proportional(13.), if e.hovered() { c::accent() } else { c::text() }, pos2(x, r.min.y + 108.), w - 24.);
            if e.on_hover_text(format!("{} [{}]. Click to open", q.title, q.version)).clicked() {
                hit = Some(q.clone());
            }
        }
        x += w;
    }
    let b = Rect::from_min_max(pos2(r.min.x, top.max.y), pos2(r.min.x + 18. + w * 4. - 10., r.max.y));
    ui.interact(b, ui.id().with("sums"), Sense::hover()).on_hover_text("Your own scores saved on this computer. Maps you deleted are not counted in stars and pp.");
    ui.add_space(4.);
    hit
}
/// Several years as one.
fn sum<'a>(l: impl Iterator<Item = &'a Year>) -> Option<Year> {
    let mut out: Option<Year> = None;
    let mut rated = 0.;
    for y in l {
        let n = y.count as f32;
        let o = out.get_or_insert(Year { year: y.year, count: 0, acc: 0., stars: 0., hard: None, best: None });
        o.acc = (o.acc * o.count as f32 + y.acc * n) / (o.count as f32 + n).max(1.);
        o.count += y.count;
        if y.stars > 0. {
            o.stars = (o.stars * rated + y.stars * n) / (rated + n).max(1.);
            rated += n;
        }
        for (o, y) in [(&mut o.hard, &y.hard), (&mut o.best, &y.best)] {
            if y.as_ref().is_some_and(|b| o.as_ref().is_none_or(|a| b.0 > a.0)) {
                *o = y.clone();
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn years_together() {
        let play = |n: &str| Play { title: n.into(), ..Default::default() };
        let y = |year, count, acc, stars, hard: f32, best: Option<(f32, &str)>| Year { year, count, acc, stars, hard: (hard > 0.).then(|| (hard, play("h"))), best: best.map(|b| (b.0, play(b.1))) };
        assert!(sum([].iter()).is_none());
        let l = [y(2024, 10, 90., 4., 6., Some((100., "a"))), y(2025, 30, 98., 0., 0., None), y(2026, 10, 90., 6., 7., Some((200., "b")))];
        let s = sum(l.iter()).unwrap();
        assert!(s.count == 50 && (s.acc - 94.8).abs() < 0.01 && (s.stars - 5.).abs() < 0.01 && s.hard.unwrap().0 == 7. && s.best.unwrap().1.title == "b");
    }
    #[test]
    fn names_of_days() {
        assert_eq!((day_name(20000, 20000).as_str(), day_name(19999, 20000).as_str(), day_name(0, 20000).as_str()), ("Today", "Yesterday", "1 Jan 1970"));
    }
}
