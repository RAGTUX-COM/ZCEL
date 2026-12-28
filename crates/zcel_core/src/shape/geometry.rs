//! The outlines of shapes: DrawingML's preset geometries, as ECMA-376
//! defines them (`presets.txt`, written by `tools/shapes/generate.py`),
//! and the custom ones a file spells out in the same terms. A geometry is
//! a list of guides, each a formula over the shape's width and height and
//! the guides before it, and paths whose points are guides or numbers.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use super::mark::{Affine, Point, Segment};

const PRESETS: &str = include_str!("presets.txt");

/// A guide's formula: an operator and what it works on, each a guide's
/// name or a number.
#[derive(Debug, Clone, PartialEq)]
pub struct Guide {
    pub name: String,
    pub op: String,
    pub args: Vec<String>,
}

/// How a path of a shape takes the shape's fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PathFill {
    None,
    #[default]
    Norm,
    Lighten,
    LightenLess,
    Darken,
    DarkenLess,
}

/// One step of a path, its numbers as written: guides' names or numbers.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Move([String; 2]),
    Line([String; 2]),
    /// Radii across and down, the start angle and the swing.
    Arc([String; 4]),
    Quad([String; 4]),
    Cubic([String; 6]),
    Close,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PathDef {
    /// The size of the space its points are in, the shape's own when not
    /// given.
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub fill: PathFill,
    pub stroke: bool,
    pub commands: Vec<Command>,
}

/// A point on a shape's outline where a connector can be joined.
#[derive(Debug, Clone, PartialEq)]
pub struct Site {
    pub angle: String,
    pub at: [String; 2],
}

/// A geometry as it is defined.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Definition {
    /// The adjustments with their defaults.
    pub adjusts: Vec<(String, f64)>,
    pub guides: Vec<Guide>,
    /// The left, top, right and bottom of the rectangle text goes in.
    pub text: Option<[String; 4]>,
    pub sites: Vec<Site>,
    /// The points that are dragged to change the adjustments.
    pub grips: Vec<Grip>,
    pub paths: Vec<PathDef>,
}

/// A point dragged to change one adjustment or two.
#[derive(Debug, Clone, PartialEq)]
pub struct Grip {
    /// The adjustment that moves it across, or away from the middle, and
    /// the least and the most it may be.
    pub first: Option<[String; 3]>,
    /// The one that moves it down, or round the middle.
    pub second: Option<[String; 3]>,
    /// Whether it goes round the shape's middle.
    pub polar: bool,
    pub at: [String; 2],
}

/// A shape's geometry: a preset by name with the adjustments the file
/// gives, or one of the file's own.
#[derive(Debug, Clone, PartialEq)]
pub enum Geometry {
    Preset {
        name: String,
        adjusts: Vec<(String, f64)>,
    },
    Custom(Arc<Definition>),
}

impl Default for Geometry {
    fn default() -> Self {
        Self::preset("rect")
    }
}

/// A path worked out for a shape of some size.
#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    pub fill: PathFill,
    pub stroke: bool,
    pub segments: Vec<Segment>,
}

/// A geometry worked out for a shape of some size, in the units of the
/// size, from the shape's top-left corner.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Outline {
    pub paths: Vec<Path>,
    /// Left, top, right and bottom of the rectangle text goes in.
    pub text: [f64; 4],
    /// Where connectors join: the point and the angle, in degrees
    /// clockwise from the right, they leave at.
    pub sites: Vec<(f64, f64, f64)>,
}

/// Every preset by its name.
fn presets() -> &'static HashMap<&'static str, Arc<Definition>> {
    static ALL: OnceLock<HashMap<&'static str, Arc<Definition>>> = OnceLock::new();
    ALL.get_or_init(|| read_all(PRESETS))
}

/// The definitions of a file `tools/shapes/generate.py` writes, by name.
pub(super) fn read_all(file: &'static str) -> HashMap<&'static str, Arc<Definition>> {
    file.split("\n@ ")
        .skip(1)
        .filter_map(|block| {
            let (name, body) = block.split_once('\n')?;
            Some((name, Arc::new(read_preset(body))))
        })
        .collect()
}

/// The names of the preset shapes.
pub fn preset_names() -> Vec<&'static str> {
    let mut names: Vec<&str> = presets().keys().copied().collect();
    names.sort_unstable();
    names
}

/// The adjustments of the preset `name`, in their order and with their
/// defaults; `None` when there is no such preset.
pub fn preset_adjusts(name: &str) -> Option<&'static [(String, f64)]> {
    presets().get(name).map(|d| d.adjusts.as_slice())
}

fn read_preset(body: &str) -> Definition {
    let mut out = Definition::default();
    let angles = Values {
        w: 0.,
        h: 0.,
        named: HashMap::new(),
    };
    for line in body.lines() {
        let words: Vec<&str> = line.split(' ').collect();
        let at = |i: usize| words.get(i).copied().unwrap_or("0").to_owned();
        let push = |out: &mut Definition, command| {
            if let Some(path) = out.paths.last_mut() {
                path.commands.push(command);
            }
        };
        match words[0] {
            // The arcs of warps start at an angle by its name.
            "a" => out.adjusts.push((at(1), angles.get(&at(2)))),
            "g" => out.guides.push(Guide {
                name: at(1),
                op: at(2),
                args: words[3..].iter().map(|w| (*w).to_owned()).collect(),
            }),
            "r" => out.text = Some([at(1), at(2), at(3), at(4)]),
            "c" => out.sites.push(Site {
                angle: at(1),
                at: [at(2), at(3)],
            }),
            "p" => out.paths.push(PathDef {
                width: at(1).parse().ok(),
                height: at(2).parse().ok(),
                fill: match words.get(3).copied() {
                    Some("n") => PathFill::None,
                    Some("l") => PathFill::Lighten,
                    Some("L") => PathFill::LightenLess,
                    Some("d") => PathFill::Darken,
                    Some("D") => PathFill::DarkenLess,
                    _ => PathFill::Norm,
                },
                stroke: words.get(4) != Some(&"0"),
                commands: Vec::new(),
            }),
            "M" => push(&mut out, Command::Move([at(1), at(2)])),
            "L" => push(&mut out, Command::Line([at(1), at(2)])),
            "A" => push(&mut out, Command::Arc([at(1), at(2), at(3), at(4)])),
            "Q" => push(&mut out, Command::Quad([at(1), at(2), at(3), at(4)])),
            "C" => push(
                &mut out,
                Command::Cubic([at(1), at(2), at(3), at(4), at(5), at(6)]),
            ),
            "Z" => push(&mut out, Command::Close),
            "h" => {
                let way =
                    |i: usize| (words.get(i) != Some(&"-")).then(|| [at(i), at(i + 1), at(i + 2)]);
                out.grips.push(Grip {
                    first: way(2),
                    second: way(5),
                    polar: words.get(1) == Some(&"pol"),
                    at: [at(8), at(9)],
                });
            }
            _ => {}
        }
    }
    out
}

/// DrawingML's angles are in 60000ths of a degree.
const DEGREE: f64 = 60_000.;

fn radians(angle: f64) -> f64 {
    (angle / DEGREE).to_radians()
}

/// The guides of a shape, by name.
struct Values {
    w: f64,
    h: f64,
    named: HashMap<String, f64>,
}

impl Values {
    /// What `word` is: a number, a guide worked out before, or one of the
    /// guides every shape has.
    fn get(&self, word: &str) -> f64 {
        if let Ok(number) = word.parse::<f64>() {
            return number;
        }
        if let Some(value) = self.named.get(word) {
            return *value;
        }
        let (w, h) = (self.w, self.h);
        let short = w.min(h);
        let part = |prefix: &str, of: f64| {
            let n: f64 = word.strip_prefix(prefix)?.parse().ok()?;
            (n > 0.).then_some(of / n)
        };
        match word {
            "w" | "r" => w,
            "h" | "b" => h,
            "l" | "t" => 0.,
            "hc" => w / 2.,
            "vc" => h / 2.,
            "ss" => short,
            "ls" => w.max(h),
            "cd2" => 180. * DEGREE,
            "cd4" => 90. * DEGREE,
            "cd8" => 45. * DEGREE,
            "3cd4" => 270. * DEGREE,
            "3cd8" => 135. * DEGREE,
            "5cd8" => 225. * DEGREE,
            "7cd8" => 315. * DEGREE,
            _ => part("ssd", short)
                .or_else(|| part("wd", w))
                .or_else(|| part("hd", h))
                .unwrap_or(0.),
        }
    }

    fn at(&self, [x, y]: &[String; 2]) -> Point {
        (self.get(x), self.get(y))
    }

    fn work_out(&self, op: &str, args: &[String]) -> f64 {
        let arg = |i: usize| args.get(i).map_or(0., |a| self.get(a));
        let (x, y, z) = (arg(0), arg(1), arg(2));
        let over = |a: f64, b: f64| if b == 0. { 0. } else { a / b };
        let value = match op {
            "val" => x,
            "*/" => over(x * y, z),
            "+-" => x + y - z,
            "+/" => over(x + y, z),
            "?:" => {
                if x > 0. {
                    y
                } else {
                    z
                }
            }
            "abs" => x.abs(),
            "sqrt" => x.max(0.).sqrt(),
            "max" => x.max(y),
            "min" => x.min(y),
            "pin" => {
                if y < x {
                    x
                } else if y > z {
                    z
                } else {
                    y
                }
            }
            "mod" => (x * x + y * y + z * z).sqrt(),
            "sin" => x * radians(y).sin(),
            "cos" => x * radians(y).cos(),
            "tan" => x * radians(y).tan(),
            "at2" => y.atan2(x).to_degrees() * DEGREE,
            "cat2" => x * z.atan2(y).cos(),
            "sat2" => x * z.atan2(y).sin(),
            _ => 0.,
        };
        if value.is_finite() { value } else { 0. }
    }
}

impl Geometry {
    pub fn preset(name: &str) -> Self {
        Self::Preset {
            name: name.to_owned(),
            adjusts: Vec::new(),
        }
    }

    /// The outline of a shape `w` by `h`, in any unit. A preset nobody
    /// knows is a rectangle.
    pub fn outline(&self, w: f64, h: f64) -> Outline {
        let none = Vec::new();
        let (definition, adjusts) = match self {
            Self::Preset { name, adjusts } => {
                let all = presets();
                let Some(found) = all.get(name.as_str()).or_else(|| all.get("rect")) else {
                    return Outline::default();
                };
                (found, adjusts)
            }
            Self::Custom(definition) => (definition, &none),
        };
        definition.outline(w, h, adjusts)
    }

    /// The names of its adjustments, in the order the preset has them.
    pub(crate) fn adjust_names(&self) -> Vec<String> {
        let adjusts = self.definition().map_or(&[][..], |(d, _)| &d.adjusts);
        adjusts.iter().map(|(name, _)| name.clone()).collect()
    }

    /// Its definition, with the adjustments given.
    fn definition(&self) -> Option<(&Definition, &[(String, f64)])> {
        match self {
            Self::Preset { name, adjusts } => Some((presets().get(name.as_str())?, adjusts)),
            Self::Custom(definition) => Some((definition, &[])),
        }
    }

    /// Where the points that are dragged to change the shape are, in one
    /// `w` by `h`.
    pub fn grips(&self, w: f64, h: f64) -> Vec<Point> {
        self.definition().map_or_else(Vec::new, |(d, adjusts)| {
            let values = d.values(w, h, adjusts);
            d.grips.iter().map(|g| values.at(&g.at)).collect()
        })
    }

    /// The adjustments that bring grip `index` as near `to` as it goes, all
    /// of the shape's.
    pub fn pull(&self, (w, h): Point, index: usize, to: Point) -> Option<Vec<(String, f64)>> {
        let (definition, adjusts) = self.definition()?;
        let grip = definition.grips.get(index)?;
        let values = definition.values(w, h, adjusts);
        let mut now: Vec<(String, f64)> = definition
            .adjusts
            .iter()
            .map(|(name, _)| (name.clone(), values.get(name)))
            .collect();
        let center = (w / 2., h / 2.);
        let far = |p: Point| (p.0 - center.0).hypot(p.1 - center.1);
        let limits = |now: &[(String, f64)], way: &[String; 3]| {
            let values = definition.values(w, h, now);
            let (least, most) = (values.get(&way[1]), values.get(&way[2]));
            (least, most.max(least))
        };
        // Which way of the grip an adjustment moves it: across, down, or
        // away from the middle.
        let solve =
            |now: &mut Vec<(String, f64)>, way: &[String; 3], along: &dyn Fn(Point) -> f64| {
                let (least, most) = limits(now, way);
                let Some(place) = now.iter().position(|(n, _)| *n == way[0]) else {
                    return;
                };
                let off = |now: &mut Vec<(String, f64)>, value: f64| {
                    now[place].1 = value;
                    along(definition.values(w, h, now).at(&grip.at)) - along(to)
                };
                let mut value = now[place].1.clamp(least, most);
                for _ in 0..12 {
                    let gap = off(now, value);
                    // Toward the side there is room on, or the slope is lost
                    // at a limit.
                    let step = if value + 500. > most { -500. } else { 500. };
                    let slope = (off(now, value + step) - gap) / step;
                    if slope.abs() < 1e-12 || gap.abs() < 1e-6 {
                        break;
                    }
                    value = (value - gap / slope).clamp(least, most);
                }
                now[place].1 = value.round();
            };
        if grip.polar {
            if let Some(way) = &grip.second
                && let Some(place) = now.iter().position(|(n, _)| *n == way[0])
            {
                let (least, most) = limits(&now, way);
                let turn = (to.1 - center.1).atan2(to.0 - center.0).to_degrees();
                let turn = turn.rem_euclid(360.) * DEGREE;
                // Some count their angles from below zero.
                let turn = if turn > most && turn - 360. * DEGREE >= least {
                    turn - 360. * DEGREE
                } else {
                    turn
                };
                now[place].1 = turn.clamp(least, most).round();
            }
            if let Some(way) = &grip.first {
                solve(&mut now, way, &far);
            }
        } else {
            if let Some(way) = &grip.first {
                solve(&mut now, way, &|p| p.0);
            }
            if let Some(way) = &grip.second {
                solve(&mut now, way, &|p| p.1);
            }
        }
        // One that hangs on others in a way not followed here stays.
        let gap = |p: Point| (p.0 - to.0).hypot(p.1 - to.1);
        let reached = definition.values(w, h, &now).at(&grip.at);
        (gap(reached) <= gap(values.at(&grip.at)) + 0.01).then_some(now)
    }

    /// Whether the geometry is the plain rectangle.
    pub fn is_rect(&self) -> bool {
        matches!(self, Self::Preset { name, .. } if name == "rect")
    }
}

impl Definition {
    fn values(&self, w: f64, h: f64, adjusts: &[(String, f64)]) -> Values {
        let mut values = Values {
            w,
            h,
            named: HashMap::with_capacity(self.guides.len() + self.adjusts.len()),
        };
        for (name, value) in &self.adjusts {
            // Older files call the only adjustment of a shape `adj`, or
            // `adj1` where the definition says the other.
            let given = adjusts
                .iter()
                .find(|(n, _)| n == name)
                .or_else(|| {
                    let twin = match name.as_str() {
                        "adj" => "adj1",
                        "adj1" => "adj",
                        _ => return None,
                    };
                    adjusts.iter().find(|(n, _)| n == twin)
                })
                .map_or(*value, |(_, v)| *v);
            values.named.insert(name.clone(), given);
        }
        for guide in &self.guides {
            let value = values.work_out(&guide.op, &guide.args);
            values.named.insert(guide.name.clone(), value);
        }
        values
    }

    pub(super) fn outline(&self, w: f64, h: f64, adjusts: &[(String, f64)]) -> Outline {
        let values = self.values(w, h, adjusts);
        let text = self.text.as_ref().map_or([0., 0., w, h], |t| {
            [
                values.get(&t[0]),
                values.get(&t[1]),
                values.get(&t[2]),
                values.get(&t[3]),
            ]
        });
        Outline {
            paths: self.paths.iter().map(|p| path(p, &values)).collect(),
            text,
            sites: self
                .sites
                .iter()
                .map(|s| {
                    (
                        values.get(&s.at[0]),
                        values.get(&s.at[1]),
                        values.get(&s.angle) / DEGREE,
                    )
                })
                .collect(),
        }
    }
}

fn path(def: &PathDef, values: &Values) -> Path {
    let scale = |of: f64, own: Option<f64>| match own {
        Some(own) if own > 0. => of / own,
        // A path one unit of nothing across is drawn as it is.
        _ => 1.,
    };
    let (sx, sy) = (scale(values.w, def.width), scale(values.h, def.height));
    // Worked out in the path's own units and only then stretched to the
    // shape, or the angles of arcs would mean something else.
    let xy = |x: &str, y: &str| (values.get(x), values.get(y));
    let mut segments = Vec::with_capacity(def.commands.len());
    let mut now = (0., 0.);
    let mut start = now;
    for command in &def.commands {
        match command {
            Command::Move([x, y]) => {
                now = xy(x, y);
                start = now;
                segments.push(Segment::Move(now));
            }
            Command::Line([x, y]) => {
                now = xy(x, y);
                segments.push(Segment::Line(now));
            }
            Command::Quad([x1, y1, x2, y2]) => {
                let (c, to) = (xy(x1, y1), xy(x2, y2));
                let toward =
                    |p: (f64, f64)| (p.0 + (c.0 - p.0) * 2. / 3., p.1 + (c.1 - p.1) * 2. / 3.);
                segments.push(Segment::Cubic(toward(now), toward(to), to));
                now = to;
            }
            Command::Cubic([x1, y1, x2, y2, x3, y3]) => {
                now = xy(x3, y3);
                segments.push(Segment::Cubic(xy(x1, y1), xy(x2, y2), now));
            }
            Command::Arc([wr, hr, from, swing]) => {
                let radii = (values.get(wr), values.get(hr));
                arc(
                    &mut segments,
                    &mut now,
                    radii,
                    values.get(from),
                    values.get(swing),
                );
            }
            Command::Close => {
                segments.push(Segment::Close);
                now = start;
            }
        }
    }
    Path {
        fill: def.fill,
        stroke: def.stroke,
        segments: Affine::scale(sx, sy).path(&segments),
    }
}

/// An arc of an ellipse from where the path is, which is at angle `from`
/// of it, on through `swing`. The angles are those a line from the
/// centre makes, which on an ellipse is not the parameter of the point.
fn arc(out: &mut Vec<Segment>, now: &mut (f64, f64), (rx, ry): (f64, f64), from: f64, swing: f64) {
    let parameter = |angle: f64| {
        // Whole turns are kept, so that a swing keeps its length.
        let a = radians(angle);
        let turns = (a / std::f64::consts::TAU).round() * std::f64::consts::TAU;
        let rest = a - turns;
        if rx.abs() < f64::EPSILON || ry.abs() < f64::EPSILON {
            return a;
        }
        turns + (rx.abs() * rest.sin()).atan2(ry.abs() * rest.cos())
    };
    let start = parameter(from);
    let mut end = parameter(from + swing);
    if swing.abs() >= 360. * DEGREE {
        end = start + swing.signum() * std::f64::consts::TAU;
    }
    let sweep = end - start;
    let center = (now.0 - rx * start.cos(), now.1 - ry * start.sin());
    let pieces = (sweep.abs() / std::f64::consts::FRAC_PI_2)
        .ceil()
        .clamp(1., 8.) as usize;
    let step = sweep / pieces as f64;
    let k = 4. / 3. * (step / 4.).tan();
    for i in 0..pieces {
        let (a, b) = (start + step * i as f64, start + step * (i + 1) as f64);
        let at = |t: f64| (center.0 + rx * t.cos(), center.1 + ry * t.sin());
        let (p, q) = (at(a), at(b));
        out.push(Segment::Cubic(
            (p.0 - k * rx * a.sin(), p.1 + k * ry * a.cos()),
            (q.0 + k * rx * b.sin(), q.1 - k * ry * b.cos()),
            q,
        ));
        *now = q;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(outline: &Outline) -> Vec<(i64, i64)> {
        outline
            .paths
            .iter()
            .flat_map(|p| &p.segments)
            .filter_map(|s| match s {
                Segment::Move(p) | Segment::Line(p) | Segment::Cubic(_, _, p) => {
                    Some((p.0.round() as i64, p.1.round() as i64))
                }
                Segment::Close => None,
            })
            .collect()
    }

    #[test]
    fn a_grip_follows_the_pointer() {
        let set = |name: &str, adjusts: Vec<(String, f64)>| Geometry::Preset {
            name: name.into(),
            adjusts,
        };
        let size = (1000., 600.);
        let far = |a: Point, b: Point| (a.0 - b.0).hypot(a.1 - b.1);
        let (mut grips, mut stuck) = (0, 0);
        for name in preset_names() {
            let shape = set(name, Vec::new());
            for (index, from) in shape.grips(size.0, size.1).into_iter().enumerate() {
                for by in [(30., 20.), (-30., -20.)] {
                    let to = (from.0 + by.0, from.1 + by.1);
                    let Some(adjusts) = shape.pull(size, index, to) else {
                        stuck += 1;
                        continue;
                    };
                    let now = set(name, adjusts).grips(size.0, size.1)[index];
                    assert!(
                        far(now, to) <= far(from, to) + 0.1,
                        "{name} {index}: {from:?} pulled to {to:?} went to {now:?}"
                    );
                }
                grips += 1;
            }
        }
        assert!(grips > 200 && stuck < 12, "{grips}, {stuck}");
        // A corner rounded by 150 of the shorter side's 600.
        let round = set("roundRect", Vec::new()).pull(size, 0, (150., 80.));
        assert_eq!(round, Some(vec![("adj".into(), 25_000.)]));
        // No further than half of it.
        let round = set("roundRect", Vec::new()).pull(size, 0, (700., 0.));
        assert_eq!(round, Some(vec![("adj".into(), 50_000.)]));
        let slice = set("pie", Vec::new()).pull((600., 600.), 0, (300., 600.));
        assert_eq!(slice.unwrap()[0], ("adj1".into(), 5_400_000.));
    }

    #[test]
    fn every_preset_of_the_standard_is_read_and_drawn() {
        let names = preset_names();
        assert_eq!(names.len(), 187);
        for name in names {
            let outline = Geometry::preset(name).outline(1000., 600.);
            assert!(!outline.paths.is_empty(), "{name}");
            for (x, y) in points(&outline) {
                assert!(
                    (-1500..2500).contains(&x) && (-1500..2500).contains(&y),
                    "{name} goes to {x}, {y}"
                );
            }
        }
    }

    #[test]
    fn a_right_arrow_follows_its_adjustments() {
        let plain = Geometry::preset("rightArrow").outline(1000., 600.);
        assert_eq!(
            points(&plain),
            [
                (0, 150),
                (700, 150),
                (700, 0),
                (1000, 300),
                (700, 600),
                (700, 450),
                (0, 450)
            ]
        );
        let thin = Geometry::Preset {
            name: "rightArrow".into(),
            adjusts: vec![("adj1".into(), 20_000.), ("adj2".into(), 100_000.)],
        };
        assert_eq!(points(&thin.outline(1000., 600.))[0], (0, 240));
        assert_eq!(points(&thin.outline(1000., 600.))[2], (400, 0));
    }

    #[test]
    fn an_ellipse_goes_through_its_four_sides() {
        let outline = Geometry::preset("ellipse").outline(200., 100.);
        assert_eq!(
            points(&outline),
            [(0, 50), (100, 0), (200, 50), (100, 100), (0, 50)]
        );
        // Text goes in the rectangle inside it.
        let [l, t, r, b] = outline.text;
        assert!((l - 29.29).abs() < 0.01 && (r - 170.71).abs() < 0.01);
        assert!((t - 14.64).abs() < 0.01 && (b - 85.36).abs() < 0.01);
    }

    #[test]
    fn a_path_in_a_space_of_its_own_is_stretched_to_the_shape() {
        let number = |n: &str| n.to_owned();
        let custom = Geometry::Custom(Arc::new(Definition {
            grips: Vec::new(),
            paths: vec![PathDef {
                width: Some(10.),
                height: Some(20.),
                stroke: true,
                commands: vec![
                    Command::Move([number("0"), number("0")]),
                    Command::Line([number("10"), number("5")]),
                    Command::Close,
                ],
                ..PathDef::default()
            }],
            ..Definition::default()
        }));
        assert_eq!(points(&custom.outline(100., 100.)), [(0, 0), (100, 25)]);
    }

    #[test]
    fn an_unknown_preset_is_a_rectangle() {
        assert_eq!(
            Geometry::preset("nonesuch").outline(10., 10.),
            Geometry::preset("rect").outline(10., 10.)
        );
    }
}
