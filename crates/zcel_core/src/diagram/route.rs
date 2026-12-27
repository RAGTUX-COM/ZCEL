//! Connectors: the lines and arrows between the shapes of a diagram, once
//! those have their places.

use std::collections::HashMap;

use super::definition::{Quantity as Q, Way, geometry};
use super::place::{Form, MM, Placer};
use super::walk::At;

/// How much of the way between two shapes an arrow leaves free at its
/// start and its end when nothing says.
const BEGIN_PAD: f64 = 0.22;
const END_PAD: f64 = 0.25;
/// The width Excel gives the box of a line that goes straight down, in
/// millimetres.
const THIN: f64 = 91_440. / MM;

pub(super) struct Route {
    /// In millimetres, before it is turned.
    pub place: [f64; 4],
    pub turn: f64,
    pub form: Form,
}

type Point = (f64, f64);

/// Every connector's way, by its shape.
pub(super) fn all(placer: &Placer<'_>) -> HashMap<usize, Route> {
    // The shapes a point has, by their names.
    let mut named: HashMap<(&str, usize), usize> = HashMap::new();
    for (n, made) in placer.walk.made.iter().enumerate() {
        if let At::Node(branch) = made.at {
            named.entry((&made.node.name, branch)).or_insert(n);
        }
    }
    (0..placer.walk.made.len())
        .filter(|n| placer.way(*n) == Way::Connector)
        .filter_map(|n| Some((n, route(placer, n, &named)?)))
        .collect()
}

/// The shapes a connector goes from and to.
fn ends(
    placer: &Placer<'_>,
    n: usize,
    named: &HashMap<(&str, usize), usize>,
) -> Option<(usize, usize)> {
    let at = placer.at(n);
    let branches = &placer.walk.tree.branches;
    let here = at.branch();
    let (from, to) = match at {
        At::Par(_) => (branches[here].parent, here),
        _ => {
            let beside = &branches[branches[here].parent].children;
            (
                here,
                beside[(branches[here].index + 1) % beside.len().max(1)],
            )
        }
    };
    let called = |key: &str, branch: usize| {
        let name = placer.param(n, key)?;
        // One in the frame next to it, when its own point has none.
        named.get(&(name, branch)).copied()
    };
    // Those before and after it in its frame, going round.
    let siblings = &placer.walk.made[placer.walk.made[n].parent?].children;
    let place = siblings.iter().position(|k| *k == n)?;
    let is_shape = |k: &usize| !matches!(placer.way(*k), Way::Connector | Way::Space);
    let mut round = siblings.iter().cycle().skip(place + 1).take(siblings.len());
    let after = round.find(|k| is_shape(k)).copied();
    let mut back = siblings.iter().rev().cycle();
    let mut back = back
        .by_ref()
        .skip(siblings.len() - place)
        .take(siblings.len());
    let before = back.find(|k| is_shape(k)).copied();
    let is_ring = placer.walk.made[n]
        .parent
        .is_some_and(|p| placer.way(p) == Way::Cycle);
    if is_ring && matches!(at, At::Par(_)) && placer.param(n, "srcNode").is_none() {
        // From the one in the middle to the one it is for.
        let first = siblings.iter().find(|k| is_shape(k)).copied();
        return Some((first?, after?));
    }
    // One down a tree comes from the shape that has it under it.
    let above = siblings
        .first()
        .and_then(|_| {
            let frame = placer.walk.made[n].parent?;
            let is_under = placer.way(frame) == Way::HierarchyChildren;
            let above = placer.walk.made[frame].parent.filter(|_| is_under)?;
            Some(solid(placer, above))
        })
        .filter(|_| matches!(at, At::Par(_)));
    let from = called("srcNode", from).or(above).or(before)?;
    let to = solid(placer, called("dstNode", to).or(after)?);
    let from = solid(placer, from);
    (from != to).then_some((from, to))
}

/// A frame's first shape that is one, or the frame itself.
fn solid(placer: &Placer<'_>, frame: usize) -> usize {
    let has_form = |k: usize| placer.shape(k).is_some_and(|s| s.form.is_some());
    let made = &placer.walk.made;
    let mut k = frame;
    while k < made.len() && (k == frame || made[k].parent.is_some_and(|p| p >= frame)) {
        if has_form(k) && placer.way(k) != Way::Connector {
            return k;
        }
        k += 1;
    }
    frame
}

/// A point on the edge of a shape by its DrawingML name, and the way it
/// faces.
fn site(name: &str, [x, y, w, h]: [f64; 4]) -> Option<(Point, Point)> {
    let (mx, my) = (x + w / 2., y + h / 2.);
    Some(match name {
        "bCtr" => ((mx, y + h), (0., 1.)),
        "tCtr" => ((mx, y), (0., -1.)),
        "midL" => ((x, my), (-1., 0.)),
        "midR" => ((x + w, my), (1., 0.)),
        "ctr" => ((mx, my), (0., 0.)),
        "tL" => ((x, y), (-1., 0.)),
        "tR" => ((x + w, y), (1., 0.)),
        "bL" => ((x, y + h), (-1., 0.)),
        "bR" => ((x + w, y + h), (1., 0.)),
        _ => return None,
    })
}

/// Where the line from the middle of a shape towards `to` leaves it.
fn edge([x, y, w, h]: [f64; 4], round: bool, to: Point) -> Point {
    let (mx, my) = (x + w / 2., y + h / 2.);
    let (dx, dy) = (to.0 - mx, to.1 - my);
    if dx.hypot(dy) < 1e-9 {
        return (mx, my);
    }
    let reach = match round {
        true => 1. / (dx / (w / 2.).max(1e-9)).hypot(dy / (h / 2.).max(1e-9)),
        false => {
            let across = w / 2. / dx.abs().max(1e-9);
            let down = h / 2. / dy.abs().max(1e-9);
            across.min(down)
        }
    };
    (mx + dx * reach, my + dy * reach)
}

fn middle([x, y, w, h]: [f64; 4]) -> Point {
    (x + w / 2., y + h / 2.)
}

fn route(placer: &Placer<'_>, n: usize, named: &HashMap<(&str, usize), usize>) -> Option<Route> {
    let (from, to) = ends(placer, n, named)?;
    let (a, b) = (placer.rects[from], placer.rects[to]);
    let (ma, mb) = (middle(a), middle(b));
    let flat = placer.param(n, "dim") == Some("1D");
    // The nearest of the sites a definition allows.
    let nearest = |names: Option<&str>, rect: [f64; 4], other: Point| {
        let sites = names?.split_whitespace();
        let sites = sites.filter_map(|name| site(name.trim_matches(','), rect));
        sites.min_by(|(p, _), (q, _)| {
            let far = |p: &Point| (p.0 - other.0).hypot(p.1 - other.1);
            far(p).total_cmp(&far(q))
        })
    };
    let begin = nearest(placer.param(n, "begPts"), a, mb);
    let end = nearest(placer.param(n, "endPts"), b, begin.map_or(ma, |s| s.0));
    let ring = ring_of(placer, n, (from, to));
    let is_radial = |key: &str| placer.param(n, key) == Some("radial");
    let on_ring = |turn: f64| ring.as_ref().map(|r| r.at(turn));
    let (start, stop) = (
        begin
            .map(|s| s.0)
            .or_else(|| on_ring(ring.as_ref()?.first).filter(|_| is_radial("begPts")))
            .unwrap_or_else(|| edge(a, placer.is_round(from), mb)),
        end.map(|s| s.0)
            .or_else(|| on_ring(ring.as_ref()?.last).filter(|_| is_radial("endPts")))
            .unwrap_or_else(|| edge(b, placer.is_round(to), ma)),
    );
    let bends = placer.param(n, "connRout") == Some("bend");
    let curved = matches!(placer.param(n, "connRout"), Some("curve" | "longCurve"));
    let heads = (
        placer.param(n, "begSty") == Some("arr"),
        placer.param(n, "endSty").unwrap_or("arr") == "arr",
    );
    if flat && bends {
        let down = begin.map_or((0., 0.), |s| s.1);
        let up = end.map_or((0., 0.), |s| s.1);
        return Some(bent(placer, n, (start, down), (stop, up), heads));
    }
    let (dx, dy) = (stop.0 - start.0, stop.1 - start.1);
    let far = dx.hypot(dy);
    let pad = |what: Q, usual: f64, far: f64| {
        let own = placer.walk.made[n].constraints.iter().rev();
        let own = own.filter(|c| c.what == what).find_map(|c| match &c.from {
            Some((Q::Distance, _)) => Some(c.factor * far),
            None => Some(c.value),
            _ => placer.values[n].get(what),
        });
        own.unwrap_or(usual * far)
    };
    let pads = |far: f64| {
        (
            pad(Q::BeginPad, BEGIN_PAD, far),
            pad(Q::EndPad, END_PAD, far),
        )
    };
    if curved && let Some(ring) = &ring {
        let far = ring.radius * (ring.last - ring.first).to_radians().abs();
        let (before, after) = pads(far);
        let turns = |long: f64| (long / ring.radius.max(1e-9)).to_degrees();
        let ends = (turns(before), turns(after));
        return Some(match flat {
            true => arc(ring, ends, heads),
            false => arrow_round(placer, n, ring, ends),
        });
    }
    let (before, after) = pads(far);
    let long = (far - before - after).max(far * 0.02).max(0.01);
    let way = match far > 1e-9 {
        true => (dx / far, dy / far),
        false => (1., 0.),
    };
    let from = before + long / 2.;
    let centre = (start.0 + way.0 * from, start.1 + way.1 * from);
    let turn = way.1.atan2(way.0).to_degrees().rem_euclid(360.);
    if flat {
        let high = placer.values[n].get(Q::Height).unwrap_or(0.);
        return Some(Route {
            place: [centre.0 - long / 2., centre.1 - high / 2., long, high],
            turn,
            form: Form::Line {
                points: vec![(0., high * MM / 2.), (long * MM, high * MM / 2.)],
                heads,
                arc: None,
            },
        });
    }
    let high = placer.values[n].get(Q::Height).unwrap_or(long);
    // A shape of the definition's own, in the middle of the way.
    let own = placer
        .shape(n)
        .filter(|s| s.form.as_deref() != Some("conn"));
    if let Some((shape, own)) = own.and_then(|s| Some((s, s.geometry()?))) {
        let wide = placer.values[n].get(Q::Width).unwrap_or(long);
        return Some(Route {
            place: [centre.0 - wide / 2., centre.1 - high / 2., wide, high],
            turn: (turn + shape.turn).rem_euclid(360.),
            form: Form::Shape(own),
        });
    }
    let both = placer.param(n, "begSty") == Some("arr") && heads.1;
    let none = !heads.1 && !heads.0;
    // A definition may give the parts of the arrow each their size.
    let of = |what: Q| placer.values[n].get(what).filter(|v| *v > 0.);
    let (high, body, head) = match of(Q::ArrowHeight) {
        Some(high) => {
            let body = of(Q::StemThickness).map_or(0.6, |s| s / high);
            let head = of(Q::ArrowWidth).unwrap_or(high / 2.);
            (high, body, head / high.min(long))
        }
        None => (high, 0.6, 0.5),
    };
    let adjusts = [(1, body), (2, head)];
    let form = match (both, none) {
        (true, _) => geometry("leftRightArrow", &adjusts),
        (_, true) => geometry("rect", &[]),
        _ => geometry("rightArrow", &adjusts),
    };
    Some(Route {
        place: [centre.0 - long / 2., centre.1 - high / 2., long, high],
        turn,
        form: Form::Shape(form),
    })
}

/// A line that goes on as its start faces, across, and into its end.
fn bent(
    placer: &Placer<'_>,
    n: usize,
    (start, down): (Point, Point),
    (stop, up): (Point, Point),
    heads: (bool, bool),
) -> Route {
    let along = down.1 != 0.;
    let into = up.1 != 0.;
    let points = if along != into && (down != (0., 0.)) && (up != (0., 0.)) {
        // One corner.
        let corner = if along {
            (start.0, stop.1)
        } else {
            (stop.0, start.1)
        };
        vec![start, corner, stop]
    } else {
        // Two, a set way before the end or after the start.
        let bend = placer.values[n].get(Q::BendDistance);
        let (s, e) = if along {
            (start.1, stop.1)
        } else {
            (start.0, stop.0)
        };
        let far = (e - s).abs();
        let bend = bend.unwrap_or(far / 2.).clamp(0., far);
        let sign = if e >= s { 1. } else { -1. };
        let at = match placer.param(n, "bendPt") {
            Some("beg") => s + sign * bend,
            Some("end") => e - sign * bend,
            _ => f64::midpoint(s, e),
        };
        match along {
            true => vec![start, (start.0, at), (stop.0, at), stop],
            false => vec![start, (at, start.1), (at, stop.1), stop],
        }
    };
    let xs = points.iter().map(|p| p.0);
    let ys = points.iter().map(|p| p.1);
    let (l, r) = (
        xs.clone().fold(f64::INFINITY, f64::min),
        xs.fold(f64::NEG_INFINITY, f64::max),
    );
    let (t, b) = (
        ys.clone().fold(f64::INFINITY, f64::min),
        ys.fold(f64::NEG_INFINITY, f64::max),
    );
    let (mut place, mut points) = ([l, t, r - l, b - t], points);
    // One that goes straight is in the middle of a narrow box.
    if place[2] < 0.03 {
        points = vec![start, (start.0, stop.1)];
        place = [start.0 - THIN / 2., t, THIN, b - t];
    } else if place[3] < 0.03 {
        points = vec![start, (stop.0, start.1)];
        place = [l, start.1 - THIN / 2., r - l, THIN];
    }
    let points = points.into_iter();
    let points = points.map(|(x, y)| ((x - place[0]) * MM, (y - place[1]) * MM));
    Route {
        form: Form::Line {
            points: points.collect(),
            heads,
            arc: None,
        },
        place,
        turn: 0.,
    }
}

/// The circle the shapes of a cycle stand on, between two of them: angles
/// are in degrees clockwise from the right.
struct Ring {
    centre: Point,
    radius: f64,
    /// Where it leaves the one shape and where it comes to the other.
    first: f64,
    last: f64,
}

impl Ring {
    fn at(&self, turn: f64) -> Point {
        let (sin, cos) = turn.to_radians().sin_cos();
        (
            self.centre.0 + self.radius * cos,
            self.centre.1 + self.radius * sin,
        )
    }

    fn is_backwards(&self) -> bool {
        self.last < self.first
    }
}

fn ring_of(placer: &Placer<'_>, n: usize, (from, to): (usize, usize)) -> Option<Ring> {
    let cycle = placer.walk.made[n].parent?;
    if placer.way(cycle) != Way::Cycle {
        return None;
    }
    let values = &placer.values[cycle];
    let radius = values.get(Q::Diameter)? / 2.;
    let centre = (values.get(Q::CenterX)?, values.get(Q::CenterY)?);
    let angle = |p: Point| (p.1 - centre.1).atan2(p.0 - centre.0).to_degrees();
    let backwards = placer.number(cycle, "spanAng").unwrap_or(360.) < 0.;
    let start = angle(middle(placer.rects[from]));
    let end = angle(middle(placer.rects[to]));
    let whole = match backwards {
        true => -(start - end).rem_euclid(360.),
        false => (end - start).rem_euclid(360.),
    };
    let ring = Ring {
        centre,
        radius,
        first: start,
        last: start + whole,
    };
    let inside = |k: usize, turn: f64| {
        let p = ring.at(turn);
        let [x, y, w, h] = placer.rects[k];
        let (dx, dy) = (p.0 - x - w / 2., p.1 - y - h / 2.);
        match placer.is_round(k) {
            true => (dx / (w / 2.).max(1e-9)).hypot(dy / (h / 2.).max(1e-9)) < 1.,
            false => dx.abs() < w / 2. && dy.abs() < h / 2.,
        }
    };
    let steps = 1440;
    let turn_at = |i: i32| start + whole * f64::from(i) / f64::from(steps);
    let leaves = (0..steps).find(|i| !inside(from, turn_at(*i)))?;
    let enters = (leaves..=steps).find(|i| inside(to, turn_at(*i)))?;
    Some(Ring {
        first: turn_at(leaves),
        last: turn_at(enters),
        ..ring
    })
}

/// A line on a ring, `ends` degrees short of the shapes.
fn arc(ring: &Ring, ends: (f64, f64), heads: (bool, bool)) -> Route {
    let sign = if ring.is_backwards() { -1. } else { 1. };
    let (first, last) = (ring.first + sign * ends.0, ring.last - sign * ends.1);
    let (r, side) = (ring.radius, ring.radius * 2.);
    let corner = (ring.centre.0 - r, ring.centre.1 - r);
    let on = |turn: f64| {
        let (x, y) = ring.at(turn);
        ((x - corner.0) * MM, (y - corner.1) * MM)
    };
    Route {
        place: [corner.0, corner.1, side, side],
        turn: 0.,
        form: Form::Line {
            points: vec![on(first), on(last)],
            heads,
            arc: Some([r * MM, r * MM, r * MM, first, last - first]),
        },
    }
}

/// An arrow bent round a ring. Its parts are the shares of its height that
/// Excel's have.
fn arrow_round(placer: &Placer<'_>, n: usize, ring: &Ring, ends: (f64, f64)) -> Route {
    let high = placer.values[n].get(Q::Height).unwrap_or(ring.radius / 4.);
    let high = high.clamp(0.01, ring.radius.max(0.02));
    let sign = if ring.is_backwards() { -1. } else { 1. };
    let (first, last) = (ring.first + sign * ends.0, ring.last - sign * ends.1);
    let head = (high / 2. / ring.radius.max(1e-9)).to_degrees();
    let head = head.min((last - first).abs() / 2.);
    // The middle of the arrow is a little within the ring.
    let half = ring.radius - 0.05 * high + 0.7 * high;
    let side = half * 2.;
    let name = match ring.is_backwards() {
        true => "leftCircularArrow",
        false => "circularArrow",
    };
    let adjusts = [
        (1, 0.6 * high / side),
        (2, sign * head),
        (3, (last - sign * head).rem_euclid(360.)),
        (4, first.rem_euclid(360.)),
        (5, 0.7 * high / side),
    ];
    Route {
        place: [ring.centre.0 - half, ring.centre.1 - half, side, side],
        turn: 0.,
        form: Form::Shape(geometry(name, &adjusts)),
    }
}
