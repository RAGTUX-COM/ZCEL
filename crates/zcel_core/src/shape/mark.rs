//! What a shape is drawn as: filled and stroked paths and lines of text,
//! placed where they show, so that the window, the PDF and a test all
//! draw the same thing. Lengths are pixels at 100% (96 to the inch) from
//! the top-left corner of the drawing's box, y going down.

use std::sync::Arc;

use super::color::Rgba;
use super::effect::Tint;
use crate::Picture;
use crate::print::Font;

/// A point, across then down.
pub type Point = (f64, f64);

/// One step of a path. Every path starts with a move.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment {
    Move(Point),
    Line(Point),
    /// A Bézier curve by its two control points and its end.
    Cubic(Point, Point, Point),
    Close,
}

/// A map from one plane to another: `x' = a x + c y + e`,
/// `y' = b x + d y + f`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl Affine {
    pub const IDENTITY: Self = Self {
        a: 1.,
        b: 0.,
        c: 0.,
        d: 1.,
        e: 0.,
        f: 0.,
    };

    pub const fn translate(x: f64, y: f64) -> Self {
        Self {
            e: x,
            f: y,
            ..Self::IDENTITY
        }
    }

    pub const fn scale(x: f64, y: f64) -> Self {
        Self {
            a: x,
            d: y,
            ..Self::IDENTITY
        }
    }

    /// A turn of `degrees` clockwise, as seen with y going down.
    pub fn rotate(degrees: f64) -> Self {
        let (sin, cos) = degrees.to_radians().sin_cos();
        // Quarter turns come out exact.
        let near = |v: f64| if v.abs() < 1e-12 { 0. } else { v };
        let (sin, cos) = (near(sin), near(cos));
        Self {
            a: cos,
            b: sin,
            c: -sin,
            d: cos,
            e: 0.,
            f: 0.,
        }
    }

    /// This map, then `next`.
    pub fn then(self, next: Self) -> Self {
        Self {
            a: next.a * self.a + next.c * self.b,
            b: next.b * self.a + next.d * self.b,
            c: next.a * self.c + next.c * self.d,
            d: next.b * self.c + next.d * self.d,
            e: next.a * self.e + next.c * self.f + next.e,
            f: next.b * self.e + next.d * self.f + next.f,
        }
    }

    pub fn apply(&self, (x, y): Point) -> Point {
        (
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        )
    }

    /// The map back, if there is one.
    pub fn inverse(&self) -> Option<Self> {
        let det = self.a * self.d - self.b * self.c;
        if det.abs() < 1e-12 {
            return None;
        }
        let (a, b, c, d) = (self.d / det, -self.b / det, -self.c / det, self.a / det);
        Some(Self {
            a,
            b,
            c,
            d,
            e: -(a * self.e + c * self.f),
            f: -(b * self.e + d * self.f),
        })
    }

    /// Whether it turns what it maps inside out, as a flip does.
    pub fn mirrors(&self) -> bool {
        self.a * self.d - self.b * self.c < 0.
    }

    pub fn path(&self, path: &[Segment]) -> Vec<Segment> {
        path.iter()
            .map(|s| match *s {
                Segment::Move(p) => Segment::Move(self.apply(p)),
                Segment::Line(p) => Segment::Line(self.apply(p)),
                Segment::Cubic(p, q, r) => {
                    Segment::Cubic(self.apply(p), self.apply(q), self.apply(r))
                }
                Segment::Close => Segment::Close,
            })
            .collect()
    }
}

/// How the colours of a gradient lie in its box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spread {
    /// Along a direction, given by the colour's place at the left, and
    /// what it gains across and down the box.
    Linear { start: f64, across: f64, down: f64 },
    /// From a rectangle in the box (left, top, right, bottom, as shares
    /// of it) out to the box's sides.
    Rect([f64; 4]),
    /// From a point out in circles through the furthest corner.
    Circle([f64; 4]),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Paint {
    Solid(Rgba),
    Gradient {
        /// Places from 0 to 1, in order, with their colours.
        stops: Arc<[(f64, Rgba)]>,
        spread: Spread,
        /// From where the gradient shows to its box, 0 to 1 a side.
        to_box: Affine,
    },
    /// Eight rows of eight dots, a pixel each, the high bit first: a dot
    /// that is set is `ink`, the others `ground`.
    Pattern {
        rows: [u8; 8],
        ink: Rgba,
        ground: Rgba,
    },
    Picture {
        picture: Arc<Picture>,
        /// From where the picture shows to the image, 0 to 1 a side.
        to_image: Affine,
        /// Whether the image is repeated outside itself, rather than
        /// nothing showing there.
        tiled: bool,
        alpha: f32,
        /// What the image's colours are put through, in order.
        tints: Arc<[Tint]>,
    },
}

impl Paint {
    /// The colour at a point, for the paints that have one by themselves
    /// (all but pictures).
    pub fn color_at(&self, at: Point) -> Rgba {
        match self {
            Self::Solid(color) => *color,
            Self::Gradient {
                stops,
                spread,
                to_box,
            } => gradient_color(stops, spread.place(to_box.apply(at))),
            Self::Pattern { rows, ink, ground } => {
                let cell = |v: f64| (v.floor() as i64).rem_euclid(8) as usize;
                if rows[cell(at.1)] & (0x80 >> cell(at.0)) != 0 {
                    *ink
                } else {
                    *ground
                }
            }
            Self::Picture { .. } => Rgba::CLEAR,
        }
    }

    /// Whether nothing painted with it shows.
    pub fn is_clear(&self) -> bool {
        match self {
            Self::Solid(color) => color.alpha <= 0.,
            Self::Gradient { stops, .. } => stops.iter().all(|(_, c)| c.alpha <= 0.),
            Self::Pattern { ink, ground, .. } => ink.alpha <= 0. && ground.alpha <= 0.,
            Self::Picture { alpha, .. } => *alpha <= 0.,
        }
    }
}

impl Spread {
    /// Where along the gradient a point of its box is, from 0 to 1.
    fn place(&self, (u, v): Point) -> f64 {
        let beyond = |at: f64, near: f64, far: f64| {
            if at < near {
                (near - at) / near.max(1e-9)
            } else if at > far {
                (at - far) / (1. - far).max(1e-9)
            } else {
                0.
            }
        };
        let place = match *self {
            Self::Linear {
                start,
                across,
                down,
            } => start + across * u + down * v,
            Self::Rect([l, t, r, b]) => beyond(u, l, r).max(beyond(v, t, b)),
            Self::Circle([l, t, r, b]) => {
                let (cx, cy) = ((l + r) / 2., (t + b) / 2.);
                let reach = cx.max(1. - cx).hypot(cy.max(1. - cy));
                (u - cx).hypot(v - cy) / reach.max(1e-9)
            }
        };
        place.clamp(0., 1.)
    }
}

fn gradient_color(stops: &[(f64, Rgba)], place: f64) -> Rgba {
    let Some(after) = stops.iter().position(|(at, _)| *at >= place) else {
        return stops.last().map_or(Rgba::CLEAR, |(_, c)| *c);
    };
    if after == 0 {
        return stops[0].1;
    }
    let ((from, a), (to, b)) = (stops[after - 1], stops[after]);
    let share = (place - from) / (to - from).max(1e-9);
    if stops.len() == 2 {
        return blend(a, b, share);
    }
    a.mix(b, share as f32)
}

/// Two colours alone are blended by their light (a gamma of 2.2) and along
/// a bell's slope, as measured in what Excel draws; between three or more
/// the way is straight.
fn blend(a: Rgba, b: Rgba, share: f64) -> Rgba {
    const REACH: f64 = 1.42;
    const GAMMA: f64 = 2.2;
    let share = (erf((2. * share - 1.) * REACH) / erf(REACH) + 1.) / 2.;
    let channel = |shift: u32| {
        let light = |c: Rgba| (f64::from((c.rgb >> shift) & 0xff) / 255.).powf(GAMMA);
        let mixed = light(a) + (light(b) - light(a)) * share;
        ((mixed.max(0.).powf(1. / GAMMA) * 255.).round() as u32) << shift
    };
    Rgba {
        rgb: channel(16) | channel(8) | channel(0),
        alpha: a.alpha + (b.alpha - a.alpha) * share as f32,
    }
}

/// The error function, to within 1.5e-7 (Abramowitz and Stegun 7.1.26).
fn erf(x: f64) -> f64 {
    let t = 1. / (1. + 0.327_591_1 * x.abs());
    let sum = [
        1.061_405_429,
        -1.453_152_027,
        1.421_413_741,
        -0.284_496_736,
        0.254_829_592,
    ]
    .iter()
    .fold(0., |sum, c| (sum + c) * t);
    x.signum() * (1. - sum * (-x * x).exp())
}

/// How a line ends, where it is not closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Cap {
    #[default]
    Flat,
    Round,
    Square,
}

/// How a line turns a corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Join {
    #[default]
    Round,
    Bevel,
    Miter,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    /// The inside of a path, by the nonzero rule.
    Fill { path: Vec<Segment>, paint: Paint },
    Stroke {
        path: Vec<Segment>,
        paint: Paint,
        width: f64,
        /// Lengths of dashes and gaps in turn; none for a whole line.
        dash: Vec<f64>,
        cap: Cap,
        join: Join,
    },
    /// A piece of a line of text in one font, whose size is in pixels.
    Text {
        text: String,
        font: Font,
        color: Rgba,
        /// Extra space after each character.
        spacing: f64,
        /// From the text, starting at the origin on its baseline, to
        /// where it shows.
        place: Affine,
        /// The four corners of what it is cut off outside of, if it is.
        clip: Option<[Point; 4]>,
    },
    /// Not `marks` but what an effect makes of them drawn together.
    Layer { marks: Vec<Mark>, effect: Effect },
}

/// What is drawn of some marks: only where they are opaque counts for all
/// but [`Self::Soft`] and [`Self::Mirror`], which show them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Effect {
    /// The marks in one colour, put through a map.
    Shadow { map: Affine, blur: f64, color: Rgba },
    /// The marks in one colour, grown by a radius and fading as they grow.
    Glow { radius: f64, color: Rgba },
    /// The marks, fading out towards their edge.
    Soft { radius: f64 },
    /// The marks put through a map, fading between two places given
    /// before it, each with its opacity.
    Mirror {
        map: Affine,
        blur: f64,
        from: (Point, f32),
        to: (Point, f32),
    },
    /// The shadow the marks' own edge casts on them.
    Inner { by: Point, blur: f64, color: Rgba },
}

impl Effect {
    /// The box around what is drawn of marks that fill `area`.
    fn reach(&self, area: [f64; 4]) -> [f64; 4] {
        let [l, t, r, b] = area;
        let grown = |[l, t, r, b]: [f64; 4], by: f64| [l - by, t - by, r + by, b + by];
        let mapped = |map: &Affine| {
            let corners = [(l, t), (r, t), (r, b), (l, b)].map(|p| map.apply(p));
            corners[1..].iter().fold(
                [corners[0].0, corners[0].1, corners[0].0, corners[0].1],
                |b, p| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)],
            )
        };
        match self {
            Self::Shadow { map, blur, .. } | Self::Mirror { map, blur, .. } => {
                grown(mapped(map), *blur)
            }
            Self::Glow { radius, .. } => grown(area, *radius),
            Self::Soft { .. } | Self::Inner { .. } => area,
        }
    }
}

/// A path as runs of straight lines close to it, each with whether it is
/// closed.
pub fn flatten(path: &[Segment]) -> Vec<(Vec<Point>, bool)> {
    let mut out: Vec<(Vec<Point>, bool)> = Vec::new();
    // A path may go on after a close, from where the closed run began.
    let mut start = (0., 0.);
    let mut open = false;
    for segment in path {
        match *segment {
            Segment::Move(p) => {
                out.push((vec![p], false));
                start = p;
                open = true;
            }
            Segment::Close => {
                if let Some(last) = out.last_mut().filter(|_| open) {
                    last.1 = true;
                }
                open = false;
            }
            Segment::Line(_) | Segment::Cubic(..) => {
                if !open {
                    out.push((vec![start], false));
                    open = true;
                }
                let Some((points, _)) = out.last_mut() else {
                    continue;
                };
                let from = points[points.len() - 1];
                match *segment {
                    Segment::Cubic(p, q, r) => {
                        let long = dist(from, p) + dist(p, q) + dist(q, r);
                        let n = (long.sqrt() * 1.5).ceil().clamp(4., 64.) as usize;
                        points.extend((1..=n).map(|i| {
                            let t = i as f64 / n as f64;
                            let s = 1. - t;
                            let mix = |a: f64, b: f64, c: f64, d: f64| {
                                s * s * s * a
                                    + 3. * s * s * t * b
                                    + 3. * s * t * t * c
                                    + t * t * t * d
                            };
                            (mix(from.0, p.0, q.0, r.0), mix(from.1, p.1, q.1, r.1))
                        }));
                    }
                    Segment::Line(p) => points.push(p),
                    _ => {}
                }
            }
        }
    }
    out
}

pub(super) fn dist(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Whether `at` is inside a path, by the nonzero rule.
fn inside(path: &[Segment], at: Point) -> bool {
    let mut winding = 0;
    for (points, _) in flatten(path) {
        for (i, &a) in points.iter().enumerate() {
            let b = points[(i + 1) % points.len()];
            let side = (b.0 - a.0) * (at.1 - a.1) - (at.0 - a.0) * (b.1 - a.1);
            if a.1 <= at.1 && b.1 > at.1 && side > 0. {
                winding += 1;
            } else if a.1 > at.1 && b.1 <= at.1 && side < 0. {
                winding -= 1;
            }
        }
    }
    winding != 0
}

/// How far `at` is from the line of a path.
fn distance(path: &[Segment], at: Point) -> f64 {
    let mut near = f64::INFINITY;
    for (mut points, closed) in flatten(path) {
        if closed {
            points.push(points[0]);
        }
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let along = (b.0 - a.0, b.1 - a.1);
            let len = along.0 * along.0 + along.1 * along.1;
            let t = if len > 0. {
                (((at.0 - a.0) * along.0 + (at.1 - a.1) * along.1) / len).clamp(0., 1.)
            } else {
                0.
            };
            near = near.min(dist(at, (a.0 + along.0 * t, a.1 + along.1 * t)));
        }
    }
    near
}

/// Whether a press at `at` lands on what `marks` draw: inside a fill,
/// within `reach` of a line, or on a piece of text.
pub fn hit(marks: &[Mark], at: Point, reach: f64) -> bool {
    marks.iter().any(|mark| match mark {
        Mark::Fill { path, paint } => !paint.is_clear() && inside(path, at),
        Mark::Stroke { path, width, .. } => distance(path, at) <= (width / 2.).max(reach),
        Mark::Text {
            text, font, place, ..
        } => place.inverse().is_some_and(|back| {
            // Close enough: half the size a character.
            let (x, y) = back.apply(at);
            let size = f64::from(font.size);
            let wide = text.chars().count() as f64 * size * 0.55;
            (0. ..=wide).contains(&x) && (-size..=size * 0.3).contains(&y)
        }),
        // A shadow is not pressed.
        Mark::Layer {
            marks,
            effect: Effect::Soft { .. },
        } => hit(marks, at, reach),
        Mark::Layer { .. } => false,
    })
}

/// The left, top, right and bottom of what `marks` draw; `None` when they
/// draw nothing.
pub fn bounds(marks: &[Mark]) -> Option<[f64; 4]> {
    let mut out: Option<[f64; 4]> = None;
    let mut add = |(x, y): Point, by: f64| {
        let b = out.get_or_insert([x, y, x, y]);
        b[0] = b[0].min(x - by);
        b[1] = b[1].min(y - by);
        b[2] = b[2].max(x + by);
        b[3] = b[3].max(y + by);
    };
    for mark in marks {
        match mark {
            Mark::Fill { path, .. } => {
                for (points, _) in flatten(path) {
                    points.iter().for_each(|&p| add(p, 0.));
                }
            }
            Mark::Stroke {
                path, width, join, ..
            } => {
                // A mitred corner reaches past half the width.
                let by = match join {
                    Join::Miter => width * 2.,
                    _ => *width,
                };
                for (points, _) in flatten(path) {
                    points.iter().for_each(|&p| add(p, by.max(1.)));
                }
            }
            Mark::Text {
                text,
                font,
                spacing,
                place,
                clip,
                ..
            } => {
                if let Some(corners) = clip {
                    corners.iter().for_each(|&p| add(p, 0.));
                    continue;
                }
                let size = f64::from(font.size);
                let wide = text.chars().count() as f64 * (size * 1.1 + spacing.max(0.));
                for p in [
                    (0., -size * 1.2),
                    (wide, -size * 1.2),
                    (0., size * 0.5),
                    (wide, size * 0.5),
                ] {
                    add(place.apply(p), 0.);
                }
            }
            Mark::Layer { marks, effect } => {
                if let Some([l, t, r, b]) = bounds(marks).map(|area| effect.reach(area)) {
                    add((l, t), 0.);
                    add((r, b), 0.);
                }
            }
        }
    }
    out
}

/// A run of lines moved `by` to its left as it goes (y going down), its
/// corners kept sharp: one of the lines of a compound line.
pub(super) fn offset(points: &[Point], closed: bool, by: f64) -> Vec<Point> {
    let mut points: Vec<Point> = points.to_vec();
    points.dedup_by(|a, b| dist(*a, *b) < 1e-6);
    if closed && points.len() > 1 && dist(points[0], points[points.len() - 1]) < 1e-6 {
        points.pop();
    }
    let n = points.len();
    if n < 2 {
        return points;
    }
    let normal = |a: Point, b: Point| {
        let d = dist(a, b).max(1e-9);
        ((b.1 - a.1) / d, -(b.0 - a.0) / d)
    };
    (0..n)
        .map(|i| {
            let before = (closed || i > 0).then(|| normal(points[(i + n - 1) % n], points[i]));
            let after = (closed || i + 1 < n).then(|| normal(points[i], points[(i + 1) % n]));
            let (p, q) = match (before, after) {
                (Some(p), Some(q)) => (p, q),
                (Some(p), None) | (None, Some(p)) => (p, p),
                (None, None) => ((0., 0.), (0., 0.)),
            };
            let sum = (p.0 + q.0, p.1 + q.1);
            let len = (sum.0 * sum.0 + sum.1 * sum.1).max(0.1);
            let k = 2. * by / len;
            (points[i].0 + sum.0 * k, points[i].1 + sum.1 * k)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgba = Rgba {
        rgb: 0xff0000,
        alpha: 1.,
    };

    fn square() -> Vec<Segment> {
        vec![
            Segment::Move((10., 10.)),
            Segment::Line((30., 10.)),
            Segment::Line((30., 30.)),
            Segment::Line((10., 30.)),
            Segment::Close,
        ]
    }

    #[test]
    fn maps_are_put_together_and_undone() {
        let map = Affine::translate(5., 0.)
            .then(Affine::rotate(90.))
            .then(Affine::scale(2., 1.));
        assert_eq!(map.apply((0., 0.)), (0., 5.));
        assert_eq!(map.apply((0., 1.)), (-2., 5.));
        let back = map.inverse().unwrap();
        let (x, y) = back.apply(map.apply((3., 4.)));
        assert!((x - 3.).abs() < 1e-9 && (y - 4.).abs() < 1e-9);
        assert!(!map.mirrors() && Affine::scale(-1., 1.).mirrors());
    }

    #[test]
    fn a_press_lands_on_what_is_drawn() {
        let fill = [Mark::Fill {
            path: square(),
            paint: Paint::Solid(RED),
        }];
        assert!(hit(&fill, (20., 20.), 3.));
        assert!(!hit(&fill, (5., 20.), 3.));
        let line = [Mark::Stroke {
            path: square(),
            paint: Paint::Solid(RED),
            width: 1.,
            dash: Vec::new(),
            cap: Cap::Flat,
            join: Join::Round,
        }];
        assert!(!hit(&line, (20., 20.), 3.), "nothing is inside it");
        assert!(hit(&line, (20., 12.), 3.));
        assert_eq!(bounds(&fill), Some([10., 10., 30., 30.]));
    }

    #[test]
    fn gradients_run_between_their_stops() {
        let stops: Arc<[(f64, Rgba)]> = [(0., Rgba::BLACK), (1., Rgba::WHITE)].into();
        let paint = |spread| Paint::Gradient {
            stops: stops.clone(),
            spread,
            to_box: Affine::scale(0.01, 0.02),
        };
        let across = paint(Spread::Linear {
            start: 0.,
            across: 1.,
            down: 0.,
        });
        assert_eq!(across.color_at((0., 0.)), Rgba::BLACK);
        assert_eq!(across.color_at((50., 40.)).rgb, 0xbababa);
        // Red to blue at an eighth, a quarter and three eighths of the
        // way, as measured in Excel's PDF; a third stop makes it plain.
        let (red, blue) = (Rgba::solid(0xff0000), Rgba::solid(0x0000ff));
        for (at, r, b) in [(0.125, 250, 63), (0.25, 238, 106), (0.375, 217, 148)] {
            let c = gradient_color(&[(0., red), (1., blue)], at).rgb;
            assert!((c >> 16).abs_diff(r) <= 2 && (c & 0xff).abs_diff(b) <= 2);
        }
        let three = [(0., red), (0.5, blue), (1., red)];
        assert_eq!(gradient_color(&three, 0.25).rgb, 0x800080);
        let centre = paint(Spread::Rect([0.5; 4]));
        assert_eq!(centre.color_at((50., 25.)), Rgba::BLACK);
        assert_eq!(centre.color_at((100., 25.)), Rgba::WHITE);
        assert_eq!(centre.color_at((50., 0.)), Rgba::WHITE);
    }

    #[test]
    fn a_closed_run_is_moved_outwards_with_its_corners() {
        let around = [(0., 0.), (10., 0.), (10., 10.), (0., 10.)];
        // Clockwise as seen, so its left is outside.
        assert_eq!(
            offset(&around, true, 1.),
            [(-1., -1.), (11., -1.), (11., 11.), (-1., 11.)]
        );
        assert_eq!(offset(&around[..2], false, 1.), [(0., -1.), (10., -1.)]);
    }
}
