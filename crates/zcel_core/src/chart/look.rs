//! How the parts of a chart are painted, where its file or its style says
//! more than the colours of its series: gradients, patterns, shadows,
//! dark backgrounds, and the colour, size and weight of its text.
//!
//! What a part is filled with comes down to the marks every chart is drawn
//! in ([`Mark`]): a gradient is laid in bands of one colour each, a
//! pattern in lines, and what is seen through is mixed with what lies
//! under it.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use super::{
    Align, Chart, LABEL_SIZE, LINE, Mark, Part, Plot, PlotKind, Series, TITLE_SIZE, of_point,
};

/// A colour (`0xRRGGBB`) and how opaque it is, from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shade {
    pub rgb: u32,
    pub alpha: f32,
}

impl Shade {
    pub const fn solid(rgb: u32) -> Self {
        Self { rgb, alpha: 1. }
    }

    /// The colour seen where it lies over `under`.
    pub fn over(self, under: u32) -> u32 {
        mix(under, self.rgb, self.alpha)
    }
}

/// `a` with `share` of the way to `b`.
fn mix(a: u32, b: u32, share: f32) -> u32 {
    let share = share.clamp(0., 1.);
    let channel = |shift: u32| {
        let at = |c: u32| ((c >> shift) & 0xff) as f32;
        ((at(a) + (at(b) - at(a)) * share).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

/// The largest difference between two colours in one channel.
fn apart(a: u32, b: u32) -> u32 {
    let of = |shift: u32| ((a >> shift) & 0xff).abs_diff((b >> shift) & 0xff);
    of(16).max(of(8)).max(of(0))
}

/// The stops of a gradient: how far along each is, from 0 to 1, and its
/// colour, in order.
pub type Stops = Vec<(f32, Shade)>;

/// What a part is filled with.
#[derive(Debug, Clone, PartialEq)]
pub enum Paint {
    None,
    Solid(Shade),
    /// Along a line at `angle` degrees, clockwise from rightwards.
    Linear {
        angle: f32,
        stops: Stops,
    },
    /// Outwards from `center`, in shares of the width and height, to the
    /// corner furthest from it: in circles, or `square` in boxes of the
    /// part's own shape.
    Radial {
        center: (f32, f32),
        square: bool,
        stops: Stops,
    },
    Pattern {
        hatch: Hatch,
        fore: Shade,
        back: Shade,
    },
}

/// The lines of a pattern: at `angle` degrees clockwise from rightwards,
/// `spacing` pixels apart and `width` wide.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hatch {
    pub angle: f32,
    pub spacing: f32,
    pub width: f32,
}

impl Paint {
    /// One colour for the whole of it, over `under`; `None` for no fill.
    pub fn color(&self, under: u32) -> Option<u32> {
        match self {
            Self::None => None,
            Self::Solid(shade) => Some(shade.over(under)),
            Self::Linear { stops, .. } => Some(at(stops, 0.5, under)),
            // More of it lies further out.
            Self::Radial { stops, .. } => Some(at(stops, 0.65, under)),
            Self::Pattern { hatch, fore, back } => {
                let back = back.over(under);
                Some(mix(back, fore.over(back), hatch.width / hatch.spacing))
            }
        }
    }
}

/// The colour `share` of the way along `stops`, over `under`.
fn at(stops: &[(f32, Shade)], share: f32, under: u32) -> u32 {
    let Some(first) = stops.first() else {
        return under;
    };
    let mut before = first;
    for stop in stops {
        if stop.0 >= share {
            let span = stop.0 - before.0;
            let k = if span > 0. {
                (share - before.0) / span
            } else {
                1.
            };
            return mix(before.1.over(under), stop.1.over(under), k);
        }
        before = stop;
    }
    before.1.over(under)
}

/// A line: its colour, its width in pixels, whether it is dashed (the
/// lengths of a dash and a gap, in widths of the line) and whether it is
/// two lines with a gap between.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    pub shade: Shade,
    pub width: f32,
    pub dash: Option<(f32, f32)>,
    pub double: bool,
}

impl Stroke {
    pub const fn new(rgb: u32, width: f32) -> Self {
        Self {
            shade: Shade::solid(rgb),
            width,
            dash: None,
            double: false,
        }
    }
}

/// A shadow, or with no `offset` a glow: how far it fades out and how far
/// it is moved, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub shade: Shade,
    pub blur: f32,
    pub offset: (f32, f32),
}

/// What a part is painted with: its fill, the line round it, and the
/// shadow and the glow under it.
#[derive(Debug, Clone, PartialEq)]
pub struct Surface {
    pub fill: Paint,
    pub line: Option<Stroke>,
    pub shadow: Option<Shadow>,
    pub glow: Option<Shadow>,
}

impl Surface {
    pub const NONE: Self = Self {
        fill: Paint::None,
        line: None,
        shadow: None,
        glow: None,
    };

    /// Its shadow and its glow.
    pub(super) fn casts(&self) -> impl Iterator<Item = &Shadow> {
        self.shadow.iter().chain(&self.glow)
    }

    /// It in one colour, with no shadow.
    pub(super) fn flat(&self, under: u32) -> Self {
        Self {
            fill: match self.fill.color(under) {
                Some(rgb) => Paint::Solid(Shade::solid(rgb)),
                None => Paint::None,
            },
            line: self.line,
            shadow: None,
            glow: None,
        }
    }

    pub const fn solid(rgb: u32) -> Self {
        Self {
            fill: Paint::Solid(Shade::solid(rgb)),
            line: None,
            shadow: None,
            glow: None,
        }
    }
}

/// The name of a font, of which there is one copy for all that is set in
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Family(&'static str);

impl Family {
    /// The font called `name`; `None` for one of the theme's (`+mn-lt`),
    /// for no name, and past the most names there are kept.
    pub fn named(name: &str) -> Option<Self> {
        static NAMES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
        const MOST: usize = 4096;
        if name.is_empty() || name.starts_with('+') || name.len() > 256 {
            return None;
        }
        let mut names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = names.get(name) {
            return Some(Self(known));
        }
        if names.len() >= MOST {
            return None;
        }
        let kept: &'static str = Box::leak(name.into());
        names.insert(kept);
        Some(Self(kept))
    }

    pub const fn name(self) -> &'static str {
        self.0
    }
}

/// The font text is set in, with its weight, its slant and the line under
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Face {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// The font, unless it is the one all charts are set in.
    pub family: Option<Family>,
}

impl Face {
    pub const PLAIN: Self = Self {
        bold: false,
        italic: false,
        underline: false,
        family: None,
    };

    /// The plain face, or the bold one.
    pub const fn weighted(bold: bool) -> Self {
        Self {
            bold,
            ..Self::PLAIN
        }
    }
}

impl Mark {
    /// The line under underlined text that is `width` wide: its ends and
    /// how thick it is.
    pub fn underline(&self, width: f32) -> Option<[(f32, f32); 2]> {
        match self {
            Self::Text {
                x,
                y,
                size,
                face,
                align,
                ..
            } if face.underline => {
                let left = match align {
                    Align::Start => *x,
                    Align::Center => x - width / 2.,
                    Align::End => x - width,
                };
                let y = y + size * UNDER;
                Some([(left, y), (left + width, y)])
            }
            Self::Turned {
                x,
                y,
                size,
                face,
                degrees,
                ..
            } if face.underline => {
                let (sin, cos) = degrees.to_radians().sin_cos();
                let down = size * (UNDER - LINE / 2.);
                let (mx, my) = (x - sin * down, y + cos * down);
                let half = width / 2.;
                Some([
                    (mx - cos * half, my - sin * half),
                    (mx + cos * half, my + sin * half),
                ])
            }
            _ => None,
        }
    }
}

/// How far below the top of a line of text the line under it is, in sizes
/// of the text.
const UNDER: f32 = 1.12;

/// How text is set: its colour, its size in pixels, its face, whether it
/// is in capitals, and how it is turned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lettering {
    pub color: u32,
    pub size: f32,
    pub face: Face,
    pub caps: bool,
    /// Degrees clockwise, where its file says so. Followed by titles, data
    /// labels and the labels of the axes of a flat chart.
    pub turn: Option<f32>,
}

impl Lettering {
    pub const fn new(color: u32, size: f32) -> Self {
        Self {
            color,
            size,
            face: Face::PLAIN,
            caps: false,
            turn: None,
        }
    }

    /// The height of a line of it.
    pub(super) fn line(&self) -> f32 {
        self.size * LINE
    }

    /// `text` as it is set.
    fn cased(&self, text: &str) -> String {
        if self.caps {
            text.to_uppercase()
        } else {
            text.to_owned()
        }
    }

    pub(super) fn width(&self, text: &str, measure: &dyn Fn(&str, f32, Face) -> f32) -> f32 {
        measure(&self.cased(text), self.size, self.face)
    }

    /// The widest of `texts`: of very many, of those with the most
    /// letters, for measuring takes time.
    pub(super) fn widest<'a>(
        &self,
        texts: impl IntoIterator<Item = &'a String>,
        measure: &dyn Fn(&str, f32, Face) -> f32,
    ) -> f32 {
        let mut texts: Vec<&String> = texts.into_iter().collect();
        if texts.len() > 1000 {
            texts.select_nth_unstable_by_key(200, |t| std::cmp::Reverse(t.len()));
            texts.truncate(200);
        }
        let widths = texts.into_iter().map(|t| self.width(t, measure));
        widths.fold(0., f32::max)
    }

    /// `text` with its top at `y`.
    pub(super) fn mark(&self, x: f32, y: f32, text: &str, align: Align) -> Mark {
        Mark::Text {
            x,
            y,
            text: self.cased(text),
            size: self.size,
            face: self.face,
            color: self.color,
            align,
        }
    }
}

impl Lettering {
    /// `text` turned `degrees` clockwise about its middle at (`x`, `y`).
    pub(super) fn turned(&self, x: f32, y: f32, text: &str, degrees: f32) -> Mark {
        Mark::Turned {
            x,
            y,
            text: self.cased(text),
            size: self.size,
            face: self.face,
            color: self.color,
            degrees,
        }
    }

    /// `text` with its middle at (`x`, `y`), turned `degrees` clockwise.
    pub(super) fn about(&self, x: f32, y: f32, text: &str, degrees: f32) -> Mark {
        if degrees == 0. {
            self.mark(x, y - self.line() / 2., text, Align::Center)
        } else {
            self.turned(x, y, text, degrees)
        }
    }

    /// A label of an axis above (`outward` -1) or below (1) the plot, whose
    /// labels start at `from`, for the place `at` along it. Turned, it
    /// starts or ends there.
    pub(super) fn level(
        &self,
        at: f32,
        from: f32,
        outward: f32,
        text: &str,
        measure: &dyn Fn(&str, f32, Face) -> f32,
    ) -> Mark {
        let turn = self.turn.unwrap_or(0.);
        if turn == 0. {
            let y = from + 15.9 * outward - self.line() / 2.;
            return self.mark(at, y, text, Align::Center);
        }
        let wide = self.width(text, measure);
        let high = Self::turned_box((wide, self.line()), turn).1;
        let y = from + (15.9 - self.line() / 2. + high / 2.) * outward;
        // The end nearest the axis is the one at its place.
        let off = match turn.abs() >= 89.99 {
            true => 0.,
            false => wide / 2. * turn.to_radians().cos() * turn.signum() * outward,
        };
        self.turned(at + off, y, text, turn)
    }

    /// A label of an axis beside the plot, the side of it at `x` with the
    /// label to the right (`outward` 1) or to the left (-1) of it.
    pub(super) fn aside(
        &self,
        x: f32,
        middle: f32,
        outward: f32,
        text: &str,
        measure: &dyn Fn(&str, f32, Face) -> f32,
    ) -> Mark {
        let turn = self.turn.unwrap_or(0.);
        if turn == 0. {
            let align = if outward > 0. {
                Align::Start
            } else {
                Align::End
            };
            return self.mark(x, middle - self.line() / 2., text, align);
        }
        let wide = Self::turned_box((self.width(text, measure), self.line()), turn).0;
        self.turned(x + wide / 2. * outward, middle, text, turn)
    }

    /// How wide the widest of `texts` is, turned as they are.
    pub(super) fn reach<'a>(
        &self,
        texts: impl IntoIterator<Item = &'a String>,
        measure: &dyn Fn(&str, f32, Face) -> f32,
    ) -> f32 {
        let wide = self.widest(texts, measure);
        match self.turn {
            Some(turn) if turn != 0. => Self::turned_box((wide, self.line()), turn).0,
            _ => wide,
        }
    }

    /// How wide and high a box `w` wide and `h` high is once turned
    /// `degrees`.
    pub(super) fn turned_box((w, h): (f32, f32), degrees: f32) -> (f32, f32) {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (sin, cos) = (sin.abs(), cos.abs());
        (w * cos + h * sin, w * sin + h * cos)
    }
}

/// The shape of a marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Symbol {
    Circle,
    Square,
    Diamond,
    Triangle,
    X,
    Star,
    Dot,
    Dash,
    Plus,
}

impl Symbol {
    /// In the order of the Type list of Excel's Format pane.
    pub const ALL: [Self; 9] = [
        Self::Square,
        Self::Diamond,
        Self::Triangle,
        Self::X,
        Self::Star,
        Self::Dot,
        Self::Dash,
        Self::Circle,
        Self::Plus,
    ];

    /// The file's name for it (`ST_MarkerStyle`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Circle => "circle",
            Self::Square => "square",
            Self::Diamond => "diamond",
            Self::Triangle => "triangle",
            Self::X => "x",
            Self::Star => "star",
            Self::Dot => "dot",
            Self::Dash => "dash",
            Self::Plus => "plus",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    /// Whether it is lines and no shape: Excel gives such a one no fill.
    pub fn is_strokes(self) -> bool {
        matches!(self, Self::X | Self::Star | Self::Plus)
    }
}

/// How a series, or one point of it, is painted.
#[derive(Debug, Clone, PartialEq)]
pub struct SeriesLook {
    /// The series' index in the file.
    pub index: u32,
    /// The point, for one with a look of its own.
    pub point: Option<u32>,
    /// The colour the chart had for it when this was read: with another
    /// since, it is painted in that alone.
    /// `None` for a point only its label is known of.
    pub color: Option<u32>,
    pub body: Surface,
    /// The marker's shape, how wide it is in pixels and its look.
    pub marker: Option<(Symbol, f32, Surface)>,
    /// The text of its data labels and the box round each.
    pub labels: Option<(Lettering, Surface)>,
}

/// The look of a part beside those every chart has: the box round a title,
/// an entry of the legend, a trendline and its label, error bars, the fill
/// of a data table.
#[derive(Debug, Clone, PartialEq)]
pub struct PartLook {
    pub part: Part,
    pub text: Option<Lettering>,
    pub body: Option<Surface>,
    /// The colour and the weight a trendline or error bars had when this
    /// was read: with others since, they are drawn in those.
    pub spec: (Option<u32>, Option<f32>),
}

impl PartLook {
    pub const fn new(part: Part) -> Self {
        Self {
            part,
            text: None,
            body: None,
            spec: (None, None),
        }
    }
}

/// How an axis is painted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AxisLook {
    pub line: Option<Stroke>,
    pub text: Lettering,
    pub title: Lettering,
    pub gridlines: Stroke,
    pub minor_gridlines: Stroke,
}

/// How a chart is painted.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub area: Surface,
    pub plot: Surface,
    pub title: Lettering,
    pub legend: Lettering,
    pub legend_box: Surface,
    /// In the order of [`super::Chart::axes`].
    pub axes: [AxisLook; 4],
    /// The text of data labels whose series does not say.
    pub label: Lettering,
    /// The text and the lines of a data table.
    pub table: (Lettering, Stroke),
    /// Drop lines, and series lines with them.
    pub drop: Stroke,
    pub high_low: Stroke,
    pub up: Surface,
    pub down: Surface,
    /// Leader lines, from a slice to its label.
    pub leader: Stroke,
    /// The floor, the side wall and the back wall of a 3-D chart.
    pub walls: [Surface; 3],
    pub series: Vec<SeriesLook>,
    /// Of the parts with a look of their own.
    pub parts: Vec<PartLook>,
}

const TEXT: u32 = 0x595959;
const PALE: u32 = 0xD9D9D9;

impl Default for Look {
    /// Excel's default style.
    fn default() -> Self {
        let text = Lettering::new(TEXT, LABEL_SIZE);
        let axis = AxisLook {
            line: Some(Stroke::new(PALE, 1.)),
            text,
            title: Lettering::new(TEXT, LABEL_SIZE * 10. / 9.),
            gridlines: Stroke::new(PALE, 1.),
            minor_gridlines: Stroke::new(0xF2F2F2, 1.),
        };
        let value = AxisLook { line: None, ..axis };
        Self {
            area: Surface {
                line: Some(Stroke::new(PALE, 1.)),
                ..Surface::solid(0xFFFFFF)
            },
            plot: Surface::NONE,
            title: Lettering::new(TEXT, TITLE_SIZE),
            legend: text,
            legend_box: Surface::NONE,
            axes: [axis, value, value, axis],
            label: Lettering::new(0x404040, LABEL_SIZE),
            table: (text, Stroke::new(PALE, 1.)),
            drop: Stroke::new(0xA6A6A6, 1.),
            high_low: Stroke::new(0x404040, 1.),
            up: Surface {
                line: Some(Stroke::new(PALE, 1.)),
                ..Surface::solid(0xFFFFFF)
            },
            down: Surface {
                line: Some(Stroke::new(TEXT, 1.)),
                ..Surface::solid(TEXT)
            },
            leader: Stroke::new(0xA6A6A6, 1.),
            walls: [Surface::NONE; 3],
            series: Vec::new(),
            parts: Vec::new(),
        }
    }
}

impl Look {
    /// The look `part` has of its own.
    pub(super) fn part(&self, part: Part) -> Option<&PartLook> {
        let at = self.parts.partition_point(|l| l.part < part);
        self.parts.get(at).filter(|l| l.part == part)
    }

    /// What `part` is painted with, of the parts with a look of their own.
    pub(super) fn body_of(&self, part: Part) -> Surface {
        self.part(part)
            .and_then(|l| l.body.clone())
            .unwrap_or(Surface::NONE)
    }

    /// The look `part` has of its own, to be changed.
    pub(super) fn part_mut(&mut self, part: Part) -> &mut PartLook {
        let at = self.parts.partition_point(|l| l.part < part);
        if self.parts.get(at).is_none_or(|l| l.part != part) {
            self.parts.insert(at, PartLook::new(part));
        }
        &mut self.parts[at]
    }

    /// The looks of the series of `index`, or of a point of it. A file can
    /// have one for each of very many points.
    pub(super) fn of(&self, index: u32, point: Option<u32>) -> impl Iterator<Item = &SeriesLook> {
        let from = self
            .series
            .partition_point(|l| (l.index, l.point) < (index, point));
        self.series[from..]
            .iter()
            .take_while(move |l| (l.index, l.point) == (index, point))
    }
}

/// The look a chart was read or made with. It says nothing of the chart
/// that decides what is written, so two charts that differ in it alone
/// are the same.
#[derive(Debug, Clone, Default)]
pub struct Painted(Option<Arc<Look>>);

impl PartialEq for Painted {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Painted {
    /// `look`, its series and points put in order for `Look::of`.
    pub fn new(mut look: Look) -> Self {
        look.series.sort_by_key(|l| (l.index, l.point));
        look.parts.sort_by_key(|l| l.part);
        Self(Some(Arc::new(look)))
    }

    /// Whether it is the very look `other` is.
    pub(super) fn is(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }

    /// The look, or Excel's default style's.
    pub fn look(&self) -> &Look {
        static DEFAULT: OnceLock<Look> = OnceLock::new();
        self.0
            .as_deref()
            .unwrap_or_else(|| DEFAULT.get_or_init(Look::default))
    }
}

/// A marker: its shape, how wide it is and its look.
pub(super) type Marker = (Symbol, f32, Surface);

impl Chart {
    /// How the chart's parts are painted.
    pub fn look(&self) -> &Look {
        self.painted.look()
    }

    /// The colour under the plot: the plot area's, over the chart's.
    pub(super) fn ground(&self) -> u32 {
        let look = self.look();
        let area = look.area.fill.color(0xFFFFFF).unwrap_or(0xFFFFFF);
        look.plot.fill.color(area).unwrap_or(area)
    }

    /// The look of a series, unless its colour changed since it was read.
    pub(super) fn series_look(&self, plot: &Plot, series: &Series) -> Option<&SeriesLook> {
        let color = self.drawn_color(plot, series);
        self.look()
            .of(series.index, None)
            .next()
            .filter(|l| l.color == Some(color))
    }

    /// How a series is painted: its fill, or for a line its line.
    pub(super) fn body(&self, plot: &Plot, series: &Series) -> Surface {
        let color = self.drawn_color(plot, series);
        let look = self.series_look(plot, series);
        if !self.is_lined(plot) {
            return match look {
                Some(look) => look.body.clone(),
                // Seen through a little, as Excel fills bubbles.
                None if matches!(plot.kind, PlotKind::Bubble { .. }) => Surface {
                    fill: Paint::Solid(Shade {
                        rgb: color,
                        alpha: 0.75,
                    }),
                    ..Surface::NONE
                },
                None => Surface::solid(color),
            };
        }
        let width = super::line_width(series);
        let line = look
            .and_then(|l| l.body.line)
            .unwrap_or(Stroke::new(color, width));
        Surface {
            fill: Paint::None,
            line: (!series.no_line).then_some(Stroke { width, ..line }),
            shadow: look.and_then(|l| l.body.shadow),
            glow: look.and_then(|l| l.body.glow),
        }
    }

    fn point_look(&self, series: &Series, point: usize) -> Option<&SeriesLook> {
        self.look().of(series.index, Some(point as u32)).next()
    }

    /// How point `point` of `count` of a series is painted, `vary` when
    /// the points take colours of their own.
    pub(super) fn point_body(
        &self,
        plot: &Plot,
        series: &Series,
        point: usize,
        count: usize,
        vary: bool,
    ) -> Surface {
        let color = self.drawn_point_color(series, point as u32, count, vary);
        if let Some(look) = self
            .point_look(series, point)
            .filter(|l| l.color == Some(color))
        {
            return look.body.clone();
        }
        // One of the series' own colour.
        if !vary && of_point(&series.point_fills, point as u32).is_none() {
            return self.body(plot, series);
        }
        // The colour is its own, the lines round it the series'.
        Surface {
            fill: Paint::Solid(Shade::solid(color)),
            ..self
                .series_look(plot, series)
                .map_or(Surface::NONE, |l| l.body.clone())
        }
    }

    /// The marker a series has at its points; `marked` when it has one
    /// unless told not to.
    pub(super) fn marker(&self, plot: &Plot, series: &Series, marked: bool) -> Option<Marker> {
        if !series.markers.unwrap_or(marked) {
            return None;
        }
        self.series_look(plot, series)
            .and_then(|l| l.marker.clone())
            .or_else(|| {
                let color = self.drawn_color(plot, series);
                Some((Symbol::Circle, 7., Surface::solid(color)))
            })
    }

    /// The text and the box of the data label of a series' point.
    pub(super) fn label_look(
        &self,
        plot: &Plot,
        series: &Series,
        point: usize,
    ) -> (Lettering, Surface) {
        self.point_look(series, point)
            .and_then(|l| l.labels.clone())
            .or_else(|| self.series_look(plot, series)?.labels.clone())
            .unwrap_or((self.look().label, Surface::NONE))
    }
}

type Points = [(f32, f32)];

/// The box round `points`: left, top, right, bottom.
pub(super) fn bounds(points: &Points) -> (f32, f32, f32, f32) {
    points.iter().fold(
        (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
        |(l, t, r, b), &(x, y)| (l.min(x), t.min(y), r.max(x), b.max(y)),
    )
}

/// The part of the shape `points` where `side` is not below zero, `side`
/// being straight across the plane.
fn cut(points: &Points, side: impl Fn((f32, f32)) -> f32) -> Vec<(f32, f32)> {
    let mut out = Vec::with_capacity(points.len() + 2);
    for (i, &a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        let (da, db) = (side(a), side(b));
        if da >= 0. {
            out.push(a);
        }
        if (da >= 0.) != (db >= 0.) {
            let k = da / (da - db);
            out.push((a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k));
        }
    }
    out
}

/// How many bands `stops` take over `length` pixels: enough for none to
/// be told from the next.
fn bands(stops: &[(f32, Shade)], length: f32, under: u32) -> usize {
    let steps: u32 = stops
        .windows(2)
        .map(|w| apart(w[0].1.over(under), w[1].1.over(under)))
        .sum();
    ((steps / 3) as usize)
        .min((length / 1.5) as usize)
        .clamp(1, 64)
}

fn corners(x: f32, y: f32, w: f32, h: f32) -> [(f32, f32); 4] {
    [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
}

/// Paints a box; `under` is the colour it lies over.
pub(super) fn paint_rect(
    place: (f32, f32, f32, f32),
    surface: &Surface,
    under: u32,
    marks: &mut Vec<Mark>,
) {
    cast_rect(place, surface, under, marks);
    paint_box(place, surface, under, marks);
}

/// The colour last painted at a point; `under` when nothing is known to
/// be there.
pub(super) fn seen(marks: &[Mark], (x, y): (f32, f32), under: u32) -> u32 {
    // Over very many shapes the ground itself is near enough.
    if marks.len() > 4000 {
        return under;
    }
    let inside = |points: &Points| {
        let mut inside = false;
        for (i, a) in points.iter().enumerate() {
            let b = points[(i + 1) % points.len()];
            if (a.1 > y) != (b.1 > y) && x < a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1) {
                inside = !inside;
            }
        }
        inside
    };
    let found = marks.iter().enumerate().rev().find_map(|(i, m)| match m {
        Mark::Rect {
            x: l,
            y: t,
            w,
            h,
            fill,
            ..
        } => fill
            .filter(|_| x >= *l && x <= l + w && y >= *t && y <= t + h)
            .map(|f| (i, f)),
        Mark::Polygon { points, fill } => inside(points).then_some((i, *fill)),
        _ => None,
    });
    let Some((i, fill)) = found else { return under };
    // Under the lines of a pattern, the two together.
    if let [
        Mark::Line {
            points: a,
            color,
            width,
        },
        Mark::Line {
            points: b,
            color: next,
            ..
        },
        ..,
    ] = &marks[i + 1..]
        && color == next
        && let ([p, q], [r, _]) = (a.as_slice(), b.as_slice())
    {
        let (dx, dy) = (q.0 - p.0, q.1 - p.1);
        let apart = ((r.0 - p.0) * dy - (r.1 - p.1) * dx).abs() / dx.hypot(dy).max(0.01);
        if apart > *width {
            return mix(fill, *color, width / apart);
        }
    }
    fill
}

/// How strong a blurred edge is, `share` of the way across it.
fn faded(share: f32) -> f32 {
    share * share * (3. - 2. * share)
}

/// The shadow of a box alone.
pub(super) fn cast_rect(
    (x, y, w, h): (f32, f32, f32, f32),
    surface: &Surface,
    under: u32,
    marks: &mut Vec<Mark>,
) {
    if surface.fill == Paint::None {
        // Of its outline, which is all there is.
        let mut round = corners(x, y, w, h).to_vec();
        round.push(round[0]);
        cast_line(&round, surface, under, marks);
        return;
    }
    for shadow in surface.casts() {
        let (dx, dy) = shadow.offset;
        let under = seen(marks, (x + w / 2. + dx, y + h + dy + 1.), under);
        // Fainter the further out, down to nothing at the blur's edge.
        let steps = 9;
        for i in 0..steps {
            let out = shadow.blur / 2. * (1. - 2. * i as f32 / steps as f32);
            let share = faded((i + 1) as f32 / (steps + 1) as f32);
            let shade = Shade {
                alpha: shadow.shade.alpha * share,
                ..shadow.shade
            };
            let (w, h) = (w + out * 2., h + out * 2.);
            if w <= 0. || h <= 0. {
                continue;
            }
            marks.push(Mark::Rect {
                x: x - out + shadow.offset.0,
                y: y - out + shadow.offset.1,
                w,
                h,
                fill: Some(shade.over(under)),
                stroke: None,
            });
        }
    }
}

/// A box without its shadow.
pub(super) fn paint_box(
    (x, y, w, h): (f32, f32, f32, f32),
    surface: &Surface,
    under: u32,
    marks: &mut Vec<Mark>,
) {
    let rect = |y: f32, h: f32, fill: u32| Mark::Rect {
        x,
        y,
        w,
        h,
        fill: Some(fill),
        stroke: None,
    };
    match &surface.fill {
        Paint::None => {}
        Paint::Solid(shade) => {
            // A line of one pixel is the box's own.
            let edge = surface.line.filter(|l| l.width <= 1. && l.dash.is_none());
            marks.push(Mark::Rect {
                x,
                y,
                w,
                h,
                fill: Some(shade.over(under)),
                stroke: edge.map(|l| (l.shade.over(under), l.width)),
            });
            if edge.is_some() {
                return;
            }
        }
        Paint::Linear { angle, stops } if *angle == 90. => {
            // Each band goes on to the bottom, for no seam to show.
            let count = bands(stops, h, under);
            for i in 0..count {
                let from = i as f32 / count as f32;
                let color = at(stops, (i as f32 + 0.5) / count as f32, under);
                marks.push(rect(y + h * from, h * (1. - from), color));
            }
        }
        _ => fill(&corners(x, y, w, h), &surface.fill, under, marks),
    }
    if let Some(line) = &surface.line {
        // A thick line lies on both sides of the edge, a thin one inside.
        let inset = if line.width > 1. { 0. } else { line.width / 2. };
        let half = line.width / 2.;
        let (w2, h2) = ((w - inset * 2.).max(0.), (h - inset * 2.).max(0.));
        let mut points = corners(x + inset, y + inset, w2, h2).to_vec();
        // Past the corner, for it to be square.
        points.push((points[0].0, points[0].1 - half));
        stroke(&points, line, under, marks);
    }
}

/// Paints the shape `points`; `under` is the colour it lies over.
pub(super) fn paint(points: &Points, surface: &Surface, under: u32, marks: &mut Vec<Mark>) {
    if points.len() < 3 {
        return;
    }
    for shadow in surface.casts() {
        let (l, t, r, b) = bounds(points);
        let (cx, cy) = ((l + r) / 2., (t + b) / 2.);
        let (dx, dy) = shadow.offset;
        // The middle of what is seen on its four sides.
        let at = |x: f32, y: f32| seen(marks, (x + dx, y + dy), under);
        let across = mix(at(l - 1., cy), at(r + 1., cy), 0.5);
        let under = mix(across, mix(at(cx, t - 1.), at(cx, b + 1.), 0.5), 0.5);
        let reach = (r - l).max(b - t) / 2.;
        let steps = 8;
        for i in 0..steps {
            let out = shadow.blur / 2. * (1. - i as f32 / steps as f32);
            let k = 1. + out / reach.max(1.);
            // Half as strong as it gets at the edge itself.
            let share = faded((i + 1) as f32 / steps as f32 / 2.);
            marks.push(Mark::Polygon {
                points: points
                    .iter()
                    .map(|&(x, y)| {
                        (
                            cx + (x - cx) * k + shadow.offset.0,
                            cy + (y - cy) * k + shadow.offset.1,
                        )
                    })
                    .collect(),
                fill: Shade {
                    alpha: shadow.shade.alpha * share,
                    ..shadow.shade
                }
                .over(under),
            });
        }
    }
    fill(points, &surface.fill, under, marks);
    if let Some(line) = &surface.line {
        let mut round = points.to_vec();
        round.push(points[0]);
        stroke(&round, line, under, marks);
    }
}

fn fill(points: &Points, paint: &Paint, under: u32, marks: &mut Vec<Mark>) {
    let mut push = |points: Vec<(f32, f32)>, fill: u32| {
        if points.len() > 2 {
            marks.push(Mark::Polygon { points, fill });
        }
    };
    let (l, t, r, b) = bounds(points);
    match paint {
        Paint::None => {}
        Paint::Solid(shade) => push(points.to_vec(), shade.over(under)),
        Paint::Linear { angle, stops } => {
            let (sin, cos) = angle.to_radians().sin_cos();
            let along = |(x, y): (f32, f32)| x * cos + y * sin;
            // From the first corner of the box the line meets to the last.
            let ends = corners(l, t, r - l, b - t).map(along);
            let from = ends.into_iter().fold(f32::MAX, f32::min);
            let to = ends.into_iter().fold(f32::MIN, f32::max);
            let length = (to - from).max(0.01);
            let count = bands(stops, length, under);
            for i in 0..count {
                let color = at(stops, (i as f32 + 0.5) / count as f32, under);
                let start = from + length * i as f32 / count as f32;
                let part = if i == 0 {
                    points.to_vec()
                } else {
                    cut(points, |p| along(p) - start)
                };
                push(part, color);
            }
        }
        Paint::Radial {
            center,
            square,
            stops,
        } => {
            let (w, h) = ((r - l).max(0.01), (b - t).max(0.01));
            let (cx, cy) = (l + w * center.0, t + h * center.1);
            // A circle reaches the corner furthest away.
            let far = corners(l, t, w, h)
                .map(|c| (c.0 - cx).hypot(c.1 - cy))
                .into_iter()
                .fold(0., f32::max);
            let count = bands(stops, far, under);
            for i in (0..count).rev() {
                let color = at(stops, (i as f32 + 0.5) / count as f32, under);
                if i + 1 == count {
                    push(points.to_vec(), color);
                    continue;
                }
                let share = (i + 1) as f32 / count as f32;
                if *square {
                    let near = |at: f32, end: f32| at + (end - at) * share;
                    let (x, y) = (near(cx, l), near(cy, t));
                    let (w, h) = (near(cx, r) - x, near(cy, b) - y);
                    let (x2, y2) = (x + w, y + h);
                    let mut part = cut(points, |p| p.0 - x);
                    part = cut(&part, |p| x2 - p.0);
                    part = cut(&part, |p| p.1 - y);
                    part = cut(&part, |p| y2 - p.1);
                    push(part, color);
                    continue;
                }
                let share = far * share;
                let mut part: Vec<(f32, f32)> = (0..72)
                    .map(|n| {
                        let angle = n as f32 / 72. * std::f32::consts::TAU;
                        (cx + angle.cos() * share, cy + angle.sin() * share)
                    })
                    .collect();
                // Only boxes are filled so; the ring is held to it.
                part = cut(&part, |p| p.0 - l);
                part = cut(&part, |p| r - p.0);
                part = cut(&part, |p| p.1 - t);
                part = cut(&part, |p| b - p.1);
                push(part, color);
            }
        }
        Paint::Pattern { hatch, fore, back } => {
            let back = back.over(under);
            push(points.to_vec(), back);
            let color = fore.over(back);
            let (sin, cos) = hatch.angle.to_radians().sin_cos();
            // Across the lines, and along them.
            let across = |(x, y): (f32, f32)| y * cos - x * sin;
            let along = |(x, y): (f32, f32)| x * cos + y * sin;
            let ends = corners(l, t, r - l, b - t).map(across);
            let first = ends.into_iter().fold(f32::MAX, f32::min) / hatch.spacing;
            let last = ends.into_iter().fold(f32::MIN, f32::max) / hatch.spacing;
            // On a shape larger than any window, fewer.
            let count = (last.floor() - first.ceil() + 1.).clamp(0., 10_000.);
            let apart = ((last - first) / 10_000.).max(1.);
            for n in 0..count as u32 {
                // Where the line meets the edges, two by two.
                let at = (first.ceil() + n as f32 * apart) * hatch.spacing;
                let mut meets: Vec<f32> = Vec::new();
                for (i, &a) in points.iter().enumerate() {
                    let b = points[(i + 1) % points.len()];
                    let (da, db) = (across(a) - at, across(b) - at);
                    if (da >= 0.) != (db >= 0.) {
                        let k = da / (da - db);
                        meets.push(along(a) + (along(b) - along(a)) * k);
                    }
                }
                meets.sort_by(f32::total_cmp);
                for pair in meets.as_chunks::<2>().0 {
                    let point = |s: f32| (s * cos - at * sin, s * sin + at * cos);
                    marks.push(Mark::Line {
                        points: vec![point(pair[0]), point(pair[1])],
                        color,
                        width: hatch.width,
                    });
                }
            }
        }
    }
}

/// Draws a marker about `at`.
pub(super) fn paint_marker(
    at: (f32, f32),
    (symbol, size, surface): &Marker,
    under: u32,
    marks: &mut Vec<Mark>,
) {
    let shape = marker(at, *symbol, *size);
    if !symbol.is_strokes() {
        return paint(&shape, surface, under, marks);
    }
    // A fill given to one of lines fills the square they are in.
    let square = Surface {
        line: None,
        ..surface.clone()
    };
    if square.fill != Paint::None {
        paint(&shape, &square, under, marks);
    }
    let Some(line) = &surface.line else { return };
    let half = size / 2.;
    let mut across = |dx: f32, dy: f32| {
        let ends = [(at.0 - dx, at.1 - dy), (at.0 + dx, at.1 + dy)];
        stroke(&ends, line, under, marks);
    };
    if *symbol != Symbol::Plus {
        across(half, half);
        across(half, -half);
    }
    if *symbol != Symbol::X {
        across(0., half);
    }
    if *symbol == Symbol::Plus {
        across(half, 0.);
    }
}

/// The shadow of a series' line, which lies under every line.
pub(super) fn cast_line(points: &Points, body: &Surface, under: u32, marks: &mut Vec<Mark>) {
    let Some(line) = &body.line else { return };
    if points.len() < 2 {
        return;
    }
    for shadow in body.casts() {
        let steps = 4;
        for i in 0..steps {
            let share = faded((i + 1) as f32 / (steps + 1) as f32);
            let shade = Shade {
                alpha: shadow.shade.alpha * share,
                ..shadow.shade
            };
            marks.push(Mark::Line {
                points: points
                    .iter()
                    .map(|p| (p.0 + shadow.offset.0, p.1 + shadow.offset.1))
                    .collect(),
                color: shade.over(under),
                width: line.width + shadow.blur * (1. - i as f32 / steps as f32),
            });
        }
    }
}

/// Draws a series' line, without its shadow.
pub(super) fn paint_line(points: &Points, body: &Surface, under: u32, marks: &mut Vec<Mark>) {
    if let Some(line) = body.line.as_ref().filter(|_| points.len() > 1) {
        stroke(points, line, under, marks);
    }
}

/// Draws a line through `points`; `under` is the colour it lies over.
pub(super) fn stroke(points: &Points, line: &Stroke, under: u32, marks: &mut Vec<Mark>) {
    if line.shade.alpha <= 0. {
        return;
    }
    let color = line.shade.over(under);
    let mut push = |points: Vec<(f32, f32)>, color: u32, width: f32| {
        marks.push(Mark::Line {
            points,
            color,
            width,
        });
    };
    match line.dash {
        Some((on, off)) => {
            // A line as thin as can be has dashes that can be seen.
            let unit = line.width.max(0.25);
            for dash in super::decor::dashes(points, on * unit, off * unit) {
                push(dash, color, line.width);
            }
        }
        None => push(points.to_vec(), color, line.width),
    }
    if line.double {
        // The gap is a third of the line.
        push(points.to_vec(), under, line.width / 3.);
    }
}

/// The corners of a marker of `symbol`, `size` wide, about `at`.
fn marker((x, y): (f32, f32), symbol: Symbol, size: f32) -> Vec<(f32, f32)> {
    let half = size / 2.;
    match symbol {
        Symbol::Circle => (0..16)
            .map(|n| {
                let angle = n as f32 / 16. * std::f32::consts::TAU;
                (x + half * angle.cos(), y + half * angle.sin())
            })
            .collect(),
        Symbol::Square | Symbol::X | Symbol::Star | Symbol::Plus => {
            corners(x - half, y - half, size, size).to_vec()
        }
        // A fifth as high as wide, a dot the right half of a dash.
        Symbol::Dash => corners(x - half, y - size * 0.1, size, size * 0.2).to_vec(),
        Symbol::Dot => corners(x, y - size * 0.1, half, size * 0.2).to_vec(),
        Symbol::Diamond => vec![(x, y - half), (x + half, y), (x, y + half), (x - half, y)],
        Symbol::Triangle => vec![(x, y - half), (x + half, y + half), (x - half, y + half)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fills(marks: &[Mark]) -> Vec<u32> {
        marks
            .iter()
            .filter_map(|m| match m {
                Mark::Rect { fill, .. } => *fill,
                Mark::Polygon { fill, .. } => Some(*fill),
                _ => None,
            })
            .collect()
    }

    fn gradient(angle: f32) -> Surface {
        let stops = vec![(0., Shade::solid(0)), (1., Shade::solid(0xFFFFFF))];
        Surface {
            fill: Paint::Linear { angle, stops },
            ..Surface::NONE
        }
    }

    #[test]
    fn what_is_seen_through_is_mixed_with_what_is_under() {
        let half = Shade {
            rgb: 0x000000,
            alpha: 0.5,
        };
        assert_eq!(half.over(0xFFFFFF), 0x808080);
        assert_eq!(Shade::solid(0x123456).over(0xFFFFFF), 0x123456);
    }

    #[test]
    fn a_gradient_runs_from_its_first_colour_to_its_last() {
        for angle in [0., 45., 90.] {
            let mut marks = Vec::new();
            paint_rect((10., 10., 90., 90.), &gradient(angle), 0xFFFFFF, &mut marks);
            let fills = fills(&marks);
            assert!(fills.len() > 20, "{angle}");
            assert!(fills.windows(2).all(|w| w[0] < w[1]), "{angle}: {fills:x?}");
            assert!(fills[0] < 0x101010 && fills[fills.len() - 1] > 0xF0F0F0);
        }
        // One of a single colour is one shape.
        let mut marks = Vec::new();
        let same = vec![(0., Shade::solid(7)), (1., Shade::solid(7))];
        let surface = Surface {
            fill: Paint::Linear {
                angle: 90.,
                stops: same,
            },
            ..Surface::NONE
        };
        paint_rect((0., 0., 50., 50.), &surface, 0xFFFFFF, &mut marks);
        assert_eq!(fills(&marks), [7]);
    }

    #[test]
    fn a_radial_gradient_stays_in_its_box() {
        let surface = Surface {
            fill: Paint::Radial {
                center: (0.5, 0.5),
                stops: vec![(0., Shade::solid(0xFFFFFF)), (1., Shade::solid(0))],
                square: false,
            },
            ..Surface::NONE
        };
        let mut marks = Vec::new();
        paint_rect((5., 5., 100., 50.), &surface, 0xFFFFFF, &mut marks);
        let fills = fills(&marks);
        assert!(fills[0] < 0x101010 && fills[fills.len() - 1] > 0xF0F0F0);
        for mark in &marks {
            if let Mark::Polygon { points, .. } = mark {
                let (l, t, r, b) = bounds(points);
                assert!(l >= 4.99 && t >= 4.99 && r <= 105.01 && b <= 55.01);
            }
        }
    }

    #[test]
    fn a_patterns_lines_are_held_to_the_shape() {
        let surface = Surface {
            fill: Paint::Pattern {
                hatch: Hatch {
                    angle: 45.,
                    spacing: 4.,
                    width: 1.,
                },
                fore: Shade::solid(0),
                back: Shade::solid(0xFFFFFF),
            },
            ..Surface::NONE
        };
        let triangle = [(0., 0.), (60., 0.), (0., 60.)];
        let mut marks = Vec::new();
        paint(&triangle, &surface, 0xFFFFFF, &mut marks);
        let mut lines = 0;
        for mark in &marks {
            if let Mark::Line { points, .. } = mark {
                lines += 1;
                for (x, y) in points {
                    assert!(*x >= -0.01 && *y >= -0.01 && x + y <= 60.01, "{x} {y}");
                }
            }
        }
        assert!(lines > 15, "{lines}");
    }
}
