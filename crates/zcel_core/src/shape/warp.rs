//! The transforms of WordArt: DrawingML's preset text warps, as ECMA-376
//! defines them (`warps.txt`, written by `tools/shapes/generate.py`). A
//! warp is one path or more. Text is set along a single path, its letters
//! as they are; with paths in pairs it is stretched between the two of a
//! pair. How Excel puts letters to the paths was measured on the PDF it
//! makes of `wordart.xlsx`.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use super::EMU;
use super::geometry::{Definition, read_all};
use super::mark::{Affine, Point, Segment, dist, flatten};

const WARPS: &str = include_str!("warps.txt");

/// How far below the path it follows a line's baseline is, as a share of
/// how far its font reaches up. Fonts differ by a hundredth of their size.
pub(super) const SINK: f64 = 0.205;

/// The most parts one step of a letter's outline is bent in.
const PARTS: usize = 16;

/// A transform by its name in the file, with its adjustments.
#[derive(Debug, Clone, PartialEq)]
pub struct Warp {
    pub name: String,
    pub adjusts: Vec<(String, f64)>,
}

fn all() -> &'static HashMap<&'static str, Arc<Definition>> {
    static ALL: OnceLock<HashMap<&'static str, Arc<Definition>>> = OnceLock::new();
    ALL.get_or_init(|| read_all(WARPS))
}

/// The names of the transforms there are.
pub fn warp_names() -> Vec<&'static str> {
    let mut names: Vec<&str> = all().keys().copied().collect();
    names.sort_unstable();
    names
}

/// The paths of a warp in a box of some size.
pub(super) enum Ways {
    Between(Vec<Pair>),
    Along(Vec<Track>),
}

impl Ways {
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Between(pairs) => pairs.len(),
            Self::Along(tracks) => tracks.len(),
        }
    }
}

impl Warp {
    /// Whether text goes along its path rather than between two.
    pub fn follows(&self) -> bool {
        matches!(
            self.name.as_str(),
            "textArchUp" | "textArchDown" | "textCircle" | "textButton"
        )
    }

    /// Whether zcel knows it, and it is not the one that changes nothing.
    pub fn is_known(&self) -> bool {
        all().contains_key(self.name.as_str())
    }

    fn paths(&self, (w, h): (f64, f64)) -> Option<Vec<Course>> {
        let mut adjusts = self.adjusts.clone();
        if self.follows() {
            // The definitions measure where the text begins as it is seen
            // from the middle, and Excel along the ellipse, from which the
            // seen angle is worked out here.
            for (_, angle) in &mut adjusts {
                let along = (*angle / 60_000.).to_radians();
                let seen = (h * along.sin()).atan2(w * along.cos()).to_degrees();
                *angle = seen.rem_euclid(360.) * 60_000.;
            }
        }
        let outline = (all().get(self.name.as_str())?).outline(w * EMU, h * EMU, &adjusts);
        let small = Affine::scale(1. / EMU, 1. / EMU);
        let course = |p: &super::geometry::Path| Course::of(&p.segments, small);
        outline.paths.iter().map(course).collect()
    }

    /// Its paths in a box of `size`; `None` when it has none that can be
    /// followed.
    pub(super) fn ways(&self, size: (f64, f64)) -> Option<Ways> {
        let paths = self.paths(size)?;
        if !self.follows() {
            let mut paths = paths.into_iter();
            let mut pairs = Vec::new();
            while let (Some(top), Some(bottom)) = (paths.next(), paths.next()) {
                pairs.push(Pair { top, bottom });
            }
            return (!pairs.is_empty()).then_some(Ways::Between(pairs));
        }
        let tracks = paths.into_iter().enumerate().map(|(n, course)| Track {
            grows: match (self.name.as_str(), n) {
                ("textArchDown", _) | ("textButton", 2) => Grows::Under,
                ("textButton", 1) => Grows::Down,
                _ => Grows::Over,
            },
            index: n,
            warp: self.clone(),
            size,
            course,
        });
        let tracks: Vec<Track> = tracks.collect();
        (!tracks.is_empty()).then_some(Ways::Along(tracks))
    }
}

/// A path by the distance along it.
#[derive(Clone)]
struct Course {
    points: Vec<Point>,
    /// How far along the path each point is.
    far: Vec<f64>,
}

impl Course {
    fn of(path: &[Segment], map: Affine) -> Option<Self> {
        let runs = flatten(path);
        let mut points: Vec<Point> = Vec::new();
        for p in runs.into_iter().flat_map(|(points, _)| points) {
            let p = map.apply(p);
            if !(p.0.is_finite() && p.1.is_finite()) {
                return None;
            }
            if points.last().is_none_or(|last| dist(*last, p) > 1e-9) {
                points.push(p);
            }
        }
        let mut sum = 0.;
        let mut far = vec![0.; points.len()];
        for i in 1..points.len() {
            sum += dist(points[i - 1], points[i]);
            far[i] = sum;
        }
        (!points.is_empty()).then_some(Self { points, far })
    }

    fn length(&self) -> f64 {
        self.far.last().copied().unwrap_or(0.)
    }

    /// The point so far along, and the way the path runs there. Past its
    /// ends it goes on straight.
    fn at(&self, along: f64) -> (Point, Point) {
        let n = self.points.len();
        if n < 2 {
            return ((self.points[0].0 + along, self.points[0].1), (1., 0.));
        }
        let i = self.far.partition_point(|f| *f <= along).clamp(1, n - 1);
        let (a, b) = (self.points[i - 1], self.points[i]);
        let long = (self.far[i] - self.far[i - 1]).max(1e-9);
        let way = ((b.0 - a.0) / long, (b.1 - a.1) / long);
        let on = along - self.far[i - 1];
        ((a.0 + way.0 * on, a.1 + way.1 * on), way)
    }
}

/// Two paths text is stretched between.
pub(super) struct Pair {
    top: Course,
    bottom: Course,
}

impl Pair {
    /// `path` with the box `ink` (left, top, right, bottom) stretched over
    /// what is between the two.
    pub(super) fn bend(&self, path: &[Segment], [l, t, r, b]: [f64; 4]) -> Vec<Segment> {
        let (wide, high) = ((r - l).max(1e-6), (b - t).max(1e-6));
        let (over, under) = (self.top.length(), self.bottom.length());
        let map = |p: Point| {
            let (u, v) = ((p.0 - l) / wide, (p.1 - t) / high);
            let (a, b) = (self.top.at(u * over).0, self.bottom.at(u * under).0);
            (a.0 + (b.0 - a.0) * v, a.1 + (b.1 - a.1) * v)
        };
        let mut out = Vec::with_capacity(path.len() * 2);
        let (mut now, mut start) = ((0., 0.), (0., 0.));
        let straight = |a: Point, b: Point| {
            let part = |s: f64| (a.0 + (b.0 - a.0) * s, a.1 + (b.1 - a.1) * s);
            [a, part(1. / 3.), part(2. / 3.), b]
        };
        for segment in path {
            match *segment {
                Segment::Move(p) => {
                    (now, start) = (p, p);
                    out.push(Segment::Move(map(p)));
                }
                Segment::Line(p) => {
                    bend_curve(straight(now, p), 1, wide, &map, &mut out);
                    now = p;
                }
                Segment::Cubic(p, q, r) => {
                    bend_curve([now, p, q, r], 2, wide, &map, &mut out);
                    now = r;
                }
                Segment::Close => {
                    if dist(now, start) > 1e-6 {
                        bend_curve(straight(now, start), 1, wide, &map, &mut out);
                    }
                    now = start;
                    out.push(Segment::Close);
                }
            }
        }
        out
    }
}

/// A curve by its four points put through `map`, in parts short enough
/// beside the `wide` text for each to be a curve again; at least `least`.
fn bend_curve(
    [from, p, q, to]: [Point; 4],
    least: usize,
    wide: f64,
    map: &dyn Fn(Point) -> Point,
    out: &mut Vec<Segment>,
) {
    let long = dist(from, p) + dist(p, q) + dist(q, to);
    let parts = ((long / wide * 40.).ceil() as usize).clamp(least, PARTS);
    let at = |t: f64| {
        let s = 1. - t;
        let mix = |a: f64, b: f64, c: f64, d: f64| {
            s * s * s * a + 3. * s * s * t * b + 3. * s * t * t * c + t * t * t * d
        };
        (mix(from.0, p.0, q.0, to.0), mix(from.1, p.1, q.1, to.1))
    };
    for i in 0..parts {
        let on = |third: f64| map(at((i as f64 + third) / parts as f64));
        // The curve through four points of the part.
        let four = [on(0.), on(1. / 3.), on(2. / 3.), on(1.)];
        let inner = |k: fn(&Point) -> f64| {
            let [a, b, c, d] = [0, 1, 2, 3].map(|i| k(&four[i]));
            (
                (-5. * a + 18. * b - 9. * c + 2. * d) / 6.,
                (2. * a - 9. * b + 18. * c - 5. * d) / 6.,
            )
        };
        let (x, y) = (inner(|p| p.0), inner(|p| p.1));
        out.push(Segment::Cubic((x.0, y.0), (x.1, y.1), four[3]));
    }
}

/// Where the lines go that are not on the path itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grows {
    /// Over the path, the last line on it.
    Over,
    /// Round under it, the first line on it.
    Under,
    /// Straight down from it, the first line on it.
    Down,
}

/// A path text goes along.
pub(super) struct Track {
    course: Course,
    grows: Grows,
    /// Which of the warp's paths it is, to have it again in a box of
    /// another size.
    index: usize,
    warp: Warp,
    size: (f64, f64),
}

impl Track {
    /// The path of line `n` of `count`, each `height` tall: that of a box
    /// larger by the lines between it and the path.
    pub(super) fn line(&self, n: usize, count: usize, height: f64) -> Option<Self> {
        let by = match self.grows {
            Grows::Over => (count - 1 - n) as f64 * height,
            Grows::Under | Grows::Down => n as f64 * height,
        };
        let (w, h) = self.size;
        let course = if by == 0. {
            self.course.clone()
        } else if self.grows == Grows::Down {
            let mut course = self.course.clone();
            course.points.iter_mut().for_each(|p| p.1 += by);
            course
        } else {
            let size = ((w + 2. * by).max(1.), (h + 2. * by).max(1.));
            let mut course = self.warp.paths(size)?.into_iter().nth(self.index)?;
            let shift = ((w - size.0) / 2., (h - size.1) / 2.);
            for p in &mut course.points {
                *p = (p.0 + shift.0, p.1 + shift.1);
            }
            course
        };
        Some(Self {
            course,
            warp: self.warp.clone(),
            ..*self
        })
    }

    pub(super) fn length(&self) -> f64 {
        self.course.length()
    }

    /// The point `up` above the path so far along it.
    fn above(&self, along: f64, up: f64) -> Point {
        let (p, way) = self.course.at(along);
        (p.0 + way.1 * up, p.1 - way.0 * up)
    }

    /// The map of a letter whose middle is `half` along its baseline to
    /// where it stands on the path.
    pub(super) fn stand(&self, along: f64, up: f64, half: f64) -> Affine {
        let (x, y) = self.above(along, up);
        let (_, way) = self.course.at(along);
        Affine::translate(-half, 0.).then(Affine {
            a: way.0,
            b: way.1,
            c: -way.1,
            d: way.0,
            e: x,
            f: y,
        })
    }

    /// A band along the path between two places on it and two heights
    /// above it.
    pub(super) fn band(&self, (from, to): (f64, f64), (top, foot): (f64, f64)) -> Vec<Segment> {
        const STEPS: usize = 48;
        let at = |i: usize| from + (to - from) * i as f64 / STEPS as f64;
        let there = (0..=STEPS).map(|i| self.above(at(i), top));
        let back = (0..=STEPS).rev().map(|i| self.above(at(i), foot));
        let mut out: Vec<Segment> = there.chain(back).map(Segment::Line).collect();
        if let Some(Segment::Line(p)) = out.first().copied() {
            out[0] = Segment::Move(p);
        }
        out.push(Segment::Close);
        out
    }
}
