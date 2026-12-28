//! The outlines of shapes: OpenDocument's enhanced geometry, a path whose
//! numbers are worked out from formulas over the shape's size and its
//! adjustments, and the paths SVG has. What comes out is for a shape of the
//! size it has.

use std::collections::HashMap;

use zcel_core::shape::geometry::PathFill;
use zcel_core::shape::mark::{Affine, Point, Segment};

use super::super::xml::Node;

/// Formulas that name others and brackets inside one another past this
/// many mean a file made to overflow something. A formula that names one
/// before it goes no deeper: that one is worked out already.
const MAX_DEPTH: usize = 150;

/// The longest path that is read, in bytes and in what it draws: a few
/// bytes can ask for four curves.
pub(super) const MAX_PATH: usize = 4 << 20;
pub(super) const MAX_SEGMENTS: usize = 400_000;

/// A path of this many bytes that draws nothing is one that was too long.
pub(super) const LONG: usize = MAX_SEGMENTS;

/// The most points that lines can be joined at.
const MAX_SITES: usize = 1000;

/// A part of an outline.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Part {
    pub fill: PathFill,
    pub stroked: bool,
    pub segments: Vec<Segment>,
    /// Which of the paths it is, those that draw nothing counted too.
    place: usize,
}

impl Part {
    fn new() -> Self {
        Self::of(PathFill::Norm, Vec::new())
    }

    pub(super) fn of(fill: PathFill, segments: Vec<Segment>) -> Self {
        Self {
            fill,
            stroked: true,
            segments,
            place: 0,
        }
    }
}

/// An outline in the units of the size it was asked for.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Outline {
    pub parts: Vec<Part>,
    /// Left, top, right and bottom of where text goes.
    pub text: [f64; 4],
    pub sites: Vec<Point>,
}

/// The numbers of a list with spaces or commas between them.
pub(super) fn numbers(text: &str) -> Vec<f64> {
    text.split([' ', ',', '\t', '\n', '\r'])
        .filter_map(|n| n.parse().ok())
        .filter(|n: &f64| n.is_finite())
        .collect()
}

/// The left, top, width and height of an `svg:viewBox`.
pub(super) fn view_box(text: Option<&str>) -> Option<[f64; 4]> {
    let list = numbers(text?);
    let [x, y, w, h] = list.get(..4)?.try_into().ok()?;
    (w > 0. && h > 0.).then_some([x, y, w, h])
}

/// What formulas are worked out with.
struct Values<'a> {
    formulas: HashMap<&'a str, &'a str>,
    /// `None` while it is being worked out: one that needs itself is zero.
    known: HashMap<&'a str, Option<f64>>,
    modifiers: Vec<f64>,
    constants: [(&'static str, f64); 14],
    depth: usize,
}

impl<'a> Values<'a> {
    fn named(&mut self, name: &str) -> f64 {
        let Some((&name, &formula)) = self.formulas.get_key_value(name) else {
            return 0.;
        };
        if let Some(known) = self.known.get(name) {
            return known.unwrap_or(0.);
        }
        if self.depth >= MAX_DEPTH {
            return 0.;
        }
        self.depth += 1;
        self.known.insert(name, None);
        let mut reader = Formula {
            rest: formula,
            values: self,
        };
        let value = reader.sum();
        self.depth -= 1;
        self.known.insert(name, Some(value));
        value
    }

    fn modifier(&self, digits: &str) -> f64 {
        let at = digits.parse::<usize>().ok();
        at.and_then(|at| self.modifiers.get(at))
            .copied()
            .unwrap_or(0.)
    }
}

/// How much of `text` is a number without a sign.
fn number_len(text: &str) -> usize {
    let bytes = text.as_bytes();
    let digits = |mut at: usize| {
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        at
    };
    let mut end = digits(0);
    if bytes.get(end) == Some(&b'.') {
        end = digits(end + 1);
    }
    if end > 0 && matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let after = digits(end + 1 + sign);
        if after > end + 1 + sign {
            end = after;
        }
    }
    end
}

/// A formula as it is read.
struct Formula<'v, 'a> {
    rest: &'a str,
    values: &'v mut Values<'a>,
}

impl Formula<'_, '_> {
    fn next(&mut self, wanted: char) -> bool {
        self.rest = self.rest.trim_start();
        match self.rest.strip_prefix(wanted) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn sum(&mut self) -> f64 {
        let mut out = self.product();
        loop {
            if self.next('+') {
                out += self.product();
            } else if self.next('-') {
                out -= self.product();
            } else {
                return if out.is_finite() { out } else { 0. };
            }
        }
    }

    fn product(&mut self) -> f64 {
        let mut out = self.one();
        loop {
            if self.next('*') {
                out *= self.one();
            } else if self.next('/') {
                let by = self.one();
                out = if by == 0. { 0. } else { out / by };
            } else {
                return out;
            }
        }
    }

    fn one(&mut self) -> f64 {
        let mut minus = false;
        while self.next('-') {
            minus = !minus;
        }
        let value = self.plain();
        if minus { -value } else { value }
    }

    fn plain(&mut self) -> f64 {
        if self.next('(') {
            return self.arguments()[0];
        }
        if self.next('?') {
            let (name, rest) = self.rest.split_at(name_len(self.rest));
            self.rest = rest;
            return self.values.named(name);
        }
        if self.next('$') {
            let (digits, rest) = self.rest.split_at(number_len(self.rest));
            self.rest = rest;
            return self.values.modifier(digits);
        }
        let long = number_len(self.rest);
        if long > 0 {
            let (number, rest) = self.rest.split_at(long);
            self.rest = rest;
            return number.parse().unwrap_or(0.);
        }
        let (name, rest) = self.rest.split_at(name_len(self.rest));
        if name.is_empty() {
            // Nothing a formula has: the rest of it counts for nothing.
            self.rest = "";
            return 0.;
        }
        self.rest = rest;
        if !self.next('(') {
            let constants = &self.values.constants;
            let found = constants.iter().find(|(n, _)| *n == name);
            return found.map_or(0., |(_, value)| *value);
        }
        let [x, y, z] = self.arguments();
        match name {
            "abs" => x.abs(),
            "sqrt" => x.max(0.).sqrt(),
            "sin" => x.sin(),
            "cos" => x.cos(),
            "tan" => x.tan(),
            "atan" => x.atan(),
            "atan2" => x.atan2(y),
            "min" => x.min(y),
            "max" => x.max(y),
            "if" => {
                if x > 0. {
                    y
                } else {
                    z
                }
            }
            _ => 0.,
        }
    }

    /// What is in brackets, the first of which is read.
    fn arguments(&mut self) -> [f64; 3] {
        let mut out = [0.; 3];
        if self.values.depth >= MAX_DEPTH {
            self.rest = "";
            return out;
        }
        self.values.depth += 1;
        let mut at = 0;
        loop {
            let value = self.sum();
            if let Some(place) = out.get_mut(at) {
                *place = value;
            }
            at += 1;
            if !self.next(',') {
                break;
            }
        }
        self.next(')');
        self.values.depth -= 1;
        out
    }
}

/// How much of `text` is a name.
fn name_len(text: &str) -> usize {
    text.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(text.len())
}

/// The outline an enhanced geometry gives a shape `w` by `h`; `None`
/// without a path.
pub(super) fn enhanced(node: &Node, w: f64, h: f64) -> Option<Outline> {
    // LibreOffice writes a path twice when it has commands OpenDocument
    // has not: without them, and whole.
    let path = node
        .get("drawooo:enhanced-path")
        .or_else(|| node.get("draw:enhanced-path"))
        .filter(|p| p.len() <= MAX_PATH)?;
    let kind = node.get("draw:type").unwrap_or_default();
    let view = node.get("svg:viewBox");
    let [left, top, own_w, own_h] = view_box(view).unwrap_or_else(|| {
        // An empty box is one of hundredths of a millimetre.
        let empty = view.is_some_and(|v| numbers(v) == [0.; 4]) && kind.starts_with("ooxml-");
        if empty && w > 0. && h > 0. {
            [0., 0., w / 360., h / 360.]
        } else {
            [0., 0., 21_600., 21_600.]
        }
    });
    // A geometry with a point it is stretched at has more room the way the
    // shape is longer than its box, instead of being pulled wide.
    let stretch = |name: &str| node.get(name).and_then(|n| n.parse::<f64>().ok());
    let (at_x, at_y) = (
        stretch("draw:path-stretchpoint-x"),
        stretch("draw:path-stretchpoint-y"),
    );
    let ratio = (w * own_h) / (h * own_w);
    let more = |at: Option<f64>, ratio: f64| {
        at.filter(|_| ratio.is_finite() && ratio > 1.)
            .map_or(1., |_| ratio)
    };
    let (room_w, room_h) = (own_w * more(at_x, ratio), own_h * more(at_y, 1. / ratio));
    let flag = |name: &str| f64::from(u8::from(node.get(name) != Some("false")));
    let mut values = Values {
        formulas: node
            .all("draw:equation")
            .filter_map(|e| Some((e.get("draw:name")?, e.get("draw:formula")?)))
            .collect(),
        known: HashMap::new(),
        modifiers: numbers(node.get("draw:modifiers").unwrap_or_default()),
        constants: [
            ("left", left),
            ("top", top),
            ("right", left + room_w),
            ("bottom", top + room_h),
            ("width", own_w),
            ("height", own_h),
            ("xstretch", at_x.unwrap_or(0.)),
            ("ystretch", at_y.unwrap_or(0.)),
            ("pi", std::f64::consts::PI),
            ("hasstroke", flag("draw:stroke")),
            ("hasfill", flag("draw:fill")),
            // In hundredths of a millimetre.
            ("logwidth", w / 360.),
            ("logheight", h / 360.),
            ("e", std::f64::consts::E),
        ],
        depth: 0,
    };
    // In their order, so that each finds those it needs worked out.
    for equation in node.all("draw:equation") {
        if let Some(name) = equation.get("draw:name") {
            values.named(name);
        }
    }

    let mut reader = Steps::new(words(path, &mut values));
    if kind.starts_with("mso") {
        reader.swings = Some(if kind == "mso-spt143" { 1. } else { 65_536. });
    }
    reader.read((own_w, room_w), (own_h, room_h));
    if reader.count > MAX_SEGMENTS {
        return None;
    }
    let to_shape = Affine::translate(-left, -top).then(Affine::scale(w / room_w, h / room_h));
    // Each path can have a box of its own.
    let boxes = numbers(node.get("drawooo:sub-view-size").unwrap_or_default());
    let to_shape = |place: usize| match boxes.as_chunks::<2>().0.get(place) {
        Some([own_w, own_h]) if *own_w > 0. && *own_h > 0. => Affine::scale(w / own_w, h / own_h),
        _ => to_shape,
    };
    let mut parts = reader.parts;
    for part in &mut parts {
        part.segments = to_shape(part.place).path(&part.segments);
    }
    let to_shape = to_shape(0);
    let points = |text: Option<&str>, values: &mut Values<'_>| -> Vec<Point> {
        let text = text.filter(|t| t.len() <= MAX_PATH).unwrap_or_default();
        let list = plain_numbers(&words(text, values));
        let mut out = Vec::with_capacity(list.len() / 2);
        for pair in list.as_chunks::<2>().0 {
            let edge = |v: f64, own: f64, room: f64| if v == own { room } else { v };
            out.push(to_shape.apply((edge(pair[0], own_w, room_w), edge(pair[1], own_h, room_h))));
        }
        out
    };
    let text = match points(node.get("draw:text-areas"), &mut values)[..] {
        [from, to, ..] if to.0 > from.0 && to.1 > from.1 => [from.0, from.1, to.0, to.1],
        _ => [0., 0., w, h],
    };
    let mut sites = points(node.get("draw:glue-points"), &mut values);
    sites.truncate(MAX_SITES);
    Some(Outline { parts, text, sites })
}

/// A word of a path.
#[derive(Debug, Clone, Copy)]
enum Word {
    Step(char),
    /// A number, and whether it stands there itself.
    Number(f64, bool),
}

fn plain_numbers(words: &[Word]) -> Vec<f64> {
    let number = |w: &Word| match w {
        Word::Number(n, _) => Some(*n),
        Word::Step(_) => None,
    };
    words.iter().filter_map(number).collect()
}

fn words(mut text: &str, values: &mut Values<'_>) -> Vec<Word> {
    let mut out = Vec::new();
    while let Some(c) = text.chars().next() {
        let after = &text[c.len_utf8()..];
        match c {
            '?' => {
                let (name, rest) = after.split_at(name_len(after));
                out.push(Word::Number(values.named(name), false));
                text = rest;
            }
            '$' => {
                let (digits, rest) = after.split_at(number_len(after));
                out.push(Word::Number(values.modifier(digits), false));
                text = rest;
            }
            '-' | '+' | '.' | '0'..='9' => {
                let signed = matches!(c, '-' | '+');
                let long = number_len(if signed { after } else { text }) + usize::from(signed);
                let (number, rest) = text.split_at(long.max(1));
                let value = number.parse().unwrap_or(0.);
                out.push(Word::Number(value, true));
                text = rest;
            }
            _ => {
                if c.is_ascii_alphabetic() {
                    out.push(Word::Step(c));
                }
                text = after;
            }
        }
    }
    out
}

/// A path as it is drawn.
struct Steps {
    words: Vec<Word>,
    parts: Vec<Part>,
    part: Part,
    now: Point,
    start: Point,
    /// How many segments were made.
    count: usize,
    /// For shapes of `.xls` files: how much a degree is. Their arcs say
    /// how far they go against the clock, not where to.
    swings: Option<f64>,
}

impl Steps {
    fn new(words: Vec<Word>) -> Self {
        Self {
            words,
            parts: Vec::new(),
            part: Part::new(),
            now: (0., 0.),
            start: (0., 0.),
            count: 0,
            swings: None,
        }
    }

    fn finish_part(&mut self) {
        let place = self.part.place + 1;
        let next = Part {
            place,
            ..Part::new()
        };
        let part = std::mem::replace(&mut self.part, next);
        if !part.segments.is_empty() {
            self.parts.push(part);
        }
    }

    /// What there is to draw, or no more once it is too much.
    fn push(&mut self, segment: Segment) {
        self.count += 1;
        if self.count <= MAX_SEGMENTS {
            self.part.segments.push(segment);
        }
    }

    fn line(&mut self, to: Point, only_move: bool) {
        if only_move {
            self.start = to;
            self.push(Segment::Move(to));
        } else {
            self.push(Segment::Line(to));
        }
        self.now = to;
    }

    /// Goes on along an ellipse about `center`, from one parameter of it
    /// to another.
    fn arc(&mut self, center: Point, (rx, ry): Point, from: f64, to: f64) {
        let pieces = ((to - from).abs() / std::f64::consts::FRAC_PI_2 - 1e-9)
            .ceil()
            .clamp(1., 4.) as usize;
        let step = (to - from) / pieces as f64;
        let k = 4. / 3. * (step / 4.).tan();
        for i in 0..pieces {
            let (a, b) = (from + step * i as f64, from + step * (i + 1) as f64);
            let at = |t: f64| (center.0 + rx * t.cos(), center.1 + ry * t.sin());
            let (p, q) = (at(a), at(b));
            self.push(Segment::Cubic(
                (p.0 - k * rx * a.sin(), p.1 + k * ry * a.cos()),
                (q.0 + k * rx * b.sin(), q.1 - k * ry * b.cos()),
                q,
            ));
            self.now = q;
        }
    }

    /// The steps of an enhanced path. A number that is the box's own width
    /// or height is that of the room there is.
    fn read(&mut self, width: (f64, f64), height: (f64, f64)) {
        use std::f64::consts::{FRAC_PI_2, TAU};
        let words = std::mem::take(&mut self.words);
        let mut at = 0;
        while at < words.len() {
            let Word::Step(step) = words[at] else {
                at += 1;
                continue;
            };
            at += 1;
            let size = match step {
                'M' | 'L' | 'X' | 'Y' => 2,
                'Q' | 'G' => 4,
                'C' | 'T' | 'U' => 6,
                'A' | 'B' | 'W' | 'V' => 8,
                'Z' => {
                    self.push(Segment::Close);
                    self.now = self.start;
                    continue;
                }
                'N' => {
                    self.finish_part();
                    continue;
                }
                'F' | 'H' | 'I' | 'J' | 'K' => {
                    self.part.fill = match step {
                        'F' => PathFill::None,
                        'H' => PathFill::Darken,
                        'I' => PathFill::DarkenLess,
                        'J' => PathFill::Lighten,
                        _ => PathFill::LightenLess,
                    };
                    continue;
                }
                'S' => {
                    self.part.stroked = false;
                    continue;
                }
                _ => continue,
            };
            let mut round = 0;
            loop {
                let mut n = [0.; 8];
                let mut found = 0;
                while found < size
                    && let Some(Word::Number(value, itself)) = words.get(at + found)
                {
                    let across = found % 2 == 0;
                    let (own, room) = if across { width } else { height };
                    // Angles are no places.
                    let place = !matches!((step, found), ('G', _) | ('T' | 'U', 4..));
                    n[found] = if *itself && place && *value == own {
                        room
                    } else {
                        *value
                    };
                    found += 1;
                }
                if found < size {
                    at += found;
                    break;
                }
                at += size;
                let p = |i: usize| (n[i], n[i + 1]);
                match step {
                    'M' => self.line(p(0), true),
                    'L' => self.line(p(0), false),
                    'C' => {
                        self.push(Segment::Cubic(p(0), p(2), p(4)));
                        self.now = p(4);
                    }
                    'Q' => {
                        let toward = |a: Point, c: Point| {
                            (a.0 + (c.0 - a.0) * 2. / 3., a.1 + (c.1 - a.1) * 2. / 3.)
                        };
                        let (c, to) = (p(0), p(2));
                        self.push(Segment::Cubic(toward(self.now, c), toward(to, c), to));
                        self.now = to;
                    }
                    'T' | 'U' => {
                        let (center, radii) = (p(0), p(2));
                        let (from, to) = match self.swings {
                            Some(degree) => {
                                let swing = (n[5] / degree).clamp(-360., 360.);
                                let from = -n[4] / degree;
                                (from.to_radians(), (from - swing).to_radians())
                            }
                            None => {
                                let from = leg(radii, n[4]);
                                let turns = (n[5] - n[4]) / 360.;
                                let whole = turns != 0. && (turns - turns.round()).abs() < 1e-9;
                                let on = (leg(radii, n[5]) - from).rem_euclid(TAU);
                                (from, from + if whole { TAU } else { on })
                            }
                        };
                        let start = (
                            center.0 + radii.0 * from.cos(),
                            center.1 + radii.1 * from.sin(),
                        );
                        self.line(start, step == 'U');
                        self.arc(center, radii, from, to);
                    }
                    'A' | 'B' | 'W' | 'V' => {
                        let (a, b) = (p(0), p(2));
                        let center = ((a.0 + b.0) / 2., (a.1 + b.1) / 2.);
                        let radii = ((b.0 - a.0).abs() / 2., (b.1 - a.1).abs() / 2.);
                        let angle = |to: Point| {
                            let (dx, dy) = (to.0 - center.0, to.1 - center.1);
                            (dy * radii.0).atan2(dx * radii.1)
                        };
                        let (from, mut to) = (angle(p(4)), angle(p(6)));
                        let clockwise = matches!(step, 'W' | 'V');
                        // Two ends in one place are the whole way round.
                        if clockwise && to <= from + 1e-9 {
                            to += TAU;
                        } else if !clockwise && to >= from - 1e-9 {
                            to -= TAU;
                        }
                        let start = (
                            center.0 + radii.0 * from.cos(),
                            center.1 + radii.1 * from.sin(),
                        );
                        let only_move = matches!(step, 'B' | 'V') || self.part.segments.is_empty();
                        self.line(start, only_move);
                        self.arc(center, radii, from, to);
                    }
                    'X' | 'Y' => {
                        let to = p(0);
                        let (dx, dy) = (to.0 - self.now.0, to.1 - self.now.1);
                        // A quarter that starts across, then one that
                        // starts down, in turn.
                        let across = (step == 'X') == (round % 2 == 0);
                        let k = 4. / 3. * (FRAC_PI_2 / 4.).tan();
                        let (a, b) = if across {
                            ((self.now.0 + dx * k, self.now.1), (to.0, to.1 - dy * k))
                        } else {
                            ((self.now.0, self.now.1 + dy * k), (to.0 - dx * k, to.1))
                        };
                        self.push(Segment::Cubic(a, b, to));
                        self.now = to;
                    }
                    _ => {
                        // As DrawingML has arcs, in degrees.
                        let radii = p(0);
                        let parameter = |angle: f64| {
                            let turns = (angle / TAU).round() * TAU;
                            let (sin, cos) = (angle - turns).sin_cos();
                            turns + (radii.0 * sin).atan2(radii.1 * cos)
                        };
                        let from = parameter(n[2].to_radians());
                        let swing = n[3].clamp(-360., 360.).to_radians();
                        let to = if swing.abs() >= TAU - 1e-9 {
                            from + swing
                        } else {
                            parameter(n[2].to_radians() + swing)
                        };
                        let center = (
                            self.now.0 - radii.0 * from.cos(),
                            self.now.1 - radii.1 * from.sin(),
                        );
                        self.arc(center, radii, from, to);
                    }
                }
                round += 1;
                if !matches!(words.get(at), Some(Word::Number(..))) {
                    break;
                }
            }
        }
        self.finish_part();
    }
}

/// The parameter of the point where the leg of an angle in degrees meets
/// an ellipse.
fn leg((rx, ry): Point, angle: f64) -> f64 {
    let (sin, cos) = angle.rem_euclid(360.).to_radians().sin_cos();
    (rx * sin).atan2(ry * cos)
}

/// The curves of an arc of SVG: its radii, how they are turned, whether it
/// is the long way round and whether that is clockwise.
fn svg_arc(from: Point, n: &[f64; 7], to: Point) -> Vec<Segment> {
    let (rx, ry) = (n[0].abs(), n[1].abs());
    if rx == 0. || ry == 0. || from == to {
        return vec![Segment::Line(to)];
    }
    // In a plane where the ellipse is a circle of one about its middle.
    let to_plane = Affine::rotate(-n[2]).then(Affine::scale(1. / rx, 1. / ry));
    let (a, b) = (to_plane.apply(from), to_plane.apply(to));
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let half = dx.hypot(dy) / 2.;
    // One too small to reach is as large as it must be.
    let radius = half.max(1.);
    let off = (radius * radius - half * half).max(0.).sqrt() / (2. * half);
    let off = if (n[3] != 0.) == (n[4] != 0.) {
        off
    } else {
        -off
    };
    let center = ((a.0 + b.0) / 2. + dy * off, (a.1 + b.1) / 2. - dx * off);
    let angle = |p: Point| (p.1 - center.1).atan2(p.0 - center.0);
    let (start, mut end) = (angle(a), angle(b));
    let whole = std::f64::consts::TAU;
    if n[4] != 0. && end < start {
        end += whole;
    } else if n[4] == 0. && end > start {
        end -= whole;
    }
    let mut steps = Steps::new(Vec::new());
    steps.arc(center, (radius, radius), start, end);
    Affine::scale(rx, ry)
        .then(Affine::rotate(n[2]))
        .path(&steps.part.segments)
}

/// The path of an `svg:d`; nothing for one that is too long.
pub(super) fn svg(text: &str) -> Vec<Segment> {
    let mut out = Vec::new();
    if text.len() > MAX_PATH {
        return out;
    }
    let mut rest = text;
    let mut step = 'M';
    let (mut now, mut start): (Point, Point) = ((0., 0.), (0., 0.));
    // The last point a curve was pulled to, and how many it had.
    let mut pulled: Option<(Point, u8)> = None;
    loop {
        if out.len() > MAX_SEGMENTS {
            return Vec::new();
        }
        rest = rest.trim_start_matches([' ', ',', '\t', '\n', '\r']);
        let Some(c) = rest.chars().next() else {
            return out;
        };
        if c.is_ascii_alphabetic() {
            step = c;
            rest = &rest[1..];
            if matches!(c, 'Z' | 'z') {
                out.push(Segment::Close);
                now = start;
                pulled = None;
            }
            continue;
        }
        let size = match step.to_ascii_uppercase() {
            'M' | 'L' | 'T' => 2,
            'H' | 'V' => 1,
            'C' => 6,
            'S' | 'Q' => 4,
            'A' => 7,
            _ => return out,
        };
        let mut n = [0.; 7];
        for (at, place) in n[..size].iter_mut().enumerate() {
            rest = rest.trim_start_matches([' ', ',', '\t', '\n', '\r']);
            // The two flags of an arc need no room between them.
            if size == 7 && matches!(at, 3 | 4) && rest.starts_with(['0', '1']) {
                *place = f64::from(u8::from(rest.starts_with('1')));
                rest = &rest[1..];
                continue;
            }
            let sign = usize::from(rest.starts_with(['-', '+']));
            let long = number_len(&rest[sign..]) + sign;
            let Some(value) = rest[..long].parse::<f64>().ok().filter(|v| v.is_finite()) else {
                return out;
            };
            *place = value;
            rest = &rest[long..];
        }
        let from = if step.is_ascii_lowercase() {
            now
        } else {
            (0., 0.)
        };
        let p = |i: usize| (from.0 + n[i], from.1 + n[i + 1]);
        let mirror = |kind: u8| match pulled {
            Some((c, k)) if k == kind => (2. * now.0 - c.0, 2. * now.1 - c.1),
            _ => now,
        };
        let mut quad = |c: Point, to: Point| {
            let toward = |a: Point| (a.0 + (c.0 - a.0) * 2. / 3., a.1 + (c.1 - a.1) * 2. / 3.);
            out.push(Segment::Cubic(toward(now), toward(to), to));
            (to, Some((c, 2)))
        };
        (now, pulled) = match step.to_ascii_uppercase() {
            'M' => {
                start = p(0);
                out.push(Segment::Move(start));
                // More points after the first are lines.
                step = if step == 'm' { 'l' } else { 'L' };
                (start, None)
            }
            'Q' => quad(p(0), p(2)),
            'T' => {
                let c = mirror(2);
                quad(c, p(0))
            }
            'C' => {
                out.push(Segment::Cubic(p(0), p(2), p(4)));
                (p(4), Some((p(2), 3)))
            }
            'S' => {
                out.push(Segment::Cubic(mirror(3), p(0), p(2)));
                (p(2), Some((p(0), 3)))
            }
            'A' => {
                out.extend(svg_arc(now, &n, p(5)));
                (p(5), None)
            }
            other => {
                let to = match other {
                    'H' => (from.0 + n[0], now.1),
                    'V' => (now.0, from.1 + n[0]),
                    _ => p(0),
                };
                out.push(Segment::Line(to));
                (to, None)
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::xml::Pull;
    use super::*;

    fn read(xml: &str, w: f64, h: f64) -> Outline {
        let whole = Pull::new(xml.as_bytes()).all();
        enhanced(whole.child("draw:enhanced-geometry").unwrap(), w, h).unwrap()
    }

    fn ends(part: &Part) -> Vec<(i64, i64)> {
        let end = |s: &Segment| match s {
            Segment::Move(p) | Segment::Line(p) | Segment::Cubic(_, _, p) => {
                Some((p.0.round() as i64, p.1.round() as i64))
            }
            Segment::Close => None,
        };
        part.segments.iter().filter_map(end).collect()
    }

    #[test]
    fn formulas_are_worked_out() {
        let out = read(
            r#"<draw:enhanced-geometry svg:viewBox="0 0 100 100" draw:modifiers="25 -4" draw:enhanced-path="M ?a ?b L ?c ?d ?e ?f N"><draw:equation draw:name="a" draw:formula="$0 * 2 + -(3 - 1)"/><draw:equation draw:name="b" draw:formula="if($1, 7, max(8, abs($1)))"/><draw:equation draw:name="c" draw:formula="?d + right / 4"/><draw:equation draw:name="d" draw:formula="sqrt(16)*sin(pi/2)"/><draw:equation draw:name="e" draw:formula="?f"/><draw:equation draw:name="f" draw:formula="1 + ?e"/></draw:enhanced-geometry>"#,
            100.,
            100.,
        );
        // Two that need each other are worked out as far as they go.
        assert_eq!(ends(&out.parts[0]), [(48, 8), (29, 4), (1, 1)]);
    }

    #[test]
    fn arcs_go_the_way_they_say() {
        let box_of = |path: &str| {
            let xml = format!(
                r#"<draw:enhanced-geometry svg:viewBox="0 0 100 100" draw:enhanced-path="{path}"/>"#
            );
            ends(&read(&xml, 200., 100.).parts[0])
        };
        // From the right to the top: a quarter one way, three the other.
        assert_eq!(box_of("B 0 0 100 100 100 50 50 0 N"), [(200, 50), (100, 0)]);
        assert_eq!(
            box_of("V 0 0 100 100 100 50 50 0 N"),
            [(200, 50), (100, 100), (0, 50), (100, 0)]
        );
        assert_eq!(
            box_of("U 50 50 50 50 0 360 N"),
            [(200, 50), (100, 100), (0, 50), (100, 0), (200, 50)]
        );
        assert_eq!(box_of("M 0 50 G 50 50 180 90 N"), [(0, 50), (100, 0)]);
        assert_eq!(
            box_of("M 0 50 Y 50 0 100 50 N"),
            [(0, 50), (100, 0), (200, 50)]
        );
    }

    #[test]
    fn a_stretched_geometry_keeps_its_corners() {
        let xml = r#"<draw:enhanced-geometry svg:viewBox="0 0 21600 21600" draw:path-stretchpoint-x="10800" draw:path-stretchpoint-y="10800" draw:text-areas="0 0 21600 21600" draw:enhanced-path="M ?a 0 L ?b 0 21600 ?a S N"><draw:equation draw:name="a" draw:formula="3600"/><draw:equation draw:name="b" draw:formula="right-?a"/></draw:enhanced-geometry>"#;
        let out = read(xml, 43_200., 21_600.);
        assert_eq!(
            ends(&out.parts[0]),
            [(3600, 0), (39_600, 0), (43_200, 3600)]
        );
        assert!(!out.parts[0].stroked && out.parts[0].fill == PathFill::Norm);
        assert_eq!(out.text, [0., 0., 43_200., 21_600.]);
    }

    /// Formulas inside one another, and ones that name the next, without
    /// end.
    #[test]
    fn a_geometry_made_to_overflow_is_read() {
        let deep = "(".repeat(300_000);
        let xml = format!(
            r#"<draw:enhanced-geometry draw:enhanced-path="M ?a 0 L 5 5 N"><draw:equation draw:name="a" draw:formula="{deep}1"/></draw:enhanced-geometry>"#
        );
        assert_eq!(read(&xml, 10., 10.).parts.len(), 1);
        let chain: String = (0..100_000)
            .map(|i| {
                let next = i + 1;
                format!(r#"<draw:equation draw:name="f{i}" draw:formula="?f{next}+?f{next}"/>"#)
            })
            .collect();
        let xml = format!(
            r#"<draw:enhanced-geometry draw:enhanced-path="M ?f0 0 L 5 5 N">{chain}</draw:enhanced-geometry>"#
        );
        assert_eq!(read(&xml, 10., 10.).parts.len(), 1);
    }

    #[test]
    fn paths_of_svg_are_read() {
        assert_eq!(
            svg("m10 0-10 30h20z"),
            [
                Segment::Move((10., 0.)),
                Segment::Line((0., 30.)),
                Segment::Line((20., 30.)),
                Segment::Close,
            ]
        );
        assert_eq!(
            svg("M0 0C1 1 2 1 3 0s2-1 3 0V5H1"),
            [
                Segment::Move((0., 0.)),
                Segment::Cubic((1., 1.), (2., 1.), (3., 0.)),
                Segment::Cubic((4., -1.), (5., -1.), (6., 0.)),
                Segment::Line((6., 5.)),
                Segment::Line((1., 5.)),
            ]
        );
        assert_eq!(svg("M1 1 x").len(), 1);
    }

    /// Angles are where their legs meet the ellipse, whole turns of them
    /// count for nothing, and 360 degrees between two are all of it: as in
    /// LibreOffice, whose shapes from `.xls` files say how far to go
    /// instead.
    #[test]
    fn angles_of_ellipses_are_where_their_legs_meet_them() {
        let drawn = |path: &str, kind: &str| {
            let xml = format!(
                r#"<draw:enhanced-geometry svg:viewBox="0 0 200 100" draw:type="{kind}" draw:enhanced-path="{path}"/>"#
            );
            ends(&read(&xml, 200., 100.).parts[0])
        };
        let plain = |path: &str| drawn(path, "non-primitive");
        assert_eq!(plain("U 100 50 100 50 0 45 N"), [(200, 50), (145, 95)]);
        assert_eq!(plain("U 100 50 100 50 0 450 N"), [(200, 50), (100, 100)]);
        assert_eq!(plain("U 100 50 100 50 360 0 N").len(), 5);
        assert_eq!(plain("U 100 50 100 50 0 23592960 N").len(), 5);
        assert_eq!(plain("U 100 50 100 50 -90 0 N"), [(100, 0), (200, 50)]);
        let quarter = "U 100 50 100 50 0 5898240 N";
        assert_eq!(drawn(quarter, "mso-spt100"), [(200, 50), (100, 0)]);
    }

    /// What LibreOffice says of its own: a path with commands OpenDocument
    /// has not, boxes for parts of it, and none at all.
    #[test]
    fn what_libreoffice_adds_to_paths_is_read() {
        let xml = r#"<draw:enhanced-geometry svg:viewBox="0 0 200 100" draw:enhanced-path="M 0 50 N" drawooo:enhanced-path="H M 0 50 G 100 50 180 90 N K M 0 0 L 10 10 N" drawooo:sub-view-size="200 100 20 20"/>"#;
        let out = read(xml, 200., 100.);
        assert_eq!(ends(&out.parts[0]), [(0, 50), (100, 0)]);
        assert_eq!(ends(&out.parts[1]), [(0, 0), (100, 50)]);
        let fills: Vec<_> = out.parts.iter().map(|p| p.fill).collect();
        assert_eq!(fills, [PathFill::Darken, PathFill::LightenLess]);
        // Hundredths of a millimetre, 360 EMU each.
        let xml = r#"<draw:enhanced-geometry svg:viewBox="0 0 0 0" draw:type="ooxml-non-primitive" draw:enhanced-path="M 0 0 L 100 50 N"/>"#;
        let out = read(xml, 72_000., 36_000.);
        assert_eq!(ends(&out.parts[0]), [(0, 0), (36_000, 18_000)]);
    }

    /// Room a stretched shape has more is not in its width.
    #[test]
    fn the_width_in_formulas_is_the_box_s_own() {
        let xml = r#"<draw:enhanced-geometry svg:viewBox="0 0 100 100" draw:path-stretchpoint-x="50" draw:path-stretchpoint-y="50" draw:enhanced-path="M ?a 0 L ?b 0 N"><draw:equation draw:name="a" draw:formula="width/2"/><draw:equation draw:name="b" draw:formula="right"/></draw:enhanced-geometry>"#;
        assert_eq!(ends(&read(xml, 200., 100.).parts[0]), [(50, 0), (200, 0)]);
    }

    #[test]
    fn arcs_of_svg_are_arcs() {
        let arc = |text: &str| {
            let part = Part {
                segments: svg(text),
                ..Part::new()
            };
            ends(&part)
        };
        assert_eq!(arc("M0 0A50 50 0 0 1 100 0"), [(0, 0), (50, -50), (100, 0)]);
        assert_eq!(arc("M0 0a50 50 0 0 0 100 0"), [(0, 0), (50, 50), (100, 0)]);
        // One too small for its ends is as large as it must be.
        assert_eq!(arc("M0 0A1 1 0 0 1 100 0"), [(0, 0), (50, -50), (100, 0)]);
        assert_eq!(arc("M0 0A0 1 0 01 100 0"), [(0, 0), (100, 0)]);
        assert_eq!(
            arc("M0 0A50 50 0 1150 50"),
            [(0, 0), (50, -50), (100, 0), (50, 50)]
        );
    }

    /// A few bytes ask for four curves each.
    #[test]
    fn a_path_without_end_is_none() {
        let path = "U 1 1 1 1 0 360 ".repeat(300_000);
        let xml = format!(r#"<draw:enhanced-geometry draw:enhanced-path="{path}"/>"#);
        let whole = Pull::new(xml.as_bytes()).all();
        let node = whole.child("draw:enhanced-geometry").unwrap();
        assert!(enhanced(node, 10., 10.).is_none());
        assert!(svg(&"L 1 1 ".repeat(2_000_000)).is_empty());
    }
}
