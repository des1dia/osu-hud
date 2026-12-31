//! The mistakes page: what repeats over many replays.
use parking_lot::Mutex;
use crate::{
    config,
    review::{self, BPM, Bin, CAUSES, DIRS, Find, GRID, JUMPS, Pick, Stat, Topic, bpm_name},
    setup::Rep,
    theme::*,
    ui::{cut, seg, spaced},
};
use eframe::egui::{self, Align2, Color32, FontId, Mesh, Rect, RichText, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, mpsc},
};

/// Changes together with the counting: old caches are then useless.
const VERSION: u32 = 1;
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Cache {
    version: u32,
    list: HashMap<String, Option<Stat>>,
}
struct Row {
    year: i32,
    key: String,
    player: String,
    replay: PathBuf,
    map: PathBuf,
}
pub struct Tour {
    pub title: String,
    pub list: Vec<(PathBuf, PathBuf, f64)>,
    pub i: usize,
}
pub struct Trends {
    done: Arc<Mutex<HashMap<String, Option<Stat>>>>,
    rx: Option<mpsc::Receiver<()>>,
    rows: Vec<Row>,
    seen: (usize, usize),
    player: String,
    players: Vec<(String, usize)>,
    take: usize,
    year: Option<i32>,
    sum: Option<(usize, Stat)>,
    hidden: HashMap<String, f32>,
    show_hidden: bool,
}
fn dir_vec(i: usize) -> Vec2 {
    Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4)
}
fn panel(ui: &Ui, r: Rect, t: &str) -> Rect {
    ui.painter().rect_filled(r, 10., c::panel());
    ui.painter().text(r.min + vec2(16., 13.), Align2::LEFT_TOP, t, bold(14.5), c::text());
    Rect::from_min_max(r.min + vec2(16., 42.), r.max - vec2(16., 14.))
}

impl Trends {
    pub fn new() -> Self {
        let c: Cache = config::load("mistakes.json");
        let list = if c.version == VERSION { c.list } else { HashMap::new() };
        Self { done: Arc::new(Mutex::new(list)), rx: None, rows: vec![], seen: (usize::MAX, 0), player: String::new(), players: vec![], take: 50, year: None, sum: None, hidden: config::load("tips.json"), show_hidden: false }
    }
    fn sync(&mut self, ctx: &egui::Context, reps: &[Rep], user: Option<&str>, hidden: &[String]) {
        if (reps.len(), hidden.len()) != self.seen {
            self.seen = (reps.len(), hidden.len());
            // One play can be both in Replays and in Data\r.
            let mut keys = std::collections::HashSet::new();
            self.rows = reps
                .iter()
                .filter_map(|r| {
                    let key = format!("{}-{}-{}", r.head.md5, r.head.player, r.head.score);
                    let map = r.file.clone()?;
                    keys.insert(key.clone()).then(|| Row { year: crate::setup::year(r.head.date), key, player: r.head.player.clone(), replay: r.head.path.clone(), map })
                })
                .collect();
            let mut n: HashMap<&str, usize> = HashMap::new();
            self.rows.iter().for_each(|r| *n.entry(&r.player).or_default() += 1);
            self.players = n.into_iter().filter(|(p, _)| !hidden.iter().any(|h| h == p)).map(|(p, n)| (p.to_owned(), n)).collect();
            self.players.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            if !self.players.iter().any(|p| p.0 == self.player) {
                let own = user.and_then(|u| self.players.iter().find(|p| p.0.eq_ignore_ascii_case(u)));
                self.player = own.or(self.players.first()).map(|p| p.0.clone()).unwrap_or_default();
            }
            (self.sum, self.rx) = (None, None);
        }
        if self.rx.is_none() {
            let todo: Vec<(String, PathBuf, PathBuf)> = {
                let d = self.done.lock();
                self.picked().filter(|r| !d.contains_key(&r.key)).map(|r| (r.key.clone(), r.replay.clone(), r.map.clone())).collect()
            };
            if !todo.is_empty() {
                let ((tx, rx), done, ctx) = (mpsc::channel(), self.done.clone(), ctx.clone());
                std::thread::spawn(move || {
                    for (key, r, m) in todo {
                        crate::setup::rest();
                        let s = std::panic::catch_unwind(|| review::study(&r, &m).map(|(_, m, j)| review::stat(&m, &j)).ok()).unwrap_or(None);
                        done.lock().insert(key, s);
                        ctx.request_repaint();
                        if tx.send(()).is_err() {
                            break;
                        }
                    }
                    let list = done.lock().clone();
                    config::save("mistakes.json", &Cache { version: VERSION, list });
                });
                self.rx = Some(rx);
            }
        }
        if let Some(rx) = &self.rx {
            loop {
                match rx.try_recv() {
                    Ok(()) => self.sum = None,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(_) => {
                        (self.rx, self.sum) = (None, None);
                        break;
                    }
                }
            }
        }
        if self.sum.is_none() {
            let d = self.done.lock();
            let mut s = Stat::default();
            let mut n = 0;
            for r in self.picked() {
                if let Some(x) = d.get(&r.key) {
                    n += 1;
                    if let Some(x) = x {
                        s.add(x);
                    }
                }
            }
            drop(d);
            self.sum = Some((n, s));
        }
    }
    fn picked(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(|r| r.player == self.player && self.year.is_none_or(|y| r.year == y)).take(self.take)
    }
    pub fn show(&mut self, ui: &mut Ui, reps: Option<&[Rep]>, user: Option<&str>, hidden: &mut Vec<String>) -> Option<Tour> {
        ui.spacing_mut().interact_size.y = 32.;
        let Some(reps) = reps else {
            ui.label(RichText::new("Reading replays…").color(c::dim()));
            return None;
        };
        self.sync(ui.ctx(), reps, user, hidden);
        if self.rows.is_empty() {
            ui.label(RichText::new("No replays with installed maps yet. osu! saves one after every map you pass.").color(c::dim()));
            return None;
        }
        let mut again = false;
        ui.horizontal(|ui| {
            again |= seg(ui, &mut self.take, &[(20, "Last 20"), (50, "Last 50"), (200, "Last 200")]);
            let mut l: Vec<i32> = self.rows.iter().filter(|r| r.player == self.player).map(|r| r.year).collect();
            l.sort_unstable_by(|a, b| b.cmp(a));
            l.dedup();
            if l.len() > 1 || self.year.is_some() {
                egui::ComboBox::from_id_salt("year").width(100.).height(420.).selected_text(self.year.map_or("All years".into(), |y| y.to_string())).show_ui(ui, |ui| {
                    again |= ui.selectable_value(&mut self.year, None, "All years").changed();
                    for y in l {
                        again |= ui.selectable_value(&mut self.year, Some(y), y.to_string()).changed();
                    }
                });
            }
            if self.players.len() > 1 || !hidden.is_empty() {
                let mine = user.and_then(|u| self.players.iter().find(|p| p.0.eq_ignore_ascii_case(u))).map(|p| p.0.clone());
                egui::ComboBox::from_id_salt("who").width(170.).height(420.).selected_text(&self.player).show_ui(ui, |ui| {
                    ui.set_min_width(250.);
                    for (p, n) in &self.players {
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
                        let cross = Rect::from_min_max(pos2(r.max.x - 30., r.min.y), r.max);
                        let e = ui.interact(Rect::from_min_max(r.min, cross.left_bottom()), ui.id().with(("who", p)), Sense::click());
                        let on = *p == self.player;
                        if on || e.hovered() {
                            ui.painter().rect_filled(r, 5., if on { c::raise() } else { c::hover() });
                        }
                        cut(ui, &format!("{p}  ({n})"), FontId::proportional(14.), if on { c::accent() } else { c::text() }, r.min + vec2(9., 6.), r.width() - 48.);
                        if e.clicked() {
                            self.player = p.clone();
                            again = true;
                            ui.close();
                        }
                        let x = ui.interact(cross, ui.id().with(("hide", p)), Sense::click()).on_hover_text("Hide this player. The replay files stay.");
                        let (c, s) = (cross.center(), Stroke::new(1.8, if x.hovered() { c::red() } else { c::dim() }));
                        ui.painter().line_segment([c - vec2(4.5, 4.5), c + vec2(4.5, 4.5)], s);
                        ui.painter().line_segment([c + vec2(-4.5, 4.5), c + vec2(4.5, -4.5)], s);
                        if x.clicked() {
                            hidden.push(p.clone());
                            again = true;
                        }
                    }
                    if !hidden.is_empty() {
                        ui.separator();
                        if ui.button(format!("Show {} hidden", hidden.len())).clicked() {
                            hidden.clear();
                            again = true;
                        }
                    }
                });
                if let Some(m) = mine.filter(|_| self.players.len() > 1)
                    && ui.button("Only me").on_hover_text("Hide everyone else").clicked() {
                        hidden.extend(self.players.iter().map(|p| p.0.clone()).filter(|p| *p != m));
                        self.player = m;
                        again = true;
                    }
            }
            let want = self.picked().count();
            let have = self.sum.as_ref().map_or(0, |s| s.0);
            let t = if have < want { format!("Analysing {have} of {want}…") } else { format!("{have} replays of {}", self.player) };
            ui.label(RichText::new(t).color(c::dim()));
        });
        if again {
            (self.sum, self.rx) = (None, None);
            ui.ctx().request_repaint();
        }
        let Some((_, s)) = self.sum.clone() else { return None };
        ui.add_space(6.);
        let mut hit = None;
        crate::theme::finger(egui::ScrollArea::vertical()).id_salt("mistakes").auto_shrink(false).show(ui, |ui| {
            let w = ui.available_width() - 10.;
            hit = self.cards(ui, w, &s);
            ui.add_space(12.);
            let gap = 12.;
            let (r, _) = ui.allocate_exact_size(vec2(w, 268.), Sense::hover());
            let c = (w - gap * 2.) / 3.;
            let cell = |i: usize| Rect::from_min_size(r.min + vec2((c + gap) * i as f32, 0.), vec2(c, 268.));
            heat(ui, panel(ui, cell(0), "Where you click"), &s);
            causes(ui, panel(ui, cell(1), "Why you miss"), &s);
            rose(ui, panel(ui, cell(2), "Jump direction"), &s);
            ui.add_space(12.);
            let (r, _) = ui.allocate_exact_size(vec2(w, 208.), Sense::hover());
            let c = (w - gap) / 2.;
            let names: Vec<String> = (0..BPM.len()).map(bpm_name).collect();
            bars(ui, panel(ui, Rect::from_min_size(r.min, vec2(c, 208.)), "Streams: misses by BPM"), &names, &s.bpm);
            let names: Vec<String> = JUMPS.iter().map(|x| x.to_string()).collect();
            bars(ui, panel(ui, Rect::from_min_size(r.min + vec2(c + gap, 0.), vec2(c, 208.)), "Jumps: misses by distance, in circles"), &names, &s.jump);
            ui.add_space(14.);
        });
        hit
    }
    fn cards(&mut self, ui: &mut Ui, w: f32, s: &Stat) -> Option<Tour> {
        let all = review::finds(s);
        let key = |f: &Find| format!("{}|{}", self.player, f.id);
        let gone = |f: &Find| self.hidden.get(&key(f)).is_some_and(|w| f.weight < w * 1.3);
        let count = all.iter().filter(|f| gone(f)).count();
        let list: Vec<(Find, bool)> = all.iter().map(|f| (f.clone(), gone(f))).filter(|f| self.show_hidden || !f.1).take(if self.show_hidden { 6 } else { 4 }).collect();
        if list.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(w, 74.), Sense::hover());
            ui.painter().rect_filled(r, 10., c::panel());
            let (a, b) = if count > 0 { ("Nothing new", "You have hidden all the tips. They come back if things get worse.") } else if s.plays < 5 { ("Not enough data yet", "A few more replays are needed to see patterns.") } else { ("No clear pattern", "Your misses are spread evenly. That is a good sign.") };
            ui.painter().text(r.min + vec2(18., 15.), Align2::LEFT_TOP, a, bold(17.), c::text());
            ui.painter().text(r.min + vec2(18., 42.), Align2::LEFT_TOP, b, FontId::proportional(14.), c::dim());
        }
        let mut hit = None;
        let mut flip = None;
        for (row, pair) in list.chunks(2).enumerate() {
            let c = if pair.len() == 1 { w } else { (w - 12.) / 2. };
            let text = |t: String, col| ui.painter().layout(t, FontId::proportional(13.5), col, c - 52.);
            let body: Vec<_> = pair.iter().map(|(f, _)| (f.facts.iter().map(|t| text(t.clone(), c::text())).collect::<Vec<_>>(), text(format!("Try: {}", f.tip), c::dim()))).collect();
            let h = body.iter().map(|b| b.0.iter().map(|g| g.size().y + 4.).sum::<f32>() + b.1.size().y).fold(0., f32::max) + 122.;
            let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            for (i, ((f, off), (facts, tip))) in pair.iter().zip(body).enumerate() {
                let b = Rect::from_min_size(r.min + vec2((c + 12.) * i as f32, 0.), vec2(c, h));
                let col = topic_color(f.topic).gamma_multiply(if *off { 0.5 } else { 1. });
                let p = ui.painter().clone();
                p.rect_filled(b, 10., c::panel());
                let g = p.layout_no_wrap(f.topic.name().into(), bold(12.), c::ink());
                let chip = Rect::from_min_size(b.min + vec2(16., 13.), g.size() + vec2(16., 5.));
                p.rect_filled(chip, chip.height() / 2., col);
                p.galley(chip.min + vec2(8., 2.5), g, c::ink());
                if row == 0 && i == 0 && !off {
                    p.text(pos2(chip.max.x + 10., chip.center().y), Align2::LEFT_CENTER, "Start here", FontId::proportional(13.), c::dim());
                }
                cut(ui, &f.title, bold(17.), if *off { c::dim() } else { c::text() }, b.min + vec2(16., 40.), c - 32.);
                let mut y = b.min.y + 67.;
                for g in facts {
                    p.circle_filled(pos2(b.min.x + 21., y + 9.), 2.5, col);
                    let dy = g.size().y + 4.;
                    p.galley(pos2(b.min.x + 32., y), g, c::text());
                    y += dy;
                }
                p.galley(pos2(b.min.x + 32., y), tip, c::dim());
                let ex = f.pick.map_or(vec![], |k| self.examples(k));
                let y = b.max.y - 40.;
                let mut x = b.min.x + 16.;
                if !ex.is_empty() {
                    let q = Rect::from_min_size(pos2(x, y), vec2(150., 28.));
                    if ui.put(q, egui::Button::new(RichText::new(format!("Watch {} example{}", ex.len(), if ex.len() == 1 { "" } else { "s" })).size(13.)).fill(c::hover())).clicked() {
                        hit = Some(Tour { title: f.title.clone(), list: ex, i: 0 });
                    }
                    x += 158.;
                }
                let q = Rect::from_min_size(pos2(x, y), vec2(74., 28.));
                let (t, about) = if *off { ("Restore", "Show this tip again.") } else { ("Got it", "Hide this tip. It comes back if it gets much worse.") };
                if ui.put(q, egui::Button::new(RichText::new(t).size(13.).color(c::dim())).fill(Color32::TRANSPARENT).stroke(Stroke::new(1., c::line()))).on_hover_text(about).clicked() {
                    flip = Some((key(f), f.weight, *off));
                }
            }
            ui.add_space(6.);
        }
        if let Some((k, weight, off)) = flip {
            if off { self.hidden.remove(&k) } else { self.hidden.insert(k, weight) };
            config::save("tips.json", &self.hidden);
        }
        if count == 0 {
            self.show_hidden = false;
        } else if ui.button(if self.show_hidden { "Hide them again".to_owned() } else { format!("Show {count} hidden") }).clicked() {
            self.show_hidden ^= true;
        }
        hit
    }
    /// Newest first. No more than three from one play, or all examples would come from one map.
    fn examples(&self, pick: Pick) -> Vec<(PathBuf, PathBuf, f64)> {
        let d = self.done.lock();
        let rows = self.picked().filter_map(|r| Some((r, d.get(&r.key)?.as_ref()?)));
        rows.flat_map(|(r, s)| s.bad.iter().filter(|b| pick.fits(b)).take(3).map(|b| (r.replay.clone(), r.map.clone(), b.t as f64))).take(20).collect()
    }
}
fn topic_color(t: Topic) -> Color32 {
    [c::accent(), c::blue(), c::amber(), c::green(), c::violet(), c::teal()][t as usize]
}

fn heat(ui: &Ui, r: Rect, s: &Stat) {
    let p = ui.painter();
    let rad = (r.height() - 22.).min(r.width()) / 2. / review::REACH;
    let c = pos2(r.center().x, r.min.y + rad * review::REACH);
    let step = rad * review::REACH * 2. / GRID as f32;
    let max = s.grid.iter().copied().max().unwrap_or(0).max(1) as f32;
    for (i, n) in s.grid.iter().enumerate().filter(|x| *x.1 > 0) {
        let q = c + vec2((i % GRID) as f32 + 0.5 - GRID as f32 / 2., (i / GRID) as f32 + 0.5 - GRID as f32 / 2.) * step;
        // Square root, or rare misses at the edge would be invisible.
        let k = (*n as f32 / max).sqrt();
        p.circle_filled(q, step * (0.16 + 0.34 * k), c::accent().lerp_to_gamma(c::amber(), k).gamma_multiply(0.3 + 0.7 * k));
    }
    p.circle_stroke(c, rad, Stroke::new(2., c::text()));
    p.line_segment([c - vec2(5., 0.), c + vec2(5., 0.)], Stroke::new(1.5, c::text()));
    p.line_segment([c - vec2(0., 5.), c + vec2(0., 5.)], Stroke::new(1.5, c::text()));
    let v = vec2(s.off.0, s.off.1) / s.off.2.max(1) as f32;
    let t = if v.length() < 0.03 { "Centred well".to_owned() } else { format!("Average: {:.0}% {}", v.length() * 100., DIRS[((v.angle() / std::f32::consts::FRAC_PI_4).round() as i32).rem_euclid(8) as usize]) };
    p.text(r.center_bottom() + vec2(0., 4.), Align2::CENTER_BOTTOM, t, FontId::proportional(13.), c::dim());
}
fn causes(ui: &Ui, r: Rect, s: &Stat) {
    let all: u32 = s.cause.iter().sum();
    let max = s.cause.iter().copied().max().unwrap_or(0).max(1) as f32;
    let h = r.height() / CAUSES.len() as f32;
    for (i, (name, n)) in CAUSES.iter().zip(s.cause).enumerate() {
        let y = r.min.y + h * i as f32;
        let p = ui.painter();
        p.text(pos2(r.min.x, y), Align2::LEFT_TOP, *name, FontId::proportional(13.), if n > 0 { c::text() } else { c::dim() });
        p.text(pos2(r.max.x, y), Align2::RIGHT_TOP, format!("{:.0}%", 100. * n as f32 / all.max(1) as f32), num(14.), if n > 0 { c::text() } else { c::dim() });
        let b = Rect::from_min_size(pos2(r.min.x, y + 20.), vec2(r.width(), 6.));
        p.rect_filled(b, 3., c::raise());
        p.rect_filled(Rect::from_min_size(b.min, vec2(b.width() * n as f32 / max, 6.)), 3., if n as f32 == max { c::accent() } else { c::bar() });
    }
}
fn rose(ui: &Ui, r: Rect, s: &Stat) {
    let p = ui.painter();
    let c = r.center() - vec2(0., 8.);
    let rad = ((r.height() - 58.) / 2.).min(r.width() / 2. - 40.);
    let ok = |b: &Bin| b.n >= 50;
    let max = s.dir.iter().filter(|b| ok(b)).map(Bin::rate).fold(0.5, f32::max);
    let worst = s.dir.iter().enumerate().filter(|x| ok(x.1) && x.1.miss > 0).max_by(|a, b| a.1.rate().total_cmp(&b.1.rate())).map(|x| x.0);
    p.circle_stroke(c, rad, Stroke::new(1., c::line()));
    p.circle_stroke(c, rad * 0.5, Stroke::new(1., c::line().gamma_multiply(0.6)));
    for (i, b) in s.dir.iter().enumerate() {
        let k = if ok(b) { b.rate() / max } else { 0. };
        let col = if worst == Some(i) { c::accent() } else { c::bar() };
        let mut m = Mesh::default();
        m.colored_vertex(c, col);
        for q in -4..=4 {
            m.colored_vertex(c + Vec2::angled((i as f32 + q as f32 / 9.) * std::f32::consts::FRAC_PI_4) * rad * k.max(0.02), col);
        }
        (1..9).for_each(|q| m.add_triangle(0, q, q + 1));
        p.add(Shape::mesh(m));
        let v = dir_vec(i);
        p.text(c + vec2(v.x * (rad + 21.), v.y * (rad + 13.)), Align2::CENTER_CENTER, if ok(b) { format!("{:.1}%", b.rate()) } else { "–".into() }, num(12.5), if worst == Some(i) { c::accent() } else { c::dim() });
    }
    p.text(r.center_bottom() + vec2(0., 4.), Align2::CENTER_BOTTOM, "Miss rate by where the cursor goes", FontId::proportional(13.), c::dim());
}
fn bars(ui: &Ui, r: Rect, names: &[String], b: &[Bin]) {
    let p = ui.painter();
    let w = r.width() / b.len() as f32;
    let max = b.iter().filter(|b| b.n >= 50).map(Bin::rate).fold(0.5, f32::max);
    let base = r.max.y - 34.;
    p.hline(r.x_range(), base, Stroke::new(1., c::line()));
    for (i, (n, b)) in names.iter().zip(b).enumerate() {
        let x = r.min.x + w * (i as f32 + 0.5);
        p.text(pos2(x, base + 6.), Align2::CENTER_TOP, n, num(12.5), if b.n >= 50 { c::text() } else { c::dim() });
        p.text(pos2(x, base + 21.), Align2::CENTER_TOP, if b.n > 0 { format!("{} notes", spaced(b.n as i32)) } else { "none".into() }, FontId::proportional(11.), c::dim());
        if b.n < 50 {
            continue;
        }
        let h = ((base - r.min.y - 18.) * b.rate() / max).max(2.);
        let q = Rect::from_min_max(pos2(x - (w * 0.3).min(26.), base - h), pos2(x + (w * 0.3).min(26.), base));
        p.rect_filled(q, 3., if b.rate() >= max * 0.99 && b.miss > 0 { c::accent() } else { c::bar() });
        p.text(pos2(x, base - h - 4.), Align2::CENTER_BOTTOM, format!("{:.1}%", b.rate()), num(12.5), c::text());
    }
}
