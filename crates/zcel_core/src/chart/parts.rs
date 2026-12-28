//! The parts of a chart that can be selected: the chart area, the plot
//! area, the titles, the axes, the legend and its entries, the series and
//! their points, labels, trendlines and error bars. Each has the name
//! Excel's Chart Elements box gives it and the place the layout draws it
//! in, so a point of the chart can be turned into the part there.
//!
//! The names were read from Excel 365's Chart Elements box for each kind
//! of chart (`tools/oracle/windows/chart-part-names.ps1`).
//!
//! The layout says where the parts are as it draws them: while
//! [`parts`] runs it, every `note` the drawing code makes is kept, on the
//! thread that draws. Nothing is kept otherwise, and the marks are the
//! same either way.

use super::Face;
use std::cell::RefCell;

use super::look::Lettering;
use super::{
    AxisPart, Chart, ChartData, ChartElement, LINE, Mark, PlotKind, Series, arranged,
    format_general, legend,
};

/// A part of a chart. Series are told apart by their index in the file
/// ([`Series::index`]), axes by their place in [`Chart::axes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    ChartArea,
    PlotArea,
    Title,
    Legend,
    /// An entry of the legend, counted in the order the legend lists
    /// them: the series (or the points of a pie), then the trendlines.
    LegendEntry(u32),
    Axis(usize),
    AxisTitle(usize),
    Gridlines {
        axis: usize,
        minor: bool,
    },
    Series(u32),
    Point {
        series: u32,
        point: u32,
    },
    /// All the data labels of a series, and one of them.
    DataLabels(u32),
    DataLabel {
        series: u32,
        point: u32,
    },
    /// The `n`th trendline of a series, counted from 0, and the label
    /// with its equation.
    Trendline {
        series: u32,
        n: u32,
    },
    TrendlineLabel {
        series: u32,
        n: u32,
    },
    ErrorBars {
        series: u32,
        along_x: bool,
    },
    DataTable,
    DropLines,
    HighLowLines,
    UpBars,
    DownBars,
    SeriesLines,
}

/// Where a part is drawn, or a piece of it. Positions are in pixels from
/// the chart's top-left corner.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// Left, top, width and height.
    Box(f32, f32, f32, f32),
    Line {
        points: Vec<(f32, f32)>,
        width: f32,
    },
    /// A filled shape, and the corners it has handles at when selected.
    Area {
        points: Vec<(f32, f32)>,
        corners: Vec<(f32, f32)>,
    },
    /// A point of a line, with how far from it a click still means it.
    Dot(f32, f32, f32),
}

impl Shape {
    /// The box round it: left, top, right, bottom.
    fn bounds(&self) -> (f32, f32, f32, f32) {
        match self {
            Self::Box(x, y, w, h) => (*x, *y, x + w, y + h),
            Self::Line { points, .. } | Self::Area { points, .. } => super::look::bounds(points),
            Self::Dot(x, y, r) => (x - r, y - r, x + r, y + r),
        }
    }

    /// Whether a click at (`x`, `y`) is on it: within `near` pixels of a
    /// line.
    fn holds(&self, (x, y): (f32, f32), near: f32) -> bool {
        match self {
            Self::Box(l, t, w, h) => x >= *l && x <= l + w && y >= *t && y <= t + h,
            Self::Line { points, width } => {
                let reach = width / 2. + near;
                points
                    .windows(2)
                    .any(|ends| distance((x, y), ends[0], ends[1]) <= reach)
            }
            Self::Area { points, .. } => inside(points, (x, y)),
            Self::Dot(cx, cy, r) => (x - cx).hypot(y - cy) <= r + near / 2.,
        }
    }
}

/// How far `p` is from the line from `a` to `b`.
fn distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = dx * dx + dy * dy;
    let along = if length > 0. {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / length).clamp(0., 1.)
    } else {
        0.
    };
    (p.0 - a.0 - dx * along).hypot(p.1 - a.1 - dy * along)
}

/// Whether `p` is inside the shape `points` go round.
fn inside(points: &[(f32, f32)], p: (f32, f32)) -> bool {
    let mut within = false;
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            within = !within;
        }
    }
    within
}

thread_local! {
    /// What the layout running on this thread says of its parts, while
    /// [`parts`] asks.
    static NOTES: RefCell<Option<Vec<(Part, Shape)>>> = const { RefCell::new(None) };
}

/// What a value axis runs from and to, and how far apart its labels are
/// (on a logarithmic one the base their steps multiply by).
pub type Scale = (f64, f64, f64);

thread_local! {
    /// The scales of the axes, by their place in [`Chart::axes`], while
    /// [`parts`] asks.
    static SCALES: RefCell<[Option<Scale>; 4]> = const { RefCell::new([None; 4]) };
}

/// Keeps the scale axis `n` is drawn with, in powers of `log` if it has
/// one, if anybody asks.
pub(super) fn note_scale(n: usize, (start, end, step): Scale, log: Option<f64>) {
    let scale = match log {
        Some(base) => (base.powf(start), base.powf(end), base),
        None => (start, end, step),
    };
    SCALES.with_borrow_mut(|scales| scales[n % 4] = Some(scale));
}

/// Keeps where `part`, or a piece of it, is drawn, if anybody asks.
pub(super) fn note(part: Part, shape: impl FnOnce() -> Shape) {
    NOTES.with_borrow_mut(|notes| {
        if let Some(notes) = notes {
            notes.push((part, shape()));
        }
    });
}

/// [`note`] of a box.
pub(super) fn note_box(part: Part, (x, y, w, h): (f32, f32, f32, f32)) {
    note(part, || Shape::Box(x, y, w, h));
}

/// [`note`] of a line.
pub(super) fn note_line(part: Part, points: &[(f32, f32)], width: f32) {
    note(part, || Shape::Line {
        points: points.to_vec(),
        width,
    });
}

/// [`note`] of point `point` of the series of `index`, at `at` and
/// clicked within `reach` of it.
pub(super) fn note_dot(index: u32, point: usize, (x, y): (f32, f32), reach: f32) {
    let part = Part::Point {
        series: index,
        point: point as u32,
    };
    note(part, || Shape::Dot(x, y, reach.max(2.)));
}

/// [`note`] of the text the layout drew last, with `pad` round it.
pub(super) fn note_text(
    part: Part,
    marks: &[Mark],
    pad: (f32, f32),
    measure: &dyn Fn(&str, f32, Face) -> f32,
) {
    note_marks(part, &marks[marks.len().saturating_sub(1)..], pad, measure);
}

/// [`note`] of one box round all of `marks`, with `pad` round it.
pub(super) fn note_marks(
    part: Part,
    marks: &[Mark],
    pad: (f32, f32),
    measure: &dyn Fn(&str, f32, Face) -> f32,
) {
    if !noting() {
        return;
    }
    let boxes = marks.iter().filter_map(|m| mark_box(m, measure));
    let all = boxes.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)));
    if let Some((l, t, r, b)) = all {
        note_box(
            part,
            (l - pad.0, t - pad.1, r - l + pad.0 * 2., b - t + pad.1 * 2.),
        );
    }
}

/// Whether anybody asks where the parts are.
pub(super) fn noting() -> bool {
    NOTES.with_borrow(Option::is_some)
}

/// The box round a mark: left, top, right, bottom.
pub(super) fn mark_box(
    mark: &Mark,
    measure: &dyn Fn(&str, f32, Face) -> f32,
) -> Option<(f32, f32, f32, f32)> {
    Some(match mark {
        Mark::Rect { x, y, w, h, .. } => (*x, *y, x + w, y + h),
        Mark::Line { points, .. } | Mark::Polygon { points, .. } => {
            if points.is_empty() {
                return None;
            }
            super::look::bounds(points)
        }
        Mark::Text {
            x,
            y,
            text,
            size,
            face,
            align,
            ..
        } => {
            let w = measure(text, *size, *face);
            let left = match align {
                super::Align::Start => *x,
                super::Align::Center => x - w / 2.,
                super::Align::End => x - w,
            };
            (left, *y, left + w, y + size * LINE)
        }
        Mark::Turned {
            x,
            y,
            text,
            size,
            face,
            degrees,
            ..
        } => {
            let flat = (measure(text, *size, *face), size * LINE);
            let (w, h) = Lettering::turned_box(flat, *degrees);
            (x - w / 2., y - h / 2., x + w / 2., y + h / 2.)
        }
    })
}

/// What a selected part is marked with: boxes drawn round it and the
/// round handles on it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Handles {
    /// Left, top, width and height of each.
    pub outlines: Vec<(f32, f32, f32, f32)>,
    pub dots: Vec<(f32, f32)>,
}

/// The parts of a chart as laid out: which there are and where.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Parts {
    /// In the order they were drawn.
    regions: Vec<(Part, Shape)>,
    /// The parts the Chart Elements box lists, in its order, with their
    /// names.
    listed: Vec<(Part, String)>,
    scales: [Option<Scale>; 4],
}

/// The parts of a chart laid out in a box `size` pixels wide and high,
/// as [`super::layout`] draws it.
pub fn parts(
    chart: &Chart,
    data: &ChartData,
    size: (f32, f32),
    measure: &dyn Fn(&str, f32, Face) -> f32,
) -> Parts {
    // A layout that asks within one that asks is not known here; the
    // notes of the outer one are kept apart all the same.
    let outer = NOTES.replace(Some(Vec::new()));
    let others = SCALES.replace([None; 4]);
    let _ = arranged(chart, data, size, measure);
    let regions = NOTES.replace(outer).unwrap_or_default();
    let mut parts = Parts {
        regions,
        scales: SCALES.replace(others),
        listed: Vec::new(),
    };
    parts.list(chart, data);
    parts
}

impl Part {
    /// The part this one is a member of, which is selected before it: the
    /// series of a point, the legend of an entry, the labels of a label.
    pub fn group(self) -> Option<Self> {
        match self {
            Self::Point { series, .. } => Some(Self::Series(series)),
            Self::DataLabel { series, .. } => Some(Self::DataLabels(series)),
            Self::LegendEntry(_) => Some(Self::Legend),
            _ => None,
        }
    }

    /// The index of the point it is of.
    pub fn point(self) -> Option<u32> {
        match self {
            Self::Point { point, .. } | Self::DataLabel { point, .. } => Some(point),
            _ => None,
        }
    }

    /// The series it is of, by its index.
    pub fn series(self) -> Option<u32> {
        match self {
            Self::Series(series)
            | Self::DataLabels(series)
            | Self::Point { series, .. }
            | Self::DataLabel { series, .. }
            | Self::Trendline { series, .. }
            | Self::TrendlineLabel { series, .. }
            | Self::ErrorBars { series, .. } => Some(series),
            _ => None,
        }
    }

    /// The part Esc goes to from this one: the group of a member, the
    /// plot area from what is in it, the chart area from the rest, and
    /// `None`, out of the chart's parts, from the chart area.
    pub fn outer(self) -> Option<Self> {
        if let Some(group) = self.group() {
            return Some(group);
        }
        match self {
            Self::ChartArea => None,
            Self::PlotArea | Self::Title | Self::Legend | Self::DataTable | Self::AxisTitle(_) => {
                Some(Self::ChartArea)
            }
            _ => Some(Self::PlotArea),
        }
    }

    /// Whether what is drawn of it is a box, which a selection draws
    /// round, rather than shapes with a handle on each corner.
    fn boxed(self) -> bool {
        matches!(
            self,
            Self::ChartArea
                | Self::PlotArea
                | Self::Title
                | Self::Legend
                | Self::LegendEntry(_)
                | Self::Axis(_)
                | Self::AxisTitle(_)
                | Self::DataLabels(_)
                | Self::DataLabel { .. }
                | Self::TrendlineLabel { .. }
                | Self::DataTable
        )
    }

    /// Whether it can be dragged to another place: the titles, the
    /// legend, the plot area and a single data label.
    pub fn moves(self) -> bool {
        matches!(
            self,
            Self::Title
                | Self::AxisTitle(_)
                | Self::Legend
                | Self::PlotArea
                | Self::DataLabel { .. }
                | Self::TrendlineLabel { .. }
        )
    }

    /// Whether its box can be dragged larger and smaller.
    pub fn sizes(self) -> bool {
        matches!(self, Self::Legend | Self::PlotArea)
    }

    /// Which lies over which where they meet: the higher is clicked.
    fn rank(self) -> u8 {
        match self {
            Self::DataLabel { .. } | Self::DataLabels(_) => 90,
            Self::TrendlineLabel { .. } => 85,
            Self::Trendline { .. } => 80,
            Self::ErrorBars { .. } => 75,
            Self::Point { .. } | Self::Series(_) => 70,
            Self::UpBars | Self::DownBars => 65,
            Self::HighLowLines | Self::DropLines | Self::SeriesLines => 60,
            Self::LegendEntry(_) => 55,
            Self::Legend | Self::Title | Self::AxisTitle(_) => 50,
            Self::Axis(_) | Self::DataTable => 40,
            Self::Gridlines { minor: false, .. } => 30,
            Self::Gridlines { minor: true, .. } => 29,
            Self::PlotArea => 10,
            Self::ChartArea => 0,
        }
    }

    /// Its name in Excel's Chart Elements box.
    pub fn name(self, chart: &Chart, data: &ChartData) -> String {
        match self {
            Self::ChartArea => "Chart Area".to_owned(),
            Self::PlotArea => "Plot Area".to_owned(),
            Self::Title => "Chart Title".to_owned(),
            Self::Legend => "Legend".to_owned(),
            Self::LegendEntry(n) => match legend::owner(chart, n as usize) {
                Some(legend::Owner::Series(series)) => {
                    format!("{} Legend Entry", series_name(chart, data, series))
                }
                Some(legend::Owner::Trendline(series, k)) => format!(
                    "{} Trendline {} Legend Entry",
                    series_name(chart, data, series),
                    k + 1
                ),
                _ => format!("Legend Entry {}", n + 1),
            },
            Self::Axis(n) => axis_name(chart, n),
            Self::AxisTitle(n) => format!("{} Title", axis_name(chart, n)),
            Self::Gridlines { axis, minor } => format!(
                "{} {} Gridlines",
                axis_name(chart, axis),
                if minor { "Minor" } else { "Major" }
            ),
            Self::Series(series) => series_name(chart, data, series),
            Self::Point { series, point } => format!(
                "{} {}",
                series_name(chart, data, series),
                point_name(chart, data, series, point)
            ),
            Self::DataLabels(series) => format!("{} Data Labels", series_name(chart, data, series)),
            Self::DataLabel { series, point } => format!(
                "{} {} Data Label",
                series_name(chart, data, series),
                point_name(chart, data, series, point)
            ),
            Self::Trendline { series, n } => {
                format!("{} Trendline {}", series_name(chart, data, series), n + 1)
            }
            Self::TrendlineLabel { series, n } => format!(
                "{} Trendline {} Equation",
                series_name(chart, data, series),
                n + 1
            ),
            Self::ErrorBars { series, along_x } => format!(
                "{} {} Error Bars",
                series_name(chart, data, series),
                if along_x { "X" } else { "Y" }
            ),
            Self::DataTable => "Data Table".to_owned(),
            Self::DropLines => "Drop Lines 1".to_owned(),
            Self::HighLowLines => "High-Low Lines 1".to_owned(),
            Self::UpBars => "Up-Bars 1".to_owned(),
            Self::DownBars => "Down-Bars 1".to_owned(),
            Self::SeriesLines => "Series Lines 1".to_owned(),
        }
    }
}

impl Chart {
    /// Where the series of `index` is: its plot and its place there.
    pub fn series_at(&self, index: u32) -> Option<(usize, usize)> {
        self.plots.iter().enumerate().find_map(|(p, plot)| {
            let n = plot.series.iter().position(|s| s.index == index)?;
            Some((p, n))
        })
    }

    /// Whether the title `part` of an axis lies above or below the plot,
    /// and not up beside it.
    pub fn lies_level(&self, part: Part) -> bool {
        let Part::AxisTitle(n) = part else {
            return false;
        };
        let bars = |p: &super::Plot| {
            matches!(
                p.kind,
                PlotKind::Bar {
                    horizontal: true,
                    ..
                }
            )
        };
        matches!(n % 4, 1 | 2) == self.plots.first().is_some_and(bars)
    }

    /// The series of `index`.
    pub fn series_of(&self, index: u32) -> Option<&Series> {
        self.all_series().find(|s| s.index == index)
    }
}

/// The axes in the order of [`Chart::axes`].
const AXES: [AxisPart; 4] = [
    AxisPart::Category,
    AxisPart::Value,
    AxisPart::SecondaryValue,
    AxisPart::SecondaryCategory,
];

impl Chart {
    /// Whether Delete takes `part` away: all but the chart area, which
    /// is the chart itself, the plot area, a point and a legend entry.
    pub fn deletes_part(&self, part: Part) -> bool {
        !matches!(part, Part::ChartArea | Part::PlotArea)
            && !(self.is_extended() && matches!(part, Part::Point { .. } | Part::LegendEntry(_)))
    }

    /// Whether it is of a kind Excel 2016 brought, which has another file.
    fn is_extended(&self) -> bool {
        let first = self.plots.first();
        first.is_some_and(|p| matches!(p.kind, PlotKind::Extended(_)))
    }

    /// Takes `part` out of the chart, as Delete does in Excel: a title,
    /// the legend, an axis, its gridlines, a series, its labels (or one
    /// of them), a trendline, error bars, the data table, the lines and
    /// bars between the series, an entry of the legend; and with a point
    /// its whole series. Says whether that changed the chart.
    pub fn delete_part(&mut self, part: Part) -> bool {
        if !self.deletes_part(part) {
            return false;
        }
        let before = self.clone();
        let series = |chart: &mut Self, index: u32, change: &mut dyn FnMut(&mut Series)| {
            let all = chart.plots.iter_mut().flat_map(|p| &mut p.series);
            all.filter(|s| s.index == index).for_each(change);
        };
        match part {
            Part::ChartArea | Part::PlotArea => {}
            Part::LegendEntry(n) => {
                if let Err(at) = self.legend_hidden.binary_search(&n) {
                    self.legend_hidden.insert(at, n);
                }
                // One that is not there has no look.
                self.formats.retain(|(p, _)| *p != part);
            }
            Part::Title => {
                self.pick_element(ChartElement::Title(None));
            }
            Part::Legend => {
                self.legend = None;
                self.legend_hidden.clear();
            }
            Part::DataTable => self.data_table = None,
            Part::Axis(n) => self.axis_mut(AXES[n % 4]).deleted = true,
            Part::AxisTitle(n) => self.axis_mut(AXES[n % 4]).title = None,
            Part::Gridlines { axis, minor: false } => {
                self.axis_mut(AXES[axis % 4]).gridlines = false
            }
            Part::Gridlines { axis, minor: true } => {
                self.axis_mut(AXES[axis % 4]).minor_gridlines = false;
            }
            Part::Series(index) | Part::Point { series: index, .. } => {
                let n = self.all_series().position(|s| s.index == index);
                if let Some(n) = n {
                    self.remove_series(n);
                }
            }
            Part::DataLabels(index) => series(self, index, &mut |s| s.set_labels(None)),
            Part::DataLabel {
                series: index,
                point,
            } => series(self, index, &mut |s| {
                if let Some(labels) = &mut s.detail.labels
                    && !labels.hidden.contains(&point)
                {
                    labels.hidden.push(point);
                    labels.hidden.sort_unstable();
                }
            }),
            Part::Trendline { series: index, n } => {
                let hidden = self.entries_without(index, n);
                series(self, index, &mut |s| {
                    let mut lines = s.trendlines().to_vec();
                    if (n as usize) < lines.len() {
                        lines.remove(n as usize);
                        s.set_trendlines(lines);
                    }
                });
                self.forget_trendline(index, n);
                self.legend_hidden = hidden;
            }
            Part::TrendlineLabel { series: index, n } => series(self, index, &mut |s| {
                if let Some(line) = s.detail.trendlines.get_mut(n as usize) {
                    line.equation = false;
                    line.r_squared = false;
                }
            }),
            Part::ErrorBars {
                series: index,
                along_x,
            } => series(self, index, &mut |s| {
                let kept = s.error_bars().filter(|e| e.along_x != along_x);
                let kept: Vec<_> = kept.cloned().collect();
                s.set_error_bars(kept);
            }),
            Part::DropLines => self.plots.iter_mut().for_each(|p| p.lines.drop = false),
            Part::HighLowLines => self.plots.iter_mut().for_each(|p| p.lines.high_low = false),
            Part::SeriesLines => self.plots.iter_mut().for_each(|p| p.lines.series = false),
            Part::UpBars | Part::DownBars => {
                self.plots.iter_mut().for_each(|p| p.lines.up_down = None);
            }
        }
        *self != before
    }
}

impl Chart {
    /// The entries deleted from the legend once trendline `n` of the series
    /// `index` has gone, whose entry goes with it.
    fn entries_without(&self, index: u32, n: u32) -> Vec<u32> {
        let trend = |at: &u32| {
            matches!(legend::owner(self, *at as usize),
                Some(legend::Owner::Trendline(s, k)) if (s, k) == (index, n))
        };
        let all = self.all_series().map(|s| 1 + s.detail.trendlines.len());
        let Some(entry) = (0..all.sum::<usize>() as u32).find(trend) else {
            return self.legend_hidden.clone();
        };
        let left = self.legend_hidden.iter().filter(|at| **at != entry);
        left.map(|at| at - u32::from(*at > entry)).collect()
    }
}

/// `Series "North"`, or `Series 2` for the second series when it has no
/// name.
fn series_name(chart: &Chart, data: &ChartData, index: u32) -> String {
    let place = chart.all_series().position(|s| s.index == index);
    let named = chart.series_of(index).is_some_and(|s| s.name.is_some());
    let name = chart
        .series_at(index)
        .and_then(|(p, n)| data.plots.get(p)?.get(n))
        .map(|d| d.name.as_str())
        .filter(|name| named && !name.is_empty());
    match name {
        Some(name) => format!("Series \"{name}\""),
        None => format!("Series {}", place.map_or(index + 1, |p| p as u32 + 1)),
    }
}

/// `Point "Feb"`: by its category, by its x value on a chart of points,
/// or by its number when it has neither.
fn point_name(chart: &Chart, data: &ChartData, index: u32, point: u32) -> String {
    let at = chart.series_at(index);
    let series = at.and_then(|(p, n)| data.plots.get(p)?.get(n));
    let by_x = at.is_some_and(|(p, _)| chart.plots[p].kind.has_x_values());
    let i = point as usize;
    let name = series.and_then(|d| {
        if by_x {
            return d.xs.get(i).copied().flatten().map(format_general);
        }
        d.categories.get(i).filter(|c| !c.is_empty()).cloned()
    });
    match name {
        Some(name) => format!("Point \"{name}\""),
        None => format!("Point {}", point + 1),
    }
}

/// `Vertical (Value) Axis` and the like, for axis `n` of [`Chart::axes`].
fn axis_name(chart: &Chart, n: usize) -> String {
    let kind = chart.plots.first().map(|p| &p.kind);
    let sideways = matches!(
        kind,
        Some(PlotKind::Bar {
            horizontal: true,
            ..
        })
    );
    let by_x = kind.is_some_and(PlotKind::has_x_values);
    let category = n == 0 || n == 3;
    let secondary = if n >= 2 { "Secondary " } else { "" };
    if matches!(kind, Some(PlotKind::Radar { .. })) {
        return format!("{secondary}Radar (Value) Axis");
    }
    let side = if category != sideways {
        "Horizontal"
    } else {
        "Vertical"
    };
    let what = if category && !by_x {
        "Category"
    } else {
        "Value"
    };
    format!("{secondary}{side} ({what}) Axis")
}

/// How near a line a click has to be to mean it, in pixels.
const NEAR: f32 = 3.;

impl Parts {
    /// The scale value axis `n` ([`Chart::axes`]) is drawn with.
    pub fn scale(&self, n: usize) -> Option<Scale> {
        self.scales[n % 4]
    }

    /// Fills in what the Chart Elements box lists: the parts that are no
    /// series' by name, then each series with its labels, error bars and
    /// trendlines.
    fn list(&mut self, chart: &Chart, data: &ChartData) {
        let mut seen: Vec<Part> = Vec::new();
        for (part, _) in &self.regions {
            let top = part.group().unwrap_or(*part);
            if !seen.contains(&top) {
                seen.push(top);
            }
        }
        let series_of = |part: &Part| match *part {
            Part::Series(s)
            | Part::DataLabels(s)
            | Part::ErrorBars { series: s, .. }
            | Part::Trendline { series: s, .. }
            | Part::TrendlineLabel { series: s, .. } => Some(s),
            _ => None,
        };
        let mut plain: Vec<(Part, String)> = seen
            .iter()
            .filter(|p| series_of(p).is_none())
            .map(|p| (*p, p.name(chart, data)))
            .collect();
        plain.sort_by(|a, b| a.1.cmp(&b.1));
        self.listed = plain;
        for series in chart.all_series() {
            // The series, its labels, its error bars, its trendlines each
            // with its equation.
            let within = |part: &Part| match *part {
                Part::Series(_) => (0, 0),
                Part::DataLabels(_) => (1, 0),
                Part::ErrorBars { along_x, .. } => (2, u32::from(along_x)),
                Part::Trendline { n, .. } => (3, n * 2),
                Part::TrendlineLabel { n, .. } => (3, n * 2 + 1),
                _ => (9, 0),
            };
            let mut own: Vec<Part> = seen
                .iter()
                .filter(|p| series_of(p) == Some(series.index))
                .copied()
                .collect();
            own.sort_by_key(within);
            self.listed
                .extend(own.into_iter().map(|p| (p, p.name(chart, data))));
        }
    }

    /// The parts the Chart Elements box lists, in its order, with their
    /// names.
    pub fn listed(&self) -> &[(Part, String)] {
        &self.listed
    }

    /// Whether the chart has `part`, drawn somewhere.
    pub fn has(&self, part: Part) -> bool {
        self.regions
            .iter()
            .any(|(p, _)| *p == part || p.group() == Some(part))
    }

    /// The part at (`x`, `y`), the smallest there is: a point rather than
    /// its series. Where several are, the one Excel takes: a label before
    /// a line, a line before a bar, and of two alike the one drawn last.
    pub fn hit(&self, at: (f32, f32)) -> Option<Part> {
        let mut best: Option<Part> = None;
        for (part, shape) in &self.regions {
            // Gridlines are thin, and what is beside them is the plot.
            let near = match part {
                Part::Gridlines { .. } => NEAR - 1.,
                _ => NEAR,
            };
            if shape.holds(at, near) && best.is_none_or(|b| part.rank() >= b.rank()) {
                best = Some(*part);
            }
        }
        best
    }

    /// The members of a group, in order: the points of a series, the
    /// entries of the legend, the labels of a series' data labels.
    pub fn members(&self, group: Part) -> Vec<Part> {
        let mut out: Vec<Part> = Vec::new();
        for (part, _) in &self.regions {
            if part.group() == Some(group) && !out.contains(part) {
                out.push(*part);
            }
        }
        out.sort_by_key(|p| match *p {
            Part::Point { point, .. } | Part::DataLabel { point, .. } => point,
            Part::LegendEntry(n) => n,
            _ => 0,
        });
        out
    }

    /// The pieces of `part`, a group having those of its members.
    fn shapes(&self, part: Part) -> impl Iterator<Item = &Shape> {
        self.regions
            .iter()
            .filter(move |(p, _)| *p == part || p.group() == Some(part))
            .map(|(_, shape)| shape)
    }

    /// The box round all of `part`: left, top, width and height.
    pub fn bounds(&self, part: Part) -> Option<(f32, f32, f32, f32)> {
        let boxes = self.shapes(part).map(Shape::bounds);
        let (l, t, r, b) =
            boxes.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))?;
        Some((l, t, r - l, b - t))
    }

    /// What `part` is marked with when it is selected: a box with a
    /// handle on each corner round a title, an axis or a label, and on
    /// each side too round what can be made larger; handles on the
    /// corners of bars and slices, the points of a line and the ends of
    /// gridlines and other lines.
    pub fn handles(&self, part: Part) -> Handles {
        let mut handles = Handles::default();
        if part == Part::ChartArea {
            // The chart's own frame and handles show it.
            return handles;
        }
        if part.boxed() {
            let boxes: Vec<(f32, f32, f32, f32)> = match part {
                // A box round each label.
                Part::DataLabels(_) => self
                    .shapes(part)
                    .map(Shape::bounds)
                    .map(|(l, t, r, b)| (l, t, r - l, b - t))
                    .collect(),
                _ => self.bounds(part).into_iter().collect(),
            };
            for (x, y, w, h) in boxes {
                handles.outlines.push((x, y, w, h));
                handles
                    .dots
                    .extend([(x, y), (x + w, y), (x, y + h), (x + w, y + h)]);
                if part.sizes() {
                    handles.dots.extend([
                        (x + w / 2., y),
                        (x + w / 2., y + h),
                        (x, y + h / 2.),
                        (x + w, y + h / 2.),
                    ]);
                }
            }
            return handles;
        }
        // The points of a series show where it is; its line between them
        // has no handles of its own.
        let has_points = matches!(part, Part::Series(_))
            && self.regions.iter().any(|(p, _)| p.group() == Some(part));
        for (owner, shape) in &self.regions {
            let own = *owner == part && !(has_points && matches!(shape, Shape::Line { .. }));
            if !(own || owner.group() == Some(part)) {
                continue;
            }
            match shape {
                Shape::Box(x, y, w, h) => {
                    handles
                        .dots
                        .extend([(*x, *y), (x + w, *y), (*x, y + h), (x + w, y + h)]);
                }
                Shape::Line { points, .. } => {
                    handles.dots.extend(points.first());
                    if points.len() > 1 {
                        handles.dots.extend(points.last());
                    }
                }
                Shape::Area { corners, .. } => handles.dots.extend(corners),
                Shape::Dot(x, y, _) => handles.dots.push((*x, *y)),
            }
            if handles.dots.len() >= MOST_HANDLES {
                break;
            }
        }
        handles
    }

    /// The part a click selects when `hit` is under it and `selected` is
    /// selected: a group first, and its member under the click once the
    /// group, or another member of it, is selected.
    pub fn clicked(selected: Option<Part>, hit: Part) -> Part {
        match hit.group() {
            Some(group)
                if selected != Some(group) && selected.and_then(Part::group) != Some(group) =>
            {
                group
            }
            _ => hit,
        }
    }

    /// The part an arrow key goes to from `selected`. Up and Down go from
    /// one part the Chart Elements box lists to the one before or after,
    /// round and round; Left and Right go through the members of a group
    /// (the points of a series, the entries of the legend, the labels),
    /// the group itself standing between the last and the first, and
    /// through the listed parts where there are no members.
    pub fn walked(&self, selected: Part, step: Step) -> Part {
        let group = selected.group().unwrap_or(selected);
        let forward = matches!(step, Step::Down | Step::Right);
        let turn = |n: usize, len: usize| {
            if forward {
                (n + 1) % len
            } else {
                (n + len - 1) % len
            }
        };
        if matches!(step, Step::Left | Step::Right) {
            let mut ring = vec![group];
            ring.extend(self.members(group));
            if ring.len() > 1 {
                let at = ring.iter().position(|p| *p == selected).unwrap_or(0);
                return ring[turn(at, ring.len())];
            }
        }
        let len = self.listed.len();
        match self.listed.iter().position(|(p, _)| *p == group) {
            Some(at) => self.listed[turn(at, len)].0,
            None => self.listed.first().map_or(selected, |(p, _)| *p),
        }
    }
}

/// The most handles a selected part shows: a series of very many points
/// is marked on the first of them.
const MOST_HANDLES: usize = 2000;

/// An arrow key among a chart's parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Up,
    Down,
    Left,
    Right,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{
        AxisOptions, DataLabels, ErrorAmount, ErrorBars, Grouping, LegendPos, Plot, SeriesDetail,
        SeriesExtras, Source, Trendline,
    };
    use crate::{Book, SheetId};

    const S: SheetId = SheetId(0);

    fn measure(text: &str, size: f32, _: Face) -> f32 {
        text.chars().count() as f32 * size * 0.5
    }

    fn source(formula: &str) -> Option<Source> {
        Some(Source {
            formula: Some(formula.to_owned()),
            ..Source::default()
        })
    }

    fn book() -> Book {
        let mut book = Book::new();
        let cells = [
            ("A1", "Month"),
            ("B1", "North"),
            ("C1", "South"),
            ("A2", "Jan"),
            ("B2", "10"),
            ("C2", "30"),
            ("A3", "Feb"),
            ("B3", "40"),
            ("C3", "25"),
            ("A4", "Mar"),
            ("B4", "25"),
            ("C4", "15"),
        ];
        for (at, text) in cells {
            book.set_input(S, at.parse().unwrap(), text).unwrap();
        }
        book
    }

    fn series(index: u32, column: char) -> Series {
        Series {
            index,
            name: source(&format!("Sheet1!${column}$1")),
            categories: source("Sheet1!$A$2:$A$4"),
            values: source(&format!("Sheet1!${column}$2:${column}$4")),
            ..Series::default()
        }
    }

    fn chart(kind: PlotKind) -> Chart {
        Chart {
            title: Some(Source {
                cached: vec![Some(crate::chart::Datum::Text("Sales".to_owned()))],
                ..Source::default()
            }),
            plots: vec![Plot::new(kind, vec![series(0, 'B'), series(1, 'C')])],
            legend: Some(LegendPos::Right),
            value_axis: AxisOptions {
                gridlines: true,
                ..AxisOptions::default()
            },
            ..Chart::default()
        }
    }

    fn columns() -> PlotKind {
        PlotKind::Bar {
            horizontal: false,
            grouping: Grouping::Standard,
            gap: 1.5,
            overlap: 0.,
        }
    }

    fn laid(chart: &Chart) -> (Parts, ChartData) {
        let data = book().chart_data(S, chart);
        (parts(chart, &data, (480., 288.), &measure), data)
    }

    fn names(parts: &Parts) -> Vec<&str> {
        parts.listed().iter().map(|(_, n)| n.as_str()).collect()
    }

    /// The middle of a part's box.
    fn middle(parts: &Parts, part: Part) -> (f32, f32) {
        let (x, y, w, h) = parts.bounds(part).unwrap();
        (x + w / 2., y + h / 2.)
    }

    #[test]
    fn the_parts_of_columns_are_listed_as_excel_lists_them() {
        let mut chart = chart(columns());
        chart.category_axis.title = Some(Source::default()).map(|mut s| {
            s.cached = vec![Some(crate::chart::Datum::Text("Months".to_owned()))];
            s
        });
        chart.value_axis.minor_gridlines = true;
        let north = &mut chart.plots[0].series[0];
        north.extras = SeriesExtras {
            labels: true,
            trendlines: 1,
            error_bars: 1,
            x_error_bars: 0,
        };
        north.detail = SeriesDetail {
            labels: Some(DataLabels {
                value: true,
                ..DataLabels::default()
            }),
            trendlines: vec![Trendline {
                equation: true,
                ..Trendline::default()
            }],
            error_bars: vec![ErrorBars {
                along_x: false,
                plus: true,
                minus: true,
                amount: ErrorAmount::Fixed(5.),
                no_end_cap: false,
                color: None,
                width: None,
            }],
            ..SeriesDetail::default()
        };
        let (parts, _) = laid(&chart);
        // Read from Excel 365's box for a chart of columns with these.
        assert_eq!(
            names(&parts),
            [
                "Chart Area",
                "Chart Title",
                "Horizontal (Category) Axis",
                "Horizontal (Category) Axis Title",
                "Legend",
                "Plot Area",
                "Vertical (Value) Axis",
                "Vertical (Value) Axis Major Gridlines",
                "Vertical (Value) Axis Minor Gridlines",
                "Series \"North\"",
                "Series \"North\" Data Labels",
                "Series \"North\" Y Error Bars",
                "Series \"North\" Trendline 1",
                "Series \"North\" Trendline 1 Equation",
                "Series \"South\"",
            ]
        );
    }

    #[test]
    fn members_and_axes_are_named_as_excel_names_them() {
        let chart = chart(columns());
        let (_, data) = laid(&chart);
        let name = |part: Part, chart: &Chart| part.name(chart, &data);
        let point = Part::Point {
            series: 0,
            point: 1,
        };
        assert_eq!(name(point, &chart), "Series \"North\" Point \"Feb\"");
        let label = Part::DataLabel {
            series: 1,
            point: 1,
        };
        assert_eq!(
            name(label, &chart),
            "Series \"South\" Point \"Feb\" Data Label"
        );
        assert_eq!(
            name(Part::LegendEntry(1), &chart),
            "Series \"South\" Legend Entry"
        );
        let x_bars = Part::ErrorBars {
            series: 1,
            along_x: true,
        };
        assert_eq!(name(x_bars, &chart), "Series \"South\" X Error Bars");
        // Bars lie along the other axes.
        let bars = self::chart(PlotKind::Bar {
            horizontal: true,
            grouping: Grouping::Standard,
            gap: 1.5,
            overlap: 0.,
        });
        assert_eq!(name(Part::Axis(0), &bars), "Vertical (Category) Axis");
        assert_eq!(
            name(Part::AxisTitle(1), &bars),
            "Horizontal (Value) Axis Title"
        );
        // Points have two axes of values and are named by their x.
        let mut points = self::chart(PlotKind::Scatter {
            lines: false,
            markers: true,
        });
        for s in &mut points.plots[0].series {
            s.categories = source("Sheet1!$B$2:$B$4");
        }
        points.plots[0].series[1].name = None;
        let data = book().chart_data(S, &points);
        assert_eq!(
            Part::Axis(0).name(&points, &data),
            "Horizontal (Value) Axis"
        );
        assert_eq!(point.name(&points, &data), "Series \"North\" Point \"40\"");
        // A series without a name goes by its number.
        let second = Part::Point {
            series: 1,
            point: 0,
        };
        assert_eq!(second.name(&points, &data), "Series 2 Point \"10\"");
        // The second pair of axes.
        let secondary = Part::Gridlines {
            axis: 2,
            minor: true,
        };
        assert_eq!(
            name(secondary, &chart),
            "Secondary Vertical (Value) Axis Minor Gridlines"
        );
        assert_eq!(
            name(Part::Axis(3), &chart),
            "Secondary Horizontal (Category) Axis"
        );
        // A pie's legend has an entry for each slice.
        let pie = self::chart(PlotKind::Pie {
            hole: 0.,
            first_angle: 0.,
        });
        assert_eq!(name(Part::LegendEntry(0), &pie), "Legend Entry 1");
    }

    #[test]
    fn a_point_of_the_chart_is_the_part_drawn_there() {
        let chart = chart(columns());
        let (parts, _) = laid(&chart);
        // A bar is its point; beside the bars the plot; outside it the chart.
        let bar = Part::Point {
            series: 0,
            point: 1,
        };
        assert_eq!(parts.hit(middle(&parts, bar)), Some(bar));
        let (px, py, pw, ph) = parts.bounds(Part::PlotArea).unwrap();
        assert_eq!(parts.hit((px + pw - 1., py + 6.)), Some(Part::PlotArea));
        assert_eq!(parts.hit((3., 3.)), Some(Part::ChartArea));
        assert_eq!(parts.hit(middle(&parts, Part::Title)), Some(Part::Title));
        // The legend's entries are in it; its edge is the legend's own.
        let entry = Part::LegendEntry(1);
        assert_eq!(parts.hit(middle(&parts, entry)), Some(entry));
        let (lx, ly, ..) = parts.bounds(Part::Legend).unwrap();
        assert_eq!(parts.hit((lx + 1., ly + 0.5)), Some(Part::Legend));
        // A gridline is hit on it and just beside it, between the bars.
        let grid = Part::Gridlines {
            axis: 1,
            minor: false,
        };
        // The highest of them below the top of the plot; the lowest is
        // under the axis.
        let line = parts
            .regions
            .iter()
            .filter_map(|(p, s)| match s {
                Shape::Line { points, .. } if *p == grid && points[0].1 > py + 4. => {
                    Some(points[0].1)
                }
                _ => None,
            })
            .fold(f32::MAX, f32::min);
        assert_eq!(parts.hit((px + pw - 1., line + 1.5)), Some(grid));
        assert_eq!(parts.hit((px + pw - 1., line + 4.)), Some(Part::PlotArea));
        // The labels of an axis are the axis.
        let (ax, ay, aw, ah) = parts.bounds(Part::Axis(1)).unwrap();
        assert!(ax + aw <= px + 1., "the value axis is left of the plot");
        let label = parts
            .regions
            .iter()
            .find_map(|(p, s)| (*p == Part::Axis(1)).then(|| s.bounds()))
            .unwrap();
        assert_eq!(
            parts.hit(((label.0 + label.2) / 2., (label.1 + label.3) / 2.)),
            Some(Part::Axis(1))
        );
        assert!(ah > ph * 0.8 && ay < py + 1.);
    }

    #[test]
    fn what_lies_over_a_bar_is_clicked_before_it() {
        let mut chart = chart(columns());
        let north = &mut chart.plots[0].series[0];
        north.extras.labels = true;
        north.detail.labels = Some(DataLabels {
            value: true,
            position: Some(crate::chart::LabelPos::Center),
            ..DataLabels::default()
        });
        north.extras.trendlines = 1;
        north.detail.trendlines = vec![Trendline::default()];
        let (parts, _) = laid(&chart);
        let label = Part::DataLabel {
            series: 0,
            point: 1,
        };
        let bar = Part::Point {
            series: 0,
            point: 1,
        };
        // The label is in the middle of its bar.
        let at = middle(&parts, label);
        assert_eq!(parts.hit(at), Some(label));
        let (bx, by, ..) = parts.bounds(bar).unwrap();
        assert_eq!(parts.hit((bx + 1., by + 1.)), Some(bar));
        // The trendline crosses the bars.
        let trend = Part::Trendline { series: 0, n: 0 };
        let on = parts
            .regions
            .iter()
            .find_map(|(p, s)| match s {
                Shape::Line { points, .. } if *p == trend => Some(points[points.len() / 2]),
                _ => None,
            })
            .unwrap();
        assert_eq!(parts.hit(on), Some(trend));
    }

    #[test]
    fn a_click_selects_the_group_and_then_its_member() {
        let bar = Part::Point {
            series: 0,
            point: 1,
        };
        let other = Part::Point {
            series: 0,
            point: 2,
        };
        // The series first, then the bar, then another bar at once.
        assert_eq!(Parts::clicked(None, bar), Part::Series(0));
        assert_eq!(Parts::clicked(Some(Part::Title), bar), Part::Series(0));
        assert_eq!(Parts::clicked(Some(Part::Series(0)), bar), bar);
        assert_eq!(Parts::clicked(Some(bar), other), other);
        // A bar of another series is that series.
        assert_eq!(Parts::clicked(Some(Part::Series(1)), bar), Part::Series(0));
        let entry = Part::LegendEntry(0);
        assert_eq!(Parts::clicked(None, entry), Part::Legend);
        assert_eq!(Parts::clicked(Some(Part::Legend), entry), entry);
        let label = Part::DataLabel {
            series: 1,
            point: 0,
        };
        assert_eq!(Parts::clicked(None, label), Part::DataLabels(1));
        assert_eq!(Parts::clicked(Some(Part::DataLabels(1)), label), label);
        assert_eq!(Parts::clicked(Some(Part::Legend), Part::Title), Part::Title);
    }

    #[test]
    fn lines_and_slices_have_their_points() {
        let line = chart(PlotKind::Line {
            grouping: Grouping::Standard,
            markers: false,
        });
        let (parts, _) = laid(&line);
        let point = Part::Point {
            series: 0,
            point: 1,
        };
        let at = middle(&parts, point);
        assert_eq!(parts.hit(at), Some(point));
        // Between two points the line is the series'.
        let next = middle(
            &parts,
            Part::Point {
                series: 0,
                point: 2,
            },
        );
        let between = ((at.0 + next.0) / 2., (at.1 + next.1) / 2.);
        assert_eq!(parts.hit(between), Some(Part::Series(0)));
        assert_eq!(parts.members(Part::Series(0)).len(), 3);
        // A series is marked on its points, a point on itself.
        assert_eq!(parts.handles(Part::Series(0)).dots.len(), 3);
        assert_eq!(parts.handles(point).dots, [at]);

        let pie = chart(PlotKind::Pie {
            hole: 0.,
            first_angle: 0.,
        });
        let (parts, _) = laid(&pie);
        let (x, y, w, h) = parts.bounds(Part::PlotArea).unwrap();
        // The first slice starts at the top and goes clockwise.
        let first = Part::Point {
            series: 0,
            point: 0,
        };
        assert_eq!(parts.hit((x + w / 2. + 4., y + h * 0.2)), Some(first));
        // In the corner of the plot's square is the plot, not a slice.
        assert_eq!(parts.hit((x + 2., y + 2.)), Some(Part::PlotArea));
        assert_eq!(parts.members(Part::Legend).len(), 3);
        // A slice has a handle at its point and at the ends of its edge.
        assert_eq!(parts.handles(first).dots.len(), 3);
    }

    #[test]
    fn a_selected_part_is_marked_as_excel_marks_it() {
        let chart = chart(columns());
        let (parts, _) = laid(&chart);
        // A box with four handles round a title, eight round the plot.
        let title = parts.handles(Part::Title);
        assert_eq!((title.outlines.len(), title.dots.len()), (1, 4));
        let plot = parts.handles(Part::PlotArea);
        assert_eq!((plot.outlines.len(), plot.dots.len()), (1, 8));
        assert_eq!(parts.handles(Part::Legend).dots.len(), 8);
        // The corners of each bar of a series, and of one bar.
        let series = parts.handles(Part::Series(1));
        assert_eq!((series.outlines.len(), series.dots.len()), (0, 12));
        let bar = Part::Point {
            series: 1,
            point: 0,
        };
        let (x, y, w, h) = parts.bounds(bar).unwrap();
        assert_eq!(
            parts.handles(bar).dots,
            [(x, y), (x + w, y), (x, y + h), (x + w, y + h)]
        );
        // The ends of every gridline.
        let grid = Part::Gridlines {
            axis: 1,
            minor: false,
        };
        let lines = parts.shapes(grid).count();
        assert!(lines > 2);
        assert_eq!(parts.handles(grid).dots.len(), lines * 2);
        // The chart's own frame marks its area.
        assert_eq!(parts.handles(Part::ChartArea), Handles::default());
    }

    #[test]
    fn arrow_keys_walk_the_parts() {
        let chart = chart(columns());
        let (parts, _) = laid(&chart);
        let listed: Vec<Part> = parts.listed().iter().map(|(p, _)| *p).collect();
        // Down through what the box lists and round to the first; Up back.
        let mut at = Part::ChartArea;
        let mut seen = vec![at];
        for _ in 1..listed.len() {
            at = parts.walked(at, Step::Down);
            seen.push(at);
        }
        assert_eq!(seen, listed);
        assert_eq!(parts.walked(at, Step::Down), Part::ChartArea);
        assert_eq!(parts.walked(Part::ChartArea, Step::Up), at);
        // Right into a series' points, through them and back to it.
        let point = |point| Part::Point { series: 0, point };
        let series = Part::Series(0);
        assert_eq!(parts.walked(series, Step::Right), point(0));
        assert_eq!(parts.walked(point(0), Step::Right), point(1));
        assert_eq!(parts.walked(point(2), Step::Right), series);
        assert_eq!(parts.walked(series, Step::Left), point(2));
        // Down from a point goes on from its series.
        assert_eq!(parts.walked(point(1), Step::Down), Part::Series(1));
        assert_eq!(
            parts.walked(Part::Legend, Step::Right),
            Part::LegendEntry(0)
        );
        // Where there are no members Right is Down.
        assert_eq!(
            parts.walked(Part::Title, Step::Right),
            parts.walked(Part::Title, Step::Down)
        );
        // Esc goes outwards.
        assert_eq!(point(1).outer(), Some(series));
        assert_eq!(series.outer(), Some(Part::PlotArea));
        assert_eq!(Part::PlotArea.outer(), Some(Part::ChartArea));
        assert_eq!(Part::LegendEntry(0).outer(), Some(Part::Legend));
        assert_eq!(Part::ChartArea.outer(), None);
    }

    #[test]
    fn delete_takes_the_part_out_of_the_chart() {
        let mut chart = chart(columns());
        chart.value_axis.title = Some(Source::default());
        for s in &mut chart.plots[0].series {
            s.set_labels(Some(DataLabels {
                value: true,
                ..DataLabels::default()
            }));
            s.set_trendlines(vec![Trendline {
                equation: true,
                ..Trendline::default()
            }]);
        }
        // What cannot be deleted stays.
        for part in [Part::ChartArea, Part::PlotArea] {
            assert!(!chart.deletes_part(part));
            assert!(!chart.delete_part(part));
        }
        assert!(chart.delete_part(Part::Title));
        assert!(chart.title.is_none() && chart.auto_title_deleted);
        assert!(chart.delete_part(Part::Legend));
        assert_eq!(chart.legend, None);
        assert!(!chart.delete_part(Part::Legend), "it has none any more");
        assert!(chart.delete_part(Part::AxisTitle(1)));
        assert!(chart.value_axis.title.is_none());
        let grid = Part::Gridlines {
            axis: 1,
            minor: false,
        };
        assert!(chart.delete_part(grid) && !chart.value_axis.gridlines);
        assert!(chart.delete_part(Part::Axis(0)) && chart.category_axis.deleted);
        // One label, then all of a series', the other series keeping its own.
        let label = Part::DataLabel {
            series: 1,
            point: 2,
        };
        assert!(chart.delete_part(label));
        assert_eq!(
            chart.plots[0].series[1]
                .detail
                .labels
                .as_ref()
                .unwrap()
                .hidden,
            [2]
        );
        assert!(chart.delete_part(Part::DataLabels(0)));
        assert!(chart.plots[0].series[0].labels().is_none());
        assert!(chart.plots[0].series[1].labels().is_some());
        // The equation, then the line.
        let equation = Part::TrendlineLabel { series: 0, n: 0 };
        assert!(chart.delete_part(equation));
        assert!(!chart.plots[0].series[0].detail.trendlines[0].equation);
        assert!(chart.delete_part(Part::Trendline { series: 0, n: 0 }));
        assert!(chart.plots[0].series[0].trendlines().is_empty());
        assert_eq!(chart.plots[0].series[1].trendlines().len(), 1);
        // A series by its index, whatever its place.
        assert!(chart.delete_part(Part::Series(1)));
        assert_eq!(chart.all_series().map(|s| s.index).collect::<Vec<_>>(), [0]);
    }

    #[test]
    fn asking_for_the_parts_leaves_the_marks_as_they_are() {
        let chart = chart(columns());
        let data = book().chart_data(S, &chart);
        let before = crate::chart::layout(&chart, &data, (480., 288.), &measure);
        let _ = parts(&chart, &data, (480., 288.), &measure);
        let after = crate::chart::layout(&chart, &data, (480., 288.), &measure);
        assert_eq!(before, after);
        // And nothing is kept once it has answered.
        assert!(!noting());
    }

    #[test]
    fn an_entry_deleted_from_the_legend_stays_that_of_its_series() {
        let entries = |chart: &Chart| -> Vec<u32> {
            let (parts, _) = laid(chart);
            (0..9)
                .filter(|n| parts.bounds(Part::LegendEntry(*n)).is_some())
                .collect()
        };
        let mut chart = chart(columns());
        chart.legend = Some(LegendPos::Right);
        for s in &mut chart.plots[0].series {
            s.set_trendlines(vec![Trendline::default()]);
        }
        // Two series, then their trendlines.
        assert_eq!(entries(&chart), [0, 1, 2, 3]);
        assert!(chart.delete_part(Part::LegendEntry(1)));
        assert!(!chart.delete_part(Part::LegendEntry(1)), "it went");
        assert!(chart.delete_part(Part::LegendEntry(3)));
        assert_eq!(chart.legend_hidden, [1, 3]);
        assert_eq!(entries(&chart), [0, 2]);
        assert_eq!(chart.all_series().count(), 2);
        // A series added comes before the trendlines, as measured in Excel.
        let mut more = chart.clone();
        more.add_series();
        assert_eq!(more.legend_hidden, [1, 4]);
        // Without the first series those of the second are 0 and 1, and
        // without its trendline there is one left.
        let mut less = chart.clone();
        assert!(less.delete_part(Part::Series(0)));
        assert_eq!(less.legend_hidden, [0, 1]);
        assert!(entries(&less).is_empty());
        assert!(chart.delete_part(Part::Trendline { series: 0, n: 0 }));
        assert_eq!(chart.legend_hidden, [1, 2]);
        // A legend that is taken away and put back has them all.
        assert!(chart.delete_part(Part::Legend));
        assert!(chart.legend_hidden.is_empty());
    }

    #[test]
    fn deleting_a_point_takes_its_series() {
        let mut chart = chart(columns());
        let point = Part::Point {
            series: 0,
            point: 1,
        };
        assert!(chart.delete_part(point));
        assert_eq!(chart.all_series().map(|s| s.index).collect::<Vec<_>>(), [1]);
    }
}
