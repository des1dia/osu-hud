//! The map page: what the map is, its difficulties, pp and the trainer.
use crate::{
    api::Http,
    config,
    images::{self, Images, Job},
    reps::rows,
    library::Status,
    mods::{self, DT, EZ, HD, HR, effective},
    pp::{Ask as PpAsk, PpCalc},
    setup::Rep,
    theme::*,
    trainer::{self, Base, Look, Want},
    ui::{clock, cut, main_button, spaced, stats},
    web::{Diff, Set},
};
use eframe::egui::{self, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use std::{collections::HashMap, path::PathBuf, sync::mpsc};

pub enum Ask {
    Back,
    Get,
    Site,
    Listen,
    /// Autoplay with these mods.
    Auto(u32),
    Replay(usize),
    Train(Want),
    TrainAuto(Want),
    Practice,
}
/// The trainer of one difficulty.
struct Train {
    file: PathBuf,
    want: Want,
    base: Base,
    look: Option<Look>,
    /// The worker answers with the wish it counted for.
    tx: mpsc::Sender<Want>,
    rx: mpsc::Receiver<(Want, Option<Look>)>,
    asked: Option<Want>,
    ready: Option<Want>,
}
impl Train {
    fn new(ctx: &egui::Context, file: PathBuf, want: Want) -> Option<Self> {
        let raw = std::fs::read(&file).ok()?;
        let base = trainer::base(&raw)?;
        let ((tx, jobs), (done, rx)) = (mpsc::channel::<Want>(), mpsc::channel());
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let raw = String::from_utf8_lossy(&raw).trim_start_matches('\u{feff}').to_owned();
            while let Ok(w) = jobs.recv() {
                // While a slider moves, only the last position matters.
                let w = jobs.try_iter().last().unwrap_or(w);
                if done.send((w, trainer::look(&raw, &w, &base))).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Some(Self { file, want, base, look: None, tx, rx, asked: None, ready: None })
    }
    fn show(&mut self, ui: &mut Ui, busy: bool, offset: &mut f32) -> Option<Ask> {
        let mut ask = None;
        if let Some((w, l)) = self.rx.try_iter().last() {
            (self.ready, self.look) = (Some(w), l);
        }
        if self.asked != Some(self.want) {
            self.asked = Some(self.want);
            let _ = self.tx.send(self.want);
        }
        let (w, b) = (&mut self.want, self.base);
        ui.spacing_mut().interact_size.y = 27.;
        ui.spacing_mut().item_spacing.y = 6.;
        // Name, slider, value and a button that brings the map's own value back.
        let line = |ui: &mut Ui, name: &str, v: &mut u32, range: std::ops::RangeInclusive<u32>, text: String, own: Option<String>| {
            let (mut moved, mut back) = (false, false);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(52., 27.), Sense::hover());
                ui.painter().text(r.left_center(), Align2::LEFT_CENTER, name, bold(14.5), c::text());
                ui.spacing_mut().slider_width = (ui.available_width() - 250.).clamp(140., 420.);
                moved = ui.add(egui::Slider::new(v, range).show_value(false).trailing_fill(true)).changed();
                let (r, _) = ui.allocate_exact_size(vec2(130., 27.), Sense::hover());
                put(ui.painter(), r.left_center() + vec2(6., 0.), Align2::LEFT_CENTER, &text, num(16.), if own.is_some() { c::accent() } else { c::text() });
                if let Some(o) = own {
                    back = ui.button(o).on_hover_text("Back to the map's own value").clicked();
                }
            });
            (moved, back)
        };
        let mut v = w.speed;
        let t = format!("{:.2}x   {:.0} BPM", w.rate(), b.bpm * w.speed as f32 / 100.);
        let (moved, back) = line(ui, "Speed", &mut v, 50..=200, t, (w.speed != 100).then(|| "1.00x".into()));
        if moved {
            w.speed = v;
        }
        if back {
            w.speed = 100;
        }
        ui.horizontal(|ui| {
            ui.add_space(60.);
            for s in [75, 80, 90, 95, 105, 110, 115, 120, 130, 150] {
                let on = w.speed == s;
                if ui.add(egui::Button::new(RichText::new(format!("{:.2}", s as f32 / 100.)).size(12.5).color(if on { c::on_accent() } else { c::text() })).fill(if on { c::accent() } else { c::raise() }).corner_radius(12.)).clicked() {
                    w.speed = s;
                }
            }
        });
        ui.add_space(4.);
        for (i, name) in trainer::NAMES.iter().enumerate() {
            let now = w.shown(&b, i);
            let mut v = (now * 10.).round() as u32;
            let max = (w.max(i) * 10.) as u32;
            let (moved, back) = line(ui, name, &mut v, 0..=max, if w.capped(&b, i) { format!("{now:.1}  limit") } else { format!("{now:.1}") }, ((now - b.vals[i]).abs() > 0.04).then(|| format!("map {:.1}", b.vals[i])));
            if moved {
                w.set[i] = Some(v);
            }
            if back {
                // With "follow the speed" on, an empty field would move again.
                w.set[i] = (i < 2 && w.scale && w.speed != 100).then_some((b.vals[i] * 10.).round() as u32);
            }
        }
        ui.add_space(4.);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 18.;
            ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1., c::dim());
            if ui.checkbox(&mut w.scale, "AR and OD follow the speed").changed() && w.scale {
                (w.set[0], w.set[1]) = (None, None);
            }
            ui.checkbox(&mut w.pitch, "Change pitch");
            if ui.checkbox(&mut w.dt, "I will play it with DT").on_hover_text("osu! stops at AR 10 and OD 10. With DT on they can go up to 11.").changed() {
                w.set[0] = w.set[0].map(|v| v.min((w.max(0) * 10.) as u32));
                w.set[1] = w.set[1].map(|v| v.min((w.max(1) * 10.) as u32));
            }
        });
        ui.add_space(6.);
        let l = self.look.filter(|_| self.ready.is_some());
        let n = |v: Option<f32>| v.map_or("–".into(), |v| format!("{v:.0} pp"));
        stats(ui, &[("Stars", l.map_or("–".into(), |l| format!("{:.2}★", l.stars)), l.map_or(c::dim(), |l| star(l.stars))), ("Length", l.map_or("–".into(), |l| clock(l.length)), c::text()), ("95%", n(l.map(|l| l.pp[0])), c::text()), ("97%", n(l.map(|l| l.pp[1])), c::text()), ("99%", n(l.map(|l| l.pp[2])), c::text()), ("SS", n(l.map(|l| l.pp[3])), c::text())]);
        ui.label(RichText::new("Unranked: pp only shows how hard it is.").color(c::dim()));
        ui.add_space(4.);
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 34.;
            ui.spacing_mut().button_padding = vec2(14., 7.);
            let can = w.changes(&b) && !busy;
            if main_button(ui, if busy { "Making the map…" } else { "Create and open in osu!" }, can) {
                ask = Some(Ask::Train(*w));
            }
            if ui.add_enabled(can, egui::Button::new("Watch autoplay")).clicked() {
                ask = Some(Ask::TrainAuto(*w));
            }
            if ui.add_enabled(!busy, egui::Button::new("Practice the hardest part")).on_hover_text("The hardest 10 seconds as a looped map at 75, 90 and 100% speed").clicked() {
                ask = Some(Ask::Practice);
            }
        });
        if w.speed != 100 || w.dt {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Music offset").color(c::dim()));
                ui.add(egui::DragValue::new(offset).range(-100.0..=100.).speed(0.5).suffix(" ms")).on_hover_text("Change it if notes in new maps are early or late. Replays use it too.");
            });
        }
        ask
    }
}
type Calc = Option<([f32; 4], f32)>;
pub struct Info {
    pub set: Set,
    sel: usize,
    pub mods: u32,
    /// Are the map and the song here, so that autoplay can play them? It is asked again when the key changes.
    can: Option<((usize, Status, bool, usize), bool)>,
    calc: HashMap<(i32, u32), Option<Calc>>,
    tx: mpsc::Sender<(Diff, u32)>,
    rx: mpsc::Receiver<(i32, u32, Calc)>,
    train: Option<Train>,
}
impl Info {
    pub fn new(ctx: &egui::Context, web: Set, own: Option<Set>, map: i32) -> Self {
        let set = match own {
            Some(mut o) => {
                for d in &mut o.diffs {
                    if let Some(w) = web.diffs.iter().find(|w| w.id == d.id) {
                        (d.combo, d.plays, d.passes) = (w.combo, w.plays, w.passes);
                    }
                }
                Set { plays: web.plays, favs: web.favs, day: web.day, status: if o.status.is_empty() { web.status } else { o.status.clone() }, ..o }
            }
            None => web,
        };
        let ((tx, jobs), (done, rx)) = (mpsc::channel::<(Diff, u32)>(), mpsc::channel());
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut c = PpCalc::new(config::data_dir().join("maps"), Some(Http::new()));
            while let Ok((d, m)) = jobs.recv() {
                let mut one = |acc| c.calc(&PpAsk { id: d.id, md5: &d.md5, local: d.file.clone(), mods: m, lazer: false, acc, play: None }, true);
                let r = one(95.).and_then(|a| Some(([a.fc, one(97.)?.fc, one(99.)?.fc, a.ss], a.stars)));
                if done.send((d.id, m, r)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        let sel = set.diffs.iter().position(|d| d.id == map).unwrap_or(set.diffs.len().saturating_sub(1));
        Self { set, sel, mods: 0, can: None, calc: HashMap::new(), tx, rx, train: None }
    }
    /// The same mods as before.
    pub fn with(self, mods: u32) -> Self {
        Self { mods, ..self }
    }
    pub fn open_trainer(&mut self, ctx: &egui::Context) {
        let want = self.train.as_ref().map_or_else(Want::default, |t| Want { set: [None; 4], ..t.want });
        self.train = self.diff().and_then(|d| d.file.clone()).and_then(|f| Train::new(ctx, f, want));
    }
    pub fn diff(&self) -> Option<&Diff> {
        self.set.diffs.get(self.sel)
    }
    pub fn show(&mut self, ui: &mut Ui, images: &mut Images, worth: &mut crate::reps::Worth, st: Status, full: bool, waiting: bool, direct: bool, listening: bool, busy: bool, offset: &mut f32, reps: &[&Rep]) -> Option<Ask> {
        for (id, m, r) in self.rx.try_iter() {
            self.calc.insert((id, m), Some(r));
        }
        let key = (self.sel, st, full, self.calc.len());
        if self.can.is_none_or(|c| c.0 != key) {
            let can = self.diff().is_some_and(|d| d.file.as_ref().map_or(full && d.id > 0, |f| crate::library::playable(f)));
            self.can = Some((key, can));
        }
        let can = self.can.is_some_and(|c| c.1);
        let mut ask = ui.button("‹  Back").clicked().then_some(Ask::Back);
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ask = Some(Ask::Back);
        }
        ui.add_space(4.);
        let s = &self.set;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 10., 176.), Sense::hover());
        ui.painter().rect_filled(r, 10., c::raise());
        let file = s.diffs.iter().find_map(|d| d.file.clone());
        let key = file.as_ref().map_or(format!("hero{}", s.id), |f| format!("hero{}", f.display()));
        if let Some(t) = images.get(&key, || Job::hero(s.id, file.clone())).or_else(|| images.get(&format!("card{}", s.id), || Job::card(s.id, file.clone()))) {
            images::paint(ui, &t, r, 10., Color32::from_gray(105));
        }
        let (x, w) = (r.min.x + 22., r.width() - 44.);
        cut(ui, &s.title, bold(28.), c::text(), pos2(x, r.min.y + 18.), w);
        cut(ui, &format!("{}, mapped by {}", s.artist, s.creator), FontId::proportional(15.5), c::text(), pos2(x, r.min.y + 56.), w);
        let mut facts = vec![];
        let name = match s.status.as_str() {
            "ranked" => "Ranked",
            "approved" => "Approved",
            "qualified" => "Qualified",
            "loved" => "Loved",
            "" => "",
            _ => "Unranked",
        };
        if !name.is_empty() {
            facts.push(name.to_owned());
        }
        if s.plays > 0 {
            facts.push(format!("{} plays", spaced(s.plays as i32)));
            facts.push(format!("{} favourites", spaced(s.favs as i32)));
        }
        cut(ui, &facts.join(",  "), FontId::proportional(14.), c::text(), pos2(x, r.min.y + 80.), w);
        let row = Rect::from_min_size(pos2(x, r.max.y - 54.), vec2(w, 36.));
        let mut toggle = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            ui.spacing_mut().button_padding = vec2(16., 8.);
            let label = match st {
                Status::Installed => "Open in osu!",
                Status::Missing if waiting => "Download again",
                Status::Missing if direct => "Download via osu!direct",
                Status::Missing => "Download in browser",
                _ => "Import into osu!",
            };
            if main_button(ui, label, true) {
                ask = Some(Ask::Get);
            }
            if can && ui.button("Watch autoplay").clicked() {
                ask = Some(Ask::Auto(self.mods));
            }
            if self.diff().is_some_and(|d| d.file.is_some()) {
                let on = self.train.is_some();
                if ui.add(egui::Button::new(if on { RichText::new("Trainer").color(c::on_accent()) } else { "Trainer".into() }).fill(if on { c::accent_hi() } else { c::raise() })).on_hover_text("Change speed, AR, OD, CS and HP").clicked() {
                    toggle = true;
                }
            }
            if (s.id > 0 || st == Status::Installed) && ui.button(if listening { "Stop" } else { "Listen" }).clicked() {
                ask = Some(Ask::Listen);
            }
            if s.id > 0 && ui.link("osu! website").clicked() {
                ask = Some(Ask::Site);
            }
            if waiting && st == Status::Missing {
                ui.label(RichText::new("Waiting for install. After the download, press F5 in osu!").color(c::accent()));
            }
        });
        ui.add_space(16.);

        let area = ui.available_rect_before_wrap();
        let left = Rect::from_min_size(area.min, vec2(300., area.height()));
        let right = Rect::from_min_max(pos2(left.max.x + 24., area.min.y), pos2(area.max.x - 10., area.max.y));
        let mut sel = self.sel;
        ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
            ui.label(RichText::new(format!("Difficulties: {}", self.set.diffs.len())).font(bold(15.)));
            crate::theme::finger(egui::ScrollArea::vertical()).id_salt("diffs").auto_shrink(false).show(ui, |ui| {
                for (i, d) in self.set.diffs.iter().enumerate() {
                    let (r, e) = ui.allocate_exact_size(vec2(290., 34.), Sense::click());
                    let on = i == sel;
                    if on || e.hovered() {
                        ui.painter().rect_filled(r, 6., if on { c::raise() } else { c::hover() });
                    }
                    if on {
                        ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(0., 6.), vec2(3., 22.)), 1.5, c::accent());
                    }
                    put(ui.painter(), pos2(r.min.x + 12., r.center().y), Align2::LEFT_CENTER, &format!("{:.2}★", d.stars), num(14.5), star(d.stars));
                    cut(ui, &d.version, FontId::proportional(14.), c::text(), pos2(r.min.x + 72., r.center().y - 9.), 210.);
                    if e.clicked() {
                        sel = i;
                    }
                }
            });
        });
        let moved = std::mem::replace(&mut self.sel, sel) != sel;
        if toggle && self.train.take().is_some() {
            toggle = false;
        }
        if toggle || (moved && self.train.is_some()) {
            self.open_trainer(ui.ctx());
        }
        let Some(d) = self.diff().cloned() else { return ask };
        if let Some(t) = self.train.as_mut().filter(|t| Some(&t.file) == d.file.as_ref()) {
            let got = ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
                cut(ui, &format!("Trainer: [{}]", d.version), bold(17.), c::text(), right.min, right.width());
                ui.add_space(30.);
                crate::theme::finger(egui::ScrollArea::vertical()).id_salt("trainer").auto_shrink(false).show(ui, |ui| t.show(ui, busy, offset)).inner
            });
            return ask.or(got.inner);
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("[{}]", d.version)).font(bold(17.)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    for (m, n) in [(EZ, "EZ"), (DT, "DT"), (HR, "HR"), (HD, "HD")] {
                        let on = self.mods & m != 0;
                        if ui.add(egui::Button::new(RichText::new(n).font(bold(13.)).color(if on { c::on_accent() } else { c::dim() })).fill(if on { c::accent() } else { c::raise() })).clicked() {
                            self.mods ^= m;
                            if self.mods & (HR | EZ) == HR | EZ {
                                self.mods ^= (HR | EZ) & !m;
                            }
                        }
                    }
                });
            });
            let e = effective(d.ar, d.od, d.bpm, d.length, self.mods);
            let mul = |v: f32, k: f32| (if self.mods & HR != 0 { v * k } else if self.mods & EZ != 0 { v * 0.5 } else { v }).min(10.);
            let (id, m) = (d.id, self.mods);
            if let std::collections::hash_map::Entry::Vacant(e) = self.calc.entry((id, m)) {
                e.insert(None);
                let _ = self.tx.send((d.clone(), m));
            }
            let c = &self.calc[&(id, m)];
            let stars = c.flatten().map_or(d.stars, |c| c.1);
            let mut rows1 = vec![("Stars", format!("{stars:.2}★"), star(stars)), ("Length", clock(e.length), c::text()), ("BPM", format!("{:.0}", e.bpm), c::text())];
            for (n, v) in [("AR", e.ar), ("OD", e.od), ("CS", mul(d.cs, 1.3)), ("HP", mul(d.hp, 1.4))] {
                rows1.push((n, format!("{v:.1}"), c::text()));
            }
            rows1.push(("Circles", spaced(d.circles as i32), c::text()));
            rows1.push(("Sliders", spaced(d.sliders as i32), c::text()));
            if d.combo > 0 {
                rows1.push(("Combo", format!("{}x", spaced(d.combo as i32)), c::text()));
            }
            if d.plays > 0 {
                rows1.push(("Pass rate", format!("{:.0}%", 100. * d.passes as f32 / d.plays as f32), c::text()));
            }
            stats(ui, &rows1);
            ui.painter().hline(ui.max_rect().x_range(), ui.cursor().min.y, Stroke::new(1., c::line()));
            ui.add_space(8.);
            let n = mods::name(m);
            ui.label(RichText::new(if n.is_empty() { "pp for FC".into() } else { format!("pp for FC with +{n}") }).font(bold(15.)));
            match c {
                None => _ = ui.label(RichText::new("Calculating…").color(c::dim())),
                Some(None) => _ = ui.label(RichText::new("Could not calculate: the map file is unavailable.").color(c::dim())),
                Some(Some((p, _))) => stats(ui, &["95%", "97%", "99%", "SS"].iter().zip(p).map(|(n, v)| (*n, format!("{v:.0} pp"), c::text())).collect::<Vec<_>>()),
            }
            if !reps.is_empty() {
                ui.label(RichText::new("Replays on this difficulty").font(bold(15.)));
                if let Some((i, _)) = rows(ui, images, worth, reps, false, None) {
                    ask = Some(Ask::Replay(i));
                }
            }
        });
        ask
    }
}
