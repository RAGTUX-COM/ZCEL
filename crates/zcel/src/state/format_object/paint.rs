//! Fill & Line, and the same of a shape's letters: what each is painted
//! with, the stops of a gradient, and how a line is drawn.

use std::sync::Arc;

use zcel_core::shape::color::{ColorBase, ColorChange, Rgba, ShapeColor};
use zcel_core::shape::geometry::Geometry;
use zcel_core::shape::line::{Compound, Head, HeadKind};
use zcel_core::shape::mark::{Cap, Join};
use zcel_core::shape::{Dash, Fill, Gradient, GradientWay, LineLook, PictureLay, Shape};
use zcel_io::shapes::{LetterEdit, ShapeEdit};

use super::super::GridState;
use super::{
    Control, FormatMemory, POINT, Part, Row, Section, Unit, Value, What, asked_in, is_line,
    letters, line_says, missing, number, row, same, slider,
};

/// The most stops a gradient has in Excel, and the fewest.
const STOPS: std::ops::RangeInclusive<usize> = 2..=10;

const GRADIENT_PRESETS: [&str; 30] = [
    "Light Gradient - Accent 1",
    "Light Gradient - Accent 2",
    "Light Gradient - Accent 3",
    "Light Gradient - Accent 4",
    "Light Gradient - Accent 5",
    "Light Gradient - Accent 6",
    "Top Spotlight - Accent 1",
    "Top Spotlight - Accent 2",
    "Top Spotlight - Accent 3",
    "Top Spotlight - Accent 4",
    "Top Spotlight - Accent 5",
    "Top Spotlight - Accent 6",
    "Medium Gradient - Accent 1",
    "Medium Gradient - Accent 2",
    "Medium Gradient - Accent 3",
    "Medium Gradient - Accent 4",
    "Medium Gradient - Accent 5",
    "Medium Gradient - Accent 6",
    "Bottom Spotlight - Accent 1",
    "Bottom Spotlight - Accent 2",
    "Bottom Spotlight - Accent 3",
    "Bottom Spotlight - Accent 4",
    "Bottom Spotlight - Accent 5",
    "Bottom Spotlight - Accent 6",
    "Radial Gradient - Accent 1",
    "Radial Gradient - Accent 2",
    "Radial Gradient - Accent 3",
    "Radial Gradient - Accent 4",
    "Radial Gradient - Accent 5",
    "Radial Gradient - Accent 6",
];

const GRADIENT_TYPES: [&str; 4] = ["Linear", "Radial", "Rectangular", "Path"];
/// The ways of a linear gradient and their angles.
const LINEAR: [(&str, f64); 8] = [
    ("Linear Diagonal - Top Left to Bottom Right", 45.),
    ("Linear Down", 90.),
    ("Linear Diagonal - Top Right to Bottom Left", 135.),
    ("Linear Right", 0.),
    ("Linear Left", 180.),
    ("Linear Diagonal - Bottom Left to Top Right", 315.),
    ("Linear Up", 270.),
    ("Linear Diagonal - Bottom Right to Top Left", 225.),
];
/// Where the others start, as a point of the shape.
const CORNERS: [(&str, (f64, f64)); 5] = [
    ("From Bottom Right Corner", (1., 1.)),
    ("From Bottom Left Corner", (0., 1.)),
    ("From Center", (0.5, 0.5)),
    ("From Top Right Corner", (1., 0.)),
    ("From Top Left Corner", (0., 0.)),
];

/// The patterns as Excel names and orders them, and DrawingML's names.
pub(crate) const PATTERNS: [(&str, &str); 48] = [
    ("Dotted: 5%", "pct5"),
    ("Dotted: 10%", "pct10"),
    ("Dotted: 20%", "pct20"),
    ("Dotted: 25%", "pct25"),
    ("Dotted: 30%", "pct30"),
    ("Dotted: 40%", "pct40"),
    ("Dotted: 50%", "pct50"),
    ("Dotted: 60%", "pct60"),
    ("Dotted: 70%", "pct70"),
    ("Dotted: 75%", "pct75"),
    ("Dotted: 80%", "pct80"),
    ("Dotted: 90%", "pct90"),
    ("Diagonal stripes: Light downward", "ltDnDiag"),
    ("Diagonal stripes: Light upward", "ltUpDiag"),
    ("Diagonal stripes: Dark downward", "dkDnDiag"),
    ("Diagonal stripes: Dark upward", "dkUpDiag"),
    ("Diagonal stripes: Wide downward", "wdDnDiag"),
    ("Diagonal stripes: Wide upward", "wdUpDiag"),
    ("Vertical stripes: light", "ltVert"),
    ("Horizontal stripes: Light", "ltHorz"),
    ("Vertical stripes: Narrow", "narVert"),
    ("Horizontal stripes: Narrow", "narHorz"),
    ("Vertical stripes: Dark", "dkVert"),
    ("Horizontal stripes: Dark", "dkHorz"),
    ("Stripes: Backslashes", "dashDnDiag"),
    ("Stripes: Slashes", "dashUpDiag"),
    (
        "Horizontal stripes: Alternating horizontal lines",
        "dashHorz",
    ),
    ("Vertical stripes: Alternating vertical lines", "dashVert"),
    ("Small confetti", "smConfetti"),
    ("Large confetti", "lgConfetti"),
    ("Zig zag", "zigZag"),
    ("Wave", "wave"),
    ("Diagonal brick", "diagBrick"),
    ("Horizontal brick", "horzBrick"),
    ("Weave", "weave"),
    ("Plaid", "plaid"),
    ("Divot", "divot"),
    ("Dotted grid", "dotGrid"),
    ("Dotted diamond grid", "dotDmnd"),
    ("Shingle", "shingle"),
    ("Trellis", "trellis"),
    ("Sphere", "sphere"),
    ("Small grid", "smGrid"),
    ("Large grid", "lgGrid"),
    ("Small checker board", "smCheck"),
    ("Large checker board", "lgCheck"),
    ("Outlined diamond grid", "openDmnd"),
    ("Solid diamond grid", "solidDmnd"),
];

const COMPOUNDS: [(&str, Compound); 5] = [
    ("Simple", Compound::Single),
    ("Double", Compound::Double),
    ("Thick Thin", Compound::ThickThin),
    ("Thin Thick", Compound::ThinThick),
    ("Triple", Compound::Triple),
];
pub(super) const DASHES: [(&str, &str); 8] = [
    ("Solid", "solid"),
    ("Round Dot", "sysDot"),
    ("Square Dot", "sysDash"),
    ("Dash", "dash"),
    ("Dash Dot", "dashDot"),
    ("Long Dash", "lgDash"),
    ("Long Dash Dot", "lgDashDot"),
    ("Long Dash Dot Dot", "lgDashDotDot"),
];
const CAPS: [(&str, Cap); 3] = [
    ("Square", Cap::Square),
    ("Round", Cap::Round),
    ("Flat", Cap::Flat),
];
const JOINS: [(&str, Join); 3] = [
    ("Round", Join::Round),
    ("Bevel", Join::Bevel),
    ("Miter", Join::Miter),
];
const HEADS: [(&str, Option<HeadKind>); 6] = [
    ("No Arrow", None),
    ("Arrow", Some(HeadKind::Triangle)),
    ("Open Arrow", Some(HeadKind::Open)),
    ("Stealth Arrow", Some(HeadKind::Stealth)),
    ("Diamond Arrow", Some(HeadKind::Diamond)),
    ("Oval Arrow", Some(HeadKind::Oval)),
];
const HEAD_SIZES: [[&str; 9]; 2] = [
    [
        "Arrow L Size 1",
        "Arrow L Size 2",
        "Arrow L Size 3",
        "Arrow L Size 4",
        "Arrow L Size 5",
        "Arrow L Size 6",
        "Arrow L Size 7",
        "Arrow L Size 8",
        "Arrow L Size 9",
    ],
    [
        "Arrow R Size 1",
        "Arrow R Size 2",
        "Arrow R Size 3",
        "Arrow R Size 4",
        "Arrow R Size 5",
        "Arrow R Size 6",
        "Arrow R Size 7",
        "Arrow R Size 8",
        "Arrow R Size 9",
    ],
];

fn names<T, const N: usize>(of: &[(&'static str, T); N]) -> Vec<&'static str> {
    of.iter().map(|(name, _)| *name).collect()
}

fn place<T: PartialEq, const N: usize>(of: &[(&str, T); N], value: &T) -> Option<usize> {
    of.iter().position(|(_, v)| v == value)
}

/// A theme's colour lighter or darker, as presets have it.
fn shade(accent: u8, part: f64, more: f64) -> ShapeColor {
    // The whole colour too is written with its share, as Excel has it,
    // for a preset of Excel's to be known again.
    let mut changes = vec![ColorChange::LumMod(part)];
    if more != 0. {
        changes.push(ColorChange::LumOff(more));
    }
    ShapeColor {
        base: ColorBase::Theme(accent),
        changes,
    }
}

/// The `n`th of the preset gradients: five kinds in six accents.
pub(super) fn preset(n: usize) -> Gradient {
    let accent = 4 + (n % 6) as u8;
    let of = |stops: &[(f64, f64, f64)]| {
        let stops = stops.iter();
        stops
            .map(|(at, part, more)| (*at, shade(accent, *part, *more)))
            .collect()
    };
    let linear = |angle| GradientWay::Linear {
        angle,
        scaled: true,
    };
    let from = |y: f64| GradientWay::Circle([0.5, y, 0.5, y]);
    let (stops, way) = match n / 6 {
        0 => (
            of(&[
                (0., 0.05, 0.95),
                (0.74, 0.45, 0.55),
                (0.83, 0.45, 0.55),
                (1., 0.3, 0.7),
            ]),
            linear(90.),
        ),
        1 => (
            of(&[(0., 0., 1.), (0.35, 0., 1.), (1., 1., 0.)]),
            from(-0.8),
        ),
        2 => (
            of(&[(0., 0.67, 0.), (0.48, 0.97, 0.03), (1., 0.6, 0.4)]),
            linear(270.),
        ),
        3 => (
            of(&[(0., 0.4, 0.6), (0.46, 0.95, 0.05), (1., 0.6, 0.)]),
            from(1.3),
        ),
        _ => (
            of(&[
                (0., 0.89, 0.),
                (0.23, 0.89, 0.),
                (0.69, 0.75, 0.),
                (0.97, 0.7, 0.),
            ]),
            from(0.5),
        ),
    };
    Gradient {
        stops,
        way,
        turns: true,
    }
}

fn opaque(color: &ShapeColor) -> f64 {
    f64::from(color.resolve(&[], Rgba::BLACK).alpha)
}

/// `color` with so much of it seen.
pub(super) fn with_opaque(color: &ShapeColor, alpha: f64) -> ShapeColor {
    let mut out = color.clone();
    out.changes.retain(|c| {
        !matches!(
            c,
            ColorChange::Alpha(_) | ColorChange::AlphaMod(_) | ColorChange::AlphaOff(_)
        )
    });
    if alpha < 1. {
        out.changes.push(ColorChange::Alpha(alpha.max(0.)));
    }
    out
}

/// Whether two colours are one, however much is seen of each.
pub(crate) fn same_color(a: &ShapeColor, b: &ShapeColor) -> bool {
    with_opaque(a, 1.) == with_opaque(b, 1.)
}

/// How much lighter than itself a colour is made, or below 0 how much
/// darker.
fn brightness(color: &ShapeColor) -> f64 {
    let (mut part, mut more) = (1., 0.);
    for change in &color.changes {
        match change {
            ColorChange::LumMod(v) => part = *v,
            ColorChange::LumOff(v) => more = *v,
            _ => {}
        }
    }
    if more > 0. { more } else { part - 1. }
}

fn with_brightness(color: &ShapeColor, by: f64) -> ShapeColor {
    let mut out = color.clone();
    out.changes
        .retain(|c| !matches!(c, ColorChange::LumMod(_) | ColorChange::LumOff(_)));
    if by != 0. {
        let mut new = vec![ColorChange::LumMod(1. - by.abs())];
        if by > 0. {
            new.push(ColorChange::LumOff(by));
        }
        // Before how much of it is seen.
        out.changes.splice(0..0, new);
    }
    out
}

impl Part {
    fn is_line(self) -> bool {
        matches!(self, Self::Line | Self::TextLine)
    }

    fn edit(self, fill: Fill) -> ShapeEdit {
        match self {
            Self::Fill => ShapeEdit::FillWith(fill),
            Self::Line => ShapeEdit::LineWith(fill),
            Self::TextFill => ShapeEdit::Letters(LetterEdit::Fill(fill)),
            Self::TextLine => ShapeEdit::Letters(LetterEdit::Line(fill)),
        }
    }

    /// The colour a part is given when it had none.
    fn usual(self) -> ShapeColor {
        ShapeColor::theme(match self {
            Self::Fill | Self::Line => 4,
            Self::TextFill | Self::TextLine => 1,
        })
    }
}

/// The place of a way of painting among the radio buttons.
fn kind(fill: &Fill, line: bool) -> Option<usize> {
    Some(match fill {
        Fill::None => 0,
        Fill::Solid(_) => 1,
        Fill::Gradient(_) => 2,
        Fill::Picture(_) if !line => 3,
        Fill::Pattern { .. } if !line => 4,
        _ => return None,
    })
}

/// Whether a line has ends, which arrowheads can be at.
fn has_ends(shape: &Shape) -> bool {
    const OPEN: [&str; 7] = [
        "arc",
        "leftBracket",
        "rightBracket",
        "leftBrace",
        "rightBrace",
        "bracketPair",
        "bracePair",
    ];
    is_line(shape)
        || matches!(&shape.geometry, Geometry::Preset { name, .. } if OPEN.contains(&name.as_str()))
}

impl GridState {
    /// What a part of a shape is painted with, by itself or by the theme's
    /// look it takes.
    fn painted(&self, shape: &Shape, part: Part) -> Fill {
        let theme = self.book.shape_theme();
        let style = shape.style.as_ref();
        match part {
            Part::Fill if shape.is_picture => shape.behind.clone().unwrap_or_default(),
            Part::Fill => shape.fill.clone().unwrap_or_else(|| {
                let Some((index, color)) = style.map(|s| &s.fill) else {
                    return Fill::None;
                };
                let of = index.checked_sub(1).and_then(|i| theme.fills.get(i));
                of.map_or(Fill::None, |fill| asked_in(fill, color))
            }),
            Part::Line => {
                let own = shape.line.fill.clone();
                own.unwrap_or_else(|| {
                    let fill = line_says(shape, &theme.lines, |l| l.fill.as_ref());
                    let asked = style.map_or(ShapeColor::rgb(0), |s| s.line.1.clone());
                    fill.map_or(Fill::None, |fill| asked_in(fill, &asked))
                })
            }
            Part::TextFill => {
                let look = letters(shape);
                look.fill.map(Arc::unwrap_or_clone).unwrap_or_else(|| {
                    let of_style = style.and_then(|s| s.text.clone());
                    let color = look.color.or(of_style);
                    Fill::Solid(color.unwrap_or(ShapeColor::theme(1)))
                })
            }
            Part::TextLine => letters(shape)
                .outline
                .and_then(|l| l.fill.clone())
                .unwrap_or_default(),
        }
    }

    /// The shapes a part of which can be painted.
    fn painted_shapes(&self, part: Part) -> Vec<&Shape> {
        let mut shapes = self.format_shapes();
        match part {
            Part::Fill => shapes.retain(|s| !is_line(s)),
            Part::Line => {}
            Part::TextFill | Part::TextLine => shapes.retain(|s| super::holds_text(s)),
        }
        shapes
    }

    fn paints(&self, part: Part) -> Vec<Fill> {
        let shapes = self.painted_shapes(part);
        shapes.into_iter().map(|s| self.painted(s, part)).collect()
    }

    pub(super) fn fill_line_sections(&self, memory: &FormatMemory) -> Vec<Section> {
        let fill = self.paint_rows(Part::Fill, memory);
        let mut line = self.paint_rows(Part::Line, memory);
        line.extend(self.line_rows());
        vec![
            Section {
                title: "Fill",
                rows: fill,
            },
            Section {
                title: "Line",
                rows: line,
            },
        ]
    }

    pub(super) fn text_fill_sections(&self, memory: &FormatMemory) -> Vec<Section> {
        let mut line = self.paint_rows(Part::TextLine, memory);
        let looks: Vec<LineLook> = self
            .painted_shapes(Part::TextLine)
            .into_iter()
            .map(|s| {
                letters(s)
                    .outline
                    .map(Arc::unwrap_or_clone)
                    .unwrap_or_default()
            })
            .collect();
        if self.paints(Part::TextLine).iter().any(|f| *f != Fill::None) {
            line.push(row(
                What::LineWidth(Part::TextLine),
                "Width",
                width(same(looks.iter().map(|l| l.width.unwrap_or(9525.)))),
            ));
            line.push(row(
                What::Dash(Part::TextLine),
                "Dash type",
                dash(looks.iter().map(|l| l.dash.as_ref())),
            ));
        }
        vec![
            Section {
                title: "Text Fill",
                rows: self.paint_rows(Part::TextFill, memory),
            },
            Section {
                title: "Text Outline",
                rows: line,
            },
        ]
    }

    /// The radio buttons that choose what a part is painted with, and the
    /// controls of the way chosen.
    fn paint_rows(&self, part: Part, memory: &FormatMemory) -> Vec<Row> {
        let fills = self.paints(part);
        let chosen = same(fills.iter().map(|f| kind(f, part.is_line()))).flatten();
        let (label, ways) = match part.is_line() {
            true => (
                "Line",
                vec![
                    ("No line", true),
                    ("Solid line", true),
                    ("Gradient line", true),
                ],
            ),
            false => (
                "Fill",
                vec![
                    ("No fill", true),
                    ("Solid fill", true),
                    ("Gradient fill", true),
                    // One the shape has is kept; there is none to put in.
                    ("Picture or texture fill", chosen == Some(3)),
                    ("Pattern fill", true),
                ],
            ),
        };
        let ways = ways
            .into_iter()
            .map(|(name, on)| (name, on && !fills.is_empty()))
            .collect();
        let mut rows = vec![
            row(What::Paint(part), label, Control::Radios(ways, chosen)).enabled(!fills.is_empty()),
        ];
        let percent = |v: f64| (v * 100.).round();
        let clear = |value| slider(value, Unit::Percent, (0., 100.), 1.);
        match (chosen, fills.first()) {
            (Some(1), _) => {
                let colors = || {
                    fills.iter().filter_map(|f| match f {
                        Fill::Solid(color) => Some(color),
                        _ => None,
                    })
                };
                rows.push(row(
                    What::Color(part),
                    if part.is_line() {
                        "Outline color"
                    } else {
                        "Fill Color"
                    },
                    Control::Color(same(colors()).cloned()),
                ));
                rows.push(row(
                    What::Transparency(part),
                    "Transparency",
                    clear(same(colors().map(|c| percent(1. - opaque(c))))),
                ));
            }
            (Some(2), Some(Fill::Gradient(gradient))) => {
                rows.extend(gradient_rows(part, gradient, memory));
            }
            (Some(3), Some(Fill::Picture(picture))) => {
                rows.push(row(
                    What::Transparency(part),
                    "Transparency",
                    clear(Some(percent(1. - f64::from(picture.alpha)))),
                ));
                rows.extend(missing(&[(
                    "Tile picture as texture",
                    Control::Check(Some(matches!(picture.lay, PictureLay::Tile { .. }))),
                )]));
            }
            (Some(4), Some(Fill::Pattern { name, ink, ground })) => {
                let at = PATTERNS.iter().position(|(_, n)| n == name);
                rows.extend([
                    row(
                        What::Pattern,
                        "Pattern",
                        Control::Patterns(ink.clone(), ground.clone(), at),
                    ),
                    row(
                        What::Foreground,
                        "Foreground",
                        Control::Color(Some(ink.clone())),
                    ),
                    row(
                        What::Background,
                        "Background",
                        Control::Color(Some(ground.clone())),
                    ),
                ]);
                if part == Part::TextFill {
                    // Which part these are of is told by `What`: letters
                    // in a pattern keep it.
                    for row in rows.iter_mut().skip(1) {
                        row.enabled = false;
                    }
                }
            }
            _ => {}
        }
        rows
    }

    /// How the line of the selected shapes is drawn, where they have one.
    fn line_rows(&self) -> Vec<Row> {
        let shapes = self.format_shapes();
        let lines = &self.book.shape_theme().lines;
        let fills = self.paints(Part::Line);
        if !fills.iter().any(|f| *f != Fill::None) {
            return Vec::new();
        }
        let widths = shapes
            .iter()
            .map(|s| line_says(s, lines, |l| l.width).unwrap_or(9525.));
        let compounds = shapes
            .iter()
            .map(|s| line_says(s, lines, |l| l.compound).unwrap_or_default());
        let caps = shapes
            .iter()
            .map(|s| line_says(s, lines, |l| l.cap).unwrap_or_default());
        let joins = shapes
            .iter()
            .map(|s| line_says(s, lines, |l| l.join).unwrap_or_default());
        let mut rows = vec![row(
            What::LineWidth(Part::Line),
            "Width",
            width(same(widths)),
        )];
        rows.extend(missing(&[(
            "Sketched style",
            Control::Combo(vec!["None"], Some(0)),
        )]));
        rows.extend([
            row(
                What::Compound,
                "Compound type",
                Control::Combo(
                    names(&COMPOUNDS),
                    same(compounds).and_then(|c| place(&COMPOUNDS, &c)),
                ),
            ),
            row(
                What::Dash(Part::Line),
                "Dash type",
                dash(
                    shapes
                        .iter()
                        .map(|s| line_says(s, lines, |l| l.dash.as_ref())),
                ),
            ),
            row(
                What::Cap,
                "Cap type",
                Control::Combo(names(&CAPS), same(caps).and_then(|c| place(&CAPS, &c))),
            ),
            row(
                What::Join,
                "Join type",
                Control::Combo(names(&JOINS), same(joins).and_then(|j| place(&JOINS, &j))),
            ),
        ]);
        let open = shapes.iter().all(|s| has_ends(s));
        for end in [false, true] {
            let head = same(shapes.iter().map(|s| self.head(s, end)));
            let kind = head.and_then(|h| place(&HEADS, &h.map(|h| h.kind)));
            let size =
                head.map(|h| h.map_or(4, |h| usize::from(h.width.min(2) * 3 + h.length.min(2))));
            let (kind_name, size_name) = match end {
                false => ("Begin Arrow type", "Begin Arrow size"),
                true => ("End Arrow type", "End Arrow size"),
            };
            rows.push(
                row(
                    What::HeadKind(end),
                    kind_name,
                    Control::Combo(names(&HEADS), kind),
                )
                .enabled(open),
            );
            rows.push(
                row(
                    What::HeadSize(end),
                    size_name,
                    Control::Combo(HEAD_SIZES[usize::from(end)].into(), size),
                )
                .enabled(open && head.flatten().is_some()),
            );
        }
        rows
    }

    fn head(&self, shape: &Shape, end: bool) -> Option<Head> {
        let lines = &self.book.shape_theme().lines;
        line_says(shape, lines, |l| if end { l.end } else { l.start })
    }

    pub(super) fn set_paint(
        &mut self,
        memory: &mut FormatMemory,
        what: What,
        value: Value,
    ) -> bool {
        let edits = self.paint_edits(memory, what, &value);
        edits.is_some_and(|edits| self.edit_shapes(&edits))
    }

    fn paint_edits(
        &self,
        memory: &mut FormatMemory,
        what: What,
        value: &Value,
    ) -> Option<Vec<ShapeEdit>> {
        let one = |edit| Some(vec![edit]);
        let now = |part| self.paints(part).into_iter().next();
        match (what, value) {
            (What::Paint(part), Value::Choice(to)) => {
                memory.stop = 0;
                let was = now(part)?;
                if kind(&was, part.is_line()) == Some(*to) && same(self.paints(part)).is_some() {
                    return None;
                }
                let solid = match &was {
                    Fill::Solid(color) => color.clone(),
                    _ => part.usual(),
                };
                one(part.edit(match to {
                    0 => Fill::None,
                    1 => Fill::Solid(solid),
                    2 => Fill::Gradient(preset(0)),
                    4 => Fill::Pattern {
                        name: "pct5".to_owned(),
                        ink: ShapeColor::theme(4),
                        ground: ShapeColor::theme(0),
                    },
                    _ => return None,
                }))
            }
            (What::Color(part), Value::Color(color)) => {
                // As much shows through it as did.
                let seen = match now(part)? {
                    Fill::Solid(was) => opaque(&was),
                    _ => 1.,
                };
                one(part.edit(Fill::Solid(with_opaque(color, seen))))
            }
            (What::Transparency(part), Value::Number(v)) => {
                let seen = 1. - v.clamp(0., 100.) / 100.;
                match now(part)? {
                    Fill::Solid(color) => one(part.edit(Fill::Solid(with_opaque(&color, seen)))),
                    Fill::Picture(_) => one(ShapeEdit::Transparency(1. - seen)),
                    _ => None,
                }
            }
            (What::Pattern | What::Foreground | What::Background, _) => {
                let Fill::Pattern {
                    mut name,
                    mut ink,
                    mut ground,
                } = now(Part::Fill)?
                else {
                    return None;
                };
                match (what, value) {
                    (What::Pattern, Value::Choice(to)) => name = PATTERNS.get(*to)?.1.to_owned(),
                    (What::Foreground, Value::Color(color)) => ink = color.clone(),
                    (What::Background, Value::Color(color)) => ground = color.clone(),
                    _ => return None,
                }
                one(ShapeEdit::FillWith(Fill::Pattern { name, ink, ground }))
            }
            (What::LineWidth(part), Value::Number(points)) => {
                let points = points.clamp(0., 1584.);
                one(match part {
                    Part::TextLine => ShapeEdit::Letters(LetterEdit::LineWidth(points)),
                    _ => ShapeEdit::LineWidth(points),
                })
            }
            (What::Dash(part), Value::Choice(to)) => {
                let name = DASHES.get(*to)?.1;
                one(match part {
                    Part::TextLine => ShapeEdit::Letters(LetterEdit::LineDash(name)),
                    _ => ShapeEdit::LineDash(name),
                })
            }
            (What::Compound, Value::Choice(to)) => {
                one(ShapeEdit::LineCompound(COMPOUNDS.get(*to)?.1))
            }
            (What::Cap, Value::Choice(to)) => one(ShapeEdit::LineCap(CAPS.get(*to)?.1)),
            (What::Join, Value::Choice(to)) => one(ShapeEdit::LineJoin(JOINS.get(*to)?.1)),
            (What::HeadKind(end) | What::HeadSize(end), Value::Choice(to)) => {
                let shapes = self.format_shapes();
                let was = shapes.first().and_then(|s| self.head(s, end));
                let head = match what {
                    What::HeadKind(_) => HEADS.get(*to)?.1.map(|kind| Head {
                        kind,
                        width: was.map_or(1, |h| h.width),
                        length: was.map_or(1, |h| h.length),
                    }),
                    _ => Some(Head {
                        width: (to / 3).min(2) as u8,
                        length: (to % 3) as u8,
                        ..was?
                    }),
                };
                one(ShapeEdit::LineHead { end, head })
            }
            _ => self.gradient_edit(memory, what, value).map(|e| vec![e]),
        }
    }

    /// A change to the gradient a part is painted with.
    fn gradient_edit(
        &self,
        memory: &mut FormatMemory,
        what: What,
        value: &Value,
    ) -> Option<ShapeEdit> {
        let part = match what {
            What::GradientPreset(part)
            | What::GradientType(part)
            | What::GradientDirection(part)
            | What::GradientAngle(part)
            | What::Stop(part)
            | What::AddStop(part)
            | What::RemoveStop(part)
            | What::StopColor(part)
            | What::StopPosition(part)
            | What::StopTransparency(part)
            | What::StopBrightness(part) => part,
            What::TurnsWithShape => Part::Fill,
            _ => return None,
        };
        let Some(Fill::Gradient(gradient)) = self.paints(part).into_iter().next() else {
            return None;
        };
        let gradient = self.gradient_after(gradient, memory, what, value)?;
        Some(part.edit(Fill::Gradient(gradient)))
    }

    /// `gradient` as a control of it changes it.
    pub(super) fn gradient_after(
        &self,
        mut gradient: Gradient,
        memory: &mut FormatMemory,
        what: What,
        value: &Value,
    ) -> Option<Gradient> {
        let at = memory.stop.min(gradient.stops.len().checked_sub(1)?);
        match (what, value) {
            (What::GradientPreset(_), Value::Choice(to)) => {
                memory.stop = 0;
                gradient = preset(*to);
            }
            (What::GradientType(_), Value::Choice(to)) => {
                let corner = [1.; 4];
                gradient.way = match to {
                    0 => GradientWay::Linear {
                        angle: 90.,
                        scaled: true,
                    },
                    1 => GradientWay::Circle(corner),
                    2 => GradientWay::Rect(corner),
                    _ => GradientWay::Outline([0.5; 4]),
                };
            }
            (What::GradientDirection(_), Value::Choice(to)) => {
                let focus = || CORNERS.get(*to).map(|(_, (x, y))| [*x, *y, *x, *y]);
                gradient.way = match gradient.way {
                    GradientWay::Linear { .. } => GradientWay::Linear {
                        angle: LINEAR.get(*to)?.1,
                        scaled: true,
                    },
                    GradientWay::Circle(_) => GradientWay::Circle(focus()?),
                    GradientWay::Rect(_) => GradientWay::Rect(focus()?),
                    GradientWay::Outline(_) => return None,
                };
            }
            (What::GradientAngle(_), Value::Number(angle)) => {
                gradient.way = GradientWay::Linear {
                    angle: angle.rem_euclid(360.),
                    scaled: false,
                };
            }
            (What::Stop(_), Value::Choice(to)) => {
                memory.stop = (*to).min(gradient.stops.len() - 1);
                return None;
            }
            (What::AddStop(_), _) => {
                if gradient.stops.len() >= *STOPS.end() {
                    return None;
                }
                // Halfway to the next, or for the last to the one before,
                // in the colour that is there.
                let other = if at + 1 < gradient.stops.len() {
                    at + 1
                } else {
                    at.checked_sub(1)?
                };
                let colors = self.book.theme().colors.colors;
                let of = |n: usize| gradient.stops[n].1.resolve(&colors, Rgba::BLACK);
                let color = of(at).mix(of(other), 0.5);
                let middle = (gradient.stops[at].0 + gradient.stops[other].0) / 2.;
                let new = with_opaque(&ShapeColor::rgb(color.rgb), f64::from(color.alpha));
                let to = at.max(other);
                gradient.stops.insert(to, (middle, new));
                memory.stop = to;
            }
            (What::RemoveStop(_), _) => {
                if gradient.stops.len() <= *STOPS.start() {
                    return None;
                }
                gradient.stops.remove(at);
                memory.stop = at.min(gradient.stops.len() - 1);
            }
            (What::StopColor(_), Value::Color(color)) => {
                let seen = opaque(&gradient.stops[at].1);
                gradient.stops[at].1 = with_opaque(color, seen);
            }
            (What::StopPosition(_), Value::Number(v)) => {
                let mut stop = gradient.stops.remove(at);
                stop.0 = v.clamp(0., 100.) / 100.;
                let to = gradient.stops.iter().filter(|s| s.0 < stop.0).count();
                // Among those at the same place it stays where it was.
                let same = gradient.stops.iter().filter(|s| s.0 == stop.0).count();
                let to = at.clamp(to, to + same);
                gradient.stops.insert(to, stop);
                memory.stop = to;
            }
            (What::StopTransparency(_), Value::Number(v)) => {
                let color = &mut gradient.stops[at].1;
                *color = with_opaque(color, 1. - v.clamp(0., 100.) / 100.);
            }
            (What::StopBrightness(_), Value::Number(v)) => {
                let color = &mut gradient.stops[at].1;
                *color = with_brightness(color, v.clamp(-100., 100.) / 100.);
            }
            (What::TurnsWithShape, Value::On(on)) => gradient.turns = *on,
            _ => return None,
        }
        Some(gradient)
    }
}

fn width(emu: Option<f64>) -> Control {
    number(
        emu.map(|w| (w / POINT * 100.).round() / 100.),
        Unit::Points,
        (0., 1584.),
        0.25,
    )
}

fn dash<'a>(dashes: impl Iterator<Item = Option<&'a Dash>>) -> Control {
    let of = |dash: Option<&Dash>| match dash {
        None => Some(0),
        Some(Dash::Preset(name)) => DASHES.iter().position(|(_, d)| d == name),
        Some(Dash::Custom(_)) => None,
    };
    dash_combo(same(dashes.map(of)).flatten())
}

pub(super) fn dash_combo(chosen: Option<usize>) -> Control {
    Control::Combo(names(&DASHES), chosen)
}

pub(super) fn gradient_rows(part: Part, gradient: &Gradient, memory: &FormatMemory) -> Vec<Row> {
    let (kind, directions, direction, angle) = match gradient.way {
        GradientWay::Linear { angle, .. } => (
            0,
            names(&LINEAR),
            LINEAR.iter().position(|(_, a)| (a - angle).abs() < 0.05),
            Some(angle),
        ),
        GradientWay::Circle(focus) | GradientWay::Rect(focus) => (
            if matches!(gradient.way, GradientWay::Circle(_)) {
                1
            } else {
                2
            },
            names(&CORNERS),
            CORNERS
                .iter()
                .position(|(_, (x, y))| [*x, *y, *x, *y] == focus),
            None,
        ),
        GradientWay::Outline(_) => (3, vec!["From Center"], Some(0), None),
    };
    let at = memory.stop.min(gradient.stops.len().saturating_sub(1));
    let (place, color) = match gradient.stops.get(at) {
        Some((place, color)) => (*place, color.clone()),
        None => return Vec::new(),
    };
    let percent = |v: f64| Some((v * 100.).round());
    let same_as = (0..GRADIENT_PRESETS.len()).position(|n| preset(n) == *gradient);
    let slide = |value, least| slider(value, Unit::Percent, (least, 100.), 1.);
    let mut rows = vec![
        row(
            What::GradientPreset(part),
            "Preset gradients",
            Control::Combo(GRADIENT_PRESETS.into(), same_as),
        ),
        row(
            What::GradientType(part),
            "Type",
            Control::Combo(GRADIENT_TYPES.into(), Some(kind)),
        ),
        row(
            What::GradientDirection(part),
            "Direction",
            Control::Combo(directions, direction),
        )
        .enabled(kind != 3),
        row(
            What::GradientAngle(part),
            "Angle",
            number(Some(angle.unwrap_or(0.)), Unit::Degrees, (0., 359.9), 10.),
        )
        .enabled(angle.is_some()),
        row(What::Words, "Gradient stops", Control::Heading),
        row(
            What::Stop(part),
            "Gradient stops",
            Control::Stops(gradient.stops.clone(), at),
        ),
        row(What::AddStop(part), "Add gradient stop", Control::Button)
            .enabled(gradient.stops.len() < *STOPS.end()),
        row(
            What::RemoveStop(part),
            "Remove gradient stop",
            Control::Button,
        )
        .enabled(gradient.stops.len() > *STOPS.start()),
        row(
            What::StopColor(part),
            "Color",
            Control::Color(Some(color.clone())),
        ),
        row(
            What::StopPosition(part),
            "Position",
            slide(percent(place), 0.),
        ),
        row(
            What::StopTransparency(part),
            "Transparency",
            slide(percent(1. - opaque(&color)), 0.),
        ),
        row(
            What::StopBrightness(part),
            "Brightness",
            slide(percent(brightness(&color)), -100.),
        ),
    ];
    if part == Part::Fill {
        rows.push(row(
            What::TurnsWithShape,
            "Rotate with shape",
            Control::Check(Some(gradient.turns)),
        ));
    }
    rows
}
