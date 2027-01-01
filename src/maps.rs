//! The Maps panel of the overlay: picks for the player, search, forgotten maps and pools.
use crate::{
    analyzer::{Analysis, Skill, Skills},
    ends::{Hold, Line},
    engine::State,
    find::Style,
    form,
    images::{self, Images, Job},
    kit::{FOOT, above, but, field, foot, group, picks, square, tip},
    library::Status,
    mods::{self, DT, HD, HR},
    recommend::{Field, Goal, Item, Key, Pool, Query, Rec, STEPS, Want, minutes, plan},
    session::End,
    signs::{Sign, sign},
    tags::Tag,
    theme::*,
    ui::{Act, PoolEdit, clock, cut, dim, main_button, note, scroll, seg, spaced, tabs, type_name},
    view::{Icon, icon},
    wm::list,
};
use egui::{Align2, Color32, CursorIcon, FontId, Rect, RichText, ScrollArea, Sense, Stroke, Ui, Vec2, pos2, vec2};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Tab {
    #[default]
    You,
    Search,
    Old,
    Pools,
}
#[derive(Default)]
struct Search {
    text: String,
    want: Want,
    genre: Option<u8>,
    styles: u8,
    /// The filters are open.
    page: bool,
    asked: Key,
    at: Option<Instant>,
    wide: bool,
}
impl Search {
    fn key(&self) -> Key {
        (format!("{} {}", self.text.trim(), self.want.rules(0)).trim().to_owned(), self.genre, self.styles)
    }
    fn chosen(&self) -> bool {
        self.genre.is_some() || self.styles != 0 || self.want != Want::default()
    }
}
pub struct Maps {
    pub tab: Tab,
    pub q: Query,
    /// The list that was asked for last.
    asked: Option<Query>,
    page: bool,
    find: Search,
    /// Age and seed of the Nostalgia tab.
    pub old: (usize, u64),
    /// The name of the pool while it is being changed. True: the field has just opened.
    name: Option<(String, bool)>,
}
impl Default for Maps {
    fn default() -> Self {
        Self { tab: Tab::You, q: Query { goal: Goal::Today, pool: Pool::All, round: 0, want: Want::default() }, asked: None, page: false, find: Search::default(), old: (1, fastrand::u64(..)), name: None }
    }
}
impl Maps {
    /// Shows picks for this goal and asks for a new list.
    pub fn open(&mut self, g: Goal) {
        (self.tab, self.page, self.asked) = (Tab::You, false, None);
        self.q.goal = g;
    }
    /// A new pool: its name can be typed right away.
    pub fn name_it(&mut self, name: String) {
        self.name = Some((name, true));
    }
    /// A list to ask for. Nothing is asked while the filters are open.
    pub fn due(&mut self, s: &State) -> bool {
        let ready = s.analysis.is_some() && !s.loading && !self.page && self.asked != Some(self.q);
        if ready {
            self.asked = Some(self.q);
        }
        ready
    }
    pub fn show(&mut self, ui: &mut Ui, s: &State, menu: bool, images: &mut Images, acts: &mut Vec<Act>) {
        ui.set_max_width(ui.available_width());
        if menu && tabs(ui, &mut self.tab, &[(Tab::You, "For you"), (Tab::Search, "Search"), (Tab::Old, "Nostalgia"), (Tab::Pools, "Pools")]) {
            // A tab always leads to its maps.
            (self.page, self.find.page, self.name) = (false, false, None);
        }
        // Every tab keeps its own place in the list.
        ui.push_id(self.tab as u8, |ui| match self.tab {
            Tab::You => self.for_you(ui, s, images, acts),
            Tab::Search => search(ui, s, &mut self.find, images, acts),
            Tab::Old => old(ui, s, &mut self.old, images, acts),
            Tab::Pools => pools(ui, s, menu, &mut self.name, images, acts),
        });
    }

    fn for_you(&mut self, ui: &mut Ui, s: &State, images: &mut Images, acts: &mut Vec<Act>) {
        if goals(ui, &mut self.q.goal) {
            self.page = false;
        }
        let form = s.analysis.as_ref().and_then(|a| form::check(&s.session.plays, a));
        let p = s.analysis.as_ref().map(|a| plan(a, form.as_ref(), &self.q));
        // While the filters are open, the last list still counts. Later a list for other filters would only confuse.
        let rec = s.rec.as_ref().filter(|r| if self.page { r.plan.is_some_and(|p| p.goal == self.q.goal) } else { r.query == Some(self.q) });
        let fresh = rec.filter(|r| !s.rec_busy && !r.items.is_empty());

        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
        let mut right = r.max.x;
        if let Some(l) = fresh {
            let done = l.items.iter().filter(|i| passed(s, i)).count();
            let count = if done > 0 { format!("{done} of {} done", l.items.len()) } else { format!("{} maps", l.items.len()) };
            right = ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, format!("{count}, about {:.0} min", minutes(&l.items)), FontId::proportional(13.), c::dim()).min.x - 10.;
        }
        cut(ui, &about(self.q, p.map(|p| p.focus)), bold(15.), c::text(), r.min + vec2(0., 2.), right - r.min.x);
        if self.q.goal == Goal::Today {
            steps(ui, s, fresh);
        }
        // The filters take the place of the list. Everything above stays where it is, so the same button leads there and back.
        if self.page {
            return self.filters(ui, s);
        }
        if let (Some(p), Some(a)) = (p, &s.analysis) {
            self.pills(ui, a, p);
        }
        ui.add_space(4.);

        above(ui, FOOT, |ui| {
            let Some(rec) = rec else {
                if s.analysis.is_none() && !s.loading {
                    return note(ui, None, "The HUD needs 5 scores to know your level. Sign in to osu! in the launcher or play a few ranked maps.");
                }
                return ghosts(ui, if s.loading { "Reading your scores…" } else { "Finding maps…" });
            };
            scroll(ui, |ui| {
                rec.notes.iter().for_each(|n| note(ui, None, n));
                if rec.items.is_empty() && !s.rec_busy {
                    if rec.notes.is_empty() {
                        note(ui, None, "No maps match. Loosen a filter or pick another goal.");
                    }
                    if self.changed() && main_button(ui, "Reset filters", true) {
                        self.reset();
                    }
                }
                ui.spacing_mut().item_spacing.y = 6.;
                let focus = rec.plan.map_or(Skills::default(), |p| p.focus);
                let lit = |t: &Tag| t.skill.is_some_and(|k| focus.has(k));
                let mut last = None;
                for i in &rec.items {
                    if let Some(k) = i.step.filter(|k| last != Some(*k)) {
                        part(ui, k as usize, rec, focus);
                        last = Some(k);
                    }
                    card(ui, i, passed(s, i), &lit, images, acts);
                }
                if rec.items.iter().any(|i| i.pp.is_some()) {
                    dim(ui, "pp for an FC. Green: what it adds to your total.");
                }
            });
        });
        let any = fresh.is_some();
        let ready = fresh.is_some_and(|r| r.items.iter().any(|i| i.status == Status::Installed));
        match foot(ui, &[but(Sign::Play, "Start").main().on(ready).hint("Opens the first map in osu!. Ctrl + PageDown in song select: the next one."), but(Sign::Refresh, "Other maps").on(!s.rec_busy).hint("Pick a different set"), but(Sign::Save, "Save as pool").on(any).hint("Keep this list on the Pools tab")]) {
            Some(0) => acts.push(Act::Start),
            Some(1) => self.q.round += 1,
            Some(_) => acts.push(Act::Save),
            None => {}
        }
    }
    fn changed(&self) -> bool {
        self.q.want != Want::default() || self.q.pool != Pool::All
    }
    fn reset(&mut self) {
        (self.q.want, self.q.pool) = (Want::default(), Pool::All);
    }
    /// What the list is made of. Grey: chosen by the HUD. Colored: chosen by the player, the cross removes it.
    fn pills(&mut self, ui: &mut Ui, a: &Analysis, p: crate::recommend::Plan) {
        let w = &mut self.q.want;
        let mut page = false;
        with_button(ui, w.ranges().count() + w.skills.len() + w.mods.is_some() as usize + (self.q.pool != Pool::All) as usize, &mut page, |ui| {
            let mut open = false;
            if w.get(Field::Stars).is_none() {
                open |= pill(ui, &format!("{:.1}–{:.1}★", p.lo, p.hi), None).0;
            }
            open |= ranges(ui, w);
            if w.skills.is_empty() {
                for k in p.focus.iter() {
                    open |= pill(ui, k.name(), None).0;
                }
            }
            for k in w.skills.iter() {
                let (hit, out) = pill(ui, k.name(), Some(skill_color(k)));
                open |= hit;
                if out {
                    w.skills.flip(k);
                }
            }
            let (hit, out) = pill(ui, &mods_name(w.mods.unwrap_or(a.mods)), w.mods.map(|_| c::accent()));
            open |= hit;
            if out {
                w.mods = None;
            }
            if self.q.pool != Pool::All {
                let (hit, out) = pill(ui, if self.q.pool == Pool::Have { "Installed" } else { "Not installed" }, Some(c::accent()));
                open |= hit;
                if out {
                    self.q.pool = Pool::All;
                }
            }
            open
        });
        self.page |= page;
    }
    fn filters(&mut self, ui: &mut Ui, s: &State) {
        let form = s.analysis.as_ref().and_then(|a| form::check(&s.session.plays, a));
        let auto = s.analysis.as_ref().map(|a| (plan(a, form.as_ref(), &Query { want: Want::with(self.q.want.mods), ..self.q }), a.mods));
        let (back, reset) = way_back(ui, self.changed());
        if reset {
            self.reset();
        }
        page(ui, |ui| {
            let w = &mut self.q.want;
            let hint = match (w.skills.len(), auto.map(|a| a.0.focus).filter(|f| !f.is_empty())) {
                (0, Some(f)) => format!("Chosen for you: {}", f.names()),
                (0, None) => "Any".into(),
                (1, _) => "You can choose more than one".into(),
                _ => "Maps that train all of this come first".into(),
            };
            group(ui, "Skills", &hint, |ui| {
                toggles(ui, Skill::ALL.into_iter().map(|k| (k, k.name(), w.skills.has(k), skill_color(k)))).into_iter().for_each(|k| w.skills.flip(k));
            });
            let usual = mods_name(auto.map_or(0, |a| a.1));
            let hint = match w.mods {
                None => format!("Nothing chosen: your usual, {usual}"),
                Some(0) => "Without mods".into(),
                Some(m) => format!("Maps are picked for {}", mods::name(m)),
            };
            group(ui, "Mods", &hint, |ui| {
                let now = w.mods;
                let list = [(0, "No mod"), (HD, "HD"), (HR, "HR"), (DT, "DT")].map(|(m, t)| (m, t, if m == 0 { now == Some(0) } else { now.is_some_and(|n| n & m != 0) }, c::accent()));
                for m in toggles(ui, list.into_iter()) {
                    w.mods = match (m, now) {
                        (0, Some(0)) => None,
                        (0, _) => Some(0),
                        (m, n) => Some(n.unwrap_or(0) ^ m).filter(|n| *n != 0),
                    };
                }
            });
            let hint = if w.mods.unwrap_or(auto.map_or(0, |a| a.1)) & (HR | DT) != 0 { "Numbers with the mods, as you play it" } else { DRAG };
            group(ui, "Map", hint, |ui| sliders(ui, w, auto.map(|a| (a.0.lo, a.0.hi))));
            group(ui, "Where", "", |ui| seg(ui, &mut self.q.pool, &[(Pool::All, "All maps"), (Pool::Have, "Installed"), (Pool::Missing, "Not installed")]));
        });
        self.page = !back;
    }
}
fn passed(s: &State, i: &Item) -> bool {
    s.session.plays.iter().any(|p| p.md5 == i.md5 && p.end == End::Pass)
}
fn mods_name(m: u32) -> String {
    if m == 0 { "No mod".into() } else { mods::name(m) }
}
fn about(q: Query, focus: Option<Skills>) -> String {
    let f = focus.unwrap_or_default().iter().map(type_name).collect::<Vec<_>>().join(" and ");
    match q.goal {
        _ if f.is_empty() => ["Today's training", "Maps at your level", "Most pp for you", "Short and easy", "A step above your comfort"][q.goal as usize].into(),
        Goal::Today => format!("Today: {f}"),
        Goal::Weak if q.want.skills.is_empty() => format!("Your weak spot: {f}"),
        Goal::Farm if q.want.skills.is_empty() => "Most pp for you".into(),
        _ => format!("Trains {f}"),
    }
}

const GOALS: [(Goal, &str, fn() -> Color32, &str); 5] = [
    (Goal::Today, "Training", c::accent, "Half an hour for your weakest skill: warm up, work, check."),
    (Goal::Weak, "Weak spots", c::amber, "Maps that train what your top plays lack."),
    (Goal::Farm, "Farm pp", c::green, "Maps that suit you and add the most pp."),
    (Goal::Warm, "Warm-up", c::blue, "Short and easy, to get your hands going."),
    (Goal::Push, "Challenge", c::red, "A step above your comfort."),
];
fn goal_icon(p: &egui::Painter, c: egui::Pos2, g: Goal, col: Color32) {
    let s = Stroke::new(1.8, col);
    let line = |v: &[(f32, f32)]| _ = p.add(egui::Shape::line(v.iter().map(|(x, y)| c + vec2(*x, *y)).collect(), s));
    match g {
        Goal::Today => {
            for (x, h) in [(-6., 5.), (0., 9.), (6., 13.)] {
                p.rect_filled(Rect::from_min_max(c + vec2(x - 2., 6.5 - h), c + vec2(x + 2., 6.5)), 1., col);
            }
        }
        Goal::Weak => {
            p.circle_stroke(c, 7., s);
            p.circle_filled(c, 2.5, col);
        }
        Goal::Farm => {
            line(&[(-8., 5.), (-2., -1.), (2., 3.), (8., -5.)]);
            line(&[(3., -5.), (8., -5.), (8., 0.)]);
        }
        Goal::Warm => {
            p.circle_stroke(c, 4., s);
            for i in 0..8 {
                let v = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4);
                p.line_segment([c + v * 6.5, c + v * 9.], s);
            }
        }
        Goal::Push => line(&[(-9., 6.), (-2., -6.), (2., 0.), (4., -3.), (9., 6.), (-9., 6.)]),
    }
}
/// True: a goal was clicked.
fn goals(ui: &mut Ui, now: &mut Goal) -> bool {
    let mut hit = false;
    const GAP: f32 = 6.;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::hover());
    let w = (r.width() - GAP * 4.) / 5.;
    for (i, (g, name, col, about)) in GOALS.into_iter().enumerate() {
        let col = col();
        let b = Rect::from_min_size(r.min + vec2((w + GAP) * i as f32, 0.), vec2(w, 56.));
        let e = ui.interact(b, ui.id().with(("goal", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(about);
        let (on, hot) = (*now == g, e.hovered());
        let p = ui.painter();
        p.rect_filled(b, 10., if on { c::ink().lerp_to_gamma(col, 0.22) } else if hot { c::hover() } else { c::panel() });
        if on {
            p.rect_stroke(b, 10., Stroke::new(1.5, col), egui::StrokeKind::Inside);
        }
        goal_icon(p, pos2(b.center().x, b.min.y + 20.), g, if on || hot { col } else { c::dim() });
        p.text(pos2(b.center().x, b.min.y + 42.), Align2::CENTER_CENTER, name, bold(12.5), if on || hot { c::text() } else { c::dim() });
        if e.clicked() {
            (*now, hit) = (g, true);
        }
    }
    ui.add_space(5.);
    hit
}
/// How much of the training is done.
fn steps(ui: &mut Ui, s: &State, l: Option<&Rec>) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.), Sense::hover());
    ui.add_space(3.);
    // Without a list yet the line keeps its place: nothing jumps later.
    let Some(l) = l else {
        ui.painter().rect_filled(r.with_max_y(r.min.y + 5.), 2.5, c::panel());
        return;
    };
    let w = r.width() / l.items.len() as f32;
    for (n, i) in l.items.iter().enumerate() {
        let b = Rect::from_min_size(r.min + vec2(w * n as f32, 0.), vec2(w - 3., 5.));
        ui.painter().rect_filled(b, 2.5, if passed(s, i) { step_color(i.step.unwrap_or(0) as usize) } else { c::raise() });
    }
}
fn step_color(k: usize) -> Color32 {
    [c::blue(), c::amber(), c::accent()][k]
}
/// The heading of a part of the training.
fn part(ui: &mut Ui, k: usize, rec: &Rec, focus: Skills) {
    let (lo, hi) = rec.plan.map_or((0., 0.), |p| (p.lo, p.hi));
    let (name, a, b) = STEPS[k];
    let what = match k {
        0 => "easy, to get your hands going".into(),
        1 if focus.is_empty() => "at your level".into(),
        1 => format!("trains {}", focus.iter().map(type_name).collect::<Vec<_>>().join(" and ")),
        _ => "one map to see where you are".into(),
    };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 25.), Sense::hover());
    let y = r.max.y - 9.;
    let e = ui.painter().text(pos2(r.min.x + 2., y), Align2::LEFT_CENTER, name, bold(15.), step_color(k)).max.x;
    ui.painter().text(pos2(e + 9., y + 0.5), Align2::LEFT_CENTER, what, FontId::proportional(13.), c::dim());
    put(ui.painter(), pos2(r.max.x - 2., y), Align2::RIGHT_CENTER, &format!("{:.1}–{:.1}★", lo + (hi - lo) * a, lo + (hi - lo) * b), num(13.), c::dim());
}
/// Empty cards while maps are being found.
fn ghosts(ui: &mut Ui, t: &str) {
    dim(ui, t);
    let n = ((ui.available_height() / (CARD + 6.)) as usize).min(4);
    for k in 0..n {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 17., CARD), Sense::hover());
        let f = 1. - k as f32 * 0.22;
        let bar = |x: f32, y: f32, w: f32, h: f32| _ = ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(x, y), vec2(w, h)), 5., c::raise().gamma_multiply(f));
        ui.painter().rect_filled(r, 10., c::panel().gamma_multiply(f));
        bar(PIC + 12., 14., 190., 14.);
        bar(PIC + 12., 39., 130., 11.);
        bar(PIC + 12., 60., 90., 16.);
    }
}

pub fn skill_color(k: Skill) -> Color32 {
    match k {
        Skill::Aim => c::red(),
        Skill::Speed => c::amber(),
        Skill::Stamina => c::violet(),
        Skill::Accuracy => c::green(),
        Skill::Consistency => c::teal(),
        Skill::HighAr | Skill::LowAr => c::blue(),
    }
}
fn tag_color(t: &Tag) -> Color32 {
    match (t.skill, t.name) {
        (Some(k), _) => skill_color(k),
        (_, "Streams") => c::amber(),
        _ => c::dim(),
    }
}
/// Labels in one line, as many as fit. `lit`: what the map was picked for.
pub fn labels(ui: &Ui, tags: &[Tag], lit: &dyn Fn(&Tag) -> bool, at: egui::Pos2, w: f32) {
    let mut x = at.x;
    let mut l: Vec<&Tag> = tags.iter().collect();
    l.sort_by_key(|t| !lit(t));
    for (n, t) in l.into_iter().enumerate() {
        let (on, col) = (lit(t), tag_color(t));
        let g = ui.painter().layout_no_wrap(t.name.to_owned(), bold(12.), if on { c::ink() } else { col });
        let b = Rect::from_min_size(pos2(x, at.y), vec2(g.size().x + 16., 20.));
        if b.max.x > at.x + w {
            break;
        }
        ui.painter().rect_filled(b, 10., if on { col } else { col.gamma_multiply(0.16) });
        ui.painter().galley(b.center() - g.size() / 2., g, col);
        ui.interact(b, ui.id().with(("tag", n, at.y as i32)), Sense::hover()).on_hover_text(&t.why);
        x = b.max.x + 5.;
    }
}
/// Numbers of a map in one line, as many as fit. `at`: the left end of the line that they stand on.
pub fn numbers(ui: &Ui, l: &[(&str, String, &str)], at: egui::Pos2, w: f32) {
    let mut x = at.x;
    for (before, v, after) in l {
        let word = |t: &str| ui.painter().layout_no_wrap(t.to_owned(), FontId::proportional(12.5), c::dim());
        let (a, v, b) = (word(before), ui.painter().layout_no_wrap(v.clone(), num(14.), c::text()), word(after));
        let gap = |g: &egui::Galley| if g.size().x > 0. { g.size().x + 4. } else { 0. };
        let whole = gap(&a) + v.size().x + gap(&b);
        if x + whole > at.x + w {
            break;
        }
        let (high, low) = (at.y - ink(ui.painter(), &num(14.)).1, at.y - ink(ui.painter(), &FontId::proportional(12.5)).1);
        let (vx, bx) = (x + gap(&a), x + gap(&a) + v.size().x + 4.);
        for (g, x, y) in [(a, x, low), (v, vx, high), (b, bx, low)] {
            ui.painter().galley(pos2(x, y), g, c::text());
        }
        x += whole + 12.;
    }
}
fn state_text(i: &Item) -> Option<(&'static str, Color32)> {
    match i.status {
        Status::Installed => None,
        Status::InSongs => Some(("Press F5 in osu!", c::amber())),
        Status::Downloaded => Some(("Downloaded, import", c::amber())),
        Status::Missing if i.waiting => Some(("Waiting for install", c::accent())),
        Status::Missing => Some(("Not installed", c::dim())),
    }
}
fn mod_pill(ui: &Ui, m: u32, at: egui::Pos2) {
    let g = ui.painter().layout_no_wrap(mods::name(m), bold(12.), c::text());
    let r = Rect::from_min_size(at, vec2(g.size().x + 12., 19.));
    ui.painter().rect_filled(r, 9.5, c::shade().gamma_multiply(0.85));
    ui.painter().galley(r.center() - g.size() / 2., g, c::text());
}
const CARD: f32 = 90.;
const PIC: f32 = 122.;
/// Title and difficulty side by side: the difficulty keeps at least a third of the line.
pub fn names(ui: &Ui, title: &str, version: &str, size: f32, at: egui::Pos2, w: f32) {
    let width = |t: &str, f: FontId| ui.painter().layout_no_wrap(t.to_owned(), f, c::text()).size().x;
    let diff = format!("[{version}]");
    let (a, b) = (width(title, bold(size)), width(&diff, FontId::proportional(size - 1.5)));
    let first = if a + b + 8. <= w { a + 1. } else { a.min((w - 8. - b).max(w * 0.6)) };
    let used = cut(ui, title, bold(size), c::text(), at, first);
    cut(ui, &diff, FontId::proportional(size - 1.5), c::dim(), at + vec2(used + 8., 1.5), w - used - 8.);
}
fn card(ui: &mut Ui, i: &Item, done: bool, lit: &dyn Fn(&Tag) -> bool, images: &mut Images, acts: &mut Vec<Act>) {
    let extra = if i.note.is_empty() { 0. } else { 19. };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), CARD + extra), Sense::click());
    if !ui.is_rect_visible(r) {
        return;
    }
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hot = resp.hovered() || resp.contains_pointer();
    ui.painter().rect_filled(r, 10., if hot { c::hover() } else { c::panel() });
    let pic = Rect::from_min_size(r.min, vec2(PIC, r.height()));
    if let Some(t) = images.get(&format!("card{}", i.set), || Job::card(i.set, i.file.clone())) {
        images::fade(ui, &t, pic, 10, 46.);
    } else {
        ui.painter().rect_filled(pic.with_max_x(pic.max.x - 10.), egui::CornerRadius { nw: 10, sw: 10, ne: 0, se: 0 }, c::raise());
    }
    let e = star_pill(ui.painter(), pos2(pic.min.x + 7., pic.max.y - 26.), i.stars, i.estimated);
    if i.mods != 0 {
        mod_pill(ui, i.mods, pos2(pic.min.x + 11. + e, pic.max.y - 26.));
    }
    let eye = pic.min + vec2(19., 19.);
    if done {
        let q = pos2(pic.min.x + 47., eye.y);
        ui.painter().circle_filled(q, 10., c::green());
        ui.painter().add(egui::Shape::line(vec![q + vec2(-4.5, 0.5), q + vec2(-1.5, 3.5), q + vec2(5., -3.5)], Stroke::new(2.2, c::ink())));
    }
    if let Some(f) = &i.auto {
        let auto = ui.interact(Rect::from_center_size(eye, Vec2::splat(30.)), ui.id().with(("auto", i.id, i.set)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Watch autoplay in the launcher");
        if hot || auto.hovered() {
            ui.painter().circle_filled(eye, 12., if auto.hovered() { c::accent() } else { c::shade().gamma_multiply(0.8) });
            icon(ui.painter(), eye, Icon::Play, if auto.hovered() { c::on_accent() } else { c::text() });
        }
        if auto.clicked() {
            acts.push(Act::Launcher(vec!["--auto".into(), f.display().to_string()]));
        }
    }

    let (x, right) = (pic.max.x + 4., r.max.x - 12.);
    names(ui, &i.title, &i.version, 15.5, pos2(x, r.min.y + 9.), right - x);
    let mut e = right;
    if let Some(v) = i.pp {
        let y = r.min.y + 49. - ink(ui.painter(), &num(15.)).1;
        if i.gain >= 0.5 {
            e = ui.painter().text(pos2(right, y), Align2::RIGHT_TOP, format!("+{:.1}", i.gain), num(15.), c::green()).min.x - 7.;
        }
        e = ui.painter().text(pos2(e, y), Align2::RIGHT_TOP, format!("{v:.0} pp"), num(15.), c::text()).min.x;
    }
    let l = [("", format!("{:.0}", i.eff.bpm), "BPM"), ("", clock(i.eff.length), ""), ("AR", format!("{:.1}", i.eff.ar), ""), ("OD", format!("{:.1}", i.eff.od), ""), ("CS", format!("{:.1}", i.cs), "")];
    numbers(ui, &l, pos2(x, r.min.y + 49.), e - x - 10.);

    let missing = i.status == Status::Missing && !i.waiting;
    let y = r.min.y + 58.;
    let b = Rect::from_min_max(pos2(right - 84., y - 2.), pos2(right, y + 23.));
    let room = match state_text(i) {
        Some((t, col)) if !missing => ui.painter().text(b.right_center(), Align2::RIGHT_CENTER, t, FontId::proportional(12.5), col).min.x,
        _ => {
            let col = if missing { c::amber() } else { c::accent() };
            ui.painter().rect_filled(b, 7., if hot { col } else { c::raise() });
            ui.painter().text(b.center(), Align2::CENTER_CENTER, if missing { "Download" } else { "Play" }, bold(13.), if hot { c::ink() } else { c::text() });
            b.min.x
        }
    };
    labels(ui, &i.tags, lit, pos2(x, y), room - x - 8.);
    if !i.note.is_empty() {
        cut(ui, &i.note, FontId::proportional(13.), c::dim(), pos2(x, r.max.y - 25.), right - x);
    }
    if resp.clicked() {
        acts.push(Act::Click(i.set, i.id, format!("{} [{}]", i.title, i.version), None));
    }
}

/// A small button with a value. Returns: clicked, removed.
fn pill(ui: &mut Ui, t: &str, own: Option<Color32>) -> (bool, bool) {
    let star = t.ends_with('★');
    let g = ui.painter().layout_no_wrap(t.trim_end_matches('★').to_owned(), bold(13.), c::text());
    let w = g.size().x + 22. + if star { 14. } else { 0. } + if own.is_some() { 18. } else { 0. };
    let (r, e) = ui.allocate_exact_size(vec2(w, 27.), Sense::click());
    let e = e.on_hover_cursor(CursorIcon::PointingHand);
    let x = Rect::from_min_max(pos2(r.max.x - 26., r.min.y), r.max);
    let over = own.is_some() && ui.rect_contains_pointer(x);
    let p = ui.painter();
    match own {
        Some(col) => {
            p.rect_filled(r, 13.5, c::ink().lerp_to_gamma(col, if e.hovered() { 0.34 } else { 0.24 }));
            p.rect_stroke(r, 13.5, Stroke::new(1.2, col), egui::StrokeKind::Inside);
            let (k, s) = (pos2(r.max.x - 14.5, r.center().y), Stroke::new(1.7, if over { c::text() } else { c::dim() }));
            p.line_segment([k + vec2(-3.5, -3.5), k + vec2(3.5, 3.5)], s);
            p.line_segment([k + vec2(-3.5, 3.5), k + vec2(3.5, -3.5)], s);
        }
        None => _ = p.rect_filled(r, 13.5, if e.hovered() { c::hover() } else { c::raise() }),
    }
    put(p, pos2(r.min.x + 11., r.center().y), Align2::LEFT_CENTER, t, bold(13.), if own.is_some() || e.hovered() { c::text() } else { c::dim() });
    if own.is_some() {
        return (e.clicked() && !over, e.clicked() && over);
    }
    (e.on_hover_text("Chosen for you. Click to change it.").clicked(), false)
}
/// Pills on the left, the Filters button on the right.
fn with_button(ui: &mut Ui, n: usize, page: &mut bool, pills: impl FnOnce(&mut Ui) -> bool) {
    let w = ui.available_width();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = vec2(6., 6.);
        ui.allocate_ui_with_layout(vec2(w - 100., 27.), egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true), |ui| {
            ui.set_width(w - 100.);
            *page |= pills(ui);
        });
        let (r, _) = ui.allocate_exact_size(vec2(94., 27.), Sense::hover());
        *page |= to_filters(ui, r, n);
    });
}
/// Opens the filters. `n`: how many are in use.
fn to_filters(ui: &mut Ui, r: Rect, n: usize) -> bool {
    let e = ui.interact(r, ui.id().with("filters"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Skills, mods, stars, length, BPM, AR, OD, CS");
    let (hot, p) = (e.hovered(), ui.painter());
    p.rect_filled(r, 7. + (r.height() - 27.) * 0.3, if hot { c::accent() } else { c::hover() });
    let col = if hot { c::on_accent() } else { c::text() };
    let k = pos2(r.center().x - 28., r.center().y);
    for (y, a) in [(-4., 6.), (0., 4.), (4., 2.)] {
        p.line_segment([k + vec2(-a, y), k + vec2(a, y)], Stroke::new(1.8, col));
    }
    p.text(k + vec2(13., 0.), Align2::LEFT_CENTER, "Filters", bold(13.5), col);
    if n > 0 {
        let q = r.right_top() + vec2(-8., 4.);
        p.circle_filled(q, 8., c::accent());
        p.text(q, Align2::CENTER_CENTER, n.to_string(), bold(11.), c::on_accent());
    }
    e.clicked()
}
/// Leads from the filters to the maps. It stands exactly where "Filters" was.
fn to_maps(ui: &mut Ui, b: Rect, label: &str, ready: bool) -> bool {
    let e = ui.interact(b, ui.id().with("back"), if ready { Sense::click() } else { Sense::hover() });
    let arrow = label == "Back";
    let (fill, col) = if !ready { (c::panel(), c::bar()) } else if e.hovered() { (c::accent_hi(), c::on_accent()) } else { (c::accent(), c::on_accent()) };
    ui.painter().rect_filled(b, 7. + (b.height() - 27.) * 0.3, fill);
    if arrow {
        sign(ui.painter(), pos2(b.center().x - 24., b.center().y), Sign::Back, col, 1.);
    }
    ui.painter().text(b.center() + vec2(if arrow { 7. } else { 0. }, 0.), Align2::CENTER_CENTER, label, bold(13.5), col);
    ready && e.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
/// Pills for lengths, AR and so on. True: one of them was clicked.
fn ranges(ui: &mut Ui, w: &mut Want) -> bool {
    let mut open = false;
    for f in Field::ALL {
        let Some(v) = w.get(f) else { continue };
        let (hit, out) = pill(ui, &f.text(v), Some(c::accent()));
        open |= hit;
        if out {
            w.set(f, None);
        }
    }
    open
}
/// The line above the filters. Returns: back, reset.
fn way_back(ui: &mut Ui, changed: bool) -> (bool, bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 27.), Sense::hover());
    let e = ui.painter().text(r.left_center(), Align2::LEFT_CENTER, "Filters", bold(17.), c::text()).max.x;
    let reset = changed && ui.put(Rect::from_min_size(pos2(e + 14., r.min.y), vec2(80., 27.)), egui::Button::new("Reset all")).clicked();
    (to_maps(ui, r.with_min_x(r.max.x - 94.), "Back", true), reset)
}
/// The filters themselves, in place of the list.
fn page(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    let h = (ui.available_height() - 4.).max(80.);
    list(ui, ScrollArea::vertical().auto_shrink(false).max_height(h), |ui| {
        ui.spacing_mut().item_spacing.y = 6.;
        body(ui);
        ui.add_space(6.);
    });
}
const DRAG: &str = "Drag an end, or the middle to move both";
/// Buttons that can be on together. Returns those clicked.
fn toggles<T: Copy>(ui: &mut Ui, l: impl Iterator<Item = (T, &'static str, bool, Color32)>) -> Vec<T> {
    let mut out = vec![];
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6., 6.);
        for (v, t, on, col) in l {
            let g = ui.painter().layout_no_wrap(t.to_owned(), bold(13.5), if on { c::ink() } else { c::text() });
            let (r, e) = ui.allocate_exact_size(vec2((g.size().x + 40.).max(64.), 32.), Sense::click());
            let e = e.on_hover_cursor(CursorIcon::PointingHand);
            let p = ui.painter();
            p.rect_filled(r, 8., if on { col } else if e.hovered() { c::hover() } else { c::raise() });
            let x = r.center().x - (g.size().x + 14.) / 2.;
            let k = pos2(x + 3., r.center().y);
            if on {
                p.add(egui::Shape::line(vec![k + vec2(-4., 0.), k + vec2(-1., 3.), k + vec2(5., -4.)], Stroke::new(2., c::ink())));
            } else {
                p.circle_filled(k, 4., col);
            }
            p.galley(pos2(x + 14., r.center().y - g.size().y / 2.), g, c::text());
            if e.clicked() {
                out.push(v);
            }
        }
    });
    out
}
fn sliders(ui: &mut Ui, w: &mut Want, stars: Option<(f32, f32)>) {
    for f in Field::ALL {
        let mut v = w.get(f);
        if slider(ui, f, &mut v, stars.filter(|_| f == Field::Stars)) {
            w.set(f, v);
        }
    }
}
/// Two ends on one line. `auto`: what the HUD takes while nothing is chosen.
fn slider(ui: &mut Ui, f: Field, v: &mut Option<(f32, f32)>, auto: Option<(f32, f32)>) -> bool {
    let (lo, hi, step) = f.span();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 31.), Sense::hover());
    let y = r.center().y;
    ui.painter().text(pos2(r.min.x + 2., y), Align2::LEFT_CENTER, f.name(), FontId::proportional(14.), if v.is_some() { c::text() } else { c::dim() });
    let t = Rect::from_min_max(pos2(r.min.x + 66., y - 3.), pos2(r.max.x - 134., y + 3.));
    let at = |v: f32| t.min.x + t.width() * ((v - lo) / (hi - lo)).clamp(0., 1.);
    let line = Line { min: lo, max: hi, step, gap: step, both: true };
    let was = v.or(auto.map(|(a, b)| ((a / step).round() * step, (b / step).round() * step))).unwrap_or((lo, hi));
    let (e, (a, b), hold) = line.show(ui, ui.id().with(("range", f as u8)), t, was);
    let moved = (a, b) != was;
    e.on_hover_cursor(CursorIcon::PointingHand);
    let own = v.is_some() || moved;
    // Nothing chosen: quiet, so that the filters in use stand out.
    let (col, knob) = if own { (c::accent(), c::text()) } else if auto.is_some() { (c::bar(), c::dim()) } else { (c::hover(), c::bar()) };
    let p = ui.painter();
    p.rect_filled(t, 3., c::raise());
    p.rect_filled(Rect::from_min_max(pos2(at(a), t.min.y), pos2(at(b), t.max.y)), 3., col);
    // Only what a press takes, or has taken, lights up.
    let hot = [matches!(hold, Some(Hold::Low(_) | Hold::Both(_) | Hold::Any(_))), matches!(hold, Some(Hold::High(_) | Hold::Both(_) | Hold::Any(_)))];
    for (x, hot) in [at(a), at(b)].into_iter().zip(hot) {
        p.circle(pos2(x, y), if hot { 9. } else { 7.5 }, if hot { c::text() } else { knob }, Stroke::new(2.5, if own || (hot && ui.input(|i| i.pointer.primary_down())) { c::accent() } else { c::ink() }));
    }
    let text = if own || auto.is_some() { f.text((a, b)) } else { "Any".into() };
    let end = r.max.x - 24.;
    put(p, pos2(end, y), Align2::RIGHT_CENTER, text.strip_prefix(f.name()).map_or(text.as_str(), str::trim), bold(13.5), if own { c::text() } else { c::dim() });
    if v.is_some() {
        let k = pos2(r.max.x - 9., y);
        let q = ui.interact(Rect::from_center_size(k, vec2(22., 26.)), ui.id().with(("any", f as u8)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(if auto.is_some() { "Let the HUD choose" } else { "Any" });
        let s = Stroke::new(1.8, if q.hovered() { c::text() } else { c::dim() });
        ui.painter().line_segment([k + vec2(-4., -4.), k + vec2(4., 4.)], s);
        ui.painter().line_segment([k + vec2(-4., 4.), k + vec2(4., -4.)], s);
        if q.clicked() {
            *v = None;
            return true;
        }
    }
    if moved {
        *v = Some((a, b));
    }
    moved
}

fn search(ui: &mut Ui, s: &State, f: &mut Search, images: &mut Images, acts: &mut Vec<Act>) {
    const H: f32 = 42.;
    let top = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), H));
    let (changed, e) = field(ui, Sign::Search, &mut f.text, "Title, artist, mapper or tag", H, top.width() - 112.);
    if changed {
        (f.at, f.page) = (Some(Instant::now()).filter(|_| !f.text.is_empty()), false);
    }
    e.on_hover_text(crate::find::HELP);
    let side = top.with_min_x(top.max.x - 104.);
    let empty = f.text.trim().is_empty() && !f.chosen();
    let used = f.want.ranges().count() + f.styles.count_ones() as usize + f.genre.is_some() as usize;
    ui.add_space(4.);
    if f.page || empty {
        // There is no way back to maps that were never on the screen.
        let back = to_maps(ui, side, if f.asked == Key::default() { "Show maps" } else { "Back" }, !empty);
        page(ui, |ui| {
            quick(ui, s, &mut f.want);
            group(ui, "Style", if f.styles.count_ones() > 1 { "Maps with all of this" } else { "You can choose more than one" }, |ui| {
                let l = Style::ALL.map(|k| {
                    let (s, col) = look(k);
                    (k, s, k.name(), k.within(f.styles), col)
                });
                let per = if ui.available_width() < 480. { 4 } else { 7 };
                if let Some(k) = picks(ui, per, 54., &l) {
                    k.flip(&mut f.styles);
                }
            });
            group(ui, "Map", DRAG, |ui| sliders(ui, &mut f.want, None));
            group(ui, "Genre", "", |ui| {
                for g in toggles(ui, crate::genre::LIST.into_iter().map(|(g, t)| (g, t, f.genre == Some(g), c::accent()))) {
                    f.genre = Some(g).filter(|g| f.genre != Some(*g));
                }
            });
            if foot(ui, &[but(Sign::Refresh, "Reset all").on(f.chosen())]).is_some() {
                (f.want, f.genre, f.styles) = Default::default();
            }
        });
        // Something was chosen, but the page stays until the player says so.
        f.page = !back;
        return;
    }
    let mut open = to_filters(ui, side, used);
    let mut pills = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing = vec2(6., 6.);
        open |= ranges(ui, &mut f.want);
        let styles = f.styles;
        for k in Style::ALL.into_iter().filter(|k| k.within(styles)) {
            let (hit, out) = pill(ui, k.name(), Some(look(k).1));
            open |= hit;
            if out {
                k.flip(&mut f.styles);
            }
        }
        if let Some(g) = f.genre {
            let (hit, out) = pill(ui, crate::find::genre_name(Some(g)), Some(c::accent()));
            open |= hit;
            if out {
                f.genre = None;
            }
        }
    };
    if used > 0 {
        ui.horizontal_wrapped(|ui| pills(ui));
    }
    f.page |= open;
    let now = f.key();
    if now != f.asked {
        // Wait until the player stops typing.
        if f.at.is_none_or(|t| t.elapsed() > Duration::from_millis(400)) {
            (f.asked, f.wide) = (now.clone(), false);
            if now != Key::default() {
                acts.push(Act::Find(now.clone()));
            }
        } else {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
    }
    ui.add_space(4.);
    let Some(r) = s.found.as_ref().filter(|r| r.key == now) else { return ghosts(ui, "Searching…") };
    let styles = f.styles;
    let lit = move |t: &Tag| {
        let on = |s: Style| s.within(styles);
        match t.name {
            "Aim" => on(Style::Jumps),
            "Speed" => on(Style::Tapping),
            "Streams" => on(Style::Streams),
            "Alt" => on(Style::Alt),
            "Tech" => on(Style::Tech),
            "Precision" => on(Style::Precision),
            "High AR" | "Low AR" => on(Style::Reading),
            _ => false,
        }
    };
    scroll(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.;
        if !r.own.is_empty() {
            crate::kit::title(ui, "Installed", &if r.all > r.own.len() { format!("{}, closest to your level first", spaced(r.all as i32)) } else { r.all.to_string() });
            let few = if f.wide || r.site.is_empty() { r.own.len() } else { 4 };
            r.own.iter().take(few).for_each(|i| card(ui, i, passed(s, i), &lit, images, acts));
            if r.own.len() > few && foot(ui, &[but(Sign::Plus, &format!("Show {} more installed", r.own.len() - few))]).is_some() {
                f.wide = true;
            }
        }
        if !r.site.is_empty() {
            crate::kit::title(ui, "On the osu! website", "");
            r.site.iter().for_each(|i| card(ui, i, passed(s, i), &lit, images, acts));
        }
        r.notes.iter().for_each(|n| dim(ui, n));
        if r.busy {
            dim(ui, "Searching the osu! website…");
        } else if r.more {
            if foot(ui, &[but(Sign::Plus, "Show more")]).is_some() {
                acts.push(Act::More);
            }
        } else if r.own.is_empty() && r.site.is_empty() {
            tip(ui, Sign::Search, c::dim(), "Nothing found. Loosen a filter or try another word.");
        }
    });
}
/// The picture and the color of a style.
fn look(k: Style) -> (Sign, Color32) {
    match k {
        Style::Jumps => (Sign::Aim, c::red()),
        Style::Streams => (Sign::Stream, c::amber()),
        Style::Tapping => (Sign::Bolt, c::amber()),
        Style::Alt => (Sign::Keys, c::violet()),
        Style::Tech => (Sign::Tech, c::teal()),
        Style::Precision => (Sign::Dot, c::green()),
        Style::Reading => (Sign::Eye, c::blue()),
    }
}
/// Ready filters. A second click takes one off.
fn quick(ui: &mut Ui, s: &State, w: &mut Want) {
    let (len, bpm) = (Field::Length.span(), Field::Bpm.span());
    let mut l = vec![(Field::Length, (len.0, 90.), Sign::Clock, "Under 1:30", c::teal()), (Field::Length, (240., len.1), Sign::Loop, "Over 4:00", c::violet()), (Field::Bpm, (200., bpm.1), Sign::Fast, "200+ BPM", c::red())];
    if let Some(a) = &s.analysis {
        l.insert(0, (Field::Stars, ((a.comfort * 10. - 3.).round() / 10., (a.comfort * 10. + 3.).round() / 10.), Sign::Star, "My level", c::accent()));
    }
    let l: Vec<_> = l.into_iter().map(|(f, v, s, t, col)| ((f, v), s, t, w.get(f) == Some(v), col)).collect();
    if let Some((f, v)) = picks(ui, l.len(), 38., &l) {
        w.set(f, Some(v).filter(|v| w.get(f) != Some(*v)));
    }
}
/// Maps the player knew well and forgot.
fn old(ui: &mut Ui, s: &State, q: &mut (usize, u64), images: &mut Images, acts: &mut Vec<Act>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 33.;
        ui.spacing_mut().button_padding.x = 9.;
        let (r, _) = ui.allocate_exact_size(vec2(92., 37.), Sense::hover());
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, "Not played for", FontId::proportional(14.), c::dim());
        seg(ui, &mut q.0, &crate::nostalgia::AGES);
    });
    ui.add_space(2.);
    let now = s.old.as_ref().filter(|o| o.key == *q);
    if now.is_none() {
        acts.push(Act::Old);
    }
    above(ui, FOOT, |ui| {
        let Some(o) = now.filter(|o| !o.busy || !o.own.is_empty()) else { return ghosts(ui, "Finding maps…") };
        scroll(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            if !o.own.is_empty() {
                crate::kit::title(ui, "Installed", &format!("{} of {}", o.own.len(), spaced(o.all as i32)));
                o.own.iter().for_each(|i| card(ui, i, passed(s, i), &|_| false, images, acts));
            }
            if !o.site.is_empty() {
                crate::kit::title(ui, "Not installed any more", "");
                o.site.iter().for_each(|i| card(ui, i, passed(s, i), &|_| false, images, acts));
            }
            if let Some(n) = &o.note {
                dim(ui, n);
            }
            if o.busy {
                dim(ui, "Asking the osu! website about your old maps…");
            } else if o.own.is_empty() && o.site.is_empty() {
                tip(ui, Sign::Clock, c::dim(), "No maps from that long ago. Pick a shorter time.");
            }
        });
    });
    let ready = now.is_some_and(|o| !o.own.is_empty() || !o.busy);
    let own = now.map_or(&[][..], |o| &o.own);
    match foot(ui, &[but(Sign::Play, "Surprise me").main().on(!own.is_empty()).hint("Opens one of these maps in osu!"), but(Sign::Shuffle, "Other maps").on(ready).hint("Another random list")]) {
        Some(0) => acts.extend(fastrand::choice(own).map(|i| Act::Click(i.set, i.id, format!("{} [{}]", i.title, i.version), None))),
        Some(_) => q.1 = fastrand::u64(..),
        None => {}
    }
}
/// The line above a pool: which one, its name, new, delete.
fn which(ui: &mut Ui, p: &crate::pools::Pools, name: &mut Option<(String, bool)>, acts: &mut Vec<Act>) {
    const H: f32 = 36.;
    let mut edit = |e| acts.push(Act::PoolEdit(e));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        ui.spacing_mut().interact_size.y = H;
        let wide = ui.available_width();
        if let Some((t, opened)) = name {
            let (_, e) = field(ui, Sign::Pen, t, "Name of the pool", H, wide - 84.);
            if std::mem::take(opened) {
                e.request_focus();
                // The old name is selected: typing replaces it.
                let mut st = egui::text_edit::TextEditState::load(ui.ctx(), e.id).unwrap_or_default();
                let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(t.chars().count()));
                st.cursor.set_char_range(Some(all));
                st.store(ui.ctx(), e.id);
            }
            if t.chars().count() > crate::pools::NAME {
                *t = t.chars().take(crate::pools::NAME).collect();
            }
            let enter = e.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let save = square(ui, Sign::Check, H, !t.trim().is_empty(), "Save the name") || enter;
            let leave = square(ui, Sign::Close, H, true, "Keep the old name");
            if save {
                edit(PoolEdit::Rename(t.clone()));
            }
            if save || leave {
                *name = None;
            }
            return;
        }
        let Some(c) = p.current() else {
            if foot(ui, &[but(Sign::Plus, "New pool").main()]).is_some() {
                edit(PoolEdit::New);
            }
            return;
        };
        let w = &mut ui.visuals_mut().widgets;
        for w in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            w.corner_radius = 9.into();
        }
        egui::ComboBox::from_id_salt("pool").width(wide - 126.).height(420.).truncate().selected_text(RichText::new(&c.name).font(bold(14.5))).show_ui(ui, |ui| {
            for (i, x) in p.list.iter().enumerate() {
                if ui.selectable_label(i == p.now, format!("{}  ({})", x.name, x.maps.len())).clicked() {
                    edit(PoolEdit::Pick(i));
                }
            }
        });
        if square(ui, Sign::Pen, H, true, "Rename") {
            *name = Some((c.name.clone(), true));
        }
        if square(ui, Sign::Plus, H, true, "New pool") {
            edit(PoolEdit::New);
        }
        if square(ui, Sign::Trash, H, true, "Delete this pool here. Maps and osu! collections stay.") {
            edit(PoolEdit::Delete);
        }
    });
    ui.add_space(3.);
}
fn pools(ui: &mut Ui, s: &State, menu: bool, name: &mut Option<(String, bool)>, images: &mut Images, acts: &mut Vec<Act>) {
    let p = &s.pools;
    let edit = |acts: &mut Vec<Act>, e| acts.push(Act::PoolEdit(e));
    if menu {
        which(ui, p, name, acts);
    }
    let wait = if p.waiting { 52. } else { 0. };
    above(ui, if menu { FOOT + wait } else { 0. }, |ui| {
        let Some(pool) = p.current().filter(|c| !c.maps.is_empty()) else {
            return tip(ui, Sign::Save, c::dim(), "Empty. Save a list from For you, or add the current map.");
        };
        scroll(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.;
            for (i, m) in pool.maps.iter().enumerate() {
                let (r, e) = ui.allocate_exact_size(vec2(ui.available_width(), 54.), Sense::click());
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let (have, here) = (p.have.contains(&m.set), !m.md5.is_empty() && m.md5 == s.tick.md5);
                let done = s.session.plays.iter().any(|x| x.md5 == m.md5 && x.end == End::Pass);
                let e = e.on_hover_cursor(CursorIcon::PointingHand);
                let hot = menu && e.contains_pointer();
                ui.painter().rect_filled(r, 9., if hot { c::hover() } else { c::panel() });
                if let Some(t) = images.get(&format!("card{}", m.set), || Job::card(m.set, None)) {
                    images::fade(ui, &t, Rect::from_min_size(r.min, vec2(92., r.height())), 9, 36.);
                }
                if here {
                    ui.painter().rect_stroke(r, 9., Stroke::new(1.5, c::accent()), egui::StrokeKind::Inside);
                }
                star_pill(ui.painter(), pos2(r.min.x + 7., r.max.y - 25.), m.stars, false);
                let x = r.min.x + 98.;
                let mut right = r.max.x - 12.;
                let mut gone = false;
                if hot {
                    let k = pos2(r.max.x - 18., r.center().y);
                    let q = ui.interact(Rect::from_center_size(k, Vec2::splat(28.)), ui.id().with(("out", i)), Sense::click()).on_hover_text("Remove from the pool");
                    let st = Stroke::new(1.8, if q.hovered() { c::red() } else { c::dim() });
                    ui.painter().line_segment([k + vec2(-4., -4.), k + vec2(4., 4.)], st);
                    ui.painter().line_segment([k + vec2(-4., 4.), k + vec2(4., -4.)], st);
                    gone = q.clicked();
                    right -= 26.;
                }
                let (t, col) = if !have { ("Download", c::amber()) } else if done { ("Passed", c::green()) } else if here { ("Selected", c::accent()) } else { ("", c::dim()) };
                let end = ui.painter().text(pos2(right, r.center().y), Align2::RIGHT_CENTER, t, bold(12.5), col).min.x;
                names(ui, &m.title, &m.version, 14.5, pos2(x, r.min.y + 7.), end - x - 10.);
                if m.mods != 0 {
                    mod_pill(ui, m.mods, pos2(x, r.max.y - 25.));
                }
                if gone {
                    edit(acts, PoolEdit::Remove(i));
                } else if e.clicked() {
                    acts.push(Act::Go(i));
                }
            }
        });
    });
    if !menu {
        return;
    }
    if p.waiting {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::hover());
        ui.painter().rect_filled(r, 10., c::ink().lerp_to_gamma(c::amber(), 0.13));
        sign(ui.painter(), r.left_center() + vec2(20., 0.), Sign::Save, c::amber(), 0.7);
        let b = Rect::from_min_max(pos2(r.max.x - 128., r.min.y + 7.), pos2(r.max.x - 8., r.max.y - 7.));
        cut(ui, "Goes to osu! collections when osu! closes", FontId::proportional(13.), c::text(), r.min + vec2(38., 12.), b.min.x - r.min.x - 46.);
        let on = s.game && !s.tick.play;
        let e = ui.interact(b, ui.id().with("restart"), if on { Sense::click() } else { Sense::hover() });
        ui.painter().rect_filled(b, 8., if on && e.hovered() { c::line() } else { c::raise() });
        ui.painter().text(b.center(), Align2::CENTER_CENTER, "Restart osu! now", bold(12.5), if on { c::text() } else { c::bar() });
        if e.on_hover_text("osu! closes, the collections are saved, and osu! opens again on this map").clicked() {
            acts.push(Act::Restart);
        }
        ui.add_space(wait - 42. - ui.spacing().item_spacing.y);
    }
    let any = p.current().is_some_and(|c| c.maps.iter().any(|m| p.have.contains(&m.set)));
    match foot(ui, &[but(Sign::Prev, "").on(any).hint("Previous map. Ctrl + PageUp in song select."), but(Sign::Next, "Next map").main().on(any).hint("Ctrl + PageDown in song select"), but(Sign::Plus, "Add current map").on(s.tick.id > 0).hint("The map selected in osu! right now")]) {
        Some(0) => acts.push(Act::Step(-1)),
        Some(1) => acts.push(Act::Step(1)),
        Some(_) => acts.push(Act::AddCurrent),
        None => {}
    }
}
