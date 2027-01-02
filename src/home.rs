//! The Home page: who you are, what you are good at and what to play again.
use crate::{
    analyzer::{self, Score},
    api::{Api, Http, User},
    config::{self, Auth},
    engine::{self, Cache, State},
    images::{self, Images, Job},
    library::Library,
    pp::PpCalc,
    theme::*,
    training::Training,
    ui::{self, Part, cut, spaced},
};
use eframe::egui::{self, Align2, FontId, Mesh, Rect, RichText, Sense, Shape, Ui, Vec2, pos2, vec2};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, SystemTime},
};

/// The account as osu! showed it last time, so that the page is never empty.
const FILE: &str = "me.json";
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Card {
    name: String,
    pp: f32,
    rank: i32,
    avatar: String,
    /// Names from before. Old scores on this computer still have them. None: saved by a version that did not ask.
    past: Option<Vec<String>>,
}
/// All names of the account.
pub fn names() -> Vec<String> {
    let (c, set): (Card, config::Config) = (config::load(FILE), config::load("config.json"));
    let user = set.user.map(|u| u.split(',').next().unwrap_or(&u).trim().to_owned());
    [c.name].into_iter().chain(user).chain(c.past.unwrap_or_default()).filter(|n| !n.is_empty()).collect()
}
enum Msg {
    Who(Card),
    Done(Vec<Score>, bool, Option<String>),
}
pub enum Ask {
    Map { set: i32, id: i32, md5: String },
    Refresh,
    Sign,
}
pub struct Me {
    s: State,
    card: Card,
    page: Part,
    best: Option<i32>,
    online: bool,
    rx: Option<mpsc::Receiver<Msg>>,
    /// Signed in when the scores were read last time. None: nobody has looked yet.
    signed: Option<bool>,
}
impl Me {
    pub fn new() -> Self {
        let mut m = Self { s: State::default(), card: config::load(FILE), page: Part::All, best: None, online: false, rx: None, signed: None };
        m.read();
        m
    }
    /// Takes what this program or the overlay has saved.
    fn read(&mut self) {
        let c: Cache = config::load("top5.json");
        self.put(&c.top, c.online, None);
        self.s.training = Training::load();
    }
    fn put(&mut self, top: &[Score], online: bool, note: Option<String>) {
        self.online = online;
        self.best = top.iter().max_by(|a, b| a.pp.total_cmp(&b.pp)).map(|s| s.set);
        (self.s.analysis, self.s.scores, self.s.source, self.s.note) = (analyzer::analyze(top), top.len(), engine::origin(online), note);
    }
    /// Keeps the page fresh. `dir`: the osu! folder, when it is known.
    pub fn poll(&mut self, ctx: &egui::Context, dir: Option<&Path>, user: Option<&str>, auth: &Auth) {
        let signed = !auth.refresh.is_empty();
        // After signing out nothing about the account stays.
        if !signed && !self.card.name.is_empty() && self.rx.is_none() && !cfg!(feature = "demo") {
            self.card = Card::default();
            let _ = std::fs::remove_file(config::data_dir().join(FILE));
        }
        if self.rx.is_none() && self.signed != Some(signed) && let Some(d) = dir {
            // Nothing to show yet, neither skills nor the account.
            let empty = self.s.analysis.is_none() || signed && self.card.past.is_none();
            if self.signed.replace(signed).is_some() || empty || old(Duration::from_secs(3600)) {
                self.load(ctx, d, user);
            }
        }
        let Some(rx) = &self.rx else { return };
        let mut end = None;
        for m in rx.try_iter() {
            match m {
                Msg::Who(c) => {
                    config::save(FILE, &c);
                    self.card = c;
                }
                Msg::Done(t, online, note) => end = Some((t, online, note)),
            }
        }
        if let Some((t, online, note)) = end {
            self.put(&t, online, note);
            (self.rx, self.s.loading) = (None, false);
        }
    }
    /// osu! was closed: the overlay may have saved new scores.
    pub fn closed(&mut self, ctx: &egui::Context, dir: Option<&Path>, user: Option<&str>) {
        self.read();
        if self.rx.is_none() && old(Duration::from_secs(600)) && let Some(d) = dir {
            self.load(ctx, d, user);
        }
    }
    pub fn load(&mut self, ctx: &egui::Context, dir: &Path, user: Option<&str>) {
        if self.rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        (self.rx, self.s.loading) = (Some(rx), true);
        let (dir, user, ctx) = (dir.to_owned(), user.map(str::to_owned), ctx.clone());
        std::thread::spawn(move || {
            let lib = Mutex::new(Library::open(dir, config::downloads_dir()));
            let http = Http::new();
            let (mut api, mut pp) = (Api::new(http.clone(), Auth::load()), PpCalc::new(config::data_dir().join("maps"), Some(http)));
            let mut top = config::load::<Cache>("top5.json").top;
            let who = |u: User| {
                let _ = tx.send(Msg::Who(Card { name: u.name, pp: u.pp, rank: u.rank, avatar: u.avatar, past: Some(u.past) }));
                ctx.request_repaint();
            };
            let (online, note) = engine::collect(&lib, &mut api, &mut pp, &mut top, user, &mut |u| who(u));
            config::save("top5.json", &Cache { online, top: top.clone() });
            let _ = tx.send(Msg::Done(top, online, note));
            ctx.request_repaint();
        });
    }
    pub fn best(&self) -> Option<i32> {
        self.best
    }

    /// `art`: the picture behind the name, `file`: where a set is on this computer.
    pub fn show(&mut self, ui: &mut Ui, images: &mut Images, art: Option<(i32, PathBuf)>, user: Option<&str>, file: &dyn Fn(i32) -> Option<PathBuf>) -> Option<Ask> {
        const TOP: f32 = 172.;
        let r = ui.max_rect();
        let mut ask = None;
        let head = Rect::from_min_size(r.min, vec2(r.width(), TOP));
        if let Some((set, f)) = art {
            let key = crate::launcher::card_key(set, &f);
            let big = images.get(&format!("hero{}", f.display()), || Job::hero(set, Some(f.clone())));
            if let Some(t) = big.or_else(|| images.get(&key, || Job::card(set, Some(f.clone())))) {
                images::paint(ui, &t, head, 0., egui::Color32::WHITE);
            }
        }
        // The picture ends in the color of the page.
        let mut m = Mesh::default();
        for (i, (y, a)) in [(0., 70u8), (0.45, 150), (1., 255)].into_iter().enumerate() {
            let col = crate::launcher::ink(a);
            m.colored_vertex(pos2(head.min.x, head.min.y + TOP * y), col);
            m.colored_vertex(pos2(head.max.x, head.min.y + TOP * y), col);
            if i > 0 {
                let n = i as u32 * 2;
                m.add_triangle(n - 2, n - 1, n);
                m.add_triangle(n - 1, n, n + 1);
            }
        }
        ui.painter().add(Shape::mesh(m));

        let signed = (self.signed != Some(false) || cfg!(feature = "demo")) && !self.card.name.is_empty();
        let name = if signed { self.card.name.as_str() } else { user.unwrap_or("Player") };
        let pic = Rect::from_min_size(pos2(r.min.x + 28., head.max.y - 104.), Vec2::splat(76.));
        crate::social::face(ui, images, pic, name, if signed { &self.card.avatar } else { "" });
        let (x, mut end) = (pic.max.x + 18., r.max.x - 28.);
        if signed && self.card.pp > 0. {
            let g = ui.painter().text(pos2(end, pic.center().y + 15.), Align2::RIGHT_BOTTOM, "pp", num(18.), c::accent());
            end = ui.painter().text(pos2(g.min.x - 6., pic.center().y + 22.), Align2::RIGHT_BOTTOM, spaced(self.card.pp as i32), num(38.), c::text()).min.x;
        }
        cut(ui, name, bold(30.), c::text(), pos2(x, pic.min.y + 10.), end - x - 20.);
        let mut line = match (signed, self.card.rank) {
            (true, n) if n > 0 => format!("#{}", spaced(n)),
            _ if self.s.scores == 0 => "No scores yet".into(),
            _ if self.online => format!("Based on your top {} plays", self.s.scores),
            _ => format!("Based on {} scores on this computer", self.s.scores),
        };
        if self.s.loading {
            line = "Updating…".into();
        }
        cut(ui, &line, FontId::proportional(15.), c::dim(), pos2(x, pic.min.y + 48.), end - x - 20.);

        let body = Rect::from_min_max(pos2(r.min.x + 28., head.max.y + 2.), pos2(r.max.x - 20., r.max.y));
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            ui.spacing_mut().interact_size.y = 30.;
            let Some(a) = &self.s.analysis else {
                if self.s.loading {
                    ui.label(RichText::new("Reading your scores. The first time this can take a minute.").color(c::dim()));
                } else {
                    ui.label(RichText::new(format!("{} of 5 scores needed to see your skills.", self.s.scores)).size(15.));
                    ui.label(RichText::new("Sign in to osu!, or play a few ranked maps.").color(c::dim()));
                    ui.add_space(6.);
                    ui.horizontal(|ui| {
                        if self.signed == Some(false) && ui.button("Set up sign-in").clicked() {
                            ask = Some(Ask::Sign);
                        }
                        if ui.button("Check again").clicked() {
                            ask = Some(Ask::Refresh);
                        }
                    });
                }
                return;
            };
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
            ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_min_max(row.min, pos2(row.max.x - 90., row.max.y))), |ui| {
                ui::tabs(ui, &mut self.page, &[(Part::All, "Overview"), (Part::Skills, "Skills"), (Part::Loss, "Lost pp"), (Part::Retry, "Retry"), (Part::Progress, "Progress")]);
            });
            let b = Rect::from_min_size(pos2(row.max.x - 82., row.min.y), vec2(82., 28.));
            let mut again = ui.new_child(egui::UiBuilder::new().max_rect(b));
            if self.s.loading {
                again.disable();
            }
            if again.put(b, egui::Button::new(RichText::new("Refresh").size(13.))).on_hover_text("Read your scores again").clicked() {
                ask = Some(Ask::Refresh);
            }
            ui.add_space(8.);
            let open = |i: usize| a.chokes.get(i).map(|c| Ask::Map { set: c.set, id: c.id, md5: c.md5.clone() });
            let mut go = None;
            ui.push_id(self.page as u8, |ui| {
                crate::theme::finger(egui::ScrollArea::vertical()).id_salt("me").auto_shrink(false).show(ui, |ui| {
                    ui.set_max_width(ui.available_width() - 10.);
                    match self.page {
                        Part::All => {
                            let (hit, all) = overview(ui, &self.s, a, images, file, body.height() - 62.);
                            ask = hit.and_then(open).or(ask.take());
                            go = all.then_some(Part::Retry);
                        }
                        Part::Retry => ask = ui::part_retry(ui, a, Some((images, file))).and_then(open).or(ask.take()),
                        p => {
                            ui.set_max_width(ui.available_width().min(680.));
                            match p {
                                Part::Skills => ui::part_skills(ui, a, self.s.source),
                                Part::Loss => ui::part_loss(ui, a),
                                _ => ui::progress(ui, &self.s.training),
                            }
                        }
                    }
                    ui.add_space(14.);
                });
            });
            self.page = go.unwrap_or(self.page);
        });
        ask
    }
}
/// Nobody has read the scores for this long.
fn old(d: Duration) -> bool {
    let t = std::fs::metadata(config::data_dir().join("top5.json")).and_then(|m| m.modified());
    t.map_or(true, |t| SystemTime::now().duration_since(t).is_ok_and(|a| a > d))
}
/// The skills on the left, what follows from them on the right. Returns a clicked play, and whether the whole list is wanted.
fn overview(ui: &mut Ui, s: &State, a: &analyzer::Analysis, images: &mut Images, file: &dyn Fn(i32) -> Option<PathBuf>, h: f32) -> (Option<usize>, bool) {
    let w = ui.available_width();
    let (mut hit, mut all) = (None, false);
    let skills = |ui: &mut Ui, h: f32| {
        ui.spacing_mut().item_spacing.y = 8.;
        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        ui.painter().rect_filled(q, 12., c::panel());
        ui::radar(&mut ui.new_child(egui::UiBuilder::new().max_rect(q.shrink2(vec2(6., 6.)))), a, h - 12.);
        crate::kit::tiles(ui, &[("Comfort", format!("{:.2}★", a.comfort), c::text()), ("Accuracy", format!("{:.2}%", a.acc), c::text()), ("Top 5", format!("{:.0} pp", a.level), c::text())]);
    };
    let mut rest = |ui: &mut Ui, n: usize| {
        ui.spacing_mut().item_spacing.y = 8.;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.), Sense::hover());
        let w = (r.width() - 8.) / 2.;
        for (i, (t, k, col)) in [("Best at", a.strong.first(), c::green()), ("Work on", a.weak.first(), c::amber())].into_iter().enumerate() {
            let b = Rect::from_min_size(r.min + vec2((w + 8.) * i as f32, 0.), vec2(w, 58.));
            let p = ui.painter();
            p.rect_filled(b, 10., col.gamma_multiply(0.13));
            p.text(b.min + vec2(14., 9.), Align2::LEFT_TOP, t, FontId::proportional(12.5), c::dim());
            p.text(b.min + vec2(14., 27.), Align2::LEFT_TOP, k.map_or("Not clear yet", |k| k.name()), bold(16.), col);
            if let Some(v) = k.and_then(|k| a.skills.iter().find(|s| s.skill == *k)).and_then(|s| s.value) {
                p.text(b.right_center() - vec2(14., 0.), Align2::RIGHT_CENTER, v.to_string(), num(24.), c::text());
            }
        }
        if let Some(n) = &s.note {
            ui::note(ui, None, n);
        }
        if a.chokes.is_empty() {
            return;
        }
        ui.add_space(4.);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Close to an FC").font(bold(15.)));
            if a.chokes.len() > n {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| all = ui.add(egui::Button::new(RichText::new("See all").size(13.).color(c::dim())).frame(false)).clicked());
            }
        });
        hit = ui::chokes(ui, &a.chokes[..n.min(a.chokes.len())], Some((&mut *images, file)));
    };
    if w < 560. {
        skills(ui, 270.);
        rest(ui, 5);
    } else {
        // Both columns end at about the same height.
        let h = (h - 60.).clamp(270., 400.);
        let left = (w * 0.48).min(h * 1.25);
        let n = ((h + 60. - 58. - 46.) / 66.) as usize;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 16.;
            ui.allocate_ui_with_layout(vec2(left, h + 60.), egui::Layout::top_down(egui::Align::Min), |ui| skills(ui, h));
            ui.vertical(|ui| rest(ui, n));
        });
    }
    (hit, all)
}
