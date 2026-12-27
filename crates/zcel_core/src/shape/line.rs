//! A shape's line: its strokes, dashed or compound, and the arrowheads at
//! its ends. The sizes of arrowheads and of the lines of a compound line
//! were measured on the PDF Excel makes of `shapes.xlsx`.

use super::mark::{Cap, Join, Mark, Paint, Point, Segment, dist, flatten, offset};

/// A line of one colour or more lines side by side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Compound {
    #[default]
    Single,
    Double,
    ThickThin,
    ThinThick,
    Triple,
}

impl Compound {
    /// Each line's distance from the middle to the left and its width, as
    /// shares of the whole width.
    fn lines(self) -> &'static [(f64, f64)] {
        match self {
            Self::Single => &[(0., 1.)],
            Self::Double => &[(1. / 3., 1. / 3.), (-1. / 3., 1. / 3.)],
            Self::ThinThick => &[(0.4, 0.2), (-0.2, 0.6)],
            Self::ThickThin => &[(0.2, 0.6), (-0.4, 0.2)],
            Self::Triple => &[(5. / 12., 1. / 6.), (0., 1. / 3.), (-5. / 12., 1. / 6.)],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadKind {
    Triangle,
    Stealth,
    Diamond,
    Oval,
    /// Two strokes.
    Open,
}

/// An arrowhead: 0, 1 and 2 are small, medium and large.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Head {
    pub kind: HeadKind,
    pub width: u8,
    pub length: u8,
}

/// The stroke of a shape with everything decided, in pixels.
#[derive(Debug, Clone)]
pub(super) struct Pen {
    pub paint: Paint,
    pub width: f64,
    pub dash: Vec<f64>,
    pub cap: Cap,
    pub join: Join,
    pub compound: Compound,
    pub start: Option<Head>,
    pub end: Option<Head>,
}

/// Heads are never drawn for a thinner line than two points.
const THINNEST: f64 = 2. * 4. / 3.;

impl Head {
    /// Its length and width for a line `width` wide.
    fn size(self, width: f64) -> (f64, f64) {
        let of = |size: u8, table: [f64; 3]| table[usize::from(size.min(2))] * width.max(THINNEST);
        match self.kind {
            HeadKind::Open => (
                of(self.length, [2., 3., 4.5]),
                of(self.width, [2.5, 3.5, 5.]),
            ),
            _ => (of(self.length, [2., 3., 5.]), of(self.width, [2., 3., 5.])),
        }
    }

    /// How much of the line's end the head stands in for.
    fn covers(self, width: f64) -> f64 {
        let (length, wide) = self.size(width);
        match self.kind {
            HeadKind::Triangle => length - width.max(THINNEST) / 2.,
            HeadKind::Stealth => self.notch(width),
            // Its corner's outer edge is at the line's end.
            HeadKind::Open => width / 2. / (wide / 2. / length).atan().sin(),
            HeadKind::Diamond | HeadKind::Oval => 0.,
        }
    }

    /// From a stealth head's tip to the notch in its back.
    fn notch(self, width: f64) -> f64 {
        [1., 2., 3.][usize::from(self.length.min(2))] * width.max(THINNEST)
    }

    /// The head with its tip at `tip`, pointing along `along` (one long).
    fn draw(self, tip: Point, along: Point, pen: &Pen, out: &mut Vec<Mark>) {
        let (length, wide) = self.size(pen.width);
        let at = |back: f64, side: f64| {
            (
                tip.0 - along.0 * back - along.1 * side,
                tip.1 - along.1 * back + along.0 * side,
            )
        };
        let half = wide / 2.;
        let corners = match self.kind {
            HeadKind::Triangle => vec![at(0., 0.), at(length, half), at(length, -half)],
            HeadKind::Stealth => vec![
                at(0., 0.),
                at(length, half),
                at(self.notch(pen.width), 0.),
                at(length, -half),
            ],
            HeadKind::Diamond => vec![
                at(length / 2., 0.),
                at(0., half),
                at(-length / 2., 0.),
                at(0., -half),
            ],
            HeadKind::Oval => (0..32)
                .map(|i| {
                    let (sin, cos) = (f64::from(i) * std::f64::consts::TAU / 32.).sin_cos();
                    at(length / 2. * cos, half * sin)
                })
                .collect(),
            HeadKind::Open => {
                let inset = self.covers(pen.width);
                out.push(Mark::Stroke {
                    path: vec![
                        Segment::Move(at(inset + length, half)),
                        Segment::Line(at(inset, 0.)),
                        Segment::Line(at(inset + length, -half)),
                    ],
                    paint: pen.paint.clone(),
                    width: pen.width,
                    dash: Vec::new(),
                    cap: Cap::Round,
                    join: Join::Miter,
                });
                return;
            }
        };
        out.push(Mark::Fill {
            path: closed(&corners),
            paint: pen.paint.clone(),
        });
    }
}

fn closed(points: &[Point]) -> Vec<Segment> {
    let mut path = open(points);
    path.push(Segment::Close);
    path
}

fn open(points: &[Point]) -> Vec<Segment> {
    points
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            if i == 0 {
                Segment::Move(p)
            } else {
                Segment::Line(p)
            }
        })
        .collect()
}

/// Takes `by` off the start of a run of lines. Returns the point it
/// started at and the direction from the new start to it.
fn shorten(points: &mut Vec<Point>, by: f64) -> Option<(Point, Point)> {
    let tip = *points.first()?;
    let mut left = by;
    // How many points the head covers: they go at once, since a file may
    // put any number of them in one place.
    let mut gone = 0;
    while points.len() - gone > 1 {
        let (a, b) = (points[gone], points[gone + 1]);
        let d = dist(a, b);
        if d > left || points.len() - gone == 2 {
            let t = if d > 0. { (left / d).min(1.) } else { 0. };
            points[gone] = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            break;
        }
        left -= d;
        gone += 1;
    }
    points.drain(..gone);
    // The head points the way the line comes to its end.
    let from = if by > 0. { points[0] } else { *points.get(1)? };
    let d = dist(tip, from);
    (d > 1e-9).then_some((tip, ((tip.0 - from.0) / d, (tip.1 - from.1) / d)))
}

/// Strokes `path` with `pen`, its open ends taking the arrowheads.
pub(super) fn stroke(path: &[Segment], pen: &Pen, out: &mut Vec<Mark>) {
    let plain = |path: Vec<Segment>, width: f64| Mark::Stroke {
        path,
        paint: pen.paint.clone(),
        width,
        dash: pen.dash.clone(),
        cap: pen.cap,
        join: pen.join,
    };
    let headed = pen.start.is_some() || pen.end.is_some();
    if !headed && pen.compound == Compound::Single {
        out.push(plain(path.to_vec(), pen.width));
        return;
    }
    for (mut points, is_closed) in flatten(path) {
        let mut heads = Vec::new();
        if !is_closed && points.len() > 1 {
            if let Some(head) = pen.start {
                heads.push((head, shorten(&mut points, head.covers(pen.width))));
            }
            if let Some(head) = pen.end {
                points.reverse();
                heads.push((head, shorten(&mut points, head.covers(pen.width))));
                points.reverse();
            }
        }
        for &(aside, share) in pen.compound.lines() {
            let line = if aside == 0. {
                points.clone()
            } else {
                offset(&points, is_closed, aside * pen.width)
            };
            let line = if is_closed {
                closed(&line)
            } else {
                open(&line)
            };
            out.push(plain(line, pen.width * share));
        }
        for (head, place) in heads {
            if let Some((tip, along)) = place {
                head.draw(tip, along, pen, out);
            }
        }
    }
}

/// The dashes of a line by the name DrawingML gives them, in widths of
/// the line.
pub fn preset_dash(name: &str) -> &'static [f64] {
    match name {
        "dot" => &[1., 3.],
        "dash" => &[4., 3.],
        "lgDash" => &[8., 3.],
        "dashDot" => &[4., 3., 1., 3.],
        "lgDashDot" => &[8., 3., 1., 3.],
        "lgDashDotDot" => &[8., 3., 1., 3., 1., 3.],
        "sysDash" => &[3., 1.],
        "sysDot" => &[1., 1.],
        "sysDashDot" => &[3., 1., 1., 1.],
        "sysDashDotDot" => &[3., 1., 1., 1., 1., 1.],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::super::color::Rgba;
    use super::*;

    const PT: f64 = 4. / 3.;

    fn pen(width: f64, end: Option<Head>) -> Pen {
        Pen {
            paint: Paint::Solid(Rgba::BLACK),
            width: width * PT,
            dash: Vec::new(),
            cap: Cap::Flat,
            join: Join::Round,
            compound: Compound::Single,
            start: None,
            end,
        }
    }

    fn drawn(width: f64, kind: HeadKind, size: u8) -> Vec<Mark> {
        let head = Head {
            kind,
            width: size,
            length: size,
        };
        let mut out = Vec::new();
        let line = [Segment::Move((0., 0.)), Segment::Line((100. * PT, 0.))];
        stroke(&line, &pen(width, Some(head)), &mut out);
        out
    }

    /// Where the line stops and the corners of its head, in points.
    fn numbers(marks: &[Mark]) -> (f64, Vec<(f64, f64)>) {
        let points = |path: &[Segment]| {
            flatten(path)
                .into_iter()
                .flat_map(|(p, _)| p)
                .map(|(x, y)| {
                    let round = |v: f64| (v / PT * 100.).round() / 100.;
                    (round(x), round(y))
                })
                .collect::<Vec<_>>()
        };
        let paths: Vec<_> = marks
            .iter()
            .filter_map(|m| match m {
                Mark::Fill { path, .. } | Mark::Stroke { path, .. } => Some(points(path)),
                Mark::Text { .. } | Mark::Layer { .. } => None,
            })
            .collect();
        (paths[0].last().unwrap().0, paths[1].clone())
    }

    /// Measured on Excel's lines of 1.5 and 4.5 points in `shapes.xlsx`.
    #[test]
    fn arrowheads_are_the_size_excel_draws_them() {
        let (end, head) = numbers(&drawn(1.5, HeadKind::Triangle, 0));
        assert_eq!((end, head), (97., vec![(100., 0.), (96., 2.), (96., -2.)]));
        let (end, head) = numbers(&drawn(1.5, HeadKind::Triangle, 2));
        assert_eq!((end, head[1]), (91., (90., 5.)));
        let (end, head) = numbers(&drawn(4.5, HeadKind::Triangle, 1));
        assert_eq!((end, head[1]), (88.75, (86.5, 6.75)));
        let (end, head) = numbers(&drawn(1.5, HeadKind::Stealth, 1));
        assert_eq!((end, head[2]), (96., (96., 0.)));
        let (end, head) = numbers(&drawn(1.5, HeadKind::Diamond, 1));
        assert_eq!((end, head[0].0, head[2].0), (100., 97., 103.));
        // An open head is stroked, its corner's outer edge at the end.
        let (end, head) = numbers(&drawn(1.5, HeadKind::Open, 1));
        assert!((end - 98.5).abs() < 0.02, "{end}");
        assert!(
            (head[0].0 - 92.5).abs() < 0.02 && head[0].1 == 3.5,
            "{head:?}"
        );
    }

    #[test]
    fn a_compound_line_is_several() {
        let mut out = Vec::new();
        let line = [Segment::Move((0., 0.)), Segment::Line((100., 0.))];
        let pen = Pen {
            compound: Compound::ThinThick,
            ..pen(7.5, None)
        };
        stroke(&line, &pen, &mut out);
        let lines: Vec<(f64, f64)> = out
            .iter()
            .filter_map(|m| match m {
                Mark::Stroke { path, width, .. } => match path[0] {
                    Segment::Move((_, y)) => Some((y, *width)),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        // The thin one on the left as the line goes, which is up.
        assert_eq!(lines, [(-4., 2.), (2., 6.)]);
    }

    /// A line of very many points in one place is shortened for its head
    /// in one go, and stops where it would with two points.
    #[test]
    fn many_points_in_one_place_are_taken_off_at_once() {
        let mut points = vec![(0., 0.); 400_000];
        points.push((100., 0.));
        let started = std::time::Instant::now();
        let (tip, way) = shorten(&mut points, 10.).unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
        assert_eq!(points, [(10., 0.), (100., 0.)]);
        assert_eq!((tip, way), ((0., 0.), (-1., 0.)));
        let mut two = vec![(0., 0.), (100., 0.)];
        assert_eq!(shorten(&mut two, 10.), Some((tip, way)));
        assert_eq!(two, points);
    }
}
