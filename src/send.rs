//! Send a replay to a friend: a list of friends, one click sends the code to their osu! chat.
use crate::{
    api::{Api, Http},
    config::{self, Auth},
    images::Images,
    kit::{but, field, foot, square},
    share,
    signs::Sign,
    social::{Person, ago, face, friends, unix},
    theme::*,
    ui::cut,
    win,
};
use eframe::egui::{self, Align2, FontId, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2};
use serde_json::json;
use std::{collections::HashMap, path::PathBuf, sync::mpsc};

/// What is sent.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub file: PathBuf,
    pub title: String,
    pub player: String,
    pub acc: f32,
    pub miss: u32,
}
enum Step {
    Busy,
    /// True: the replay is on the server, and this HUD is not needed any more.
    Sent(bool),
    Failed(String),
}
enum Ev {
    People(Result<Vec<Person>, String>),
    Step(i64, Result<bool, String>),
}
pub struct Picker {
    pub item: Item,
    find: String,
    people: Option<Result<Vec<Person>, String>>,
    known: Vec<i64>,
    steps: HashMap<i64, Step>,
    copied: Option<Result<(), String>>,
    tx: mpsc::Sender<i64>,
    rx: mpsc::Receiver<Ev>,
}
impl Picker {
    pub fn new(item: Item, wake: impl Fn() + Send + 'static) -> Self {
        let ((tx, ask), (out, rx)) = (mpsc::channel::<i64>(), mpsc::channel());
        let i = item.clone();
        std::thread::spawn(move || {
            let mut api = Api::new(Http::new(), Auth::load());
            let say = |e| {
                let _ = out.send(e);
                wake();
            };
            say(Ev::People(if api.social() { friends(&mut api).map_err(|e| e.to_string()) } else { Err("Sign in to osu! in the launcher, Settings, to see your friends.".into()) }));
            for to in ask {
                say(Ev::Step(to, send(&mut api, &i, to).map_err(|e| format!("{e:#}"))));
            }
        });
        Self { item, find: String::new(), people: None, known: share::known(), steps: HashMap::new(), copied: None, tx, rx }
    }
    /// True: the player wants to close the list.
    pub fn show(&mut self, ui: &mut Ui, images: &mut Images, height: f32) -> bool {
        for e in self.rx.try_iter() {
            match e {
                Ev::People(r) => {
                    self.people = Some(r.map(|mut l| {
                        let kind = |p: &Person| (!p.online, !self.known.contains(&p.id));
                        l.sort_by(|a, b| kind(a).cmp(&kind(b)).then(b.last.cmp(&a.last)).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
                        l
                    }));
                }
                Ev::Step(id, r) => _ = self.steps.insert(id, r.map_or_else(Step::Failed, Step::Sent)),
            }
        }
        let (mut close, top) = (false, ui.cursor().min.y);
        ui.horizontal(|ui| {
            close = square(ui, Sign::Back, 36., true, "Back");
            let w = ui.available_width();
            field(ui, Sign::Search, &mut self.find, "Find a friend", 36., w);
        });
        ui.add_space(4.);
        let about = if crate::cloud::on() { "Your friend gets a code in the osu! chat and can download the replay for" } else { "Your friend gets a code in the osu! chat. Your HUD has to run until the download, up to" };
        let about = format!("{about} {} days. They do not see your IP address.", share::DAYS);
        let about = ui.painter().layout(about, FontId::proportional(12.), c::dim(), ui.available_width());
        let h = (height - (ui.cursor().min.y - top) - about.size().y - 60.).max(60.);
        let mut to = None;
        crate::theme::finger(egui::ScrollArea::vertical()).id_salt("send").auto_shrink(false).max_height(h).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.;
            let q = self.find.trim().to_lowercase();
            match &self.people {
                None => _ = ui.label(RichText::new("Loading friends…").color(c::dim())),
                Some(Err(e)) => _ = ui.label(RichText::new(e).color(c::red())),
                Some(Ok(l)) if l.is_empty() => _ = ui.label(RichText::new("No friends yet. Add them on the osu! website.").color(c::dim())),
                Some(Ok(l)) => {
                    for p in l.iter().filter(|p| p.name.to_lowercase().contains(&q)) {
                        if self.row(ui, images, p) {
                            to = Some(p.id);
                        }
                    }
                }
            }
        });
        if let Some(id) = to {
            self.steps.insert(id, Step::Busy);
            let _ = self.tx.send(id);
        }
        ui.add_space(2.);
        let done = matches!(self.copied, Some(Ok(())));
        if foot(ui, &[but(if done { Sign::Check } else { Sign::Save }, if done { "Copied. Paste it with Ctrl + V" } else { "Copy the file" }).hint("For Discord and others: paste it with Ctrl + V")]).is_some() {
            self.copied = Some(self.copy().map_err(|e| format!("{e:#}")));
        }
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), about.size().y), Sense::hover());
        match &self.copied {
            Some(Err(e)) => _ = cut(ui, e, FontId::proportional(12.5), c::red(), r.min, r.width()),
            _ => _ = ui.painter().galley(r.min, about, c::dim()),
        }
        close
    }
    fn row(&self, ui: &mut Ui, images: &mut Images, p: &Person) -> bool {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 8., 44.), Sense::hover());
        if !ui.is_rect_visible(r) {
            return false;
        }
        ui.painter().rect_filled(r, 7., c::raise());
        let f = Rect::from_min_size(r.min + vec2(9., 6.), Vec2::splat(32.));
        face(ui, images, f, &p.name, &p.avatar);
        if p.online {
            ui.painter().circle(f.right_bottom() - vec2(4., 4.), 5., c::green(), Stroke::new(2., c::raise()));
        }
        let (x, w) = (f.max.x + 11., r.width() - 150.);
        let used = cut(ui, &p.name, bold(14.), c::text(), pos2(x, r.min.y + 5.), w - 40.);
        if self.known.contains(&p.id) {
            let b = Rect::from_min_size(pos2(x + used + 7., r.min.y + 7.), vec2(31., 15.));
            ui.painter().rect_filled(b, 4., c::accent().gamma_multiply(0.2));
            ui.painter().text(b.center(), Align2::CENTER_CENTER, "HUD", bold(10.), c::accent());
        }
        let (t, col) = match self.steps.get(&p.id) {
            Some(Step::Failed(e)) => (e.clone(), c::red()),
            Some(Step::Sent(false)) => ("Keep your HUD on until they download it".into(), c::amber()),
            _ if p.online => ("Online".into(), c::green()),
            _ => (p.last.map_or("Offline".into(), |t| ago(unix() - t)), c::dim()),
        };
        cut(ui, &t, FontId::proportional(12.5), col, pos2(x, r.min.y + 23.), w);
        let b = Rect::from_min_size(pos2(r.max.x - 82., r.min.y + 8.), vec2(74., 28.));
        match self.steps.get(&p.id) {
            Some(Step::Busy) => _ = ui.painter().text(b.center(), Align2::CENTER_CENTER, "Sending…", FontId::proportional(13.), c::dim()),
            Some(Step::Sent(_)) => _ = ui.painter().text(b.center(), Align2::CENTER_CENTER, "Sent", bold(13.5), c::green()),
            s => {
                let e = ui.interact(b, ui.id().with(("send", p.id)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                ui.painter().rect_filled(b, 6., if e.hovered() { c::accent() } else { c::line() });
                ui.painter().text(b.center(), Align2::CENTER_CENTER, if s.is_some() { "Try again" } else { "Send" }, bold(13.), if e.hovered() { c::on_accent() } else { c::text() });
                return e.clicked();
            }
        }
        false
    }
    /// The game gives replays names without meaning, so the copy gets a readable one.
    fn copy(&self) -> anyhow::Result<()> {
        let d = std::env::temp_dir().join("osu-hud");
        std::fs::create_dir_all(&d)?;
        let f = d.join(format!("{}.osr", win::file_name(&format!("{} - {}", self.item.player, self.item.title))));
        std::fs::write(&f, share::load(&self.item.file)?)?;
        win::copy_file(&f)
    }
}
/// Chat rules forbid flooding, so there is a limit for the overlay and the launcher together.
const MOST: usize = 5;
fn wait(sent: &mut Vec<i64>, now: i64) -> Option<i64> {
    sent.retain(|t| (0..60).contains(&(now - t)));
    if sent.len() >= MOST {
        return Some(sent[0] + 60 - now);
    }
    sent.push(now);
    None
}
/// True: the friend can download it without this HUD.
fn send(api: &mut Api, i: &Item, to: i64) -> anyhow::Result<bool> {
    let mut sent: Vec<i64> = config::load("sent.json");
    if let Some(s) = wait(&mut sent, unix()) {
        anyhow::bail!("{MOST} replays a minute at most. Wait {s} s.");
    }
    config::save("sent.json", &sent);
    let share::Offer { code, kept } = share::offer(&i.file, to)?;
    let t = share::message(&i.title, i.acc, i.miss, &code);
    if let Err(e) = api.call("POST", "chat/new", json!({"target_id": to, "message": t, "is_action": false})) {
        share::cancel(&code);
        return Err(e);
    }
    Ok(kept)
}

#[cfg(test)]
#[test]
fn limit() {
    let mut l = vec![];
    assert!((0..5).all(|i| wait(&mut l, 100 + i).is_none()));
    assert_eq!(wait(&mut l, 110), Some(50));
    assert_eq!(wait(&mut l, 160), None, "the first one is a minute old");
    assert_eq!(l.len(), 5);
    assert_eq!(wait(&mut vec![900; 5], 100), None, "a clock that was set back does not block");
}
