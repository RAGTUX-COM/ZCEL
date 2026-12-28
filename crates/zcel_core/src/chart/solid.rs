//! Charts drawn in three dimensions: a box with a floor and two walls,
//! turned and seen from a point, with columns, bars, ribbons, areas, a
//! surface or a pie standing in it.
//!
//! All of it was measured from charts Excel 365 for Windows exported, over
//! a hundred of them, turned to and fro, near and far, of several sizes
//! and numbers of points. Their walls were given plain colours and the
//! corners found to about a pixel; what is below puts them within two and
//! a half pixels of where Excel does, half of them within 1.2.
//!
//! **The box** is 1 wide, whatever the chart. With `n` categories of `m`
//! series, `g` the gap between the columns and `d` that in depth, both in
//! widths of a column:
//!
//! - its depth is `(1 + d) / (n (m + g))` with the series side by side,
//!   `(1 + d) / (n (1 + g))` with them stacked, `m / n` with them one
//!   behind another, and `(1 + d) / 2.5 / n` for stacked areas, times
//!   Excel's Depth (% of base), and for bars times the height;
//! - its height is 1 for columns and bars side by side or stacked, and
//!   `(n - 1) / n` for stacked areas; with the series one behind another
//!   it is half of `n + m`, whole, over `n`, but half of `n - 1 + m` for
//!   areas and surfaces, which begin and end at a category. That is times
//!   Height (% of base), or with Autoscale times the height of the plot
//!   over its width.
//!
//! **Right angle axes** draw the front face flat: a point `z` nearer than
//! the middle is `z sin Y` further left and `z sin X` lower, whatever the
//! angles, and the whole, 0.4% narrower, is as large as fits, `2.7 sin Y`
//! left of the middle and `3.2 sin X` below it. These three corrections
//! were fitted to the pictures; nothing says why Excel makes them.
//!
//! **Otherwise** the box is turned by Y about the upright axis and then by
//! X towards the viewer, and seen by an eye whose view is `P / 2` degrees
//! high, `P` being the file's `perspective` (Excel's dialog shows half of
//! it). The eye looks straight ahead, from the place where the box takes
//! 97% of the view one way and is in the middle of it both ways. With `x`,
//! `y`, `z` a corner after turning (`z` towards the eye), `t` the tangent
//! of half the view's height and `a = max(x + z t)`, `a' = max(z t - x)`,
//! the eye is at `(a - a') / 2` across and `(a + a') / 2 / t` before the
//! middle, or as far as the same sum up and down asks for if that is more.
//!
//! **The light** leaves a face 0.4 of its colour, and adds what it lies
//! towards it: 0.24 sideways, 0.357 from above, 0.6 from the front. It
//! comes from the side of the box that is seen, but always from the right
//! with right angle axes. Pies and surfaces are lit from beside the eye.

use super::Face;
use super::look::{self, Stroke, Surface};
use super::{
    Align, AxisOptions, BESIDE, Chart, ChartData, Grouping, LabelPos, LabelSide, MARGIN, Mark,
    PlotKind, SIDE, Span, TickMark, axis_label, axis_scale, axis_title, decor, runs_joined,
    spans_of, steps, steps_along, surface, thin,
};

/// The shape of the columns or bars of a 3-D chart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BarShape {
    #[default]
    Box,
    Cylinder,
    /// To a point at its value.
    Cone,
    /// To a point at the largest value of the chart, cut off at its own.
    ConeToMax,
    Pyramid,
    PyramidToMax,
}

/// How a 3-D chart is turned and seen (Excel's 3-D Rotation), and how its
/// series stand in depth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View3d {
    /// Degrees the chart is tipped towards the viewer, -90 to 90: Excel's
    /// Y Rotation, the file's `rotX`.
    pub tip: f32,
    /// Degrees it is turned about its upright axis, 0 to 360: Excel's X
    /// Rotation, the file's `rotY`.
    pub turn: f32,
    pub right_angle: bool,
    /// The file's `perspective`, 0 to 240, twice what Excel's dialog
    /// shows.
    pub perspective: f32,
    /// The height in percent of the base; `None` lets the plot's shape
    /// decide (Autoscale).
    pub height: Option<f32>,
    /// The depth in percent of the base.
    pub depth: f32,
    /// The room between the series in depth, in percent of a column.
    pub gap_depth: f32,
    pub shape: BarShape,
    /// Columns or bars stand one series behind another.
    pub in_depth: bool,
    /// The names of the series are written along the depth.
    pub names: bool,
}

impl Default for View3d {
    /// What a file that says nothing has.
    fn default() -> Self {
        Self {
            tip: 15.,
            turn: 20.,
            right_angle: false,
            perspective: 30.,
            height: None,
            depth: 100.,
            gap_depth: 150.,
            shape: BarShape::Box,
            in_depth: false,
            names: true,
        }
    }
}

impl View3d {
    /// The view Excel gives a new chart of `kind`.
    pub fn of(kind: &PlotKind) -> Self {
        match kind {
            PlotKind::Pie { .. } => Self {
                tip: 30.,
                turn: 0.,
                ..Self::default()
            },
            PlotKind::Bar { .. } => Self {
                right_angle: true,
                ..Self::default()
            },
            _ => Self::default(),
        }
    }

    /// The view held to what Excel takes.
    pub fn held(mut self) -> Self {
        let num = |v: f32, d: f32| if v.is_finite() { v } else { d };
        self.tip = num(self.tip, 15.).clamp(-90., 90.);
        self.turn = num(self.turn, 20.).rem_euclid(360.);
        self.perspective = num(self.perspective, 30.).clamp(0., 240.);
        self.height = self.height.map(|h| num(h, 100.).clamp(5., 500.));
        self.depth = num(self.depth, 100.).clamp(20., 2000.);
        self.gap_depth = num(self.gap_depth, 150.).clamp(0., 500.);
        self
    }
}

type P3 = [f32; 3];
type Area = (f32, f32, f32, f32);

fn dot(a: P3, b: P3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn minus(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn unit(a: P3) -> P3 {
    let len = dot(a, a).sqrt().max(1e-9);
    a.map(|v| v / len)
}

/// Which way the flat shape `points` faces: towards who sees them run
/// against the clock.
fn facing(points: &[P3]) -> P3 {
    // Of all its corners, for some of them may be in one place.
    let mut sum = [0.; 3];
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        sum[0] += (a[1] - b[1]) * (a[2] + b[2]);
        sum[1] += (a[2] - b[2]) * (a[0] + b[0]);
        sum[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    unit(sum)
}

fn middle(points: &[P3]) -> P3 {
    let n = points.len().max(1) as f32;
    let sum = points.iter().fold([0.; 3], |s, p| add(s, *p));
    sum.map(|v| v / n)
}

/// `p` turned by `turn` about the upright axis and then tipped by `tip`.
fn turned(p: P3, turn: f32, tip: f32) -> P3 {
    let (sy, cy) = turn.to_radians().sin_cos();
    let (sx, cx) = tip.to_radians().sin_cos();
    let (x, z) = (p[0] * cy - p[2] * sy, p[0] * sy + p[2] * cy);
    [x, p[1] * cx - z * sx, p[1] * sx + z * cx]
}

/// [`turned`] undone.
fn turned_back(p: P3, turn: f32, tip: f32) -> P3 {
    let (sy, cy) = turn.to_radians().sin_cos();
    let (sx, cx) = tip.to_radians().sin_cos();
    let (y, z) = (p[1] * cx + p[2] * sx, p[2] * cx - p[1] * sx);
    [p[0] * cy + z * sy, y, z * cy - p[0] * sy]
}

/// How points in the box come to lie on the chart.
#[derive(Debug, Clone, Copy)]
struct Eye {
    turn: f32,
    tip: f32,
    right_angle: bool,
    /// The middle of the picture, and what lies there.
    centre: (f32, f32),
    aim: (f32, f32),
    /// Pixels to one unit of the box, one unit from the eye.
    scale: f32,
    /// How far the eye is from the middle of the box.
    away: f32,
}

/// The room left about a chart with right angle axes, both sides
/// together.
const ROUND: f32 = 5.3;

/// How much narrower than it should be Excel draws a chart with right
/// angle axes.
const NARROW: f32 = 0.996;

impl Eye {
    /// The eye that sees all of `points`, as large as `area` holds.
    fn new(view: &View3d, points: &[P3], (l, t, r, b): Area) -> Self {
        let centre = ((l + r) / 2., (t + b) / 2.);
        let (w, h) = ((r - l).max(1.), (b - t).max(1.));
        let mut eye = Self {
            turn: view.turn,
            tip: view.tip,
            right_angle: view.right_angle,
            centre,
            aim: (0., 0.),
            scale: 1.,
            away: 1.,
        };
        let most = |f: &dyn Fn(P3) -> f32| points.iter().map(|p| f(*p)).fold(f32::MIN, f32::max);
        if view.right_angle {
            let (wide, high) = (
                most(&|p| eye.flat(p).0) + most(&|p| -eye.flat(p).0),
                most(&|p| eye.flat(p).1) + most(&|p| -eye.flat(p).1),
            );
            // A little towards where the front face is drawn from the back.
            let (across, down) = (view.turn.to_radians().sin(), view.tip.to_radians().sin());
            eye.centre.0 -= 2.7 * across;
            eye.centre.1 += 0.4 + 3.2 * down;
            eye.scale = ((w - ROUND).max(1.) / wide).min((h - ROUND).max(1.) / high);
            eye.aim = (
                (most(&|p| eye.flat(p).0) - most(&|p| -eye.flat(p).0)) / 2.,
                (most(&|p| eye.flat(p).1) - most(&|p| -eye.flat(p).1)) / 2.,
            );
            return eye;
        }
        // None at all is a very long way off.
        let up = (view.perspective.max(0.2) / 4.).to_radians().tan();
        eye.scale = h / 2. / up;
        let up = up * 0.97;
        let across = up * w / h;
        let seen = |p: P3| turned(p, view.turn, view.tip);
        let sides = |k: usize, t: f32| {
            (
                most(&|p| seen(p)[k] + seen(p)[2] * t),
                most(&|p| seen(p)[2] * t - seen(p)[k]),
            )
        };
        let (a, b) = (sides(0, across), sides(1, up));
        eye.aim = ((a.0 - a.1) / 2., (b.0 - b.1) / 2.);
        eye.away = ((a.0 + a.1) / 2. / across).max((b.0 + b.1) / 2. / up);
        eye
    }

    /// Where right angle axes put a point.
    fn flat(&self, p: P3) -> (f32, f32) {
        let (across, down) = (self.turn.to_radians().sin(), self.tip.to_radians().sin());
        (NARROW * (p[0] - p[2] * across), p[1] - p[2] * down)
    }

    fn place(&self, p: P3) -> (f32, f32) {
        let ((x, y), k) = if self.right_angle {
            (self.flat(p), self.scale)
        } else {
            let q = turned(p, self.turn, self.tip);
            ((q[0], q[1]), self.scale / (self.away - q[2]).max(1e-3))
        };
        (
            self.centre.0 + (x - self.aim.0) * k,
            self.centre.1 - (y - self.aim.1) * k,
        )
    }

    /// The way from `p` to the eye.
    fn towards(&self, p: P3) -> P3 {
        if self.right_angle {
            let (across, down) = (self.turn.to_radians().sin(), self.tip.to_radians().sin());
            return [across, down, 1.];
        }
        let at = turned_back([self.aim.0, self.aim.1, self.away], self.turn, self.tip);
        minus(at, p)
    }

    /// How far `p` is from the eye along each side of the box: what stands
    /// in rows along them is drawn with the larger of these first.
    fn far(&self, p: P3) -> P3 {
        let to = self.towards(p);
        if self.right_angle {
            return [-to[0] * p[0], -to[1] * p[1], -p[2]];
        }
        to.map(f32::abs)
    }

    fn sees(&self, points: &[P3]) -> bool {
        dot(facing(points), self.towards(middle(points))) > 0.
    }
}

/// Where the light comes from.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Light {
    /// In the box: how much from the right, from above and from the front.
    Box(P3),
    /// Beside the eye, turned as this.
    Eye { from: P3, turn: f32, tip: f32 },
}

impl Light {
    fn on_box(view: &View3d) -> Self {
        let sign = |v: f32| if v >= 0. { 1. } else { -1. };
        let (sin, cos) = view.turn.to_radians().sin_cos();
        let (x, z) = match view.right_angle {
            true => (1., 1.),
            false => (sign(sin), sign(cos)),
        };
        Self::Box([0.24 * x, 0.357, 0.6 * z])
    }

    /// The light of a surface (`side` 1), or of a pie (-1).
    fn by_eye(view: &View3d, side: f32) -> Self {
        Self::Eye {
            from: [0.431 * side, 0.42, 0.445],
            turn: view.turn,
            tip: view.tip,
        }
    }

    /// The share of its colour a face looking along `normal` has.
    fn share(self, normal: P3) -> f32 {
        let lit = match self {
            Self::Box(from) => dot(normal, from),
            Self::Eye { from, turn, tip } => dot(turned(normal, turn, tip), from),
        };
        (0.4 + lit.max(0.)).min(1.05)
    }

    fn on(self, color: u32, normal: P3) -> u32 {
        dimmed(color, self.share(normal))
    }
}

/// `color` with `share` of its light.
fn dimmed(color: u32, share: f32) -> u32 {
    let channel = |shift: u32| {
        let c = ((color >> shift) & 0xff) as f32 * share;
        (c.round().clamp(0., 255.) as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

/// What the faces of a chart are drawn with.
struct Scene<'a> {
    eye: Eye,
    light: Light,
    ground: u32,
    marks: &'a mut Vec<Mark>,
}

impl Scene<'_> {
    /// Draws a face in a colour already lit. `closed` draws its edge with
    /// it, for no seam to show between it and the next.
    fn fill(&mut self, points: &[P3], color: u32, closed: bool) {
        let mut points: Vec<(f32, f32)> = points.iter().map(|p| self.eye.place(*p)).collect();
        self.marks.push(Mark::Polygon {
            points: points.clone(),
            fill: color,
        });
        if closed {
            points.push(points[0]);
            self.marks.push(Mark::Line {
                points,
                color,
                width: 0.75,
            });
        }
    }

    fn line(&mut self, points: &[P3], stroke: &Stroke) {
        let points: Vec<(f32, f32)> = points.iter().map(|p| self.eye.place(*p)).collect();
        look::stroke(&points, stroke, self.ground, self.marks);
    }

    /// Draws a face, lit, if the eye sees its outer side.
    fn face(&mut self, points: &[P3], body: &Body, closed: bool) {
        if !self.eye.sees(points) {
            return;
        }
        if let Some(color) = body.color {
            let color = self.light.on(color, facing(points));
            self.fill(points, color, closed);
        }
        if let Some(line) = body.line.filter(|_| !closed) {
            let mut round = points.to_vec();
            round.push(points[0]);
            self.line(&round, &line);
        }
    }
}

/// The colour of a body and the line along its edges.
#[derive(Debug, Clone, Copy)]
struct Body {
    color: Option<u32>,
    line: Option<Stroke>,
}

impl Body {
    fn new(surface: &Surface, ground: u32) -> Self {
        Self {
            color: surface.fill.color(ground),
            line: surface.line,
        }
    }
}

/// A column or bar: how it lies in the box and how it narrows.
#[derive(Debug, Clone, Copy)]
struct Column {
    /// Its middle and half its size across the values: along the
    /// categories, then in depth.
    at: (f32, f32),
    half: (f32, f32),
    /// Where it starts and ends along the values.
    ends: (f32, f32),
    /// Its size at each end, as a share of the whole.
    sizes: (f32, f32),
    /// The sides a round one is drawn with.
    round: Option<usize>,
    /// It lies along the width rather than up.
    lying: bool,
}

/// The sides a cylinder is drawn with, and one of very many.
const ROUNDED: usize = 32;
const ROUNDED_OF_MANY: usize = 8;

impl Column {
    fn point(&self, (u, w): (f32, f32), end: bool) -> P3 {
        let (v, size) = match end {
            true => (self.ends.1, self.sizes.1),
            false => (self.ends.0, self.sizes.0),
        };
        let along = self.at.0 + u * self.half.0 * size;
        let z = self.at.1 + w * self.half.1 * size;
        match self.lying {
            true => [v, along, z],
            false => [along, v, z],
        }
    }

    /// Its middle, by which the columns are put in order.
    fn middle(&self) -> P3 {
        let v = (self.ends.0 + self.ends.1) / 2.;
        match self.lying {
            true => [v, self.at.0, self.at.1],
            false => [self.at.0, v, self.at.1],
        }
    }

    /// Its faces, each running against the clock seen from outside, with
    /// whether it is one of many on a round side.
    fn faces(&self) -> Vec<(Vec<P3>, bool)> {
        let round: Vec<(f32, f32)> = if let Some(sides) = self.round {
            (0..sides)
                .map(|i| {
                    let (sin, cos) = (i as f32 / sides as f32 * std::f32::consts::TAU).sin_cos();
                    (cos, sin)
                })
                .collect()
        } else {
            vec![(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)]
        };
        let n = round.len();
        // Which way they run depends on which end is further along, and a
        // bar that lies is the mirror image of a column.
        let flipped = (self.ends.1 < self.ends.0) != self.lying;
        let mut out = Vec::with_capacity(n + 2);
        let mut push = |mut points: Vec<P3>, side: bool| {
            if flipped {
                points.reverse();
            }
            out.push((points, side && self.round.is_some()));
        };
        for i in 0..n {
            let (a, b) = (round[i], round[(i + 1) % n]);
            push(
                vec![
                    self.point(b, false),
                    self.point(a, false),
                    self.point(a, true),
                    self.point(b, true),
                ],
                true,
            );
        }
        if self.sizes.0 > 0. {
            push(round.iter().map(|p| self.point(*p, false)).collect(), false);
        }
        if self.sizes.1 > 0. {
            push(
                round.iter().rev().map(|p| self.point(*p, true)).collect(),
                false,
            );
        }
        out
    }
}

/// How deep and how high the box of a chart is before its height follows
/// the plot's shape, for a width of 1.
fn proportions(kind: &PlotKind, view: &View3d, count: usize, series: usize) -> (f32, f32) {
    let (n, m) = (count.max(1) as f32, series.max(1) as f32);
    let deep = 1. + view.gap_depth / 100.;
    let (depth, height) = match kind {
        _ if in_depth(kind, view) => {
            // Areas and surfaces begin and end at a category.
            let along = match kind {
                PlotKind::Area { .. } | PlotKind::Surface { .. } => count.saturating_sub(1),
                _ => count,
            };
            (m / n, ((along + series) / 2).max(1) as f32 / n)
        }
        PlotKind::Bar { grouping, gap, .. } => {
            let across = if *grouping == Grouping::Standard {
                m
            } else {
                1.
            };
            (deep / (n * (across + gap)), 1.)
        }
        _ => (deep / 2.5 / n, (n - 1.).max(1.) / n),
    };
    (depth * view.depth / 100., height)
}

impl Chart {
    /// Whether the series stand one behind another, along an axis of
    /// their own.
    pub fn has_series_axis(&self) -> bool {
        let first = self.plots.first();
        match (&self.view, first) {
            (Some(view), Some(p)) => {
                !matches!(p.kind, PlotKind::Pie { .. }) && in_depth(&p.kind, view)
            }
            _ => false,
        }
    }
}

/// Whether the series stand one behind another.
fn in_depth(kind: &PlotKind, view: &View3d) -> bool {
    match kind {
        PlotKind::Bar { .. } => view.in_depth,
        PlotKind::Area { grouping } => *grouping == Grouping::Standard,
        _ => true,
    }
}

/// The most steps a value axis `length` pixels long in the picture has.
fn steps_seen(length: f32) -> u32 {
    (((length - 30.) / 13.6).max(1.) as u32).clamp(1, 10)
}

/// The steepest an edge is with labels under it rather than beside it.
const STEEP: f32 = 0.7;

/// An edge of the box with labels along it.
#[derive(Debug, Clone, Copy)]
struct Edge {
    from: P3,
    to: P3,
}

impl Edge {
    fn at(&self, share: f32) -> P3 {
        [0, 1, 2].map(|k| self.from[k] + (self.to[k] - self.from[k]) * share)
    }

    fn slope(&self, eye: &Eye) -> f32 {
        let (a, b) = (eye.place(self.from), eye.place(self.to));
        (b.1 - a.1).abs() / (b.0 - a.0).abs().max(1e-3)
    }

    fn length(&self, eye: &Eye) -> f32 {
        let (a, b) = (eye.place(self.from), eye.place(self.to));
        (b.0 - a.0).hypot(b.1 - a.1)
    }

    /// Whether it is on the right of the picture.
    fn right(&self, eye: &Eye) -> bool {
        eye.place(self.at(0.5)).0 > eye.place([0.; 3]).0
    }
}

/// The box of a chart with axes, turned.
struct Frame {
    size: P3,
    eye: Eye,
    /// 1 with the side wall at the left end of the width, -1 at the right.
    side: f32,
    /// 1 with the back wall behind the last series, -1 with it before the
    /// first, for a chart seen from behind.
    back: f32,
}

impl Frame {
    fn new(kind: &PlotKind, view: &View3d, (count, series): (usize, usize), area: Area) -> Self {
        let (w, h) = ((area.2 - area.0).max(1.), (area.3 - area.1).max(1.));
        let (depth, height) = proportions(kind, view, count, series);
        let height = height * view.height.map_or(h / w, |p| p / 100.);
        // Bars stand along the height, and their depth goes by it.
        let long = match kind {
            PlotKind::Bar {
                horizontal: true, ..
            } => height,
            _ => 1.,
        };
        let size = [1., height, (depth * long).max(0.001)];
        let corners: Vec<P3> = (0..8)
            .map(|i| [0, 1, 2].map(|k| size[k] / 2. * if i >> k & 1 == 0 { 1. } else { -1. }))
            .collect();
        let sign = |v: f32| if v >= -1e-4 { 1. } else { -1. };
        let (sin, cos) = view.turn.to_radians().sin_cos();
        Self {
            size,
            eye: Eye::new(view, &corners, area),
            side: sign(sin),
            back: if view.right_angle { 1. } else { sign(cos) },
        }
    }

    /// A point of the box by shares of its width, height and depth, the
    /// last from the front.
    fn point(&self, x: f32, y: f32, z: f32) -> P3 {
        [
            (x - 0.5) * self.size[0],
            (y - 0.5) * self.size[1],
            (0.5 - z) * self.size[2],
        ]
    }

    /// The share of the depth the back wall is at.
    fn behind(&self) -> f32 {
        if self.back > 0. { 1. } else { 0. }
    }

    /// The share of the width the side wall is at.
    fn beside(&self) -> f32 {
        if self.side > 0. { 0. } else { 1. }
    }

    /// The near edge of the floor along the width.
    fn foot(&self, height: f32) -> Edge {
        let z = 1. - self.behind();
        Edge {
            from: self.point(0., height, z),
            to: self.point(1., height, z),
        }
    }

    /// The upright edge at the start of the width that has nothing behind
    /// it.
    fn upright(&self) -> Edge {
        let z = if self.side > 0. {
            1. - self.behind()
        } else {
            self.behind()
        };
        Edge {
            from: self.point(0., 0., z),
            to: self.point(0., 1., z),
        }
    }

    /// The edge of the floor in depth, away from the side wall.
    fn deep(&self) -> Edge {
        let x = 1. - self.beside();
        Edge {
            from: self.point(x, 0., 0.),
            to: self.point(x, 0., 1.),
        }
    }
}

/// A 3-D surface with the steps of its value axis settled, for its legend
/// names the bands between them: as many as the axis has room for in a
/// chart `w` by `h`. `None` for any other chart, and for one whose file
/// says how far apart they are.
pub(super) fn settled(chart: &Chart, data: &ChartData, (w, h): (f32, f32)) -> Option<Chart> {
    let view = chart.view?.held();
    let kind = &chart.plots[0].kind;
    if !matches!(kind, PlotKind::Surface { .. }) || chart.value_axis.major_unit.is_some() {
        return None;
    }
    let series = &data.plots[0];
    let count = series.iter().map(|s| s.values.len()).max().unwrap_or(0);
    let shown = |shown: bool, room: f32| if shown { room } else { 0. };
    let title = data.title.is_some() || chart.named_by_series();
    let level = matches!(chart.legend, Some(super::LegendPos::Bottom));
    let area = (
        MARGIN + shown(!chart.value_axis.deleted, 17.),
        MARGIN + shown(title && !chart.title_overlay, 34.7),
        w - MARGIN,
        h - MARGIN - shown(level, 24.) - shown(!chart.category_axis.deleted, 16.),
    );
    let frame = Frame::new(kind, &view, (count, series.len()), area);
    let most = steps_seen(frame.upright().length(&frame.eye));
    let mut chart = chart.clone();
    chart.value_axis.major_unit = Some(surface::scale_in(&chart, data, most).2);
    Some(chart)
}

/// Draws a chart that has a view ([`Chart::view`]) in a box of the chart.
pub(super) fn draw(
    chart: &Chart,
    data: &ChartData,
    (l, t, r, b): Area,
    measure: &dyn Fn(&str, f32, Face) -> f32,
    marks: &mut Vec<Mark>,
) {
    let Some(view) = chart.view.map(View3d::held) else {
        return;
    };
    // As far from every side of the chart.
    let off = 0.7;
    let area = (l + MARGIN - SIDE - off, t - off, r + off, b);
    if matches!(chart.plots[0].kind, PlotKind::Pie { .. }) {
        pie(chart, data, &view, area, measure, marks);
    } else {
        with_axes(chart, data, &view, area, measure, marks);
    }
}

/// A distance as a whole number of the steps two columns are told apart
/// by.
fn steps_of(far: f32) -> i64 {
    if far.is_nan() {
        return 0;
    }
    (f64::from(far) * 1e5).round() as i64
}

/// Every how many of `texts` are written so that none meets the next.
fn every(room: f32, apart: f32) -> usize {
    ((room / apart.max(0.01)).ceil() as usize).clamp(1, 1 << 20)
}

/// The most categories drawn: a chart is not wider than so many it can
/// show apart.
const MOST: usize = 400;

fn with_axes(
    chart: &Chart,
    data: &ChartData,
    view: &View3d,
    (mut l, t, r, mut b): Area,
    measure: &dyn Fn(&str, f32, Face) -> f32,
    marks: &mut Vec<Mark>,
) {
    let (plot, series) = (&chart.plots[0], &data.plots[0]);
    let kind = &plot.kind;
    let surface = matches!(kind, PlotKind::Surface { .. });
    let lying = matches!(
        kind,
        PlotKind::Bar {
            horizontal: true,
            ..
        }
    );
    let empty = Vec::new();
    let categories = series
        .iter()
        .map(|s| &s.categories)
        .max_by_key(|c| c.len())
        .unwrap_or(&empty);
    let count = series
        .iter()
        .map(|s| s.values.len())
        .max()
        .unwrap_or(0)
        .max(categories.len());
    if count == 0 || (surface && (count < 2 || series.len() < 2)) {
        return;
    }
    let deep = in_depth(kind, view);
    let grouping = kind.grouping();
    let percent = grouping == Grouping::PercentStacked;
    let mut spans = spans_of(chart, plot, series, count);
    // Areas and surfaces reach from the first category to the last.
    let edges = count > 1 && (surface || matches!(kind, PlotKind::Area { .. }));

    let (lo, hi) = spans
        .iter()
        .flatten()
        .flatten()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), s| {
            (lo.min(s.1), hi.max(s.1))
        });
    let axis = &chart.value_axis;
    // On a logarithmic axis they are powers from here on; what is not above
    // zero has no place, and a pile of bars stands on the end of the axis.
    let log = super::log_base(axis).filter(|_| !surface);
    let (mut lo, hi) = (lo, hi);
    if let Some(base) = log {
        let above = spans.iter().flatten().flatten().map(|s| s.1);
        lo = above.filter(|v| *v > 0.).fold(f64::INFINITY, f64::min);
        let piled = matches!(kind, PlotKind::Bar { .. }) && grouping != Grouping::Standard;
        for span in spans.iter_mut().flatten() {
            *span = span.filter(|s| s.1 > 0.).map(|(from, to)| {
                let from = match from > 0. {
                    true => from.log(base),
                    false if piled => f64::MIN,
                    false => 0.,
                };
                (from, to.log(base))
            });
        }
    }
    let scale_for = |length: f32| {
        if surface {
            return surface::scale_in(chart, data, steps_seen(length));
        }
        let most = if lying {
            steps_along(length)
        } else {
            steps_seen(length)
        };
        match log {
            Some(base) => super::log_scale(lo, hi, axis, base, length),
            None => axis_scale(lo, hi, axis, 0., most),
        }
    };
    let share = crate::NumberFormat::new(super::SHARE);
    let label = |scale: (f64, f64, f64), v: f64| {
        let (v, step) = match log {
            Some(base) => (base.powf(v), base.powf(v)),
            None => (v, scale.2),
        };
        let format = match percent {
            true => Some(&share),
            false => data.value_format.as_ref(),
        };
        axis_label(axis, format, step, v)
    };

    // The titles of the axes: beside the plot and under it.
    let looks = &chart.look().axes;
    let mut titles = Vec::new();
    let (upright, level) = if lying { (0, 1) } else { (1, 0) };
    if let Some(title) = axis_title(chart, data, upright) {
        let look = &looks[upright].title;
        let turn = look.turn.unwrap_or(-90.);
        let flat = (look.width(&title, measure), look.size * 1.22);
        let wide = look::Lettering::turned_box(flat, turn).0 + 4.;
        titles.push((title, upright, l + wide / 2., turn));
        l += wide + SIDE;
    }
    if let Some(title) = axis_title(chart, data, level) {
        let look = &looks[level].title;
        titles.push((title, level, b - look.line() / 2., 0.));
        b -= look.size * 1.24 + 12.;
    }
    let shown = |axis: &AxisOptions| !axis.deleted && axis.labels != LabelSide::None;
    let (upright_shown, level_shown) = match lying {
        true => (shown(&chart.category_axis), shown(axis)),
        false => (shown(axis), shown(&chart.category_axis)),
    };
    // Under the floor nothing is seen of what is along it.
    let above = view.tip >= 0.;
    let named_rows = deep && view.names;
    let names_shown = named_rows && above;
    let names: Vec<&String> = series.iter().map(|s| &s.name).collect();

    // The labels take their room by where they are, which is known once
    // the box has its place: again with the room taken.
    // The categories cross the values at zero, or as near as there is.
    let share_of = |(v0, v1, _): (f64, f64, f64), v: f64| {
        let share = (((v - v0) / (v1 - v0)) as f32).clamp(0., 1.);
        if axis.reversed { 1. - share } else { share }
    };
    let crossed = |scale: (f64, f64, f64)| {
        if lying {
            return 0.;
        }
        share_of(
            scale,
            0f64.clamp(scale.0.min(scale.1), scale.0.max(scale.1)),
        )
    };
    let place = |area: Area| Frame::new(kind, view, (count, series.len()), area);
    let value_edge = |frame: &Frame| match lying {
        true => frame.foot(0.),
        false => frame.upright(),
    };
    let mut frame = place((l, t, r, b));
    for _ in 0..2 {
        let scale = scale_for(value_edge(&frame).length(&frame.eye));
        let texts: Vec<String> = steps(scale).into_iter().map(|v| label(scale, v)).collect();
        let wide = |n: usize| {
            if n == 1 {
                looks[1].text.widest(&texts, measure)
            } else {
                looks[0].text.widest(categories, measure)
            }
        };
        let (mut left, mut right, mut under) = (0f32, 0f32, 0f32);
        let most = (r - l) * 0.35;
        if upright_shown && !frame.upright().right(&frame.eye) {
            left = left.max((wide(upright) + 5.1).min(most));
        }
        let line = |n: usize| looks[n].text.line() * 1.04;
        let mut along = |edge: Edge, wide: f32, line: f32| {
            if edge.slope(&frame.eye) <= STEEP {
                under = under.max(line);
            } else if edge.right(&frame.eye) {
                right = right.max((wide + 5.1).min(most));
            } else {
                left = left.max((wide + 5.1).min(most));
            }
        };
        if level_shown {
            // Less where the axis crosses the values above the floor.
            let edge = frame.foot(0.);
            let (_, floor) = frame.eye.place(edge.from);
            let (_, up) = frame.eye.place(frame.foot(crossed(scale)).from);
            along(edge, wide(level), (line(level) - (floor - up)).max(0.));
        }
        if named_rows {
            along(
                frame.deep(),
                looks[0].text.widest(names.iter().copied(), measure),
                line(0),
            );
        }
        if (edges || lying) && level_shown {
            // Half of the last label is past the end of the axis.
            let last = if lying {
                texts.last()
            } else {
                categories.last()
            };
            let half = last.map_or(0., |c| looks[level].text.width(c, measure) / 2.);
            let last = (half - MARGIN).clamp(6.2, most.max(6.2));
            right = right.max(last);
        }
        let area = (l + left, t, r - right, b - under);
        if area.2 - area.0 < 8. || area.3 - area.1 < 8. {
            return;
        }
        frame = place(area);
    }
    let scale = scale_for(value_edge(&frame).length(&frame.eye));
    let (v0, v1, _) = scale;
    let up = |v: f64| share_of(scale, v);
    let along = |share: f32| {
        if chart.category_axis.reversed {
            1. - share
        } else {
            share
        }
    };
    let ticks = steps(scale);

    let ground = chart.ground();
    let outside = chart.look().area.fill.color(0xFFFFFF).unwrap_or(0xFFFFFF);
    let room = (l, t, r - l, b - t);
    look::paint_rect(room, &chart.look().plot, outside, marks);
    for (title, n, at, turn) in &titles {
        let look = &looks[*n].title;
        if *n == upright {
            marks.push(look.about(*at, (t + b) / 2., title, *turn));
        } else {
            marks.push(look.about((l + r) / 2., *at, title, 0.));
        }
    }
    let mut scene = Scene {
        eye: frame.eye,
        light: if surface {
            Light::by_eye(view, 1.)
        } else {
            Light::on_box(view)
        },
        ground,
        marks,
    };

    // The walls, with the gridlines on them.
    let (side, back) = (frame.beside(), frame.behind());
    let wall = |k: usize| -> [P3; 4] {
        let corners = [(0., 0.), (1., 0.), (1., 1.), (0., 1.)];
        corners.map(|(u, v)| match k {
            0 => frame.point(u, 0., v),
            1 => frame.point(side, v, u),
            _ => frame.point(u, v, back),
        })
    };
    let inward: [P3; 3] = [[0., 1., 0.], [frame.side, 0., 0.], [0., 0., frame.back]];
    // The floor of a bar chart is where its bars start.
    let painted = if lying { [1, 0, 2] } else { [0, 1, 2] };
    let seen = |k: usize| k != 0 || above;
    for k in (0..3).filter(|k| seen(*k)) {
        let look = &chart.look().walls[painted[k]];
        let points = wall(k);
        if let Some(color) = look.fill.color(ground) {
            let color = scene.light.on(color, inward[k]);
            scene.fill(&points, color, false);
        }
        if let Some(line) = &look.line {
            let mut round = points.to_vec();
            round.push(points[0]);
            scene.line(&round, line);
        }
    }
    // A line round the walls at a share of the values or the categories.
    let rule = |scene: &mut Scene, share: f32, upright: bool, line: &Stroke| {
        if upright {
            let points = [
                frame.point(side, share, 1. - back),
                frame.point(side, share, back),
                frame.point(1. - side, share, back),
            ];
            scene.line(&points, line);
        } else {
            let points = [
                frame.point(share, 0., 1. - back),
                frame.point(share, 0., back),
                frame.point(share, 1., back),
            ];
            scene.line(&points[usize::from(!above)..], line);
        }
    };
    if axis.minor_gridlines {
        for v in super::minor_steps_of(scale, axis) {
            rule(&mut scene, up(v), !lying, &looks[1].minor_gridlines);
        }
    }
    if axis.gridlines {
        for v in &ticks {
            rule(&mut scene, up(*v), !lying, &looks[1].gridlines);
        }
    }
    let slots = if edges { count - 1 } else { count };
    if chart.category_axis.gridlines {
        for i in (0..=slots).step_by(every(3., frame.foot(0.).length(&frame.eye) / slots as f32)) {
            let share = i as f32 / slots as f32;
            rule(&mut scene, share, lying, &looks[0].gridlines);
        }
    }

    let foot = frame.foot(crossed(scale));
    let standing = frame.upright();
    let rows = frame.deep();
    let tick = |options: &AxisOptions| {
        matches!(options.ticks, Some(TickMark::Outside | TickMark::Cross)).then_some(4.)
    };
    let mark = |scene: &mut Scene, p: P3, to: (f32, f32), line: &Stroke| {
        let (x, y) = scene.eye.place(p);
        let points = [(x, y), (x + to.0, y + to.1)];
        look::stroke(&points, line, scene.ground, scene.marks);
    };
    for (edge, n, options) in [
        (standing, upright, chart.axes()[upright]),
        (foot, level, chart.axes()[level]),
        (rows, 0, chart.axes()[0]),
    ] {
        let is_rows = edge.from == rows.from && edge.to == rows.to;
        if options.deleted || (is_rows && !names_shown) || (!above && edge.from == foot.from) {
            continue;
        }
        let Some(line) = looks[n].line else { continue };
        scene.line(&[edge.from, edge.to], &line);
        let Some(long) = tick(options) else { continue };
        let steep = edge.slope(&frame.eye) > STEEP;
        let right = if edge.right(&frame.eye) { 1. } else { -1. };
        let to = if steep {
            (long * right, 0.)
        } else {
            (0., long)
        };
        let shares: Vec<f32> = if is_rows {
            let n = if surface {
                series.len() - 1
            } else {
                series.len()
            };
            (0..=n).map(|i| i as f32 / n as f32).collect()
        } else if n == 1 {
            ticks.iter().map(|v| up(*v)).collect()
        } else {
            let step = every(3., edge.length(&frame.eye) / slots as f32);
            (0..=slots)
                .step_by(step)
                .map(|i| i as f32 / slots as f32)
                .collect()
        };
        for share in shares {
            mark(&mut scene, edge.at(share), to, &line);
        }
    }

    // What stands in the box.
    let mut placed = Vec::new();
    let step = count.div_ceil(MOST);
    match kind {
        PlotKind::Surface { wireframe } => {
            sheet(
                chart, data, &frame, &ticks, &up, &along, *wireframe, &mut scene,
            );
        }
        PlotKind::Bar { gap, .. } => {
            let mut columns = Vec::new();
            let beside = grouping == Grouping::Standard && !deep;
            let m = if beside { series.len() } else { 1 };
            let slot = 1. / count as f32;
            let wide = slot / (m as f32 + gap);
            let depth = 1. / (1. + view.gap_depth / 100.);
            let row = if deep { 1. / series.len() as f32 } else { 1. };
            let length = if lying { frame.size[1] } else { frame.size[0] };
            let reach = if lying { frame.size[0] } else { frame.size[1] };
            let foremost = if log.is_some() { f64::MIN } else { 0. };
            let top = |i: usize, below: bool| {
                spans
                    .iter()
                    .filter_map(|s| s[i])
                    .map(|s| s.1)
                    .fold(
                        foremost,
                        |a: f64, v| if below { a.min(v) } else { a.max(v) },
                    )
            };
            let whole = (0..count).fold((0f64, foremost), |a, i| {
                (a.0.min(top(i, true)), a.1.max(top(i, false)))
            });
            // Of very many, those with something to see.
            let many = count * series.len() > thin::MANY;
            let long = value_edge(&frame).length(&frame.eye);
            let across = match lying {
                true => frame.upright(),
                false => frame.foot(0.),
            };
            let category = across.length(&frame.eye) / count as f32;
            let drawn = match (many, grouping) {
                (false, _) => spans.clone(),
                (true, Grouping::Standard) => {
                    let strip = match deep {
                        true => frame.deep().length(&frame.eye) * row,
                        false => category * wide / slot,
                    };
                    thin::rows(&spans, strip)
                }
                _ => thin::piles(&spans, category, |v| up(v) * long),
            };
            for (n, spans) in spans.iter().enumerate() {
                for i in (0..count).step_by(step) {
                    let Some(piece) = spans[i] else {
                        continue;
                    };
                    let shown = drawn[n][i];
                    let (from, to) = shown.unwrap_or(piece);
                    let place = if beside { n as f32 } else { 0. };
                    let at = along((i as f32 + 0.5) * slot + wide * (place + 0.5 - m as f32 / 2.));
                    let z = if deep { (n as f32 + 0.5) * row } else { 0.5 };
                    let below = log.is_none() && (to < 0. || from < 0.);
                    // What it comes to a point at.
                    let apex = match view.shape {
                        BarShape::ConeToMax | BarShape::PyramidToMax if below => Some(whole.0),
                        BarShape::ConeToMax | BarShape::PyramidToMax => Some(whole.1),
                        BarShape::Cone | BarShape::Pyramid if grouping == Grouping::Standard => {
                            Some(to)
                        }
                        BarShape::Cone | BarShape::Pyramid => Some(top(i, below)),
                        _ => None,
                    };
                    // From the end of the axis, where that is as low as goes.
                    let foot = if log.is_some() { v0.min(v1) } else { 0. };
                    let size = |v: f64| match apex {
                        Some(a) if a != foot => {
                            ((1. - (v - foot) / (a - foot)) as f32).clamp(0., 1.)
                        }
                        _ => 1.,
                    };
                    let base = from.clamp(v0.min(v1), v0.max(v1));
                    let end = to.clamp(v0.min(v1), v0.max(v1));
                    let column = Column {
                        at: ((at - 0.5) * length, (0.5 - z) * frame.size[2]),
                        half: (wide * length / 2., depth * row * frame.size[2] / 2.),
                        ends: ((up(base) - 0.5) * reach, (up(end) - 0.5) * reach),
                        sizes: (size(base), size(end)),
                        round: matches!(
                            view.shape,
                            BarShape::Cylinder | BarShape::Cone | BarShape::ConeToMax
                        )
                        .then_some(if many {
                            ROUNDED_OF_MANY
                        } else {
                            ROUNDED
                        }),
                        lying,
                    };
                    // The next of a pile of many lies on this one's end.
                    let covered = many
                        && shown.is_some()
                        && grouping != Grouping::Standard
                        && !matches!(view.shape, BarShape::ConeToMax | BarShape::PyramidToMax)
                        && drawn[n + 1..]
                            .iter()
                            .find_map(|s| s[i].filter(|s| (s.1 < s.0) == (to < from)))
                            .is_some_and(|next| next.0 == to);
                    columns.push((column, n, i, shown.map(|_| covered)));
                }
            }
            // Rounding does not make two rows of one: how far each is, in
            // steps too small to see, which keeps the order one that any
            // three columns agree on.
            columns.sort_by_cached_key(|(column, ..)| {
                let far = frame.eye.far(column.middle());
                let step = |k: usize| std::cmp::Reverse(steps_of(far[k]));
                (step(2), step(0), step(1))
            });
            let vary = plot.vary_colors && plot.series.len() == 1;
            for (column, n, i, covered) in columns {
                if let Some(covered) = covered {
                    let body = chart.point_body(plot, &plot.series[n], i, count, vary);
                    let body = Body::new(&body, ground);
                    let mut faces = column.faces();
                    if covered && column.sizes.1 > 0. && body.color.is_some() {
                        faces.pop();
                    }
                    for (points, closed) in faces {
                        scene.face(&points, &body, closed);
                    }
                }
                // A label is where the face before it ends.
                let near = |v: f32| {
                    let near = Column {
                        half: (0., column.half.1),
                        ends: (v, v),
                        sizes: (1., 1.),
                        ..column
                    };
                    frame.eye.place(near.point((0., frame.back), true))
                };
                let (base, end) = (near(column.ends.0), near(column.ends.1));
                placed.push(decor::Placed {
                    plot: 0,
                    series: n,
                    point: i,
                    anchor: if lying {
                        decor::Anchor::Bar {
                            base: base.0,
                            end: end.0,
                            across: end.1,
                        }
                    } else {
                        decor::Anchor::Bar {
                            base: base.1,
                            end: end.1,
                            across: end.0,
                        }
                    },
                });
            }
        }
        _ => {
            let filled = matches!(kind, PlotKind::Area { .. });
            let row = if deep { 1. / series.len() as f32 } else { 1. };
            let thick = row / (1. + view.gap_depth / 100.);
            let mut order: Vec<usize> = (0..spans.len()).collect();
            if deep {
                // The furthest row first.
                let z = |n: usize| frame.point(0.5, 0.5, (n as f32 + 0.5) * row);
                order.sort_by(|a, b| frame.eye.far(z(*b))[2].total_cmp(&frame.eye.far(z(*a))[2]));
            } else if !above {
                order.reverse();
            }
            for n in order {
                let z = if deep { (n as f32 + 0.5) * row } else { 0.5 };
                let depths = (z - thick / 2., z + thick / 2.);
                let color = if filled {
                    Body::new(&chart.body(plot, &plot.series[n]), ground)
                } else {
                    Body {
                        color: Some(chart.drawn_color(plot, &plot.series[n])),
                        line: None,
                    }
                };
                let x = |i: usize| match edges {
                    true => i as f32 / (count - 1) as f32,
                    false => (i as f32 + 0.5) / count as f32,
                };
                let joined = chart.blanks == super::Blanks::Joined && !filled;
                let thin: Vec<Span> = spans[n]
                    .iter()
                    .enumerate()
                    .map(|(i, s)| s.filter(|_| i % step == 0 || i + 1 == count))
                    .collect();
                for run in runs_joined(&thin, joined || step > 1) {
                    let mut line: Vec<Bit> = run
                        .iter()
                        .map(|(i, (from, to))| Bit {
                            x: along(x(*i)),
                            low: up(*from),
                            high: up(*to),
                        })
                        .collect();
                    if chart.category_axis.reversed {
                        line.reverse();
                    }
                    ribbon(&frame, &line, depths, filled, &color, &mut scene);
                    for (i, (from, to)) in &run {
                        let v = if filled { (from + to) / 2. } else { *to };
                        let z = if frame.back > 0. { depths.0 } else { depths.1 };
                        let at = frame.eye.place(frame.point(along(x(*i)), up(v), z));
                        placed.push(decor::Placed {
                            plot: 0,
                            series: n,
                            point: *i,
                            anchor: decor::Anchor::Point {
                                x: at.0,
                                y: at.1,
                                centred: filled,
                            },
                        });
                    }
                }
            }
        }
    }

    // The labels, over all.
    let marks = scene.marks;
    let eye = &frame.eye;
    let write = |edge: Edge, items: &[(f32, &str)], n: usize, marks: &mut Vec<Mark>| {
        let text = &looks[n].text;
        let line = text.line();
        let slope = edge.slope(eye);
        let stands = edge.from == standing.from && edge.to == standing.to;
        let beside = stands || slope > STEEP;
        let widest = items
            .iter()
            .take(200)
            .map(|(_, s)| text.width(s, measure))
            .fold(0., f32::max);
        // One in so many, by how far apart they come to lie.
        let apart = match items {
            [first, .., last] => {
                let (a, b) = (eye.place(edge.at(first.0)), eye.place(edge.at(last.0)));
                let between = (items.len() - 1) as f32;
                if beside {
                    every(line, (a.1 - b.1).abs() / between)
                } else {
                    // Down a slope they clear one another sooner.
                    every(widest + 6., (a.0 - b.0).abs() / between)
                        .min(every(line, (a.1 - b.1).abs() / between))
                }
            }
            _ => 1,
        };
        for (share, item) in items.iter().step_by(apart) {
            if item.is_empty() {
                continue;
            }
            let (x, y) = eye.place(edge.at(*share));
            let half = text.width(item, measure) / 2.;
            if !beside {
                let y = y + 15.4 + half * slope - line / 2.;
                marks.push(text.mark(x, y, item, Align::Center));
                continue;
            }
            let (left, right) = if stands {
                (BESIDE, 13.)
            } else {
                let off = BESIDE + 2.3 / slope.max(0.1);
                (off, off)
            };
            if edge.right(eye) {
                marks.push(text.mark(x + right, y - line / 2., item, Align::Start));
            } else {
                marks.push(text.mark(x - left, y - line / 2., item, Align::End));
            }
        }
    };
    let values: Vec<(f32, String)> = ticks.iter().map(|v| (up(*v), label(scale, *v))).collect();
    let values: Vec<(f32, &str)> = values.iter().map(|(v, s)| (*v, s.as_str())).collect();
    let named: Vec<(f32, &str)> = categories
        .iter()
        .take(count)
        .enumerate()
        .map(|(i, c)| {
            let share = if edges {
                i as f32 / (count - 1) as f32
            } else {
                (i as f32 + 0.5) / count as f32
            };
            (along(share), c.as_str())
        })
        .collect();
    let (on_upright, on_level) = match lying {
        true => (&named, &values),
        false => (&values, &named),
    };
    if upright_shown {
        write(standing, on_upright, upright, marks);
    }
    if level_shown && above {
        write(foot, on_level, level, marks);
    }
    if names_shown {
        let rows_at: Vec<(f32, &str)> = series
            .iter()
            .enumerate()
            .map(|(n, s)| {
                let share = if surface {
                    n as f32 / (series.len() - 1) as f32
                } else {
                    (n as f32 + 0.5) / series.len() as f32
                };
                (share, s.name.as_str())
            })
            .collect();
        write(rows, &rows_at, 0, marks);
    }
    decor::draw_labels(lying, chart, data, &placed, measure, marks);
}

/// A point of a line or an area: how far along it is, where it starts and
/// ends up the values, in shares of the box.
#[derive(Debug, Clone, Copy)]
struct Bit {
    x: f32,
    low: f32,
    high: f32,
}

/// Draws one stretch of a series as a ribbon, or `filled` down to where
/// it starts, between two depths.
fn ribbon(
    frame: &Frame,
    line: &[Bit],
    (near, far): (f32, f32),
    filled: bool,
    body: &Body,
    scene: &mut Scene,
) {
    let Some(color) = body.color else { return };
    // Its upper side between two points, running against the clock seen
    // from above.
    let strip = |a: (f32, f32), b: (f32, f32)| {
        vec![
            frame.point(a.0, a.1, near),
            frame.point(b.0, b.1, near),
            frame.point(b.0, b.1, far),
            frame.point(a.0, a.1, far),
        ]
    };
    let mut pieces: Vec<(usize, Vec<P3>)> = line
        .windows(2)
        .map(|w| strip((w[0].x, w[0].high), (w[1].x, w[1].high)))
        .enumerate()
        .collect();
    let normals: Vec<P3> = pieces.iter().map(|(_, p)| facing(p)).collect();
    pieces.sort_by(|a, b| {
        let far = |p: &[P3]| scene.eye.far(middle(p))[0];
        far(&b.1).total_cmp(&far(&a.1))
    });
    let front = if frame.back > 0. { near } else { far };
    if !filled {
        for (i, points) in &pieces {
            // Both its sides can be seen.
            let normal = if scene.eye.sees(points) {
                normals[*i]
            } else {
                normals[*i].map(|v| -v)
            };
            let lit = scene.light.on(color, normal);
            scene.fill(points, lit, true);
            // The edge of it, for it is as thick as a line.
            let edge = [line[*i], line[i + 1]].map(|p| frame.point(p.x, p.high, front));
            scene.line(&edge, &Stroke::new(color, 1.));
        }
        return;
    }
    // Under it, seen from below.
    for w in line.windows(2) {
        let mut points = strip((w[0].x, w[0].low), (w[1].x, w[1].low));
        points.reverse();
        scene.face(&points, body, true);
    }
    for (i, points) in &pieces {
        if !scene.eye.sees(points) {
            continue;
        }
        // The light runs on over the bends.
        let share = |k: usize| scene.light.share(normals[k]);
        let bend = |k: usize| scene.light.share(unit(add(normals[k], normals[k + 1])));
        let from = if *i > 0 { bend(i - 1) } else { share(*i) };
        let to = if i + 1 < normals.len() {
            bend(*i)
        } else {
            share(*i)
        };
        let lit = dimmed(color, (from + to) / 2.);
        scene.fill(points, lit, true);
    }
    let end = |p: &Bit| {
        vec![
            frame.point(p.x, p.low, near),
            frame.point(p.x, p.low, far),
            frame.point(p.x, p.high, far),
            frame.point(p.x, p.high, near),
        ]
    };
    if let (Some(first), Some(last)) = (line.first(), line.last()) {
        let mut before = end(first);
        before.reverse();
        scene.face(&before, body, false);
        scene.face(&end(last), body, false);
    }
    let mut face: Vec<P3> = line
        .iter()
        .map(|p| frame.point(p.x, p.low, front))
        .collect();
    face.extend(line.iter().rev().map(|p| frame.point(p.x, p.high, front)));
    let lit = scene.light.on(color, [0., 0., frame.back]);
    scene.fill(&face, lit, false);
    if let Some(edge) = &body.line {
        face.push(face[0]);
        scene.line(&face, edge);
    }
}

fn add(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// The most cells of a surface drawn across.
const CELLS: usize = 200;

/// Draws a surface: a sheet over the points, coloured in bands between the
/// value axis' steps, or as lines.
#[allow(clippy::too_many_arguments)]
fn sheet(
    chart: &Chart,
    data: &ChartData,
    frame: &Frame,
    ticks: &[f64],
    up: &dyn Fn(f64) -> f32,
    along: &dyn Fn(f32) -> f32,
    wireframe: bool,
    scene: &mut Scene,
) {
    let series = &data.plots[0];
    let count = series.iter().map(|s| s.values.len()).max().unwrap_or(0);
    let bands = ticks.len() - 1;
    let color = |k: usize| surface::band_color(chart, k.min(bands - 1), bands);
    let levels: Vec<f32> = ticks.iter().map(|v| up(*v)).collect();
    let height = |share: f32| frame.point(0., share, 0.)[1];
    let point = |i: usize, n: usize| -> P3 {
        let v = series[n].values.get(i).copied().flatten().unwrap_or(0.);
        frame.point(
            along(i as f32 / (count - 1) as f32),
            up(v),
            n as f32 / (series.len() - 1) as f32,
        )
    };
    let mut across: Vec<usize> = (0..count).step_by(count.div_ceil(CELLS).max(1)).collect();
    if across.last() != Some(&(count - 1)) {
        across.push(count - 1);
    }
    let mut triangles: Vec<[P3; 3]> = Vec::new();
    for n in 1..series.len() {
        for pair in across.windows(2) {
            let (low, high) = (point(pair[0], n - 1), point(pair[1], n - 1));
            let (top, far) = (point(pair[0], n), point(pair[1], n));
            // Folded along the higher diagonal, as the contour is.
            if low[1] + far[1] > high[1] + top[1] {
                triangles.extend([[low, high, far], [low, far, top]]);
            } else {
                triangles.extend([[low, high, top], [high, far, top]]);
            }
        }
    }
    // The furthest first, by where they stand on the floor.
    let far = |t: &[P3; 3]| {
        let mut m = middle(t);
        m[1] = 0.;
        let to = scene.eye.towards(m);
        if scene.eye.right_angle {
            -dot(to, m)
        } else {
            to[0].hypot(to[2])
        }
    };
    triangles.sort_by(|a, b| far(b).total_cmp(&far(a)));
    // The part of a shape above a height.
    let above = |points: &[P3], from: f32, over: bool| -> Vec<P3> {
        let mut out = Vec::new();
        let inside = |p: P3| (p[1] >= from) == over;
        for (i, a) in points.iter().enumerate() {
            let b = points[(i + 1) % points.len()];
            if inside(*a) {
                out.push(*a);
            }
            if inside(*a) != inside(b) {
                out.push(cross(*a, b, from));
            }
        }
        out
    };
    // The lines of a wire are those of the grid and those between bands.
    let mut wires: Vec<([P3; 2], usize)> = Vec::new();
    for t in &triangles {
        let normal = facing(t);
        let normal = if dot(normal, scene.eye.towards(middle(t))) < 0. {
            normal.map(|v| -v)
        } else {
            normal
        };
        for k in 0..bands {
            let (a, b) = (height(levels[k]), height(levels[k + 1]));
            let (a, b) = (a.min(b), a.max(b));
            if wireframe {
                let cuts: Vec<P3> = (0..3)
                    .filter_map(|e| {
                        let (p, q) = (t[e], t[(e + 1) % 3]);
                        ((p[1] >= a) != (q[1] >= a)).then(|| cross(p, q, a))
                    })
                    .collect();
                if k > 0
                    && let [p, q] = cuts[..]
                {
                    wires.push(([p, q], k - 1));
                }
                continue;
            }
            let mut part = t.to_vec();
            if k > 0 {
                part = above(&part, a, true);
            }
            if k + 1 < bands && part.len() > 2 {
                part = above(&part, b, false);
            }
            if part.len() > 2 {
                let lit = scene.light.on(color(k), normal);
                scene.fill(&part, lit, true);
            }
        }
    }
    if !wireframe {
        return;
    }
    let mut stretch = |a: P3, b: P3| {
        let mut cuts: Vec<P3> = levels[1..bands]
            .iter()
            .map(|l| height(*l))
            .filter(|h| *h > a[1].min(b[1]) && *h < a[1].max(b[1]))
            .map(|h| cross(a, b, h))
            .collect();
        cuts.extend([a, b]);
        let key = |p: &P3| dot(minus(*p, a), minus(b, a));
        cuts.sort_by(|p, q| key(p).total_cmp(&key(q)));
        for w in cuts.windows(2) {
            let y = (w[0][1] + w[1][1]) / 2.;
            let band = levels[1..bands].iter().filter(|l| y >= height(**l)).count();
            wires.push(([w[0], w[1]], band));
        }
    };
    for n in 0..series.len() {
        for pair in across.windows(2) {
            stretch(point(pair[0], n), point(pair[1], n));
        }
    }
    for n in 1..series.len() {
        for &i in &across {
            stretch(point(i, n - 1), point(i, n));
        }
    }
    for (ends, band) in wires {
        scene.line(&ends, &Stroke::new(color(band), 1.));
    }
}

/// Where the line from `a` to `b` is `h` high.
fn cross(a: P3, b: P3, h: f32) -> P3 {
    let k = (h - a[1]) / (b[1] - a[1]);
    let mut p = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k);
    p[1] = h;
    p
}

/// How high a pie is for a width of 1, Autoscale or not.
const PIE: f32 = 0.12;

/// Draws a pie: a disc of radius 0.5 and height [`PIE`], its first slice
/// starting as far round as the chart is turned. Slices pulled out by a
/// share of their radius make the whole smaller, so that it keeps its
/// place.
fn pie(
    chart: &Chart,
    data: &ChartData,
    view: &View3d,
    area: Area,
    measure: &dyn Fn(&str, f32, Face) -> f32,
    marks: &mut Vec<Mark>,
) {
    let plot = &chart.plots[0];
    let (Some(spec), Some(series)) = (plot.series.first(), data.plots[0].first()) else {
        return;
    };
    let values: Vec<f64> = series
        .values
        .iter()
        .map(|v| v.unwrap_or(0.).abs())
        .collect();
    let total: f64 = values.iter().sum();
    if total <= 0. || !total.is_finite() {
        return;
    }
    // A pie has no right angle axes.
    let view = View3d {
        right_angle: false,
        ..*view
    };
    let pulled = |i: usize| spec.detail.pulled(i as u32) as f32 / 100.;
    let most = (0..values.len())
        .filter(|i| values[*i] > 0.)
        .map(pulled)
        .fold(0., f32::max);
    let radius = 0.5 / (1. + most);
    let tall = PIE * view.height.unwrap_or(100.) / 100.;
    let half = tall * radius;
    // About its own middle, `out` from it, clockwise from the far side.
    let at = |angle: f32, out: f32, y: f32| -> P3 {
        let (sin, cos) = angle.sin_cos();
        [out * sin, y, -out * cos]
    };
    let turn = std::f32::consts::TAU;
    let round: Vec<P3> = (0..=120)
        .flat_map(|i| [half, -half].map(|y| at(i as f32 / 120. * turn, 0.5, y)))
        .collect();
    // Smaller with labels that may stand round it.
    let labelled = spec.detail.labels.as_ref().is_some_and(|l| {
        matches!(
            decor::label_position(&plot.kind, l.position),
            LabelPos::BestFit | LabelPos::OutsideEnd
        )
    });
    let area = if labelled {
        let (dx, dy) = ((area.2 - area.0) * 0.067, (area.3 - area.1) * 0.067);
        (area.0 + dx, area.1 + dy, area.2 - dx, area.3 - dy)
    } else {
        area
    };
    let eye = Eye::new(&view, &round, area);
    let ground = chart.ground();
    let mut scene = Scene {
        eye,
        light: Light::by_eye(&view, -1.),
        ground,
        marks,
    };
    // Slices without a look of their own have white lines between them.
    let plain = chart.look().series.is_empty() && values.len() > 1;
    struct Slice {
        top: Vec<P3>,
        body: Body,
    }
    let mut tops = Vec::new();
    let mut sides: Vec<(Vec<P3>, Body, bool)> = Vec::new();
    let mut slices = Vec::new();
    let mut place = None;
    let mut done = 0.;
    for (i, value) in values.iter().enumerate() {
        let share = value / total;
        if share <= 0. {
            continue;
        }
        let ends = (done, done + share);
        done = ends.1;
        // Slices too thin to tell apart are drawn as one.
        let Some((from, to)) = super::thin::slice(&mut place, ends, (area.2 - area.0) / 2.) else {
            continue;
        };
        let (from, to) = (from as f32 * turn, to as f32 * turn);
        let mid = (from + to) / 2.;
        // The labels go round what the slices pulled out leave room for.
        slices.push((i, f64::from(mid + view.turn.to_radians()), 0.));
        let off = at(mid, radius * pulled(i), 0.);
        let steps = (((to - from) / 0.04).ceil() as usize).max(2);
        let rim = |y: f32| -> Vec<P3> {
            (0..=steps)
                .map(|s| {
                    add(
                        at(from + (to - from) * s as f32 / steps as f32, radius, y),
                        off,
                    )
                })
                .collect()
        };
        let mut body = Body::new(&chart.point_body(plot, spec, i, values.len(), true), ground);
        body.line = body
            .line
            .map(|l| Stroke {
                width: l.width.min(1.),
                ..l
            })
            .or(plain.then_some(Stroke::new(0xFFFFFF, 1.)));
        let (upper, lower) = (rim(half), rim(-half));
        for s in 0..steps {
            sides.push((
                vec![upper[s], upper[s + 1], lower[s + 1], lower[s]],
                body,
                true,
            ));
        }
        let (high, low) = (add([0., half, 0.], off), add([0., -half, 0.], off));
        if to - from < turn - 1e-3 {
            sides.push((vec![high, upper[0], lower[0], low], body, false));
            sides.push((vec![upper[steps], high, low, lower[steps]], body, false));
        }
        let mut top = if view.tip >= 0. { upper } else { lower };
        top.push(if view.tip >= 0. { high } else { low });
        // Clockwise from above, which is right for what is seen from
        // below.
        if view.tip >= 0. {
            top.reverse();
        }
        tops.push(Slice { top, body });
    }
    let away = |p: &[P3]| {
        let to = scene.eye.towards(middle(p));
        dot(to, to)
    };
    sides.sort_by(|a, b| away(&b.0).total_cmp(&away(&a.0)));
    // The sides between slices have the light more from the right and a
    // little from behind.
    let cuts = Light::Eye {
        from: [0.41, 0., -0.16],
        turn: view.turn,
        tip: 0.,
    };
    let rims = scene.light;
    for (points, body, rim) in &sides {
        // Only slices apart show the sides between them.
        if *rim || most > 0. {
            scene.light = if *rim { rims } else { cuts };
            scene.face(points, body, *rim);
        }
    }
    scene.light = rims;
    // The lines down the rim between slices.
    if most <= 0. {
        for (points, body, _) in sides.iter().filter(|(.., rim)| !rim) {
            let Some(line) = &body.line else { continue };
            // Of the two at a slice's ends the one that starts it.
            let edge = [points[1], points[2]];
            let out = [edge[0][0], 0., edge[0][2]];
            let is_start = edge[0][1] > edge[1][1] && points[0][0].hypot(points[0][2]) < 1e-4;
            if is_start && dot(out, scene.eye.towards(edge[0])) > 0. {
                scene.line(&edge, line);
            }
        }
    }
    for slice in &tops {
        scene.face(&slice.top, &slice.body, false);
    }

    // The labels, on the upper side.
    let y = if view.tip >= 0. { half } else { -half };
    let edge: Vec<(f32, f32)> = (0..60)
        .map(|i| scene.eye.place(at(i as f32 / 60. * turn, 0.5, y)))
        .collect();
    let (l, t, r, b) = look::bounds(&edge);
    let centre = ((l + r) / 2., (t + b) / 2.);
    let (wide, high) = ((r - l) / 2., (b - t) / 2.);
    let room = (0., 0., area.2 + MARGIN - 2., area.3);
    decor::pie_labels(
        chart,
        0,
        series,
        total,
        centre,
        (wide, 0.),
        (high / wide.max(1.)).min(1.),
        &slices,
        room,
        measure,
        scene.marks,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{ChartForm, layout};
    use crate::{Book, CellRange, SheetId};

    const S: SheetId = SheetId(0);

    fn measure(text: &str, size: f32, _: Face) -> f32 {
        text.chars().count() as f32 * size * 0.5
    }

    fn book() -> Book {
        let mut book = Book::new();
        let rows = [
            "Month North South West",
            "Jan 10 30 12",
            "Feb 40 25 18",
            "Mar 25 15 30",
            "Apr 35 20 24",
        ];
        for (r, row) in rows.iter().enumerate() {
            for (c, text) in row.split(' ').enumerate() {
                let at = crate::CellRef::new(r as u32, c as u32);
                book.set_input(S, at, text).unwrap();
            }
        }
        book
    }

    fn chart(book: &Book, form: ChartForm) -> Chart {
        let range = CellRange::new("A1".parse().unwrap(), "D5".parse().unwrap());
        book.chart_from_range(S, range, form).unwrap()
    }

    fn marks(book: &Book, chart: &Chart) -> Vec<Mark> {
        layout(chart, &book.chart_data(S, chart), (640., 400.), &measure)
    }

    /// Where Excel has the corners of the walls that show, by the form and
    /// what is set: found in charts of 640 by 400 pixels of four
    /// categories of three series, with no axes, title or legend. Lines were
    /// fitted to the edges of the walls; the sharpest corners, where that
    /// is some pixels off, were read from the pixels.
    #[test]
    fn the_box_has_its_corners_where_excel_has_them() {
        type Set = fn(&mut View3d);
        type Corners = &'static [(f32, f32)];
        let cases: [(ChartForm, Set, Corners); 15] = [
            (
                ChartForm::Clustered3dColumn,
                |_| {},
                &[
                    (22.4, 40.0),
                    (49.1, 19.9),
                    (616.0, 19.5),
                    (616.0, 362.2),
                    (589.3, 383.2),
                    (23.9, 383.2),
                ],
            ),
            (
                ChartForm::Clustered3dColumn,
                |v| v.tip = 30.,
                &[
                    (37.7, 57.8),
                    (63.2, 21.4),
                    (600.8, 20.1),
                    (600.8, 344.8),
                    (575.2, 382.8),
                ],
            ),
            (
                ChartForm::Clustered3dColumn,
                |v| v.tip = -15.,
                &[
                    (21.9, 17.3),
                    (48.6, 37.5),
                    (616.0, 37.7),
                    (616.0, 380.4),
                    (21.9, 359.9),
                ],
            ),
            (
                ChartForm::Clustered3dColumn,
                |v| (v.tip, v.turn) = (44., 44.),
                &[(35.4, 71.5), (85.2, 21.6), (600.7, 333.1), (551.0, 383.4)],
            ),
            (
                ChartForm::Clustered3dColumn,
                |v| v.height = Some(50.),
                &[
                    (17.3, 67.4),
                    (45.0, 46.5),
                    (621.0, 46.5),
                    (621.0, 333.7),
                    (593.9, 355.2),
                ],
            ),
            (
                ChartForm::Clustered3dColumn,
                |v| v.right_angle = false,
                &[
                    (60.0, 29.1),
                    (94.3, 20.2),
                    (576.9, 45.4),
                    (562.3, 354.1),
                    (548.4, 380.3),
                    (74.2, 318.0),
                    (105.8, 297.8),
                ],
            ),
            (
                ChartForm::Clustered3dColumn,
                |v| (v.right_angle, v.tip) = (false, 30.),
                &[
                    (72.2, 44.4),
                    (103.5, 20.0),
                    (564.4, 88.4),
                    (540.1, 342.5),
                    (525.7, 379.9),
                    (95.8, 288.8),
                ],
            ),
            (
                ChartForm::Clustered3dColumn,
                |v| (v.right_angle, v.tip) = (false, -30.),
                &[
                    (95.5, 111.2),
                    (123.1, 141.8),
                    (539.9, 56.9),
                    (564.3, 310.9),
                    (103.5, 379.3),
                    (72.2, 354.9),
                ],
            ),
            (
                ChartForm::Clustered3dColumn,
                |v| (v.right_angle, v.turn) = (false, 110.),
                &[
                    (247.9, 83.6),
                    (396.3, 19.3),
                    (447.9, 21.7),
                    (442.5, 246.6),
                    (314.5, 380.0),
                    (251.7, 370.7),
                ],
            ),
            (
                ChartForm::Clustered3dColumn,
                |v| (v.right_angle, v.tip, v.turn) = (false, 45., 45.),
                &[
                    (158.0, 42.1),
                    (195.9, 20.4),
                    (464.7, 197.3),
                    (448.9, 352.0),
                    (415.1, 380.5),
                    (174.0, 197.4),
                ],
            ),
            (
                ChartForm::Clustered3dColumn,
                |v| (v.right_angle, v.perspective) = (false, 0.),
                &[
                    (68.9, 37.7),
                    (93.4, 20.5),
                    (571.5, 65.4),
                    (571.4, 362.8),
                    (547.4, 380.6),
                    (69.1, 335.8),
                ],
            ),
            (
                ChartForm::Clustered3dColumn,
                |v| (v.right_angle, v.height, v.depth) = (false, Some(100.), 200.),
                &[
                    (147.7, 31.1),
                    (186.8, 19.5),
                    (490.4, 34.9),
                    (480.5, 348.1),
                    (458.4, 379.9),
                    (160.2, 339.8),
                ],
            ),
            (
                ChartForm::Line3d,
                |_| {},
                &[
                    (23.6, 77.7),
                    (192.5, 25.6),
                    (617.6, 47.9),
                    (606.5, 250.5),
                    (538.5, 370.3),
                    (36.3, 304.9),
                    (196.6, 209.8),
                ],
            ),
            (
                ChartForm::Area3d,
                |_| {},
                &[
                    (23.6, 77.7),
                    (192.5, 25.6),
                    (617.6, 47.9),
                    (606.5, 250.5),
                    (538.5, 370.3),
                    (36.3, 304.9),
                ],
            ),
            (
                ChartForm::Clustered3dBar,
                |_| {},
                &[
                    (20.7, 31.1),
                    (37.3, 18.5),
                    (616.3, 18.4),
                    (616.3, 369.7),
                    (599.5, 382.7),
                    (21.8, 382.7),
                ],
            ),
        ];
        let book = book();
        let mut all = Vec::new();
        for (n, (form, set, corners)) in cases.into_iter().enumerate() {
            let mut chart = chart(&book, form);
            set(chart.view.as_mut().unwrap());
            (chart.legend, chart.title) = (None, None);
            chart.auto_title_deleted = true;
            chart.category_axis.deleted = true;
            chart.value_axis.deleted = true;
            chart.view.as_mut().unwrap().names = false;
            let walls = [0xFF0000, 0x00FF00, 0x0000FF].map(Surface::solid);
            chart.painted = look::Painted::new(look::Look {
                walls,
                ..look::Look::default()
            });
            // The walls come first, but for a floor seen from below.
            let seen = if chart.view.unwrap().tip < 0. { 2 } else { 3 };
            let mine: Vec<(f32, f32)> = faces(&marks(&book, &chart))
                .into_iter()
                .take(seen)
                .flat_map(|(_, points)| points)
                .collect();
            for c in corners {
                let off = |p: &(f32, f32)| (p.0 - c.0).hypot(p.1 - c.1);
                let near = mine.iter().map(off).fold(f32::MAX, f32::min);
                assert!(near < 2.5, "{n} {form:?}: {c:?} is {near} off {mine:?}");
                all.push(near);
            }
        }
        all.sort_by(f32::total_cmp);
        assert!(all[all.len() / 2] < 1.2, "{all:?}");
    }

    /// Categories, series and the height found in Excel's charts for a
    /// Height of 100% of the base.
    #[test]
    fn the_box_is_as_high_as_excels() {
        let area = PlotKind::Area {
            grouping: Grouping::Standard,
        };
        let line = ChartForm::Line3d.plot_kind();
        let surface = ChartForm::Surface3d.plot_kind();
        let cases = [
            (&area, 2, 1, 0.50),
            (&area, 3, 1, 0.33),
            (&area, 4, 2, 0.50),
            (&area, 5, 1, 0.40),
            (&area, 5, 3, 0.60),
            (&area, 7, 3, 0.57),
            (&area, 8, 1, 0.50),
            (&surface, 3, 2, 0.67),
            (&surface, 4, 2, 0.50),
            (&surface, 5, 3, 0.60),
            (&surface, 6, 2, 0.50),
            (&surface, 7, 3, 0.57),
            (&line, 3, 1, 0.67),
            (&line, 4, 2, 0.75),
            (&line, 5, 1, 0.60),
            (&line, 5, 3, 0.80),
            (&line, 6, 2, 0.67),
            (&line, 7, 3, 0.72),
        ];
        for (kind, count, series, high) in cases {
            let (_, height) = proportions(kind, &View3d::default(), count, series);
            assert!(
                (height - high).abs() < 0.01,
                "{kind:?} {count} by {series}: {height}, in Excel {high}"
            );
        }
    }

    #[test]
    fn a_turn_is_undone_and_the_eye_stands_where_it_says() {
        let p = [0.3, -0.2, 0.7];
        let back = turned_back(turned(p, 130., -35.), 130., -35.);
        assert!((0..3).all(|k| (p[k] - back[k]).abs() < 1e-5));
        // What lies on the way from a point to the eye is drawn on it.
        for right_angle in [true, false] {
            let view = View3d {
                right_angle,
                turn: 50.,
                ..View3d::default()
            };
            let frame = Frame::new(
                &ChartForm::Line3d.plot_kind(),
                &view,
                (4, 3),
                (0., 0., 600., 400.),
            );
            let to = frame.eye.towards(p);
            let nearer = add(p, to.map(|v| v * 0.3));
            let (a, b) = (frame.eye.place(p), frame.eye.place(nearer));
            assert!((a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05);
        }
    }

    /// The shades of Excel's 3-D columns of 4472C4 turned as new.
    #[test]
    fn faces_have_the_light_excel_gives_them() {
        let view = ChartForm::Clustered3dColumn.view().unwrap();
        let light = Light::on_box(&view);
        let near = |share: f32, want: f32| (share - want).abs() < 0.01;
        assert!(near(light.share([0., 0., 1.]), 1.));
        assert!(near(light.share([0., 1., 0.]), 0.757));
        assert!(near(light.share([1., 0., 0.]), 0.64));
        // Turned away from the light a face has the least there is.
        assert!(near(light.share([0., -1., 0.]), 0.4));
        assert_eq!(dimmed(0x4472C4, 1.), 0x4472C4);
        assert_eq!(dimmed(0x4472C4, 0.5), 0x223962);
        // From behind, the light comes round with the eye.
        let behind = View3d {
            right_angle: false,
            turn: 200.,
            ..view
        };
        let light = Light::on_box(&behind);
        assert!(near(light.share([0., 0., -1.]), 1.));
    }

    /// The area of the polygons of a colour, in the order drawn.
    fn faces(marks: &[Mark]) -> Vec<(u32, Vec<(f32, f32)>)> {
        marks
            .iter()
            .filter_map(|m| match m {
                Mark::Polygon { points, fill } => Some((*fill, points.clone())),
                _ => None,
            })
            .collect()
    }

    fn holds(points: &[(f32, f32)], (x, y): (f32, f32)) -> bool {
        let mut inside = false;
        for (i, a) in points.iter().enumerate() {
            let b = points[(i + 1) % points.len()];
            if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
                inside = !inside;
            }
        }
        inside
    }

    /// Of columns one behind another, the nearest is drawn over the
    /// others from whichever side the chart is seen.
    #[test]
    fn what_is_nearer_is_drawn_later() {
        let book = book();
        for (turn, nearest) in [(20., 0u32), (200., 2)] {
            let mut chart = chart(&book, ChartForm::Deep3dColumn);
            let view = chart.view.as_mut().unwrap();
            (view.right_angle, view.turn, view.tip) = (false, turn, 5.);
            let colors: Vec<u32> = (0..3).map(|n| chart.automatic_color(n)).collect();
            let faces = faces(&marks(&book, &chart));
            // The front faces, which have all their colour.
            let last = |c: u32| faces.iter().rposition(|(f, _)| *f == c);
            let order: Vec<Option<usize>> = colors.iter().map(|c| last(*c)).collect();
            assert!(order.iter().all(Option::is_some), "{order:?}");
            let top = (0..3).max_by_key(|n| order[*n]).unwrap();
            assert_eq!(top as u32, nearest, "turned {turn}: {order:?}");
        }
    }

    #[test]
    fn a_column_shows_three_faces_and_a_bar_too() {
        let book = book();
        for form in [ChartForm::Clustered3dColumn, ChartForm::Clustered3dBar] {
            let chart = chart(&book, form);
            // Twelve columns of a front, a top (or an end) and a side.
            assert_eq!(faces(&marks(&book, &chart)).len(), 36, "{form:?}");
        }
        // Stacked, those of one category stand on one another.
        let stacked = chart(&book, ChartForm::Stacked3dColumn);
        let blue = stacked.automatic_color(0);
        let drawn = faces(&marks(&book, &stacked));
        let front = drawn.iter().find(|(c, _)| *c == blue).unwrap();
        let (l, _, r, b) = look::bounds(&front.1);
        let above = stacked.automatic_color(1);
        let next = drawn.iter().find(|(c, _)| *c == above).unwrap();
        let (l2, _, r2, b2) = look::bounds(&next.1);
        assert!((l - l2).abs() < 0.1 && (r - r2).abs() < 0.1 && b2 < b);
    }

    /// Every form from every side, near and far, stays in the chart and
    /// has no place that is no number.
    #[test]
    fn every_form_stays_in_the_chart_however_it_is_turned() {
        let book = book();
        for form in ChartForm::ALL.into_iter().filter(|f| f.is_solid()) {
            for turn in (0..360).step_by(30) {
                for tip in [-90., -30., 0., 15., 60., 90.] {
                    for (right_angle, perspective) in [(true, 30.), (false, 0.), (false, 240.)] {
                        let mut chart = chart(&book, form);
                        let view = chart.view.as_mut().unwrap();
                        (view.turn, view.tip) = (turn as f32, tip);
                        (view.right_angle, view.perspective) = (right_angle, perspective);
                        let what = format!("{form:?} {turn} {tip} {perspective}");
                        for (_, points) in faces(&marks(&book, &chart)) {
                            for (x, y) in points {
                                assert!((-2. ..=642.).contains(&x), "{what}: {x}");
                                assert!((-2. ..=402.).contains(&y), "{what}: {y}");
                            }
                        }
                    }
                }
            }
        }
    }

    /// Very many bars lie nearly as far from the eye as one another: the
    /// order they are drawn in is one the sort can keep.
    #[test]
    fn bars_of_very_many_series_are_put_in_order() {
        let mut book = Book::new();
        let (rows, cols) = (60, 100);
        let mut edits = Vec::new();
        for r in 0..rows {
            for c in 0..cols {
                let value = (r * 7919 + c * 31) % 100;
                edits.push((S, crate::CellRef::new(r, c), value.to_string()));
            }
        }
        book.apply(&edits);
        let range = CellRange::new(
            crate::CellRef::new(0, 0),
            crate::CellRef::new(rows - 1, cols - 1),
        );
        for form in [ChartForm::Percent3dBar, ChartForm::Stacked3dColumn] {
            let chart = book.chart_from_range(S, range, form).unwrap();
            assert!(!marks(&book, &chart).is_empty(), "{form:?}");
        }
    }

    #[test]
    fn a_view_no_file_should_have_is_held() {
        let odd = View3d {
            tip: f32::NAN,
            turn: -90.,
            perspective: 1e9,
            height: Some(0.),
            depth: f32::INFINITY,
            gap_depth: -4.,
            ..View3d::default()
        };
        let held = odd.held();
        assert_eq!((held.tip, held.turn, held.perspective), (15., 270., 240.));
        assert_eq!((held.height, held.depth), (Some(5.), 100.));
        assert_eq!(held.gap_depth, 0.);
    }

    /// A slice pulled out leaves the others, and the pie is the smaller
    /// for it; the first slice starts away from the viewer.
    #[test]
    fn a_pies_slices_are_pulled_out() {
        let book = book();
        let mut pie = chart(&book, ChartForm::Pie3d);
        pie.legend = None;
        let count = 4;
        let top = |marks: &[Mark], n: u32, pie: &Chart| {
            let color = pie.automatic_point_tone(n, count).rgb(&pie.accents);
            let share = Light::by_eye(&pie.view.unwrap(), -1.).share([0., 1., 0.]);
            let lit = dimmed(color, share);
            let faces = faces(marks);
            let found = faces.into_iter().rfind(|(c, _)| *c == lit);
            found.unwrap_or_else(|| panic!("slice {n}")).1
        };
        let whole = marks(&book, &pie);
        let area = |p: &[(f32, f32)]| {
            let (l, t, r, b) = look::bounds(p);
            (r - l, b - t)
        };
        let before: Vec<_> = (0..count).map(|n| top(&whole, n, &pie)).collect();
        // The first is on the right, going down from the top.
        let middle = |p: &[(f32, f32)]| {
            let (l, t, r, b) = look::bounds(p);
            ((l + r) / 2., (t + b) / 2.)
        };
        let all: Vec<(f32, f32)> = before.concat();
        assert!(middle(&before[0]).0 > middle(&all).0);
        assert!(!holds(&before[0], middle(&before[2])));

        let s = &mut pie.plots[0].series[0];
        s.detail.exploded = vec![(1, 50)];
        let pulled = marks(&book, &pie);
        let after: Vec<_> = (0..count).map(|n| top(&pulled, n, &pie)).collect();
        for n in 0..4 {
            assert!(area(&after[n]).0 < area(&before[n]).0, "slice {n}");
        }
        let rest: Vec<(f32, f32)> = [0, 2, 3].iter().flat_map(|n| after[*n].clone()).collect();
        // The corner the slices had in common is no longer the second's.
        assert!(after[1].iter().all(|p| {
            let near = |q: &(f32, f32)| (p.0 - q.0).hypot(p.1 - q.1) < 3.;
            !rest.iter().any(near)
        }));
    }

    #[test]
    fn the_steps_of_an_axis_go_by_how_long_it_is_seen() {
        assert_eq!([20., 60., 110., 260.].map(steps_seen), [1, 2, 5, 10]);
        // A surface's bands are its axis' steps, whatever its legend asks.
        let book = book();
        let surface = chart(&book, ChartForm::Surface3d);
        let data = book.chart_data(S, &surface);
        let settled = settled(&surface, &data, (640., 400.)).unwrap();
        assert!(settled.value_axis.major_unit.is_some());
        assert!(super::settled(&settled, &data, (640., 400.)).is_none());
    }

    /// The axis of the series has their names, where they stand one behind
    /// another and it is not taken away.
    #[test]
    fn the_series_are_named_along_the_depth() {
        let book = book();
        let written = |chart: &Chart| {
            let marks = marks(&book, chart);
            let named = |m: &&Mark| matches!(m, Mark::Text { text, .. } if text == "South");
            marks.iter().filter(named).count()
        };
        let mut deep = chart(&book, ChartForm::Deep3dColumn);
        deep.legend = None;
        assert_eq!(written(&deep), 1);
        deep.view.as_mut().unwrap().names = false;
        assert_eq!(written(&deep), 0);
        let mut beside = chart(&book, ChartForm::Clustered3dColumn);
        beside.legend = None;
        assert_eq!(written(&beside), 0);
        assert!(deep.has_series_axis() && !beside.has_series_axis());
    }
}
