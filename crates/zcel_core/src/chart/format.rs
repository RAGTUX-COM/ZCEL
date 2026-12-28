//! What is set by hand on one part of a chart: the fill and the outline
//! of Shape Fill and Shape Outline, and the look of its text. The chart
//! keeps what was set ([`Chart::formats`]), which is what a writer puts
//! into that part of its file, and its look ([`Chart::look`]) is changed
//! with it, which is what is drawn.

use std::collections::HashMap;

use super::look::{
    Family, Lettering, Look, Paint, Painted, PartLook, SeriesLook, Shade, Stroke, Surface, Symbol,
};
use super::parts::mark_box;
use super::{Chart, Face, Mark, Part, PlotKind, PlotLines, Series, look};
use crate::shape::color::{Rgba, ShapeColor};
use crate::shape::{Gradient, GradientWay};

/// Pixels to the point.
const PX: f32 = 96. / 72.;

/// How a line is dashed, by the names of Shape Outline's Dashes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dash {
    Solid,
    RoundDot,
    SquareDot,
    Dash,
    DashDot,
    LongDash,
    LongDashDot,
    LongDashDotDot,
}

impl Dash {
    pub const ALL: [Self; 8] = [
        Self::Solid,
        Self::RoundDot,
        Self::SquareDot,
        Self::Dash,
        Self::DashDot,
        Self::LongDash,
        Self::LongDashDot,
        Self::LongDashDotDot,
    ];

    /// DrawingML's name for it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::RoundDot => "sysDot",
            Self::SquareDot => "sysDash",
            Self::Dash => "dash",
            Self::DashDot => "dashDot",
            Self::LongDash => "lgDash",
            Self::LongDashDot => "lgDashDot",
            Self::LongDashDotDot => "lgDashDotDot",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|d| d.name() == name)
    }

    /// A dash and a gap, in widths of the line.
    pub fn lengths(self) -> Option<(f32, f32)> {
        match self {
            Self::Solid => None,
            Self::RoundDot => Some((1., 1.)),
            Self::SquareDot => Some((3., 1.)),
            Self::LongDash => Some((8., 3.)),
            _ => Some((4., 3.)),
        }
    }
}

/// A colour set by hand: the one it shows, and for one picked from the
/// theme which of the theme's it is, for the file to say so.
#[derive(Debug, Clone, PartialEq)]
pub struct Ink {
    /// `0xRRGGBB`.
    pub rgb: u32,
    /// How opaque it is, from 0 to 1; one of the theme's says it too.
    pub alpha: f32,
    pub theme: Option<ShapeColor>,
}

impl Ink {
    pub const fn rgb(rgb: u32) -> Self {
        Self {
            rgb,
            alpha: 1.,
            theme: None,
        }
    }

    /// Whether a colour alone says it, as a series keeps its own.
    pub fn is_plain(&self) -> bool {
        self.theme.is_none() && self.alpha >= 1.
    }

    fn shade(&self) -> Shade {
        Shade {
            rgb: self.rgb,
            alpha: self.alpha,
        }
    }
}

/// A gradient set by hand, and its stops as the theme at the time shows
/// them.
#[derive(Debug, Clone, PartialEq)]
pub struct Fade {
    pub gradient: Gradient,
    stops: look::Stops,
}

impl Fade {
    /// `colors` are the theme's.
    pub fn new(gradient: Gradient, colors: &[u32]) -> Self {
        let stops = gradient.stops.iter().map(|(at, color)| {
            let seen = color.resolve(colors, Rgba::BLACK);
            let shade = Shade {
                rgb: seen.rgb,
                alpha: seen.alpha,
            };
            (*at as f32, shade)
        });
        Self {
            stops: stops.collect(),
            gradient,
        }
    }

    /// As it is drawn, and as a reader has it.
    fn paint(&self) -> Paint {
        let stops = self.stops.clone();
        match self.gradient.way {
            GradientWay::Linear { angle, .. } => Paint::Linear {
                angle: angle as f32,
                stops,
            },
            GradientWay::Rect([l, t, r, b])
            | GradientWay::Circle([l, t, r, b])
            | GradientWay::Outline([l, t, r, b]) => Paint::Radial {
                center: ((l + r) as f32 / 2., (t + b) as f32 / 2.),
                square: !matches!(self.gradient.way, GradientWay::Circle(_)),
                stops,
            },
        }
    }
}

/// One thing set on the markers of a series.
#[derive(Debug, Clone, PartialEq)]
pub enum MarkerEdit {
    /// No markers.
    None,
    Kind(Symbol),
    /// How wide they are, in points.
    Size(f32),
    Fill(Option<Ink>),
    Line(Option<Ink>),
    /// The weight of their outline in points.
    Weight(f32),
}

/// What is set on the markers of a series: nothing of what is `None`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MarkerFormat {
    pub kind: Option<Symbol>,
    pub size: Option<f32>,
    pub fill: Option<Option<Ink>>,
    pub line: Option<Option<Ink>>,
    pub weight: Option<f32>,
}

impl MarkerFormat {
    fn set(&mut self, edit: MarkerEdit) {
        match edit {
            MarkerEdit::None => *self = Self::default(),
            MarkerEdit::Kind(kind) => self.kind = Some(kind),
            MarkerEdit::Size(size) => self.size = Some(size),
            MarkerEdit::Fill(fill) => self.fill = Some(fill),
            MarkerEdit::Line(line) => self.line = Some(line),
            MarkerEdit::Weight(weight) => {
                self.weight = Some(weight);
                if self.line == Some(None) {
                    self.line = Some(Some(Ink::rgb(0)));
                }
            }
        }
    }

    fn edits(&self) -> impl Iterator<Item = MarkerEdit> {
        [
            self.kind.map(MarkerEdit::Kind),
            self.size.map(MarkerEdit::Size),
            self.fill.clone().map(MarkerEdit::Fill),
            self.weight.map(MarkerEdit::Weight),
            self.line.clone().map(MarkerEdit::Line),
        ]
        .into_iter()
        .flatten()
    }

    /// What it says of a shape, as a part's format says it.
    pub fn shape(&self) -> PartFormat {
        PartFormat {
            fill: self.fill.clone(),
            line: self.line.clone(),
            weight: self.weight,
            ..PartFormat::default()
        }
    }
}

/// The size in points of the markers Excel gives a line.
const MARKER: f32 = 5.;

/// A shadow cast behind a part: its colour, how far its edge is spread and
/// how far it is moved, in points, and which way, in degrees clockwise
/// from the right.
#[derive(Debug, Clone, PartialEq)]
pub struct Cast {
    pub ink: Ink,
    pub blur: f32,
    pub distance: f32,
    pub angle: f32,
}

impl Cast {
    fn shadow(&self) -> look::Shadow {
        let (sin, cos) = self.angle.to_radians().sin_cos();
        let far = self.distance * PX;
        look::Shadow {
            shade: self.ink.shade(),
            blur: self.blur * PX,
            offset: (far * cos, far * sin),
        }
    }
}

/// One thing set on a part.
#[derive(Debug, Clone, PartialEq)]
pub enum FormatEdit {
    /// A colour inside it, or no fill.
    Fill(Option<Ink>),
    /// A gradient inside it.
    Gradient(Fade),
    /// The colour of its outline, or no outline.
    Line(Option<Ink>),
    /// The outline's weight in points.
    Weight(f32),
    Dash(Dash),
    Bold(bool),
    Italic(bool),
    Underline(bool),
    /// The font of its text, or the theme's.
    Family(Option<Family>),
    /// The size of its text in points.
    Size(f32),
    /// The colour of its text.
    Color(Ink),
    /// How its text is turned, in degrees clockwise from level, up to 90
    /// either way.
    Turn(f32),
    /// Its shadow, or none.
    Shadow(Option<Cast>),
    /// The colour of its glow and how far it reaches in points, or none.
    Glow(Option<(Ink, f32)>),
    /// Of the points of a line.
    Marker(MarkerEdit),
}

/// What is set on a part: nothing of what is `None`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PartFormat {
    /// The part is first put back as the chart's style has it (Reset to
    /// Match Style).
    pub reset: bool,
    pub fill: Option<Option<Ink>>,
    pub line: Option<Option<Ink>>,
    pub weight: Option<f32>,
    pub dash: Option<Dash>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub family: Option<Option<Family>>,
    pub size: Option<f32>,
    pub color: Option<Ink>,
    pub turn: Option<f32>,
    /// In the place of `fill`.
    pub gradient: Option<Fade>,
    pub shadow: Option<Option<Cast>>,
    pub glow: Option<Option<(Ink, f32)>>,
    pub marker: MarkerFormat,
}

impl PartFormat {
    fn set(&mut self, edit: FormatEdit) {
        match edit {
            FormatEdit::Fill(fill) => {
                self.fill = Some(fill);
                self.gradient = None;
            }
            FormatEdit::Gradient(fade) => {
                self.fill = None;
                self.gradient = Some(fade);
            }
            FormatEdit::Line(line) => self.line = Some(line),
            FormatEdit::Weight(weight) => {
                self.weight = Some(weight);
                self.draw_line();
            }
            FormatEdit::Dash(dash) => {
                self.dash = Some(dash);
                self.draw_line();
            }
            FormatEdit::Bold(bold) => self.bold = Some(bold),
            FormatEdit::Italic(italic) => self.italic = Some(italic),
            FormatEdit::Underline(underline) => self.underline = Some(underline),
            FormatEdit::Family(family) => self.family = Some(family),
            FormatEdit::Size(size) => self.size = Some(size),
            FormatEdit::Color(color) => self.color = Some(color),
            FormatEdit::Turn(turn) => self.turn = Some(turn),
            FormatEdit::Shadow(cast) => self.shadow = Some(cast),
            FormatEdit::Glow(glow) => self.glow = Some(glow),
            FormatEdit::Marker(edit) => self.marker.set(edit),
        }
    }

    /// A line turned off and then given a weight or dashes is one again,
    /// in black.
    fn draw_line(&mut self) {
        if self.line == Some(None) {
            self.line = Some(Some(Ink::rgb(0)));
        }
    }

    /// Notes that `edit` was made; `own` when the series itself says it.
    fn note(&mut self, edit: &FormatEdit, own: bool) {
        match (own, edit) {
            // No fill set before does not outlive a colour.
            (true, FormatEdit::Fill(_)) => (self.fill, self.gradient) = (None, None),
            (true, FormatEdit::Line(_)) => self.line = None,
            (true, _) => {}
            (false, _) => self.set(edit.clone()),
        }
    }

    /// Says what it left to the others, that of `text` and `around`: no
    /// fill or outline, and the colour and the size of the words.
    fn keep(&mut self, text: &Lettering, around: &Surface) {
        if around.fill == Paint::None && self.gradient.is_none() {
            self.fill.get_or_insert(None);
        }
        if around.line.is_none() {
            self.line.get_or_insert(None);
        }
        self.color.get_or_insert(Ink::rgb(text.color));
        self.size.get_or_insert(text.size / PX);
    }

    /// Each thing it sets.
    fn edits(&self) -> Vec<FormatEdit> {
        [
            self.fill.clone().map(FormatEdit::Fill),
            self.gradient.clone().map(FormatEdit::Gradient),
            // The weight and dashes of a line that was turned off since
            // do not turn it on.
            self.weight.map(FormatEdit::Weight),
            self.dash.map(FormatEdit::Dash),
            self.line.clone().map(FormatEdit::Line),
            self.bold.map(FormatEdit::Bold),
            self.italic.map(FormatEdit::Italic),
            self.underline.map(FormatEdit::Underline),
            self.family.map(FormatEdit::Family),
            self.size.map(FormatEdit::Size),
            self.color.clone().map(FormatEdit::Color),
            self.turn.map(FormatEdit::Turn),
            self.shadow.clone().map(FormatEdit::Shadow),
            self.glow.clone().map(FormatEdit::Glow),
        ]
        .into_iter()
        .flatten()
        .chain(self.marker.edits().map(FormatEdit::Marker))
        .collect()
    }

    /// Whether it says anything of a shape: its fill or its outline.
    pub fn shapes(&self) -> bool {
        self.fill.is_some()
            || self.gradient.is_some()
            || self.line.is_some()
            || self.weight.is_some()
            || self.dash.is_some()
            || self.shadow.is_some()
            || self.glow.is_some()
    }

    /// Whether it says anything of text.
    pub fn letters(&self) -> bool {
        self.bold.is_some()
            || self.italic.is_some()
            || self.underline.is_some()
            || self.family.is_some()
            || self.size.is_some()
            || self.color.is_some()
            || self.turn.is_some()
    }
}

/// What can be set on a part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Takes {
    pub fill: bool,
    pub line: bool,
    pub text: bool,
    pub turn: bool,
    pub marker: bool,
    /// A shadow and a glow.
    pub effects: bool,
}

impl Takes {
    const NONE: Self = Self {
        fill: false,
        line: false,
        text: false,
        turn: false,
        marker: false,
        effects: false,
    };

    fn takes(self, edit: &FormatEdit) -> bool {
        match edit {
            FormatEdit::Fill(_) | FormatEdit::Gradient(_) => self.fill,
            FormatEdit::Line(_) | FormatEdit::Weight(_) | FormatEdit::Dash(_) => self.line,
            FormatEdit::Marker(_) => self.marker,
            FormatEdit::Turn(_) => self.turn,
            FormatEdit::Shadow(_) | FormatEdit::Glow(_) => self.effects,
            _ => self.text,
        }
    }
}

fn fill(surface: &mut Surface, fill: Option<&Ink>) {
    surface.fill = fill.map_or(Paint::None, |ink| Paint::Solid(ink.shade()));
}

/// `line` after `edit`. A weight or dashes given to no line make one, in
/// black.
fn outline(line: Option<Stroke>, edit: &FormatEdit) -> Option<Stroke> {
    let drawn = line.unwrap_or(Stroke::new(0, 0.75 * PX));
    match edit {
        FormatEdit::Line(None) => None,
        FormatEdit::Line(Some(ink)) => Some(Stroke {
            shade: ink.shade(),
            ..drawn
        }),
        FormatEdit::Weight(points) => Some(Stroke {
            // As a reader has the width its file gives in EMU.
            width: (points * 12_700.).round() / 9525.,
            ..drawn
        }),
        FormatEdit::Dash(dash) => Some(Stroke {
            dash: dash.lengths(),
            ..drawn
        }),
        _ => line,
    }
}

fn shape(surface: &mut Surface, edit: &FormatEdit) {
    match edit {
        FormatEdit::Fill(ink) => fill(surface, ink.as_ref()),
        FormatEdit::Gradient(fade) => surface.fill = fade.paint(),
        FormatEdit::Shadow(cast) => surface.shadow = cast.as_ref().map(Cast::shadow),
        FormatEdit::Glow(glow) => {
            surface.glow = glow.as_ref().map(|(ink, reach)| look::Shadow {
                shade: ink.shade(),
                blur: reach * PX * 2.,
                offset: (0., 0.),
            });
        }
        _ => surface.line = outline(surface.line, edit),
    }
}

/// A line that is always there: with no outline it is seen through.
fn rule(stroke: &mut Stroke, edit: &FormatEdit) {
    // One seen through is one that was turned off.
    let was = Some(*stroke).filter(|l| l.shade.alpha > 0.);
    *stroke = outline(was, edit).unwrap_or(Stroke {
        shade: Shade {
            alpha: 0.,
            ..stroke.shade
        },
        ..*stroke
    });
}

fn letters(text: &mut Lettering, edit: &FormatEdit) {
    match edit {
        FormatEdit::Bold(bold) => text.face.bold = *bold,
        FormatEdit::Italic(italic) => text.face.italic = *italic,
        FormatEdit::Underline(underline) => text.face.underline = *underline,
        FormatEdit::Family(family) => text.face.family = *family,
        FormatEdit::Size(points) => text.size = points * 96. / 72.,
        FormatEdit::Color(ink) => text.color = ink.rgb,
        FormatEdit::Turn(degrees) => text.turn = Some(degrees.clamp(-90., 90.)),
        _ => {}
    }
}

/// The look of point `point` of the series of `index` in `look`, one that
/// says nothing yet when it had none.
fn point_entry(look: &mut Look, index: u32, point: u32) -> &mut SeriesLook {
    let is = |l: &SeriesLook| (l.index, l.point) == (index, Some(point));
    let at = look.series.iter().position(is).unwrap_or_else(|| {
        look.series.push(SeriesLook {
            index,
            point: Some(point),
            color: None,
            body: Surface::NONE,
            marker: None,
            labels: None,
        });
        look.series.len() - 1
    });
    &mut look.series[at]
}

impl super::Plot {
    /// How many points `series` has, and whether they vary in colour.
    fn varied(&self, series: &Series) -> (usize, bool) {
        let vary = matches!(self.kind, PlotKind::Pie { .. })
            || (self.vary_colors && self.series.len() == 1);
        let count = series.values.as_ref().map_or(0, |v| v.cached.len());
        (count, vary)
    }
}

impl Chart {
    /// What can be set on `part` of this chart.
    pub fn part_takes(&self, part: Part) -> Takes {
        // A chart of the kinds Excel 2016 brought is written otherwise.
        if self
            .plots
            .iter()
            .any(|p| matches!(p.kind, PlotKind::Extended(_)))
        {
            return Takes::NONE;
        }
        let (fill, line, text) = match part {
            Part::ChartArea | Part::PlotArea | Part::UpBars | Part::DownBars => (true, true, false),
            Part::Legend
            | Part::DataLabels(_)
            | Part::DataLabel { .. }
            | Part::Title
            | Part::AxisTitle(_)
            | Part::TrendlineLabel { .. }
            | Part::DataTable => (true, true, true),
            Part::LegendEntry(_) => (false, false, true),
            Part::Axis(_) => (false, true, true),
            Part::Gridlines { .. }
            | Part::DropLines
            | Part::HighLowLines
            | Part::SeriesLines
            | Part::Trendline { .. }
            | Part::ErrorBars { .. } => (false, true, false),
            Part::Series(index) => match self.series_at(index) {
                Some((plot, _)) if self.is_lined(&self.plots[plot]) => (false, true, false),
                Some(_) => (true, true, false),
                None => (false, false, false),
            },
            // Of a line's points nothing is kept of its own.
            Part::Point { series, .. } => match self.series_at(series) {
                Some((plot, _)) => {
                    let solid = !self.is_lined(&self.plots[plot]);
                    (solid, solid, false)
                }
                None => (false, false, false),
            },
        };
        let marker = match part {
            Part::Series(_) => line && !fill,
            _ => false,
        };
        let turn = match part {
            Part::Title | Part::AxisTitle(_) | Part::DataLabels(_) | Part::DataLabel { .. } => true,
            // The names round a net and those in depth lie level.
            Part::Axis(_) => {
                let flat = |p: &super::Plot| {
                    !matches!(p.kind, PlotKind::Radar { .. } | PlotKind::Surface { .. })
                };
                self.view.is_none() && self.plots.iter().all(flat)
            }
            _ => false,
        };
        Takes {
            fill,
            line,
            text,
            turn,
            marker,
            // Those of words alone are not drawn.
            effects: match part {
                Part::ChartArea | Part::PlotArea | Part::Legend => true,
                Part::UpBars | Part::DownBars => true,
                Part::Series(_) | Part::Point { .. } => line && self.view.is_none(),
                _ => false,
            },
        }
    }

    /// Fills the series of `index` with the colour its place gives it, as
    /// Excel's Automatic does. Says whether it could.
    pub fn fill_automatically(&mut self, index: u32) -> bool {
        // Any other fill is known by its colour alone, which can be the
        // automatic one: what comes in the place of these is said.
        let more = |fill: Paint| !matches!(fill, Paint::Solid(shade) if shade.alpha >= 1.);
        let was = self.part_surface(Part::Series(index));
        let mut said = Vec::new();
        if was.is_some_and(|body| more(body.fill)) {
            said.push((Part::Series(index), self.automatic_tone(index)));
        }
        let points = self.bodies_apart(index);
        let points: Vec<u32> = points
            .into_iter()
            .filter_map(|(point, body)| more(body.fill).then_some(point))
            .collect();
        let color = Ink::rgb(self.automatic_color(index));
        if !self.format_part(Part::Series(index), &FormatEdit::Fill(Some(color))) {
            return false;
        }
        let Some((plot, at)) = self.series_at(index) else {
            return false;
        };
        self.plots[plot].series[at].fill = None;
        // Its points too are in the colours they would be.
        let mut bodies = self.bodies_apart(index);
        self.plots[plot].series[at].point_fills.clear();
        let series = &self.plots[plot].series[at];
        let (count, vary) = self.plots[plot].varied(series);
        for (point, body) in &mut bodies {
            let color = self.drawn_point_color(series, *point, count, vary);
            body.fill = Paint::Solid(Shade::solid(color));
        }
        said.extend(points.into_iter().map(|point| {
            let tone = match vary {
                true => self.automatic_point_tone(point, count as u32),
                false => self.automatic_tone(index),
            };
            let series = index;
            (Part::Point { series, point }, tone)
        }));
        self.paint_points(index, bodies);
        let formats = self.formats.iter().enumerate();
        let known: HashMap<Part, usize> = formats.map(|(n, (part, _))| (*part, n)).collect();
        for (part, tone) in said {
            let fill = Some(Ink {
                theme: Some(tone.picked()),
                ..Ink::rgb(tone.rgb(&self.accents))
            });
            match known.get(&part) {
                Some(n) => self.formats[*n].1.set(FormatEdit::Fill(fill)),
                None => self.formats.push((
                    part,
                    PartFormat {
                        fill: Some(fill),
                        ..PartFormat::default()
                    },
                )),
            }
        }
        true
    }

    /// What was set by hand on `part`.
    pub fn part_format(&self, part: Part) -> Option<&PartFormat> {
        self.formats
            .iter()
            .find(|(p, _)| *p == part)
            .map(|(_, f)| f)
    }

    /// The text of `part` as it is drawn, for a part that has text.
    pub fn part_text(&self, part: Part) -> Option<Lettering> {
        let look = self.look();
        Some(match part {
            Part::Title => look.title,
            Part::Legend => look.legend,
            Part::Axis(n) => look.axes[n % 4].text,
            Part::AxisTitle(n) => look.axes[n % 4].title,
            Part::DataLabels(index) => self.labels_of(index, None)?.0,
            Part::DataLabel { series, point } => self.labels_of(series, Some(point))?.0,
            Part::LegendEntry(n) => self.entry_text(n),
            Part::TrendlineLabel { .. } => self.trend_label(part).0,
            Part::DataTable => look.table.0,
            _ => return None,
        })
    }

    /// The fill and the outline of `part` as it is drawn, for a part that
    /// has them: with no outline none is said, and of a line its outline
    /// alone.
    pub fn part_surface(&self, part: Part) -> Option<Surface> {
        let look = self.look();
        let line = |line: Option<Stroke>| Surface {
            line: line.filter(|l| l.shade.alpha > 0.),
            ..Surface::NONE
        };
        Some(match part {
            Part::ChartArea => look.area.clone(),
            Part::PlotArea => look.plot.clone(),
            Part::UpBars => look.up.clone(),
            Part::DownBars => look.down.clone(),
            Part::Legend => look.legend_box.clone(),
            Part::Title | Part::AxisTitle(_) => look.body_of(part),
            Part::TrendlineLabel { .. } => self.trend_label(part).1,
            Part::DataTable => Surface {
                fill: look.body_of(part).fill,
                ..line(Some(look.table.1))
            },
            Part::Axis(n) => line(look.axes[n % 4].line),
            Part::Gridlines { axis, minor: false } => line(Some(look.axes[axis % 4].gridlines)),
            Part::Gridlines { axis, minor: true } => {
                line(Some(look.axes[axis % 4].minor_gridlines))
            }
            Part::DropLines | Part::SeriesLines => line(Some(look.drop)),
            Part::HighLowLines => line(Some(look.high_low)),
            Part::Trendline { .. } | Part::ErrorBars { .. } => line(self.detail_line(part)?),
            Part::Series(index) => {
                let (plot, at) = self.series_at(index)?;
                let plot = &self.plots[plot];
                self.body(plot, &plot.series[at])
            }
            Part::Point { series, point } => {
                let (plot, at) = self.series_at(series)?;
                let plot = &self.plots[plot];
                let (count, vary) = plot.varied(&plot.series[at]);
                self.point_body(plot, &plot.series[at], point as usize, count, vary)
            }
            Part::DataLabels(index) => self.labels_of(index, None)?.1,
            Part::DataLabel { series, point } => self.labels_of(series, Some(point))?.1,
            Part::LegendEntry(_) => return None,
        })
    }

    /// The text and the box of the labels of the series of `index`, or of
    /// one of them.
    fn labels_of(&self, index: u32, point: Option<u32>) -> Option<(Lettering, Surface)> {
        let (plot, series) = self.series_at(index)?;
        let plot = &self.plots[plot];
        let point = point.map_or(usize::MAX, |p| p as usize);
        Some(self.label_look(plot, &plot.series[series], point))
    }

    /// The text of entry `n` of the legend.
    pub(super) fn entry_text(&self, n: u32) -> Lettering {
        let look = self.look();
        look.part(Part::LegendEntry(n))
            .and_then(|l| l.text)
            .unwrap_or(look.legend)
    }

    /// The text and the box of a trendline's label.
    pub(super) fn trend_label(&self, part: Part) -> (Lettering, Surface) {
        let look = self.look();
        let own = look.part(part);
        let text = own.and_then(|l| l.text).unwrap_or(Lettering {
            size: super::LABEL_SIZE,
            face: Face::PLAIN,
            caps: false,
            turn: None,
            ..look.label
        });
        (text, look.body_of(part))
    }

    /// The colour, if it has one of its own, and the weight a trendline or
    /// error bars have beside their look.
    fn detail_spec(&self, part: Part) -> Option<(Option<u32>, Option<f32>)> {
        match part {
            Part::Trendline { series, n } => {
                let trend = self.series_of(series)?.detail.trendlines.get(n as usize)?;
                Some((trend.color, trend.width))
            }
            Part::ErrorBars { series, along_x } => {
                let bars = &self.series_of(series)?.detail.error_bars;
                let bars = bars.iter().find(|b| b.along_x == along_x)?;
                Some((bars.color, bars.width))
            }
            _ => None,
        }
    }

    /// The line a trendline or error bars are drawn in, `None` inside for
    /// those that are not seen.
    pub(super) fn detail_line(&self, part: Part) -> Option<Option<Stroke>> {
        let spec = self.detail_spec(part)?;
        // Changed since its look was read, it has the look it says.
        if let Some(look) = self.look().part(part).filter(|l| l.spec == spec)
            && let Some(body) = &look.body
        {
            return Some(body.line);
        }
        let (color, width) = spec;
        Some(Some(match part {
            Part::Trendline { series, n } => {
                let (plot, at) = self.series_at(series)?;
                let plot = &self.plots[plot];
                let own = &plot.series[at];
                let dashed = own.detail.trendlines[n as usize].dashed;
                Stroke {
                    dash: dashed.then_some((1.5, 1.5)),
                    ..Stroke::new(
                        color.unwrap_or_else(|| self.drawn_color(plot, own)),
                        width.map_or(2., |w| w * PX),
                    )
                }
            }
            _ => Stroke::new(
                color.unwrap_or(super::ErrorBars::COLOR),
                width.map_or(1., |w| w * PX),
            ),
        }))
    }

    /// Paints the box of a title, whose text is the last of `marks`, under
    /// that text.
    pub(super) fn paint_title_box(
        &self,
        part: Part,
        marks: &mut Vec<Mark>,
        pad: (f32, f32),
        measure: &dyn Fn(&str, f32, Face) -> f32,
    ) {
        let look = self.look();
        let Some(body) = look.part(part).and_then(|l| l.body.as_ref()) else {
            return;
        };
        if *body == Surface::NONE {
            return;
        }
        let Some(text) = marks.pop() else {
            return;
        };
        if let Some((l, t, r, b)) = mark_box(&text, measure) {
            let place = (l - pad.0, t - pad.1, r - l + pad.0 * 2., b - t + pad.1 * 2.);
            let ground = look.area.fill.color(0xFFFFFF).unwrap_or(0xFFFFFF);
            look::paint_rect(place, body, ground, marks);
        }
        marks.push(text);
    }

    /// Sets one thing on `part`; `false` if the part does not take it.
    pub fn format_part(&mut self, part: Part, edit: &FormatEdit) -> bool {
        // A point given its first look of its own has the series', with what
        // that was given since it was read.
        let handed = match part {
            Part::Point { series, point } if !self.points_apart(series).contains(&point) => {
                let theirs = self.part_format(Part::Series(series));
                let mut theirs = theirs.cloned().unwrap_or_default();
                (theirs.reset, theirs.marker) = (false, MarkerFormat::default());
                theirs
            }
            _ => PartFormat::default(),
        };
        // What a series is given its points with a look of their own are
        // too, as in Excel, and they keep the rest of theirs.
        let apart = match part {
            Part::Series(series) if !matches!(edit, FormatEdit::Marker(_)) => {
                Some((series, self.bodies_apart(series)))
            }
            _ => None,
        };
        if !self.set_on(part, edit, handed) {
            return false;
        }
        if let Some((series, bodies)) = apart {
            self.format_apart(series, bodies, edit);
        }
        if let Part::DataLabels(series) = part {
            self.format_labels_apart(series, edit);
        }
        true
    }

    /// Sets it on that part alone, one with nothing set on it yet having
    /// what is `handed` to it.
    fn set_on(&mut self, part: Part, edit: &FormatEdit, handed: PartFormat) -> bool {
        if !self.part_takes(part).takes(edit) || !self.has_part(part) {
            return false;
        }
        if let FormatEdit::Marker(MarkerEdit::Kind(kind)) = edit
            && let Some(fill) = self.marker_fill_with(part, *kind)
        {
            self.format_part(part, &FormatEdit::Marker(MarkerEdit::Fill(fill)));
        }
        let mut look = self.look().clone();
        match part {
            Part::ChartArea => shape(&mut look.area, edit),
            Part::PlotArea => shape(&mut look.plot, edit),
            Part::UpBars => shape(&mut look.up, edit),
            Part::DownBars => shape(&mut look.down, edit),
            Part::Legend => {
                shape(&mut look.legend_box, edit);
                letters(&mut look.legend, edit);
            }
            Part::Title | Part::AxisTitle(_) => {
                match part {
                    Part::AxisTitle(n) => letters(&mut look.axes[n % 4].title, edit),
                    _ => letters(&mut look.title, edit),
                }
                let mut body = look.body_of(part);
                shape(&mut body, edit);
                look.part_mut(part).body = Some(body);
            }
            Part::LegendEntry(n) => {
                let mut text = self.entry_text(n);
                letters(&mut text, edit);
                look.part_mut(part).text = Some(text);
            }
            Part::TrendlineLabel { .. } => {
                let (mut text, mut body) = self.trend_label(part);
                letters(&mut text, edit);
                shape(&mut body, edit);
                let own = look.part_mut(part);
                (own.text, own.body) = (Some(text), Some(body));
            }
            Part::Trendline { .. } | Part::ErrorBars { .. } => {
                let (Some(line), Some(spec)) = (self.detail_line(part), self.detail_spec(part))
                else {
                    return false;
                };
                let line = outline(line, edit);
                let own = look.part_mut(part);
                own.spec = spec;
                own.body = Some(Surface {
                    line,
                    ..Surface::NONE
                });
            }
            Part::DataTable => {
                letters(&mut look.table.0, edit);
                if let FormatEdit::Fill(_) | FormatEdit::Gradient(_) = edit {
                    let mut body = look.body_of(part);
                    shape(&mut body, edit);
                    look.part_mut(part).body = Some(body);
                } else {
                    rule(&mut look.table.1, edit);
                }
            }
            Part::Axis(n) => {
                let axis = &mut look.axes[n % 4];
                axis.line = outline(axis.line, edit);
                letters(&mut axis.text, edit);
            }
            Part::Gridlines { axis, minor: false } => {
                rule(&mut look.axes[axis % 4].gridlines, edit)
            }
            Part::Gridlines { axis, minor: true } => {
                rule(&mut look.axes[axis % 4].minor_gridlines, edit);
            }
            Part::DropLines | Part::SeriesLines => rule(&mut look.drop, edit),
            Part::HighLowLines => rule(&mut look.high_low, edit),
            Part::Series(index) => self.format_series(&mut look, index, edit),
            Part::DataLabels(index) => {
                let Some((plot, series)) = self.series_at(index) else {
                    return false;
                };
                let (text, around) = {
                    let plot = &self.plots[plot];
                    self.label_look(plot, &plot.series[series], usize::MAX)
                };
                let entry = self.series_entry(&mut look, plot, series);
                let labels = entry.labels.get_or_insert((text, around));
                letters(&mut labels.0, edit);
                shape(&mut labels.1, edit);
            }
            Part::DataLabel { series, point } => {
                let Some(mut labels) = self.labels_of(series, Some(point)) else {
                    return false;
                };
                letters(&mut labels.0, edit);
                shape(&mut labels.1, edit);
                point_entry(&mut look, series, point).labels = Some(labels);
            }
            Part::Point { series, point } => self.format_point(&mut look, series, point, edit),
        }
        self.painted = Painted::new(look);
        // The fill of a series and of a point is the series' own
        // (`Series::fill`, `Series::point_fills`), and so are a line's
        // colour and weight: the rest is kept here, with which of the
        // theme's colours it is.
        let lined = || match part {
            Part::Series(index) => self
                .series_at(index)
                .is_some_and(|(plot, _)| self.is_lined(&self.plots[plot])),
            _ => false,
        };
        let own = match edit {
            FormatEdit::Fill(Some(ink)) => {
                matches!(part, Part::Series(_) | Part::Point { .. }) && ink.is_plain()
            }
            FormatEdit::Line(ink) => lined() && ink.as_ref().is_none_or(Ink::is_plain),
            FormatEdit::Weight(_) => lined(),
            _ => false,
        };
        let at = match self.formats.iter().position(|(p, _)| *p == part) {
            Some(at) => at,
            None => {
                self.formats.push((part, handed));
                self.formats.len() - 1
            }
        };
        let format = &mut self.formats[at].1;
        format.note(edit, own);
        if *format == PartFormat::default() {
            self.formats.remove(at);
        }
        true
    }

    /// How the points of the series of `index` that have a look of their
    /// own are painted, in their order.
    fn bodies_apart(&self, index: u32) -> Vec<(u32, Surface)> {
        let Some((plot, at)) = self.series_at(index) else {
            return Vec::new();
        };
        let plot = &self.plots[plot];
        let series = &plot.series[at];
        let (count, vary) = plot.varied(series);
        let points = self.points_apart(index).into_iter();
        points
            .map(|p| (p, self.point_body(plot, series, p as usize, count, vary)))
            .collect()
    }

    /// Sets it on the points of the series of `index` that were painted as
    /// `bodies` says: all at once, as there can be very many.
    fn format_apart(&mut self, index: u32, mut bodies: Vec<(u32, Surface)>, edit: &FormatEdit) {
        let part = |point| Part::Point {
            series: index,
            point,
        };
        let takes = |point: u32| self.part_takes(part(point)).takes(edit);
        let (Some((plot, at)), Some(true)) =
            (self.series_at(index), bodies.first().map(|b| takes(b.0)))
        else {
            return;
        };
        let fills = &mut self.plots[plot].series[at].point_fills;
        match edit {
            FormatEdit::Fill(Some(ink)) => {
                *fills = bodies.iter().map(|(point, _)| (*point, ink.rgb)).collect();
            }
            FormatEdit::Fill(None) | FormatEdit::Gradient(_) => fills.clear(),
            _ => {}
        }
        let own = matches!(edit, FormatEdit::Fill(Some(ink)) if ink.is_plain());
        let mut known: HashMap<u32, usize> = HashMap::new();
        for (n, (part, _)) in self.formats.iter().enumerate() {
            if let Part::Point { series, point } = part
                && *series == index
            {
                known.insert(*point, n);
            }
        }
        for (point, body) in &mut bodies {
            shape(body, edit);
            let n = *known.entry(*point).or_insert_with(|| {
                self.formats.push((part(*point), PartFormat::default()));
                self.formats.len() - 1
            });
            self.formats[n].1.note(edit, own);
        }
        self.formats.retain(|(_, f)| *f != PartFormat::default());
        self.paint_points(index, bodies);
    }

    /// Sets it on the labels of the series of `index` that have a look of
    /// their own, which take what the others are given as points do.
    fn format_labels_apart(&mut self, index: u32, edit: &FormatEdit) {
        let mut look = self.look().clone();
        let mut known: HashMap<u32, usize> = HashMap::new();
        for (n, (part, _)) in self.formats.iter().enumerate() {
            if let Part::DataLabel { series, point } = part
                && *series == index
            {
                known.insert(*point, n);
            }
        }
        let own = look.series.iter_mut().filter(|l| l.index == index);
        let own = own.filter_map(|l| Some((l.point?, l.labels.as_mut()?)));
        for (point, (text, around)) in own {
            letters(text, edit);
            shape(around, edit);
            let part = Part::DataLabel {
                series: index,
                point,
            };
            match known.get(&point) {
                Some(n) => self.formats[*n].1.note(edit, false),
                None => {
                    let mut format = PartFormat::default();
                    format.note(edit, false);
                    self.formats.push((part, format));
                }
            }
        }
        self.painted = Painted::new(look);
    }

    /// Has the points of the series of `index` painted as `bodies` says.
    fn paint_points(&mut self, index: u32, bodies: Vec<(u32, Surface)>) {
        let Some((plot, at)) = self.series_at(index) else {
            return;
        };
        let series = &self.plots[plot].series[at];
        let (count, vary) = self.plots[plot].varied(series);
        let mut look = self.look().clone();
        let looks = look.series.iter().enumerate();
        let known: HashMap<u32, usize> = looks
            .filter(|(_, l)| l.index == index)
            .filter_map(|(n, l)| Some((l.point?, n)))
            .collect();
        for (point, body) in bodies {
            let color = Some(self.drawn_point_color(series, point, count, vary));
            match known.get(&point) {
                Some(n) => (look.series[*n].color, look.series[*n].body) = (color, body),
                None => look.series.push(SeriesLook {
                    index,
                    point: Some(point),
                    color,
                    body,
                    marker: None,
                    labels: None,
                }),
            }
        }
        self.painted = Painted::new(look);
    }

    /// The points of the series of `index` that have a look of their own:
    /// of a pie of Excel's, every slice.
    fn points_apart(&self, index: u32) -> Vec<u32> {
        let Some((plot, at)) = self.series_at(index) else {
            return Vec::new();
        };
        let series = &self.plots[plot].series[at];
        let looks = self.look().series.iter().filter(|l| l.index == index);
        let formats = self.formats.iter().filter_map(|(part, _)| match part {
            Part::Point { series, point } if *series == index => Some(*point),
            _ => None,
        });
        let mut points: Vec<u32> = looks
            // One known by its label alone has none.
            .filter(|l| l.color.is_some())
            .filter_map(|l| l.point)
            .chain(series.point_fills.iter().map(|(point, _)| *point))
            .chain(formats)
            .collect();
        points.sort_unstable();
        points.dedup();
        points
    }

    fn format_point(&mut self, look: &mut Look, index: u32, point: u32, edit: &FormatEdit) {
        let Some((plot, at)) = self.series_at(index) else {
            return;
        };
        let (count, vary) = self.plots[plot].varied(&self.plots[plot].series[at]);
        let mut body = {
            let plot = &self.plots[plot];
            self.point_body(plot, &plot.series[at], point as usize, count, vary)
        };
        shape(&mut body, edit);
        if matches!(edit, FormatEdit::Fill(_) | FormatEdit::Gradient(_)) {
            let fills = &mut self.plots[plot].series[at].point_fills;
            fills.retain(|(i, _)| *i != point);
            if let FormatEdit::Fill(Some(ink)) = edit {
                let to = fills.partition_point(|(i, _)| *i < point);
                fills.insert(to, (point, ink.rgb));
            }
        }
        let series = &self.plots[plot].series[at];
        let color = self.drawn_point_color(series, point, count, vary);
        let entry = point_entry(look, index, point);
        entry.color = Some(color);
        entry.body = body;
    }

    /// The look of series `series` of plot `plot` in `look`, as the
    /// series is drawn now, to be changed.
    fn series_entry<'a>(
        &self,
        look: &'a mut Look,
        plot: usize,
        series: usize,
    ) -> &'a mut SeriesLook {
        let p = &self.plots[plot];
        let s = &p.series[series];
        let color = self.drawn_color(p, s);
        let body = self.body(p, s);
        let at = look
            .series
            .iter()
            .position(|l| l.index == s.index && l.point.is_none());
        let at = at.unwrap_or_else(|| {
            look.series.push(SeriesLook {
                index: s.index,
                point: None,
                color: None,
                body: body.clone(),
                marker: None,
                labels: None,
            });
            look.series.len() - 1
        });
        let entry = &mut look.series[at];
        if entry.color != Some(color) {
            entry.color = Some(color);
            entry.body = body;
        }
        entry
    }

    fn format_series(&mut self, look: &mut Look, index: u32, edit: &FormatEdit) {
        let Some((plot, at)) = self.series_at(index) else {
            return;
        };
        if let FormatEdit::Marker(edit) = edit {
            return self.format_marker(look, (plot, at), edit);
        }
        let lined = self.is_lined(&self.plots[plot]);
        let mut body = self.series_entry(look, plot, at).body.clone();
        {
            let series = &mut self.plots[plot].series[at];
            match edit {
                FormatEdit::Fill(Some(ink)) => series.fill = Some(ink.rgb),
                // With no fill it has no colour of its own, as a reader
                // has it.
                FormatEdit::Fill(None) | FormatEdit::Gradient(_) => series.fill = None,
                FormatEdit::Line(Some(ink)) if lined => {
                    series.line = Some(ink.rgb);
                    series.no_line = false;
                }
                FormatEdit::Line(None) if lined => series.no_line = true,
                FormatEdit::Weight(points) if lined => {
                    series.line_width = Some(*points);
                    series.no_line = false;
                }
                FormatEdit::Dash(_) if lined => series.no_line = false,
                _ => {}
            }
        }
        shape(&mut body, edit);
        if lined {
            // A line that is turned off keeps its look for when it is
            // turned on.
            body.line = body.line.or(self.series_entry(look, plot, at).body.line);
        }
        let p = &self.plots[plot];
        let color = self.drawn_color(p, &p.series[at]);
        // What a line is filled with is its colour, as a reader has it.
        if lined && matches!(body.fill, Paint::Solid(_)) {
            body.fill = Paint::Solid(Shade::solid(color));
        }
        // A line's colour goes round its markers too, unless they were
        // given one.
        let index = p.series[at].index;
        let own = self
            .part_format(Part::Series(index))
            .is_some_and(|f| f.marker.line.is_some());
        let entry = self.series_entry(look, plot, at);
        entry.body = body;
        entry.color = Some(color);
        if let (true, false, FormatEdit::Line(Some(ink)), Some(marker)) =
            (lined, own, edit, &mut entry.marker)
            && let Some(line) = &mut marker.2.line
        {
            line.shade = Shade::solid(ink.rgb);
        }
    }

    /// The markers of the series of `index` as they are drawn: their
    /// shape, their size in pixels and their look. `None` for a series
    /// with none.
    pub fn markers_of(&self, index: u32) -> Option<(Symbol, f32, Surface)> {
        let (plot, at) = self.series_at(index)?;
        let plot = &self.plots[plot];
        self.marker(plot, &plot.series[at], plot.kind.marked())
    }

    /// What fill the markers of `part`, a series, take when they become
    /// `kind`, if another than they have: those of lines alone have none,
    /// and one of a shape again the series' colour.
    fn marker_fill_with(&self, part: Part, kind: Symbol) -> Option<Option<Ink>> {
        let index = part.series()?;
        let was = self.markers_of(index);
        let strokes = was.as_ref().is_some_and(|m| m.0.is_strokes());
        if strokes == kind.is_strokes() {
            return None;
        }
        if kind.is_strokes() {
            return Some(None);
        }
        let empty = was.is_some_and(|m| m.2.fill == Paint::None);
        let (plot, at) = self.series_at(index)?;
        let plot = &self.plots[plot];
        let rgb = self.drawn_color(plot, &plot.series[at]);
        let accent = self.accents.iter().position(|a| *a == rgb);
        empty.then(|| {
            Some(Ink {
                theme: accent.map(|n| ShapeColor::theme(4 + n as u8)),
                ..Ink::rgb(rgb)
            })
        })
    }

    fn format_marker(&mut self, look: &mut Look, (plot, at): (usize, usize), edit: &MarkerEdit) {
        let shown = !matches!(edit, MarkerEdit::None);
        self.plots[plot].series[at].markers = Some(shown);
        let p = &self.plots[plot];
        let color = self.drawn_color(p, &p.series[at]);
        let entry = self.series_entry(look, plot, at);
        if !shown {
            entry.marker = None;
            return;
        }
        // As Excel gives a line markers.
        let marker = entry.marker.get_or_insert_with(|| {
            let line = Some(Stroke::new(color, 0.75 * PX));
            let surface = Surface {
                line,
                ..Surface::solid(color)
            };
            (Symbol::Circle, MARKER * PX, surface)
        });
        match edit {
            MarkerEdit::None => {}
            MarkerEdit::Kind(kind) => marker.0 = *kind,
            MarkerEdit::Size(points) => marker.1 = points.round().clamp(2., 72.) * PX,
            MarkerEdit::Fill(ink) => fill(&mut marker.2, ink.as_ref()),
            MarkerEdit::Line(ink) => {
                shape(&mut marker.2, &FormatEdit::Line(ink.clone()));
            }
            MarkerEdit::Weight(points) => shape(&mut marker.2, &FormatEdit::Weight(*points)),
        }
    }

    /// Whether the chart has `part` for a format to be kept for: an axis
    /// that is hidden keeps its own, as in Excel's file.
    pub fn has_part(&self, part: Part) -> bool {
        let any = |test: &dyn Fn(&PlotLines) -> bool| self.plots.iter().any(|p| test(&p.lines));
        let axis = |n: usize| self.axes()[n % 4];
        let of =
            |index: u32, test: &dyn Fn(&Series) -> bool| self.series_of(index).is_some_and(test);
        match part {
            Part::ChartArea | Part::PlotArea | Part::Axis(_) => true,
            Part::Title => self.title.is_some() || !self.auto_title_deleted,
            Part::Legend | Part::LegendEntry(_) => self.legend.is_some(),
            Part::AxisTitle(n) => axis(n).title.is_some(),
            Part::Gridlines { axis: n, minor } => {
                if minor {
                    axis(n).minor_gridlines
                } else {
                    axis(n).gridlines
                }
            }
            Part::Series(index) | Part::Point { series: index, .. } => of(index, &|_| true),
            Part::DataLabels(index) => of(index, &|s| s.labels().is_some()),
            Part::DataLabel { series, point } => of(series, &|s| {
                s.labels().is_some_and(|l| !l.hidden.contains(&point))
            }),
            Part::Trendline { series, n } => of(series, &|s| (n as usize) < s.trendlines().len()),
            Part::TrendlineLabel { series, n } => of(series, &|s| {
                let line = s.trendlines().get(n as usize);
                line.is_some_and(|l| l.equation || l.r_squared)
            }),
            Part::ErrorBars { series, along_x } => {
                of(series, &|s| s.error_bars().any(|e| e.along_x == along_x))
            }
            Part::DataTable => self.data_table.is_some(),
            Part::DropLines => any(&|l| l.drop),
            Part::SeriesLines => any(&|l| l.series),
            Part::HighLowLines => any(&|l| l.high_low),
            Part::UpBars | Part::DownBars => any(&|l| l.up_down.is_some()),
        }
    }

    /// Settles what is kept of the parts by hand after the chart was
    /// changed from `was`: what was set on a part it no longer has goes,
    /// so another in its place (a title taken away and added again) does
    /// not take it; and a part it did not have is drawn in Excel's default
    /// look, which is what it is written with, whatever the file had made
    /// of a part it did not have. (Excel's stays dark on a chart area
    /// darkened by hand: `chart-part-formats-more.xlsx`, `DarkTitles`.)
    pub(crate) fn settle_parts(&mut self, was: &Self) {
        self.settle_kept(was);
        self.dress_callouts(was);
    }

    /// Gives labels that have become callouts Excel's look of them: grey
    /// words in a white box with a grey line round it.
    fn dress_callouts(&mut self, was: &Self) {
        let called = |chart: &Self, index: u32| {
            let labels = chart.series_of(index).and_then(Series::labels);
            labels.is_some_and(|l| l.callout)
        };
        let new: Vec<u32> = self.all_series().map(|s| s.index).collect();
        let new = new
            .into_iter()
            .filter(|i| called(self, *i) && !called(was, *i));
        let new: Vec<u32> = new.collect();
        if new.is_empty() {
            return;
        }
        // One with a look of its own keeps it, as in Excel, and so has no
        // box. That is said, for the file to have it when it is new there:
        // what is left unsaid is that of the others.
        let mut formats = std::mem::take(&mut self.formats);
        for (part, format) in &mut formats {
            if let Part::DataLabel { series, point } = *part
                && new.contains(&series)
                && !format.reset
                && let Some((text, around)) = was.labels_of(series, Some(point))
            {
                format.keep(&text, &around);
            }
        }
        self.formats = formats;
        let mut look = self.look().clone();
        for index in new {
            let Some((plot, at)) = self.series_at(index) else {
                continue;
            };
            let text = Lettering {
                turn: Some(0.),
                ..Lettering::new(0x59_5959, 9. * PX)
            };
            let around = Surface {
                line: Some(Stroke::new(0xBF_BFBF, 1.)),
                ..Surface::solid(0xFF_FFFF)
            };
            self.series_entry(&mut look, plot, at).labels = Some((text, around));
            self.formats
                .retain(|(part, _)| *part != Part::DataLabels(index));
        }
        self.painted = Painted::new(look);
    }

    /// [`Self::settle_parts`] but for callouts.
    fn settle_kept(&mut self, was: &Self) {
        let formats = std::mem::take(&mut self.formats);
        self.formats = formats
            .into_iter()
            .filter(|(part, _)| self.has_part(*part))
            .map(|(part, format)| (part, self.still(part, format)))
            .filter(|(_, format)| *format != PartFormat::default())
            .collect();
        let places = std::mem::take(&mut self.places);
        self.places = places
            .into_iter()
            .filter(|(part, _)| self.has_part(*part))
            .collect();
        // The look of a part taken away is not that of the next like it,
        // unless that was formatted with it.
        let formatted: Vec<Part> = self.formats.iter().map(|(p, _)| *p).collect();
        let kept =
            |part: Part| self.has_part(part) && (was.has_part(part) || formatted.contains(&part));
        let staying: Vec<Part> = self.look().parts.iter().map(|l| l.part).collect();
        let staying: Vec<Part> = staying.into_iter().filter(|p| kept(*p)).collect();
        let stays = |part: Part| staying.binary_search(&part).is_ok();
        if self.look().parts.iter().any(|l| !stays(l.part)) {
            let mut look = self.look().clone();
            look.parts.retain(|l| stays(l.part));
            let same = self.painted.is(&was.painted);
            self.painted = Painted::new(look);
            if same {
                return self.settle_added(was);
            }
        }
        if self.painted.is(&was.painted) {
            self.settle_added(was);
        }
    }

    /// Gives the parts that `was` did not have Excel's default look.
    fn settle_added(&mut self, was: &Self) {
        // Without a style an added part is written bare, for the reader to
        // give a look.
        if self.style.is_none() {
            return;
        }
        let mut parts = vec![
            Part::Title,
            Part::Legend,
            Part::DataTable,
            Part::DropLines,
            Part::HighLowLines,
            Part::UpBars,
        ];
        for axis in 0..4 {
            parts.push(Part::AxisTitle(axis));
            parts.push(Part::Gridlines { axis, minor: false });
            parts.push(Part::Gridlines { axis, minor: true });
        }
        parts.extend(self.all_series().map(|s| Part::DataLabels(s.index)));
        parts.retain(|p| self.has_part(*p) && !was.has_part(*p));
        if parts.is_empty() {
            return;
        }
        let mut look = self.look().clone();
        let plain = Look::default();
        for part in parts {
            match part {
                Part::Title => look.title = plain.title,
                Part::Legend => {
                    look.legend = plain.legend;
                    look.legend_box = plain.legend_box.clone();
                }
                Part::DataTable => look.table = plain.table,
                Part::DropLines => look.drop = plain.drop,
                Part::HighLowLines => look.high_low = plain.high_low,
                Part::UpBars => {
                    look.up = plain.up.clone();
                    look.down = plain.down.clone();
                }
                Part::AxisTitle(n) => look.axes[n].title = plain.axes[n].title,
                Part::Gridlines { axis, minor: false } => {
                    look.axes[axis].gridlines = plain.axes[axis].gridlines;
                }
                Part::Gridlines { axis, minor: true } => {
                    look.axes[axis].minor_gridlines = plain.axes[axis].minor_gridlines;
                }
                Part::DataLabels(index) => {
                    let Some((plot, series)) = self.series_at(index) else {
                        continue;
                    };
                    // Only one whose look the series would not say needs
                    // an entry of its own.
                    look.series
                        .retain(|l| !(l.index == index && l.point.is_some() && l.color.is_none()));
                    for l in look.series.iter_mut().filter(|l| l.index == index) {
                        l.labels = None;
                    }
                    if look.label != plain.label {
                        self.series_entry(&mut look, plot, series).labels =
                            Some((plain.label, Surface::NONE));
                    }
                }
                _ => {}
            }
        }
        self.painted = Painted::new(look);
    }

    /// `format` of `part` without the colours of the theme that another has
    /// taken the place of since, where the chart keeps them itself.
    fn still(&self, part: Part, mut format: PartFormat) -> PartFormat {
        let shown = |ink: &Option<Option<Ink>>, now: Option<u32>| match ink {
            Some(Some(ink)) => now == Some(ink.rgb),
            _ => true,
        };
        let (index, point) = match part {
            Part::Series(index) => (index, None),
            Part::Point { series, point } => (series, Some(point)),
            _ => return format,
        };
        let Some((plot, at)) = self.series_at(index) else {
            return format;
        };
        let series = &self.plots[plot].series[at];
        // One that is automatic is shown in the palette's.
        let (count, vary) = self.plots[plot].varied(series);
        let fill = Some(match point {
            Some(point) => self.drawn_point_color(series, point, count, vary),
            None => series.fill.unwrap_or_else(|| self.automatic_color(index)),
        });
        if !shown(&format.fill, fill) {
            format.fill = None;
        }
        if !self.is_lined(&self.plots[plot]) || series.markers == Some(false) {
            format.marker = MarkerFormat::default();
        }
        if point.is_none() && self.is_lined(&self.plots[plot]) {
            let line = series.line.filter(|_| !series.no_line);
            if !shown(&format.line, line) {
                format.line = None;
            }
        }
        format
    }

    /// The parts of the series of `index` after its trendline `n` was
    /// taken away: what was kept of that one goes, and what was of those
    /// after it is theirs still.
    pub(super) fn forget_trendline(&mut self, index: u32, n: u32) {
        let moved = |part: Part| match part {
            Part::Trendline { series, n: at } if series == index => match at.cmp(&n) {
                std::cmp::Ordering::Less => Some(part),
                std::cmp::Ordering::Equal => None,
                std::cmp::Ordering::Greater => Some(Part::Trendline { series, n: at - 1 }),
            },
            Part::TrendlineLabel { series, n: at } if series == index => match at.cmp(&n) {
                std::cmp::Ordering::Less => Some(part),
                std::cmp::Ordering::Equal => None,
                std::cmp::Ordering::Greater => Some(Part::TrendlineLabel { series, n: at - 1 }),
            },
            _ => Some(part),
        };
        let formats = std::mem::take(&mut self.formats);
        let kept = formats.into_iter();
        self.formats = kept.filter_map(|(p, f)| Some((moved(p)?, f))).collect();
        let places = std::mem::take(&mut self.places);
        let kept = places.into_iter();
        self.places = kept.filter_map(|(p, f)| Some((moved(p)?, f))).collect();
        if !self.look().parts.is_empty() {
            let mut look = self.look().clone();
            let parts = std::mem::take(&mut look.parts);
            let kept = parts.into_iter();
            look.parts = kept
                .filter_map(|l| {
                    Some(PartLook {
                        part: moved(l.part)?,
                        ..l
                    })
                })
                .collect();
            self.painted = Painted::new(look);
        }
    }

    /// Draws again what was set by hand on its parts, over a look the
    /// chart was just given (its style's, for another kind of chart): a
    /// part the chart no longer has, or that no longer takes it, loses
    /// what was set.
    pub fn repaint_formats(&mut self) {
        for (part, format) in std::mem::take(&mut self.formats) {
            if format.reset {
                let reset = PartFormat {
                    reset: true,
                    ..PartFormat::default()
                };
                self.formats.push((part, reset));
            }
            for edit in format.edits() {
                self.set_on(part, &edit, PartFormat::default());
            }
        }
    }

    /// `part` as `styled`, this chart in its style, has it: its look, and
    /// what was set on it by hand forgotten (Reset to Match Style).
    pub fn reset_part(&mut self, part: Part, styled: &Chart) {
        let theirs = styled.look();
        let mut look = self.look().clone();
        match part {
            Part::ChartArea => look.area = theirs.area.clone(),
            Part::PlotArea => look.plot = theirs.plot.clone(),
            Part::UpBars => look.up = theirs.up.clone(),
            Part::DownBars => look.down = theirs.down.clone(),
            Part::Legend => {
                look.legend_box = theirs.legend_box.clone();
                look.legend = theirs.legend;
            }
            Part::Title | Part::AxisTitle(_) => {
                match part {
                    Part::AxisTitle(n) => look.axes[n % 4].title = theirs.axes[n % 4].title,
                    _ => look.title = theirs.title,
                }
                look.part_mut(part).body = Some(theirs.body_of(part));
            }
            Part::DataTable => {
                look.table = theirs.table;
                look.part_mut(part).body = Some(theirs.body_of(part));
            }
            Part::LegendEntry(_) => look.parts.retain(|l| l.part != part),
            Part::TrendlineLabel { .. } => look.parts.retain(|l| l.part != part),
            // As Excel adds them.
            Part::Trendline { series, .. } => {
                let line = Stroke {
                    dash: Dash::RoundDot.lengths(),
                    ..Stroke::new(self.automatic_color(series), 1.5 * PX)
                };
                let spec = self.detail_spec(part).unwrap_or_default();
                let own = look.part_mut(part);
                own.spec = spec;
                own.body = Some(Surface {
                    line: Some(line),
                    ..Surface::NONE
                });
            }
            Part::ErrorBars { .. } => {
                let spec = self.detail_spec(part).unwrap_or_default();
                let own = look.part_mut(part);
                own.spec = spec;
                own.body = Some(Surface {
                    line: Some(Stroke::new(super::ErrorBars::COLOR, 1.)),
                    ..Surface::NONE
                });
            }
            Part::DataLabel { series, point } => {
                // As the reset of a series' labels has them.
                let plain = Lettering {
                    turn: Some(0.),
                    ..theirs.label
                };
                point_entry(&mut look, series, point).labels = Some((plain, Surface::NONE));
            }
            Part::Axis(n) => {
                look.axes[n % 4].line = theirs.axes[n % 4].line;
                look.axes[n % 4].text = theirs.axes[n % 4].text;
            }
            Part::Gridlines { axis, minor: false } => {
                look.axes[axis % 4].gridlines = theirs.axes[axis % 4].gridlines;
            }
            Part::Gridlines { axis, minor: true } => {
                look.axes[axis % 4].minor_gridlines = theirs.axes[axis % 4].minor_gridlines;
            }
            Part::DropLines | Part::SeriesLines => look.drop = theirs.drop,
            Part::HighLowLines => look.high_low = theirs.high_low,
            Part::Series(index) | Part::DataLabels(index) => {
                let labels = matches!(part, Part::DataLabels(_));
                let of = |l: &&SeriesLook| l.index == index && l.point.is_none();
                if labels {
                    if let Some(mine) = look.series.iter_mut().find(|l| of(&&**l)) {
                        // As Excel gives a series its labels: a chart in
                        // its style keeps the labels it has.
                        let plain = Lettering {
                            turn: Some(0.),
                            ..theirs.label
                        };
                        mine.labels = Some((plain, Surface::NONE));
                    }
                } else {
                    look.series.retain(|l| l.index != index);
                    look.series
                        .extend(theirs.series.iter().filter(|l| l.index == index).cloned());
                    let from = styled.series_at(index);
                    if let (Some((plot, at)), Some((p, a))) = (self.series_at(index), from) {
                        let lined = self.is_lined(&self.plots[plot]);
                        let theirs = &styled.plots[p].series[a];
                        let series = &mut self.plots[plot].series[at];
                        series.fill = theirs.fill;
                        series.point_fills.clone_from(&theirs.point_fills);
                        // The outline of bars is their look's alone.
                        if lined {
                            series.line = theirs.line;
                            series.no_line = theirs.no_line;
                            series.line_width = theirs.line_width;
                        }
                    }
                }
            }
            Part::Point { series, point } => {
                if let Some((plot, at)) = self.series_at(series) {
                    let fills = &mut self.plots[plot].series[at].point_fills;
                    fills.retain(|(i, _)| *i != point);
                }
                // Its label keeps its look.
                for l in &mut look.series {
                    if (l.index, l.point) == (series, Some(point)) {
                        l.color = None;
                    }
                }
                look.series
                    .retain(|l| l.point.is_none() || l.color.is_some() || l.labels.is_some());
                // The look of its style, for a slice.
                if let Some(styled) = theirs.of(series, Some(point)).next()
                    && styled.color.is_some()
                {
                    let mine = point_entry(&mut look, series, point);
                    mine.color = styled.color;
                    mine.body = styled.body.clone();
                }
            }
        }
        self.painted = Painted::new(look);
        self.formats.retain(|(p, _)| *p != part);
        self.formats.push((
            part,
            PartFormat {
                reset: true,
                ..PartFormat::default()
            },
        ));
    }
}
