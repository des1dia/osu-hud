//! Small pictures for buttons. Drawn by lines, so they take any color and size.
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    Maps,
    Disc,
    Gauge,
    Person,
    Pulse,
    Tune,
    Launcher,
    Close,
    Play,
    Refresh,
    Shuffle,
    Plus,
    Pen,
    Trash,
    Check,
    Send,
    Target,
    Prev,
    Next,
    Search,
    Save,
    Loop,
    Power,
    Back,
    // Styles of maps.
    Aim,
    Bolt,
    Stream,
    Keys,
    Tech,
    Dot,
    Eye,
    // Quick searches.
    Star,
    Clock,
    Fast,
}
/// `k`: 1 is a picture of about 20 points.
pub fn sign(p: &Painter, c: Pos2, s: Sign, col: Color32, k: f32) {
    let at = |x: f32, y: f32| c + vec2(x, y) * k;
    let st = Stroke::new((1.8 * k).max(1.2), col);
    let line = |v: &[(f32, f32)]| _ = p.add(Shape::line(v.iter().map(|q| at(q.0, q.1)).collect(), st));
    let ring = |v: &[(f32, f32)]| _ = p.add(Shape::closed_line(v.iter().map(|q| at(q.0, q.1)).collect(), st));
    let full = |v: &[(f32, f32)]| _ = p.add(Shape::convex_polygon(v.iter().map(|q| at(q.0, q.1)).collect(), col, Stroke::NONE));
    let circle = |x: f32, y: f32, r: f32| _ = p.circle_stroke(at(x, y), r * k, st);
    let dot = |x: f32, y: f32, r: f32| _ = p.circle_filled(at(x, y), r * k, col);
    // From one angle to another, in turns: 0 is on the right, 0.25 below.
    let arc = |x: f32, y: f32, r: f32, a: f32, b: f32| {
        let v = (0..=18).map(|i| at(x, y) + Vec2::angled(std::f32::consts::TAU * (a + (b - a) * i as f32 / 18.)) * r * k).collect();
        p.add(Shape::line(v, st));
    };
    match s {
        Sign::Maps => {
            for (x, y) in [(-4.8, -4.8), (4.8, -4.8), (-4.8, 4.8), (4.8, 4.8)] {
                p.rect_stroke(Rect::from_center_size(at(x, y), Vec2::splat(6.6 * k)), 1.5 * k, st, StrokeKind::Middle);
            }
        }
        Sign::Disc => {
            circle(0., 0., 9.);
            circle(0., 0., 2.6);
            arc(0., 0., 5.8, 0.55, 0.7);
            arc(0., 0., 5.8, 0.05, 0.2);
        }
        Sign::Gauge => {
            arc(0., 2., 9., 0.44, 1.06);
            line(&[(0., 2.), (4.2, -3.2)]);
            dot(0., 2., 1.9);
        }
        Sign::Person => {
            circle(0., -4.6, 4.1);
            arc(0., 9., 8.2, 0.53, 0.97);
            line(&[(-8.1, 7.6), (8.1, 7.6)]);
        }
        Sign::Pulse => line(&[(-10., 1.), (-5.5, 1.), (-3., -7.), (1., 8.), (4., -2.5), (5.5, 1.), (10., 1.)]),
        Sign::Tune => {
            for (y, x) in [(-6.5, 4.), (0., -4.), (6.5, 3.)] {
                line(&[(-9., y), (x - 2.6, y)]);
                line(&[(x + 2.6, y), (9., y)]);
                circle(x, y, 2.6);
            }
        }
        Sign::Launcher => {
            line(&[(1., -8.), (-8., -8.), (-8., 8.), (8., 8.), (8., -1.)]);
            line(&[(-1., 1.), (8.5, -8.5)]);
            line(&[(3.5, -8.5), (8.5, -8.5), (8.5, -3.5)]);
        }
        Sign::Close => {
            line(&[(-6., -6.), (6., 6.)]);
            line(&[(6., -6.), (-6., 6.)]);
        }
        Sign::Play => full(&[(-4.5, -7.), (7., 0.), (-4.5, 7.)]),
        Sign::Refresh => {
            arc(0., 0., 7.5, 0.06, 0.82);
            full(&[(2.2, -10.6), (8.4, -7.2), (2.6, -3.6)]);
        }
        Sign::Shuffle => {
            for d in [-1., 1.] {
                line(&[(-8., -5. * d), (-3., -5. * d), (3., 5. * d), (7.5, 5. * d)]);
                line(&[(5., 5. * d - 3.), (8., 5. * d), (5., 5. * d + 3.)]);
            }
        }
        Sign::Plus => {
            line(&[(-7., 0.), (7., 0.)]);
            line(&[(0., -7.), (0., 7.)]);
        }
        Sign::Pen => {
            ring(&[(-7.5, 7.5), (-6.5, 2.8), (3.6, -7.3), (7.3, -3.6), (-2.8, 6.5)]);
            line(&[(0.8, -4.5), (4.5, -0.8)]);
        }
        Sign::Trash => {
            line(&[(-8., -5.5), (8., -5.5)]);
            line(&[(-3., -5.5), (-3., -8.5), (3., -8.5), (3., -5.5)]);
            line(&[(-6., -5.5), (-5., 8.5), (5., 8.5), (6., -5.5)]);
            line(&[(0., -2.), (0., 5.)]);
        }
        Sign::Check => line(&[(-7., 0.5), (-2., 5.5), (7.5, -5.5)]),
        Sign::Send => {
            ring(&[(-9., -7.5), (9., 0.), (-9., 7.5), (-5.5, 0.)]);
            line(&[(-5.5, 0.), (2., 0.)]);
        }
        Sign::Target => {
            circle(0., 0., 8.5);
            circle(0., 0., 4.3);
            dot(0., 0., 1.4);
        }
        Sign::Prev => line(&[(3.5, -7.), (-3.5, 0.), (3.5, 7.)]),
        Sign::Next => line(&[(-3.5, -7.), (3.5, 0.), (-3.5, 7.)]),
        Sign::Search => {
            circle(-1.5, -1.5, 6.3);
            line(&[(3.2, 3.2), (8.5, 8.5)]);
        }
        Sign::Save => ring(&[(-6., -8.5), (6., -8.5), (6., 8.5), (0., 3.5), (-6., 8.5)]),
        Sign::Loop => {
            arc(0., 0., 8., 0.57, 0.93);
            arc(0., 0., 8., 0.07, 0.43);
            full(&[(10.8, -6.), (7.6, 0.4), (4.2, -5.4)]);
            full(&[(-10.8, 6.), (-7.6, -0.4), (-4.2, 5.4)]);
        }
        Sign::Power => {
            arc(0., 1., 7.8, -0.13, 0.63);
            line(&[(0., -9.), (0., -0.5)]);
        }
        Sign::Back => line(&[(2.5, -5.5), (-3., 0.), (2.5, 5.5)]),
        Sign::Aim => {
            circle(-6., 5., 3.2);
            circle(6., -5., 3.2);
            line(&[(-3., 2.4), (3., -2.4)]);
        }
        Sign::Bolt => ring(&[(2.5, -9.5), (-6., 1.5), (-0.5, 1.5), (-2.5, 9.5), (6., -1.5), (0.5, -1.5)]),
        Sign::Stream => {
            for (i, y) in [4.2, 0.8, -1.8, -1.8, 0.8].into_iter().enumerate() {
                circle(-8.4 + 4.2 * i as f32, y, 2.9);
            }
        }
        Sign::Keys => {
            for x in [-5., 5.] {
                p.rect_stroke(Rect::from_center_size(at(x, 0.), Vec2::splat(8. * k)), 2. * k, st, StrokeKind::Middle);
            }
            dot(-5., 0., 1.6);
        }
        Sign::Tech => line(&[(-9., 5.), (-5., -5.), (-1., 5.), (3., -5.), (6., 2.5), (9., -1.)]),
        Sign::Dot => {
            circle(0., 0., 3.);
            for (a, b) in [((-10., 0.), (-6., 0.)), ((6., 0.), (10., 0.)), ((0., -10.), (0., -6.)), ((0., 6.), (0., 10.))] {
                line(&[a, b]);
            }
        }
        Sign::Eye => {
            let lid = |d: f32| (0..=12).map(|i| (-9.5 + 19. * i as f32 / 12., d * 6.2 * (std::f32::consts::PI * i as f32 / 12.).sin())).collect::<Vec<_>>();
            line(&lid(-1.));
            line(&lid(1.));
            dot(0., 0., 2.7);
        }
        Sign::Star => crate::theme::star_mark(p, c, 9. * k, col),
        Sign::Clock => {
            circle(0., 0., 8.5);
            line(&[(0., -5.), (0., 0.5), (4., 2.5)]);
        }
        Sign::Fast => {
            line(&[(-8., -6.5), (-1.5, 0.), (-8., 6.5)]);
            line(&[(0.5, -6.5), (7., 0.), (0.5, 6.5)]);
        }
    }
}
