//! Plays a replay by the rules of osu!stable.
//! The rules were learned from danser-go and from the open source of osu!lazer. The code is our own, and real replays check it.
use crate::{
    mods::{AP, DT, EZ, HR, HT, RX},
    osr::{Frame, K1, K2, M1, M2},
};
use anyhow::{Result, bail};
use egui::{Pos2, Vec2, pos2, vec2};
use rosu_map::{
    Beatmap,
    section::{
        general::GameMode,
        hit_objects::{HitObjectKind, SliderEvent, SliderEventType, SliderEventsIter, hit_samples::{HitSampleInfo, HitSampleInfoName}},
    },
};

#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    pub custom: Option<String>,
    pub name: String,
    pub vol: f32,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Point {
    Tick,
    Repeat,
    End,
}
#[derive(Debug, Clone)]
pub struct Slider {
    pub path: Vec<Pos2>,
    lens: Vec<f32>,
    pub spans: i32,
    pub end: f64,
    pub points: Vec<(i64, Point)>,
    pub edges: Vec<Vec<Sound>>,
    tick: Sound,
}
impl Slider {
    fn at(&self, p: f32) -> Pos2 {
        let d = p.clamp(0., 1.) * self.lens.last().copied().unwrap_or(0.);
        let i = self.lens.partition_point(|l| *l < d);
        if i == 0 {
            return self.path[0];
        }
        if i >= self.path.len() {
            return *self.path.last().unwrap();
        }
        let (a, b) = (self.lens[i - 1], self.lens[i]);
        let k = if b > a { (d - a) / (b - a) } else { 0. };
        self.path[i - 1] + (self.path[i] - self.path[i - 1]) * k
    }
    pub fn ball(&self, start: f64, t: f64) -> (Pos2, i32) {
        let dur = (self.end - start).max(1.);
        let s = ((t - start) / dur).clamp(0., 1.) * self.spans as f64;
        let n = (s.floor() as i32).min(self.spans - 1);
        let f = (s - n as f64) as f32;
        (self.at(if n % 2 == 0 { f } else { 1. - f }), n)
    }
}
#[derive(Debug, Clone)]
pub enum Kind {
    Circle,
    Slider(Slider),
    Spinner { end: f64 },
}
#[derive(Debug, Clone)]
pub struct Obj {
    pub t: f64,
    pub pos: Pos2,
    pub kind: Kind,
    pub number: u32,
    pub color: usize,
    pub sounds: Vec<Sound>,
    stack: i32,
}
impl Obj {
    pub fn end(&self) -> f64 {
        match &self.kind {
            Kind::Circle => self.t,
            Kind::Slider(s) => s.end,
            Kind::Spinner { end } => *end,
        }
    }
}
pub struct Map {
    pub objs: Vec<Obj>,
    pub radius: f32,
    pub preempt: f64,
    pub fade: f64,
    /// Hit windows for 300, 100 and 50.
    pub win: [i64; 3],
    pub od: f64,
    pub mods: u32,
    pub colors: Vec<[u8; 3]>,
    pub background: String,
}

fn range(d: f64, a: f64, b: f64, c: f64) -> f64 {
    if d > 5. { b + (c - b) * (d - 5.) / 5. } else { b - (b - a) * (5. - d) / 5. }
}
fn sound(s: &HitSampleInfo) -> Sound {
    let vol = s.volume.clamp(8, 100) as f32 / 100.;
    match &s.name {
        HitSampleInfoName::File(f) => Sound { custom: Some(f.clone()), name: "normal-hitnormal".into(), vol },
        HitSampleInfoName::Default(n) => {
            let bank = ["none", "normal", "soft", "drum"][s.bank as usize % 4];
            let bank = if bank == "none" { "normal" } else { bank };
            let name = format!("{bank}-{}", n.to_lowercase_str());
            let custom = (s.custom_sample_bank > 0).then(|| if s.custom_sample_bank > 1 { format!("{name}{}", s.custom_sample_bank) } else { name.clone() });
            Sound { custom, name, vol }
        }
    }
}

impl Map {
    pub fn load(b: &[u8], mods: u32) -> Result<Self> {
        let mut m = Beatmap::from_bytes(b)?;
        if m.mode != GameMode::Osu {
            bail!("the viewer supports osu!standard only");
        }
        if m.hit_objects.is_empty() || m.hit_objects.len() > 50_000 {
            bail!("the map has no objects");
        }
        let mul = |v: f32, hr: f32| (if mods & HR != 0 { v * hr } else if mods & EZ != 0 { v * 0.5 } else { v }).min(10.) as f64;
        let (cs, ar, od) = (mul(m.circle_size, 1.3), mul(m.approach_rate, 1.4), mul(m.overall_difficulty, 1.4));
        // osu!stable itself multiplies the radius by 1.00041.
        let radius = ((54.4 - 4.48 * cs) * 1.00041) as f32;
        let preempt = range(ar, 1800., 1200., 450.).floor();
        let flip = |p: Pos2| if mods & HR != 0 { pos2(p.x, 384. - p.y) } else { p };
        let (mut number, mut color, mut objs) = (0, 0usize, Vec::<Obj>::new());
        let mut ticks: Vec<SliderEvent> = vec![];
        let version = m.format_version;
        for (i, h) in m.hit_objects.iter_mut().enumerate() {
            let t = h.start_time.floor();
            let (pos, new, skip) = match &h.kind {
                HitObjectKind::Circle(c) => (c.pos, c.new_combo, c.combo_offset),
                HitObjectKind::Slider(s) => (s.pos, s.new_combo, s.combo_offset),
                HitObjectKind::Spinner(s) => (s.pos, s.new_combo, 0),
                HitObjectKind::Hold(_) => continue,
            };
            if new || i == 0 {
                number = 0;
                color = if i == 0 { 0 } else { color + 1 } + skip.max(0) as usize;
            }
            number += 1;
            let sounds: Vec<Sound> = h.samples.iter().map(sound).collect();
            let base = pos2(pos.x, pos.y);
            let start = h.start_time;
            let kind = match &mut h.kind {
                HitObjectKind::Spinner(s) => Kind::Spinner { end: (start + s.duration).floor() },
                HitObjectKind::Slider(s) => {
                    let (spans, vel) = (s.span_count().max(1), s.velocity.max(1e-6));
                    let edges = (0..=spans as usize).map(|i| s.node_samples.get(i).map_or_else(|| sounds.clone(), |l| l.iter().map(sound).collect())).collect();
                    let c = s.path.curve();
                    let dist = c.dist();
                    let mut path: Vec<Pos2> = vec![];
                    for p in c.path() {
                        let q = flip(base + vec2(p.x, p.y));
                        if path.last().is_none_or(|l| l.distance(q) > 0.01) {
                            path.push(q);
                        }
                    }
                    if path.is_empty() {
                        path.push(flip(base));
                    }
                    let mut lens = vec![0.];
                    for w in path.windows(2) {
                        lens.push(lens.last().unwrap() + w[0].distance(w[1]));
                    }
                    let beat = m.control_points.timing_point_at(start).map_or(500., |p| p.beat_len);
                    let sv = if version < 8 { m.control_points.difficulty_point_at(start).map_or(1., |p| p.slider_velocity) } else { 1. };
                    let span = dist / vel;
                    let end = (start + span * spans as f64).floor();
                    let tick = vel * beat / m.slider_tick_rate.max(0.1) / sv;
                    let points = if span > 0. {
                        SliderEventsIter::new(start, span, vel, tick, dist, spans, &mut ticks)
                            .filter_map(|e| match e.kind {
                                SliderEventType::Tick => Some((e.time as i64, Point::Tick)),
                                SliderEventType::Repeat => Some((e.time as i64, Point::Repeat)),
                                SliderEventType::LastTick => Some(((t as i64 + (end - t) as i64 / 2).max(end as i64 - 36), Point::End)),
                                _ => None,
                            })
                            .take(20_000)
                            .collect::<Vec<_>>()
                    } else {
                        vec![(end as i64, Point::End)]
                    };
                    let mut points = points;
                    points.sort_by_key(|p| (p.0, p.1 == Point::End));
                    let head = sounds.first().cloned().unwrap_or(Sound { custom: None, name: "normal-hitnormal".into(), vol: 0.6 });
                    let part = |s: &str| s.split_once('-').map(|x| x.0.to_owned()).unwrap_or("normal".into());
                    let tick = Sound { custom: None, name: format!("{}-slidertick", part(&head.name)), vol: head.vol };
                    Kind::Slider(Slider { path, lens, spans, end, points, edges, tick })
                }
                _ => Kind::Circle,
            };
            objs.push(Obj { t, pos: flip(base), kind, number, color, sounds, stack: 0 });
        }
        let pile = heights(&objs, preempt * m.stack_leniency as f64, version);
        for (o, h) in objs.iter_mut().zip(pile) {
            o.stack = h;
            let d = Vec2::splat(h as f32 * radius / -10.);
            o.pos += d;
            if let Kind::Slider(s) = &mut o.kind {
                s.path.iter_mut().for_each(|p| *p += d);
            }
        }
        Ok(Self { objs, radius, preempt, fade: 400. * (preempt / 450.).min(1.), win: [range(od, 80., 50., 20.) as i64, range(od, 140., 100., 60.) as i64, range(od, 200., 150., 100.) as i64], od, mods, colors: m.custom_combo_colors.iter().map(|c| [c.0[0], c.0[1], c.0[2]]).collect(), background: m.background_file.clone() })
    }
    pub fn rate(&self) -> f64 {
        if self.mods & DT != 0 { 1.5 } else if self.mods & HT != 0 { 0.75 } else { 1. }
    }
    /// Half turns that a spinner of this length asks for.
    fn half_turns(&self, length: f64) -> f64 {
        length / 1000. * range(self.od, 3., 5., 7.5)
    }
    fn result(&self, off: i64) -> Res {
        [Res::R300, Res::R100, Res::R50].into_iter().zip(self.win).find(|(_, w)| off.abs() < *w).map_or(Res::Miss, |r| r.0)
    }
}

/// Notes in one place are moved apart so that each of them can be seen. Gives the height of every note in its pile.
/// A pile holds together while the pause between its notes is within `reach`.
fn heights(o: &[Obj], reach: f64, version: i32) -> Vec<i32> {
    let same = |a: Pos2, b: Pos2| a.distance(b) < 3.;
    let slider = |i: usize| if let Kind::Slider(s) = &o[i].kind { Some(s) } else { None };
    let mut h = vec![0; o.len()];
    if version < 6 {
        // Old maps are built forwards: notes on the start of a note lift it, notes on the end of a slider go under it.
        for (i, a) in o.iter().enumerate() {
            let end = slider(i).and_then(|s| s.path.last());
            if h[i] != 0 && end.is_none() {
                continue;
            }
            let (mut until, mut under) = (a.end() + reach, 0);
            for (j, b) in o.iter().enumerate().skip(i + 1) {
                if b.t > until {
                    break;
                }
                if same(a.pos, b.pos) {
                    h[i] += 1;
                } else if end.is_some_and(|e| same(*e, b.pos)) {
                    under += 1;
                    h[j] -= under;
                } else {
                    continue;
                }
                until = b.t + reach;
            }
        }
        return h;
    }
    let spinner = |i: usize| matches!(o[i].kind, Kind::Spinner { .. });
    let tail = |i: usize| slider(i).map_or(o[i].pos, |s| s.ball(o[i].t, s.end).0);
    // The note right below `cur` in the pile of `top`, and whether `cur` lies on the end of a slider.
    let below = |top: usize, cur: usize| {
        let ends = slider(top).is_some();
        let pause = |n: usize| o[cur].t - if ends { o[n].t } else { o[n].end() };
        (0..cur).rev().filter(|n| !spinner(*n)).take_while(|n| pause(*n) <= reach).find_map(|n| {
            let on_end = (ends || slider(n).is_some()) && same(tail(n), o[cur].pos);
            (on_end || !ends && same(o[n].pos, o[cur].pos)).then_some((n, on_end && !ends))
        })
    };
    for top in (0..o.len()).rev().filter(|i| !spinner(*i)) {
        if h[top] != 0 {
            continue;
        }
        let mut cur = top;
        while let Some((n, on_end)) = below(top, cur) {
            if on_end {
                // The slider stays where it is, so the circles on its end go down.
                let (end, by) = (tail(n), h[cur] + 1 - h[n]);
                (n + 1..=top).filter(|j| same(end, o[*j].pos)).for_each(|j| h[j] -= by);
                break;
            }
            h[n] = h[cur] + 1;
            cur = n;
        }
    }
    h
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Res {
    R300,
    R100,
    R50,
    Miss,
    Break,
}
#[derive(Debug, Clone, Copy)]
pub struct Mark {
    pub t: f64,
    pub obj: usize,
    pub res: Res,
    pub pos: Pos2,
    pub hits: [u32; 4],
}
#[derive(Debug, Clone, Default)]
pub struct State {
    pub head: Option<(f64, bool)>,
    pub done: Option<(f64, Res)>,
    pub track: Vec<(f64, f64)>,
    pub spin: Vec<(f64, f32)>,
    pub need: f32,
}
#[derive(Debug, Clone, Default)]
pub struct Cue {
    pub t: f64,
    pub sounds: Vec<Sound>,
}
#[derive(Default)]
pub struct Judged {
    pub marks: Vec<Mark>,
    pub states: Vec<State>,
    pub errors: Vec<(f64, f32)>,
    pub cues: Vec<Cue>,
    pub combo: Vec<(f64, u32)>,
    pub max_combo: u32,
    pub presses: Vec<(f64, u8, Pos2, bool)>,
}

// How a play is judged. First the presses are given to notes: this depends only on time and place.
// Then every note is looked at alone: a slider is followed, a spinner is turned.
// Each writes down its events, and the sorted events give the score and the combo.

const LEFT: u8 = 1;
const RIGHT: u8 = 2;
const BOTH: u8 = 3;
fn one(b: u8) -> u8 {
    if b & LEFT != 0 { LEFT } else { b & RIGHT }
}

/// One line of the replay.
struct Step {
    t: i64,
    pos: Pos2,
    keys: u8,
    /// Game buttons that are down, and those pressed right now.
    down: u8,
    new: u8,
    /// Both were down, one was released, and the one left had been down before the other.
    back: bool,
}
/// The step and the time when something happened.
type Moment = (usize, i64);

struct Tape {
    steps: Vec<Step>,
    /// Versions before May 2019 also ended notes between the steps.
    between: bool,
}
impl Tape {
    fn new(m: &Map, f: &[Frame], between: bool) -> Self {
        let mut steps: Vec<Step> = Vec::with_capacity(f.len() + 1);
        let mut was = [0u8; 2]; // two button states before the current one
        let mut add = |t: i64, pos: Pos2, keys: u8| {
            let down = LEFT * (keys & (M1 | K1) != 0) as u8 + RIGHT * (keys & (M2 | K2) != 0) as u8;
            let old = steps.last().map_or(0, |s| s.down);
            if down != old {
                was = [old, was[0]];
            }
            steps.push(Step { t, pos, keys, down, new: down & !old, back: was == [BOTH, down] });
        };
        f.iter().for_each(|f| add(f.t, pos2(f.x, f.y), f.keys));
        // If the player left early, the rest of the map is not judged.
        if let Some(l) = f.last()
            && l.t as f64 >= m.objs.last().map_or(0., Obj::end) - 1000. {
                let end = m.objs.iter().map(Obj::end).fold(0., f64::max) as i64 + m.win[2] + 20;
                add(end.max(l.t + 1), pos2(l.x, l.y), 0);
            }
        Self { steps, between }
    }
    /// The first step at `t` or later.
    fn step(&self, t: i64) -> usize {
        self.steps.partition_point(|s| s.t < t)
    }
    /// When the game notices that the time `t` has come. The note is on screen since the step `seen`.
    fn notice(&self, t: i64, seen: usize) -> Option<Moment> {
        let i = self.step(t);
        let next = self.steps.get(i)?;
        if self.between && next.t > t && i > seen {
            return Some((i - 1, t));
        }
        self.steps.get(i.max(seen)).map(|s| (i.max(seen), s.t))
    }
}

struct Press {
    at: Moment,
    button: u8,
    res: Res,
}
/// A note in time: when it appears, when it can no longer be hit, when it ends, and the press it got.
struct Life {
    seen: usize,
    late: Option<Moment>,
    end: Option<Moment>,
    press: Option<Press>,
}
impl Life {
    fn new(m: &Map, o: &Obj, tape: &Tape) -> Self {
        let seen = tape.step((o.t - m.preempt) as i64);
        let late = tape.notice(o.t as i64 + m.win[2] + 1, seen);
        let end = if matches!(o.kind, Kind::Circle) { late } else { tape.notice(o.end() as i64, seen) };
        Self { seen, late, end, press: None }
    }
}
fn past(m: Option<Moment>, step: usize) -> bool {
    m.is_some_and(|m| m.0 < step)
}

struct Lane<'a> {
    m: &'a Map,
    notes: Vec<Life>,
    /// Everything before this note is over.
    first: usize,
}
impl Lane<'_> {
    fn over(&self, k: usize, step: usize) -> bool {
        past(self.notes[k].end, step) || matches!(self.m.objs[k].kind, Kind::Circle) && self.notes[k].press.is_some()
    }
    /// The first note under the cursor that still waits for a press.
    fn under(&self, step: usize, pos: Pos2) -> Option<usize> {
        let shown = self.first..self.first + self.notes[self.first..].iter().take_while(|n| n.seen <= step).count();
        shown.into_iter().find(|k| {
            let (n, o) = (&self.notes[*k], &self.m.objs[*k]);
            n.press.is_none() && !past(n.late, step) && !self.over(*k, step) && !matches!(o.kind, Kind::Spinner { .. }) && pos.distance(o.pos) <= self.m.radius
        })
    }
    /// Note lock: a press is lost if an earlier note has to be played first or if the note is too far in time.
    fn locked(&self, k: usize, step: usize, t: i64) -> bool {
        let o = &self.m.objs[k];
        let mut open = (self.first..k).filter(|p| !self.over(*p, step)).map(|p| &self.m.objs[p]);
        let far = if self.m.mods & AP != 0 { 200 } else { 400 };
        (t - o.t as i64).abs() >= far || open.clone().any(|p| p.end() + 3. < o.t) || matches!(o.kind, Kind::Circle) && open.next_back().is_some_and(|p| p.stack > 0)
    }
    /// Gives the presses of one step to notes. False if they hit nothing.
    fn press(&mut self, step: usize, s: &Step) -> bool {
        while self.first < self.notes.len() && self.over(self.first, step) {
            self.first += 1;
        }
        let mut left = s.new;
        while left != 0 {
            let Some(k) = self.under(step, s.pos).filter(|k| !self.locked(*k, step, s.t)) else { break };
            left &= !one(left);
            self.notes[k].press = Some(Press { at: (step, s.t), button: one(s.new), res: self.m.result(s.t - self.m.objs[k].t as i64) });
        }
        left != s.new
    }
}

/// Inside one step the game first takes presses, then moves sliders and spinners, then ends notes.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Turn {
    Press,
    Hold,
    End,
}
#[derive(Clone, Copy, PartialEq)]
enum Combo {
    Same,
    Up,
    Lost,
}
struct Event {
    at: (usize, Turn, i64),
    obj: usize,
    pos: Pos2,
    combo: Combo,
    res: Option<Res>,
    cue: Option<Cue>,
}

/// The button that holds a slider. A button that was already down before the slider holds nothing until it is pressed again or left alone.
#[derive(Default)]
struct Grip(u8);
impl Grip {
    fn holds(&mut self, s: &Step) -> bool {
        let (empty, same) = (self.0 == 0, self.0 & s.down != 0);
        if s.down == 0 || empty || s.down != BOTH && !s.back {
            self.0 = one(s.down);
        }
        s.down != 0 && (empty || same || !s.back)
    }
}

/// The disc of a spinner. The cursor sets the speed it should have, and the disc gets there little by little.
struct Disc {
    speed: f64,
    wanted: f64,
    rested: bool,
    /// Average time between steps.
    pace: f64,
    hand: Option<Vec2>,
    angle: f64,
    turned: f64,
    count: i64,
}
impl Disc {
    /// The game counts in frames of 60 per second.
    const FRAME: f64 = 1000. / 60.;
    /// 477 turns per minute.
    const TOP: f64 = 0.05;
    fn new() -> Self {
        Self { speed: 0., wanted: 0., rested: false, pace: Self::FRAME, hand: None, angle: 0., turned: 0., count: 0 }
    }
    /// `gain` is how much the speed can change in a millisecond, `hand` is the cursor seen from the centre.
    fn turn(&mut self, dt: f64, rate: f64, gain: f64, hand: Vec2, held: bool) {
        let most = gain * dt / rate;
        self.speed = self.wanted.clamp(self.speed - most, self.speed + most).clamp(-Self::TOP, Self::TOP);
        let before = self.turned as i64;
        self.angle += self.speed * dt;
        self.turned += self.speed.abs() * dt / std::f64::consts::PI;
        self.count += (self.turned as i64 != before) as i64;

        self.pace = dt + (self.pace - dt) * 0.999f64.powf(dt);
        let hand = if hand == Vec2::ZERO { Vec2::X } else { hand };
        let moved = self.hand.replace(hand).map_or(0., |old| {
            let [a, b, c, d] = [old.x, old.y, hand.x, hand.y].map(f64::from);
            (a * d - b * c).atan2(a * c + b * d)
        });
        let rested = std::mem::replace(&mut self.rested, moved == 0.);
        // Slow replays are measured by real time, the others by game frames.
        let time = if self.pace / rate > Self::FRAME * 1.04 { dt / rate } else { Self::FRAME };
        self.wanted = match moved == 0. {
            true if rested => 0.,
            true => self.wanted / 3.,
            false if held && time > 0. => moved / time,
            false => 0.,
        };
    }
}

struct Judge<'a> {
    m: &'a Map,
    tape: &'a Tape,
    events: Vec<Event>,
    states: Vec<State>,
}
impl Judge<'_> {
    fn event(&mut self, obj: usize, at: Moment, turn: Turn, combo: Combo) -> &mut Event {
        self.events.push(Event { at: (at.0, turn, at.1), obj, pos: self.m.objs[obj].pos, combo, res: None, cue: None });
        self.events.last_mut().unwrap()
    }
    fn circle(&mut self, k: usize, n: &Life) {
        let o = &self.m.objs[k];
        let (at, turn, res) = match (&n.press, n.late) {
            (Some(p), _) => (p.at, Turn::Press, p.res),
            (None, Some(late)) => (late, Turn::End, Res::Miss),
            _ => return,
        };
        let hit = res != Res::Miss;
        if n.press.is_some() {
            self.states[k].head = Some((at.1 as f64, hit));
        }
        let e = self.event(k, at, turn, if hit { Combo::Up } else { Combo::Lost });
        e.res = Some(res);
        e.cue = hit.then(|| Cue { t: at.1 as f64, sounds: o.sounds.clone() });
    }
    /// `from` is the first step when the game looks at this slider: it moves only one slider at a time.
    fn slider(&mut self, k: usize, sl: &Slider, n: &Life, from: Option<usize>) {
        let (m, tape) = (self.m, self.tape);
        let o = &m.objs[k];
        let head = n.press.as_ref().is_some_and(|p| p.res != Res::Miss);
        let caught = from.map_or(0, |from| self.follow(k, sl, n, from.max(tape.step(o.t as i64)))) + head as usize;
        let all = sl.points.len() + 1;
        let res = match caught {
            0 => Res::Miss,
            c if c == all => Res::R300,
            c if c * 2 >= all => Res::R100,
            _ => Res::R50,
        };
        if let Some(p) = &n.press {
            self.states[k].head = Some((p.at.1 as f64, head));
            let e = self.event(k, p.at, Turn::Press, if head { Combo::Up } else { Combo::Lost });
            e.res = (!head).then_some(Res::Break);
            e.cue = head.then(|| Cue { t: p.at.1 as f64, sounds: sl.edges[0].clone() });
        } else if let Some(late) = n.late {
            self.states[k].head = Some((late.1 as f64, false));
            // The end of a short slider can come first. If it was a miss, there is nothing more to show.
            let shown = n.end.is_none_or(|e| late < e) || res != Res::Miss;
            self.event(k, late, Turn::End, Combo::Lost).res = shown.then_some(Res::Break);
        }
        if let Some(end) = n.end {
            let miss = res == Res::Miss;
            let e = self.event(k, end, Turn::End, if miss { Combo::Lost } else { Combo::Same });
            e.pos = sl.ball(o.t, sl.end).0;
            e.res = Some(res);
            e.cue = sl.edges.last().filter(|_| !miss).map(|s| Cue { t: sl.end, sounds: s.clone() });
        }
    }
    /// Counts the ticks, repeats and the end that the player held.
    fn follow(&mut self, k: usize, sl: &Slider, n: &Life, from: usize) -> usize {
        let (m, tape) = (self.m, self.tape);
        let to = n.end.map_or(tape.steps.len(), |e| e.0 + 1);
        let mut grip = Grip(n.press.as_ref().filter(|p| p.at.0 < from).map_or(0, |p| p.button));
        // `since` is when the cursor got on the ball.
        let (mut since, mut passed, mut caught, mut repeats) = (None, 0, 0, 0);
        for (i, s) in tape.steps.iter().enumerate().take(to).skip(from) {
            if let Some(p) = n.press.as_ref().filter(|p| p.at.0 == i) {
                grip = Grip(p.button);
            }
            let held = grip.holds(s) || m.mods & RX != 0;
            let ball = sl.ball(m.objs[k].t, s.t as f64).0;
            let area = if since.is_some() { m.radius * 2.4 } else { m.radius };
            let on = held && s.pos.distance(ball) < area;
            if on && since.is_none() {
                since = Some(s.t);
                self.states[k].track.push((s.t as f64, sl.end));
            }
            // One point per step, even if more of them have passed.
            if let Some((t, kind)) = sl.points.get(passed).filter(|p| p.0 <= s.t) {
                passed += 1;
                repeats += (*kind == Point::Repeat) as usize;
                if on && since.is_some_and(|s| s <= *t) {
                    caught += 1;
                    self.event(k, (i, s.t), Turn::Hold, Combo::Up).cue = match kind {
                        Point::Tick => Some(vec![sl.tick.clone()]),
                        Point::Repeat => sl.edges.get(repeats).or(sl.edges.last()).cloned(),
                        Point::End => None,
                    }
                    .map(|sounds| Cue { t: *t as f64, sounds });
                } else if passed < sl.points.len() {
                    let e = self.event(k, (i, s.t), Turn::Hold, Combo::Lost);
                    (e.pos, e.res) = (ball, Some(Res::Break));
                }
            }
            if !on && since.is_some() && passed < sl.points.len() {
                since = None;
                if let Some(l) = self.states[k].track.last_mut() {
                    l.1 = s.t as f64;
                }
            }
        }
        caught
    }
    fn spinner(&mut self, k: usize, end: f64, n: &Life, strict: bool) {
        let (m, steps) = (self.m, &self.tape.steps);
        let o = &m.objs[k];
        let length = end - o.t;
        // Short spinners speed up faster.
        let gain = 0.00008 + (5000. - length).max(0.) / 2_000_000.;
        let mut disc = Disc::new();
        for i in self.tape.step(o.t as i64 + 1).max(n.seen)..self.tape.step(end as i64) {
            let s = &steps[i];
            let dt = if i > 0 { s.t - steps[i - 1].t } else { 0 };
            disc.turn(dt as f64, m.rate(), gain, s.pos - o.pos, s.down != 0 || m.mods & RX != 0);
            self.states[k].spin.push((s.t as f64, disc.angle as f32));
        }
        let Some(at) = n.end else { return };
        let need = m.half_turns(length) as i64;
        // Before May 2019 spinners asked for more.
        let [n300, n100, n50] = match need {
            _ if strict => [need + 2, need + 1, need],
            0 => [0; 3],
            _ => [need + 1, need - 1, need / 4],
        };
        let res = match disc.count {
            c if c >= n300 => Res::R300,
            c if c >= n100 => Res::R100,
            c if c >= n50 => Res::R50,
            _ => Res::Miss,
        };
        let e = self.event(k, at, Turn::End, if res == Res::Miss { Combo::Lost } else { Combo::Up });
        e.res = Some(res);
        e.cue = (res != Res::Miss).then(|| Cue { t: end, sounds: o.sounds.clone() });
    }
    fn score(mut self, out: &mut Judged) {
        self.events.sort_by_key(|e| (e.at, e.obj));
        let (mut combo, mut hits) = (0, [0u32; 4]);
        for e in self.events {
            let t = e.at.2 as f64;
            let old = combo;
            match e.combo {
                Combo::Same => {}
                Combo::Up => combo += 1,
                Combo::Lost => combo = 0,
            }
            if combo != old {
                out.combo.push((t, combo));
                out.max_combo = out.max_combo.max(combo);
            }
            if combo == 0 && old >= 20 {
                out.cues.push(Cue { t, sounds: vec![Sound { custom: None, name: "combobreak".into(), vol: 1. }] });
            }
            out.cues.extend(e.cue);
            let Some(res) = e.res else { continue };
            if let Some(n) = hits.get_mut(res as usize) {
                *n += 1;
                self.states[e.obj].done = Some((t, res));
            }
            out.marks.push(Mark { t, obj: e.obj, res, pos: e.pos, hits });
        }
        out.cues.sort_by(|a, b| a.t.total_cmp(&b.t));
        out.states = self.states;
    }
}

/// `version` is the osu! version of the play: before May 2019 object ends were judged differently.
pub fn judge(m: &Map, f: &[Frame], version: i32) -> Judged {
    let tape = Tape::new(m, f, version < 20190506);
    let mut out = Judged::default();
    let mut lane = Lane { m, notes: m.objs.iter().map(|o| Life::new(m, o, &tape)).collect(), first: 0 };
    let mut keys = 0;
    for (i, s) in tape.steps.iter().enumerate() {
        let hit = lane.press(i, s);
        // A keyboard key is stored together with the mouse button of the same side.
        let real = |v: u8| if v & K1 != 0 { v & !M1 } else { v };
        let real = |v: u8| if v & K2 != 0 { real(v) & !M2 } else { real(v) };
        let new = real(s.keys) & !real(keys);
        out.presses.extend([K1, K2, M1, M2].into_iter().filter(|k| new & k != 0).map(|k| (s.t as f64, k, s.pos, hit)));
        keys = s.keys;
    }
    out.errors = lane.notes.iter().zip(&m.objs).filter_map(|(n, o)| n.press.as_ref().filter(|p| p.res != Res::Miss).map(|p| (p.at.1 as f64, (p.at.1 - o.t as i64) as f32))).collect();
    out.errors.sort_by(|a, b| a.0.total_cmp(&b.0));

    let states = m.objs.iter().map(|o| State { need: if let Kind::Spinner { end } = o.kind { m.half_turns(end - o.t) as f32 / 2. } else { 0. }, ..Default::default() }).collect();
    let mut j = Judge { m, tape: &tape, events: vec![], states };
    let mut free = Some(0);
    for (k, n) in lane.notes.iter().enumerate() {
        match &m.objs[k].kind {
            Kind::Circle => j.circle(k, n),
            Kind::Slider(s) => {
                j.slider(k, s, n, free);
                free = free.zip(n.end).map(|(f, e)| f.max(e.0 + 1));
            }
            Kind::Spinner { end } => j.spinner(k, *end, n, version < 20190510),
        }
    }
    j.score(&mut out);
    out
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Why {
    Spin,
    Drop,
    Time(f64),
    Taken,
    Aim(f32, f64),
    Idle,
}
pub fn why(m: &Map, j: &Judged, k: &Mark) -> Why {
    let o = &m.objs[k.obj];
    if matches!(o.kind, Kind::Spinner { .. }) {
        return Why::Spin;
    }
    if k.res == Res::Break && k.t > o.t + m.win[2] as f64 + 40. {
        return Why::Drop;
    }
    let w = m.win[2] as f64;
    let a = j.presses.partition_point(|p| p.0 <= o.t - w * 1.6 - 30.);
    let near = |r: f32| j.presses[a..].iter().take_while(|p| p.0 - o.t < w * 1.6 + 30.).filter(|p| p.2.distance(o.pos) <= r).min_by(|a, b| (a.0 - o.t).abs().total_cmp(&(b.0 - o.t).abs()));
    if let Some(p) = near(m.radius) {
        let d = p.0 - o.t;
        return if d.abs() >= w { Why::Time(d) } else { Why::Taken };
    }
    near(m.radius * 4.).map_or(Why::Idle, |p| Why::Aim(p.2.distance(o.pos) - m.radius, p.0 - o.t))
}
pub fn reason(m: &Map, j: &Judged, k: &Mark) -> String {
    match why(m, j, k) {
        Why::Spin => "not enough spins".into(),
        Why::Drop => "cursor left the slider ball or the key was released".into(),
        Why::Time(d) => format!("hit {:.0} ms {}", d.abs(), if d < 0. { "early" } else { "late" }),
        Why::Taken => "that press went to a nearby note".into(),
        Why::Aim(px, d) => format!("missed by {px:.0} px, {d:+.0} ms"),
        Why::Idle => "no press near the note".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Makes demo replays: HUD_MAKE=<osu! folder>.
    #[test]
    fn make_demo() {
        let Ok(dir) = std::env::var("HUD_MAKE") else { return };
        let dir = std::path::PathBuf::from(dir);
        let mut sets: Vec<_> = std::fs::read_dir(dir.join("Songs")).unwrap().flatten().map(|e| e.path().join("map.osu")).filter(|p| p.exists()).collect();
        sets.sort();
        std::fs::create_dir_all(dir.join("Replays")).unwrap();
        for (n, p) in sets.iter().rev().take(std::env::var("HUD_COUNT").map_or(14, |n| n.parse().unwrap())).enumerate() {
            let raw = std::fs::read(p).unwrap();
            use crate::mods::HD;
            let mods = [0, HD, HD | DT, HR][n % 4];
            let m = Map::load(&raw, mods).unwrap();
            let mut seed = n as u64 + 7;
            let mut rnd = move || {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                ((seed >> 33) as f32 / 2f32.powi(31)) * 2. - 1.
            };
            let mut keys: Vec<(f64, Pos2)> = vec![(-1000., pos2(256., 192.))];
            let mut down: Vec<(i64, i64, u8)> = vec![];
            for (i, o) in m.objs.iter().enumerate() {
                let bad = rnd() > 0.985;
                let j = vec2(rnd(), rnd()) * m.radius * if bad { 1.9 } else { 0.35 };
                let t = o.t + (rnd() + rnd()) as f64 * 17.;
                keys.push((t, o.pos + j));
                let mut e = o.t + 60.;
                match &o.kind {
                    Kind::Slider(s) => {
                        e = s.end;
                        let mut q = o.t + 20.;
                        while q < e {
                            keys.push((q.max(t + 1.), s.ball(o.t, q).0 + j));
                            q += 12.;
                        }
                    }
                    Kind::Spinner { end } => {
                        e = *end;
                        let mut q = o.t + 10.;
                        while q < e {
                            keys.push((q, o.pos + Vec2::angled((q - o.t) as f32 * 0.04) * 70.));
                            q += 8.;
                        }
                    }
                    _ => {}
                }
                down.push((t as i64, e as i64, if i % 2 == 0 { K1 | M1 } else { K2 | M2 }));
            }
            keys.sort_by(|a, b| a.0.total_cmp(&b.0));
            let end = m.objs.last().unwrap().end() + 800.;
            let (mut f, mut t, mut i) = (vec![], -200i64, 0);
            while (t as f64) < end {
                while i + 2 < keys.len() && keys[i + 1].0 <= t as f64 {
                    i += 1;
                }
                let (a, b) = (keys[i], keys[i + 1]);
                let q = (((t as f64 - a.0) / (b.0 - a.0).max(1.)).clamp(0., 1.)) as f32;
                let q = q * q * (3. - 2. * q);
                let c = a.1 + (b.1 - a.1) * q;
                let k = down.iter().rev().filter(|d| d.0 <= t && t < d.1).fold(0, |x, d| x | d.2);
                f.push(Frame { t, x: c.x, y: c.y, keys: k });
                t += 8 + (t % 3).abs();
            }
            let j = judge(&m, &f, 20260000);
            let mut hp = 1f32;
            let mut life = vec![];
            for k in &j.marks {
                hp = (hp + [0.03, 0.01, -0.03, -0.17, -0.06][k.res as usize]).clamp(0.05, 1.);
                life.push((k.t as f32, hp));
            }
            let h = crate::osr::Head { version: 20260000, md5: format!("{:x}", md5::compute(&raw)), player: "demo".into(), hits: j.marks.last().unwrap().hits, combo: j.max_combo, mods, life, score: 5_000_000, date: 1_798_600_000 - n as i64 * 90_000, ..Default::default() };
            println!("{:?} {}x", h.hits, h.combo);
            std::fs::write(dir.join(format!("Replays/{n}.osr")), crate::osr::tests::build(&h, &f)).unwrap();
        }
    }
    /// Compare with real replays: HUD_PAIRS=<folder with .osr and .osu>.
    #[test]
    fn real_pairs() {
        let Ok(dir) = std::env::var("HUD_PAIRS") else { return };
        let mut maps = std::collections::HashMap::new();
        let mut reps = vec![];
        let mut q = vec![std::path::PathBuf::from(dir)];
        while let Some(d) = q.pop() {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    q.push(p);
                } else if p.extension().is_some_and(|e| e == "osu") {
                    let b = std::fs::read(&p).unwrap();
                    maps.insert(format!("{:x}", md5::compute(&b)), b);
                } else if p.extension().is_some_and(|e| e == "osr") {
                    reps.push(p);
                }
            }
        }
        reps.sort();
        let (mut n, mut exact, mut near) = (0, 0, 0);
        for p in reps {
            let b = std::fs::read(&p).unwrap();
            let Ok(h) = crate::osr::head(&b) else { continue };
            let Some(raw) = maps.get(&h.md5) else { continue };
            if h.mode != 0 {
                continue;
            }
            let Ok(f) = crate::osr::frames(&b, &h) else { println!("no frames {}", p.display()); continue };
            let m = Map::load(raw, h.mods).unwrap();
            let j = judge(&m, &f, h.version);
            let got = j.marks.last().map_or([0; 4], |m| m.hits);
            let diff: u32 = (0..4).map(|i| got[i].abs_diff(h.hits[i])).sum();
            n += 1;
            exact += (diff == 0 && j.max_combo == h.combo) as u32;
            near += (diff <= 4) as u32;
            if diff > 0 && std::env::var("HUD_WHY").is_ok_and(|w| p.display().to_string().contains(&w)) {
                for k in j.marks.iter().filter(|k| k.res == Res::R100 && matches!(m.objs[k.obj].kind, Kind::Slider(_)) || matches!(k.res, Res::Miss | Res::Break | Res::R50)) {
                    let o = &m.objs[k.obj];
                    if let Kind::Spinner { end } = o.kind {
                        println!("why {:?} need {} got {:?}", o.pos, j.states[k.obj].need, j.states[k.obj].spin.last());
                        for f in f.iter().filter(|f| f.t as f64 > o.t && (f.t as f64) < end).skip(20).take(30) {
                            print!("why{} {:.0},{:.0} {}; ", f.t, f.x, f.y, f.keys);
                        }
                        println!();
                    }
                    println!("why {} #{} {:?} {:?} {:?} t{} mark {} stack {} {}", p.file_stem().unwrap().to_string_lossy(), k.obj, k.res, (j.states[k.obj].head, &j.states[k.obj].track), match &o.kind { Kind::Circle => "circle".into(), Kind::Slider(s) => format!("slider {}мс точек {} пролётов {}", s.end - o.t, s.points.len(), s.spans), _ => "spinner".to_owned() }, o.t, k.t, o.stack, reason(&m, &j, k));
                }
            }
            if diff > 0 || j.max_combo != h.combo {
                println!("{:22} v{} {:6} game {:?} {}x, ours {:?} {}x", p.file_stem().unwrap().to_string_lossy(), h.version, crate::mods::name(h.mods), h.hits, h.combo, got, j.max_combo);
            }
        }
        println!("total {n}, exact {exact}, close {near}");
    }
    fn map(objs: &str) -> Map {
        map_mods(objs, 0)
    }
    fn map_mods(objs: &str, mods: u32) -> Map {
        let t = format!("osu file format v14\n[General]\nAudioFilename: a.mp3\nStackLeniency: 0.7\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:8\nApproachRate:9\nSliderMultiplier:1\nSliderTickRate:1\n[TimingPoints]\n0,500,4,2,1,60,1,0\n[HitObjects]\n{objs}");
        Map::load(t.as_bytes(), mods).unwrap()
    }
    fn play(pos: impl Fn(i64) -> Pos2, keys: &[(i64, i64, u8)], end: i64) -> Vec<Frame> {
        (0..=end / 4).map(|i| i * 4).map(|t| Frame { t, x: pos(t).x, y: pos(t).y, keys: keys.iter().filter(|k| t >= k.0 && t < k.1).fold(0, |a, k| a | k.2) }).collect()
    }
    const C3: &str = "100,100,1000,1,0\n200,100,1400,1,0\n300,100,1800,1,0\n";
    fn c3(t: i64) -> Pos2 {
        pos2(if t < 1200 { 100. } else if t < 1600 { 200. } else { 300. }, 100.)
    }
    fn res(j: &Judged) -> Vec<Res> {
        j.marks.iter().map(|m| m.res).collect()
    }
    /// Notes that nobody pressed count as misses in the statistics too.
    #[test]
    fn idle_misses() {
        let m = map(&(0..8).map(|i| format!("{},100,{},1,0\n", 60 + i * 50, 1000 + i * 400)).collect::<String>());
        let at = |t: i64| pos2(60. + ((t - 800) / 400).clamp(0, 7) as f32 * 50., 100.);
        let keys: Vec<_> = [0, 1, 2, 3, 4, 7].map(|i| (1000 + i * 400, 1040 + i * 400, 5)).to_vec();
        let j = judge(&m, &play(at, &keys, 4300), 20260000);
        assert_eq!(res(&j).iter().filter(|r| **r == Res::Miss).count(), 2);
        let s = crate::review::stat(&m, &j);
        assert_eq!((s.all.n, s.all.miss, s.part.map(|p| p.miss)), (8, 2, [0, 0, 1, 1]), "{s:?}");
    }
    #[test]
    fn circles() {
        let m = map(C3);
        assert_eq!(m.win, [32, 76, 120]);
        let j = judge(&m, &play(c3, &[(1000, 1040, K1 | M1), (1452, 1500, K2 | M2), (1900, 1940, M1)], 2200), 20260000);
        assert_eq!(res(&j), [Res::R300, Res::R100, Res::R50]);
        assert_eq!((j.max_combo, j.errors.iter().map(|e| e.1).collect::<Vec<_>>()), (3, vec![0., 52., 100.]));
        assert_eq!(j.presses.iter().map(|p| p.1).collect::<Vec<_>>(), [K1, K2, M1]);
        let j = judge(&m, &play(|t| c3(t) + vec2(0., if t > 1600 { 60. } else { 0. }), &[(1260, 1290, 5), (1800, 1840, 5)], 2200), 20260000);
        assert_eq!(res(&j), [Res::Miss, Res::Miss, Res::Miss]);
        let why: Vec<_> = j.marks.iter().map(|k| reason(&m, &j, k)).collect();
        assert_eq!(why[1], "hit 140 ms early");
        assert!(why[2].starts_with("missed by 2"), "{}", why[2]);
        assert_eq!(why[0], "no press near the note");
    }
    #[test]
    fn note_lock() {
        let m = map("100,100,1000,1,0\n200,100,1050,1,0\n");
        let j = judge(&m, &play(|_| pos2(200., 100.), &[(1048, 1080, 5)], 1400), 20260000);
        assert_eq!(res(&j), [Res::Miss, Res::Miss]);
        let j = judge(&m, &play(|t| pos2(if t < 1020 { 100. } else { 200. }, 100.), &[(1000, 1020, 5), (1048, 1080, 10)], 1400), 20260000);
        assert_eq!(res(&j), [Res::R300, Res::R300]);
    }
    const S: &str = "100,100,1000,2,0,L|300:100,1,200\n";
    #[test]
    fn slider() {
        let m = map(S);
        let Kind::Slider(s) = &m.objs[0].kind else { panic!() };
        assert_eq!((s.end, s.points.clone()), (2000., vec![(1500, Point::Tick), (1964, Point::End)]));
        let ball = |t: i64| pos2(100. + ((t - 1000) as f32 / 5.).clamp(0., 200.), 100.);
        let j = judge(&m, &play(ball, &[(1000, 2000, 5)], 2300), 20260000);
        assert_eq!((res(&j), j.max_combo), (vec![Res::R300], 3));
        let j = judge(&m, &play(ball, &[(1000, 1700, 5)], 2300), 20260000);
        assert_eq!((res(&j), j.combo.last().unwrap().1), (vec![Res::R100], 2));
        let j = judge(&m, &play(|t| if (1400..1600).contains(&t) { pos2(0., 0.) } else { ball(t) }, &[(1000, 2000, 5)], 2300), 20260000);
        assert_eq!(res(&j), [Res::Break, Res::R100]);
        let j = judge(&m, &play(ball, &[(1200, 2000, 5)], 2300), 20260000);
        assert_eq!(res(&j), [Res::Break, Res::R100]);
        let j = judge(&m, &play(ball, &[], 2300), 20260000);
        assert_eq!(*res(&j).last().unwrap(), Res::Miss);
    }
    #[test]
    fn repeats_and_hr() {
        let m = map_mods("100,100,1000,2,0,L|200:100,3,100\n", HR);
        let Kind::Slider(s) = &m.objs[0].kind else { panic!() };
        assert_eq!((m.objs[0].pos.y, s.end), (284., 2500.));
        assert_eq!(s.points, [(1500, Point::Repeat), (2000, Point::Repeat), (2464, Point::End)]);
        assert!((s.ball(1000., 1750.).0.x - 150.).abs() < 0.1);
        let ball = |t: i64| s.ball(1000., t as f64).0;
        assert_eq!(res(&judge(&m, &play(ball, &[(1000, 2500, 5)], 2800), 20260000)), [Res::R300]);
    }
    #[test]
    fn spinner() {
        let m = map("256,192,1000,12,0,4000\n");
        let spin = |rpm: f32| move |t: i64| pos2(256., 192.) + Vec2::angled(t as f32 / 60000. * rpm * std::f32::consts::TAU) * 80.;
        let slow = |f: Vec<Frame>| f.into_iter().step_by(4).collect::<Vec<_>>();
        assert_eq!(res(&judge(&m, &slow(play(spin(400.), &[(900, 4000, 5)], 4300)), 20260000)), [Res::R300]);
        assert_eq!(res(&judge(&m, &slow(play(spin(400.), &[], 4300)), 20260000)), [Res::Miss]);
        assert_eq!(res(&judge(&m, &slow(play(spin(80.), &[(900, 4000, 5)], 4300)), 20260000)), [Res::R50]);
    }
    #[test]
    fn stacks() {
        let m = map("100,100,1000,1,0\n100,100,1100,1,0\n100,100,1200,1,0\n");
        assert_eq!(m.objs.iter().map(|o| o.stack).collect::<Vec<_>>(), [2, 1, 0]);
        assert!(m.objs[0].pos.x < m.objs[1].pos.x);
    }
    #[test]
    fn old_stacks() {
        let t = "osu file format v5\n[General]\nStackLeniency: 1\n[Difficulty]\nCircleSize:4\nOverallDifficulty:8\nSliderMultiplier:1\nSliderTickRate:1\n[TimingPoints]\n0,500\n[HitObjects]\n100,100,1000,1,0\n100,100,1100,1,0\n100,100,1200,2,0,L|200:100,1,100\n200,100,1800,1,0\n200,100,1900,1,0\n";
        let m = Map::load(t.as_bytes(), 0).unwrap();
        assert_eq!(m.objs.iter().map(|o| o.stack).collect::<Vec<_>>(), [2, 1, 0, -1, -2]);
    }
    #[test]
    fn short_slider() {
        // The slider ends before its head can no longer be hit, and the break of the combo is still shown.
        let m = map("100,100,1000,2,0,L|120:100,1,20\n");
        let Kind::Slider(s) = &m.objs[0].kind else { panic!() };
        assert_eq!(s.end, 1100.);
        let play = play(|_| pos2(110., 100.), &[(500, 1300, 5)], 1400);
        assert_eq!(res(&judge(&m, &play, 20260000)), [Res::R100, Res::Break]);
    }
    #[test]
    fn unfinished() {
        let m = map("100,100,1000,1,0\n200,100,9000,1,0\n");
        assert_eq!(res(&judge(&m, &play(|_| pos2(100., 100.), &[(1000, 1040, 5)], 2000), 20260000)), [Res::R300]);
    }
}
