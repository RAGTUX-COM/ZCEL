//! The outlines of shapes: DrawingML's preset geometries, as ECMA-376
//! defines them (`presets.txt`, written by `tools/shapes/generate.py`),
//! and the custom ones a file spells out in the same terms. A geometry is
//! a list of guides, each a formula over the shape's width and height and
//! the guides before it, and paths whose points are guides or numbers.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use super::mark::{Affine, Segment};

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
    pub paths: Vec<PathDef>,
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
    ALL.get_or_init(|| {
        PRESETS
            .split("\n@ ")
            .skip(1)
            .filter_map(|block| {
                let (name, body) = block.split_once('\n')?;
                Some((name, Arc::new(read_preset(body))))
            })
            .collect()
    })
}

/// The names of the preset shapes.
pub fn preset_names() -> Vec<&'static str> {
    let mut names: Vec<&str> = presets().keys().copied().collect();
    names.sort_unstable();
    names
}

fn read_preset(body: &str) -> Definition {
    let mut out = Definition::default();
    for line in body.lines() {
        let words: Vec<&str> = line.split(' ').collect();
        let at = |i: usize| words.get(i).copied().unwrap_or("0").to_owned();
        let push = |out: &mut Definition, command| {
            if let Some(path) = out.paths.last_mut() {
                path.commands.push(command);
            }
        };
        match words[0] {
            "a" => out.adjusts.push((at(1), at(2).parse().unwrap_or(0.))),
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
            // Adjustment handles, which nothing drags yet.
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

    /// Whether the geometry is the plain rectangle.
    pub fn is_rect(&self) -> bool {
        matches!(self, Self::Preset { name, .. } if name == "rect")
    }
}

impl Definition {
    fn outline(&self, w: f64, h: f64, adjusts: &[(String, f64)]) -> Outline {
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
