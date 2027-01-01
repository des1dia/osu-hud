//! A line with two ends that the mouse moves. One for the overlay and the launcher.
use egui::{Id, Rect, Response, Sense, Ui, vec2};

#[derive(Debug, Clone, Copy)]
pub struct Line {
    pub min: f32,
    pub max: f32,
    /// 0: any value.
    pub step: f32,
    /// The ends do not come closer than this.
    pub gap: f32,
    /// The part between the ends moves both.
    pub both: bool,
}
/// What the hand holds, and how far from its middle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hold {
    Low(f32),
    High(f32),
    Both(f32),
    /// The ends stand together: the first move decides which one it is.
    Any(f32),
}
impl Line {
    fn round(&self, v: f32) -> f32 {
        if self.step > 0. { (v / self.step).round() * self.step } else { v }
    }
    /// Taking an end does not move it. A press away from both brings the nearest one, unless it takes the middle.
    pub fn take(&self, (a, b): (f32, f32), v: f32, reach: f32) -> Hold {
        let (l, h) = ((v - a).abs(), (v - b).abs());
        let near = l.min(h) <= reach;
        if near && b - a <= self.gap * 1.01 {
            return Hold::Any(v);
        }
        if !near && self.both && v > a && v < b && (a > self.min || b < self.max) {
            return Hold::Both(v - a);
        }
        let off = |end: f32| if near { v - end } else { 0. };
        if l < h || (l == h && v < a) { Hold::Low(off(a)) } else { Hold::High(off(b)) }
    }
    pub fn pull(&self, hold: &mut Hold, (a, b): (f32, f32), v: f32) -> (f32, f32) {
        if let Hold::Any(from) = *hold {
            if (v - from).abs() < (self.max - self.min) * 0.004 {
                return (a, b);
            }
            *hold = if v < from { Hold::Low(from - a) } else { Hold::High(from - b) };
        }
        match *hold {
            Hold::Low(off) => (self.round(v - off).min(b - self.gap).max(self.min), b),
            Hold::High(off) => (a, self.round(v - off).max(a + self.gap).min(self.max)),
            Hold::Both(off) => {
                let w = b - a;
                let a = self.round(v - off).min(self.max - w).max(self.min);
                (a, a + w)
            }
            Hold::Any(_) => (a, b),
        }
    }
    /// The mouse on the line `t`. Returns the new ends and what is held, or would be taken by a press.
    pub fn show(&self, ui: &mut Ui, id: Id, t: Rect, ends: (f32, f32)) -> (Response, (f32, f32), Option<Hold>) {
        const REACH: f32 = 13.;
        let e = ui.interact(t.expand2(vec2(12., 13.)), id, Sense::click_and_drag());
        let one = (self.max - self.min) / t.width();
        let val = |x: f32| self.min + (x - t.min.x) * one;
        let to_here = ui.ctx().layer_transform_from_global(ui.layer_id()).unwrap_or_default();
        let (down, up, pos, origin, since) = ui.input(|i| (i.pointer.primary_down(), i.pointer.primary_released(), i.pointer.interact_pos(), i.pointer.press_origin(), i.pointer.press_start_time()));
        // A hold belongs to one press. The one left from an earlier press would move the wrong end.
        let kept = ui.data(|d| d.get_temp::<(Hold, Option<f64>)>(id)).filter(|k| if down { k.1 == since } else { up }).map(|k| k.0);
        // A quick click may begin and end between two frames.
        if kept.is_none() && !e.is_pointer_button_down_on() && !e.clicked() {
            ui.data_mut(|d| d.remove::<(Hold, Option<f64>)>(id));
            let near = e.hover_pos().map(|p| self.take(ends, val(p.x), REACH * one));
            return (e, ends, near);
        }
        let p = pos.map(|p| to_here * p);
        let mut hold = kept.unwrap_or_else(|| {
            let from = origin.map(|p| to_here * p).or(p).map_or(ends.0, |p| val(p.x));
            self.take(ends, from, REACH * one)
        });
        // The mouse may be gone for a moment: then nothing moves.
        let new = p.map_or(ends, |p| self.pull(&mut hold, ends, val(p.x)));
        if down {
            ui.data_mut(|d| d.insert_temp(id, (hold, since)));
        } else {
            ui.data_mut(|d| d.remove::<(Hold, Option<f64>)>(id));
        }
        (e, new, Some(hold))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, Pos2, pos2};
    const L: Line = Line { min: 0., max: 12., step: 0.1, gap: 0.1, both: true };
    fn near(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 0.06 && (a.1 - b.1).abs() < 0.06
    }
    #[test]
    fn holds() {
        assert_eq!(L.take((4., 6.), 4.2, 0.4), Hold::Low(4.2 - 4.));
        assert!(matches!(L.take((4., 6.), 5.8, 0.4), Hold::High(_)));
        assert!(matches!(L.take((4., 6.), 5., 0.4), Hold::Both(_)));
        assert_eq!((L.take((4., 6.), 1., 0.4), L.take((4., 6.), 9., 0.4)), (Hold::Low(0.), Hold::High(0.)));
        assert_eq!(L.take((0., 12.), 5., 0.4), Hold::Low(0.), "nothing is chosen yet: the nearest end comes");
        // The ends stand together, in the middle and in the corners.
        for (at, to, want) in [((5., 5.1), 7., (5., 7.1)), ((5., 5.1), 3., (3., 5.1)), ((11.9, 12.), 9., (9., 12.)), ((0., 0.1), 2., (0., 2.1))] {
            let mut h = L.take(at, at.0, 0.4);
            assert_eq!(L.pull(&mut h, at, at.0), at);
            let got = L.pull(&mut h, at, to);
            assert!(near(got, want), "{at:?} to {to}: {got:?}");
        }
        let mut h = L.take((4., 6.), 5., 0.4);
        assert!(near(L.pull(&mut h, (4., 6.), 50.), (10., 12.)));
    }
    /// The whole way through egui: many presses one after another, with normal and with bigger text.
    #[test]
    fn the_right_end_moves() {
        for zoom in [1., 1.35] {
            for gone in [false, true] {
                let ctx = egui::Context::default();
                let track = Rect::from_min_size(pos2(60., 100.), vec2(300., 6.));
                let to = egui::emath::TSTransform::new(vec2(20., 10.), zoom);
                let (mut ends, mut time) = ((4., 6.), 0.);
                let mut frame = |ev: Vec<Event>| {
                    time += 1. / 60.;
                    let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))), time: Some(time), events: ev, focused: true, ..Default::default() };
                    let _ = ctx.run_ui(raw, |ui| {
                        let layer = egui::LayerId::new(egui::Order::Middle, Id::new("panel"));
                        ui.ctx().set_transform_layer(layer, to);
                        let mut c = ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(Rect::from_min_size(Pos2::ZERO, vec2(500., 400.))));
                        ends = L.show(&mut c, Id::new("line"), track, ends).1;
                    });
                    ends
                };
                let at = |v: f32, dx: f32| to * pos2(track.min.x + track.width() * v / 12. + dx, track.center().y);
                let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
                let mut drag = |from: Pos2, to: Pos2| {
                    frame(vec![Event::PointerMoved(from)]);
                    let before = frame(vec![]);
                    let pressed = frame(vec![button(from, true)]);
                    assert_eq!(before, pressed, "zoom {zoom}: nothing moves on a press");
                    assert_eq!(before, frame(vec![]), "zoom {zoom}: nor while the hand stays");
                    for k in 1..=8 {
                        let mut l = vec![Event::PointerMoved(from + (to - from) * k as f32 / 8.)];
                        l.extend(gone.then_some(Event::PointerGone));
                        frame(l);
                    }
                    frame(vec![button(to, false)]);
                    frame(vec![])
                };
                // In turns: a hold of the last press must not come back.
                let mut now = (4., 6.);
                for (hi, v, dx) in [(false, 3., 4.), (true, 8., -5.), (false, 2., 0.), (true, 7., 6.), (true, 9., 0.), (false, 5., -6.), (true, 6., 3.), (false, 1., 2.)] {
                    let was = if hi { now.1 } else { now.0 };
                    let got = drag(at(was, dx), at(v, dx));
                    now = if hi { (now.0, v) } else { (v, now.1) };
                    assert!(near(got, now), "zoom {zoom}, gone {gone}: wanted {now:?}, got {got:?}");
                }
                // The middle moves both, then the ends are still themselves.
                let got = drag(at(3., 0.), at(5., 0.));
                assert!(near(got, (3., 8.)), "{got:?}");
                let got = drag(at(8., 0.), at(11., 0.));
                assert!(near(got, (3., 11.)), "{got:?}");
            }
        }
    }
}
