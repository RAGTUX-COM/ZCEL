//! The kinds of chart Excel 2016 brought: waterfall, funnel, histogram,
//! Pareto, box and whisker, treemap and sunburst. Excel draws them another
//! way than the kinds before them, with margins, a legend and a title of
//! their own places, and works out itself what they show of the data: the
//! bins of a histogram, the quartiles of a box, the rectangles of a
//! treemap.
//!
//! Where everything lies was measured on pictures Excel 365 for Windows
//! exported of the charts `tools/oracle/windows/make-chart-ex.ps1` makes.

use std::collections::HashMap;

use super::look::{self, Lettering, Stroke, Surface};
use super::{
    Align, AxisOptions, Chart, ChartData, LabelPos, LegendPos, Mark, Plot, PlotKind, Series,
    SeriesData, TickMark, axis_label, axis_scale, minor_steps, nice_step, steps, steps_up, thin,
};
use crate::format_general;

/// One of the kinds, with what is its own.
#[derive(Debug, Clone, PartialEq)]
pub enum Extended {
    /// Bars that each start where the one before ended.
    Waterfall {
        /// The points that are totals, drawn from zero.
        totals: Vec<u32>,
        /// Lines join each bar to the next.
        connectors: bool,
    },
    /// Bars about a middle, the first at the top.
    Funnel,
    /// How many of the values fall in each bin, or with `pareto` those
    /// from the most to the fewest under a line of their running share.
    Histogram { bins: Bins, pareto: bool },
    /// The quartiles of the values in each category, and how far the
    /// others reach.
    BoxWhisker(BoxOptions),
    /// Rectangles in rectangles, each as large as its value.
    Treemap { parents: ParentLabels },
    /// Rings round a middle, each value's share of its circle.
    Sunburst,
}

/// How a histogram sorts its values into bins.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Bins {
    /// By their categories, the values of one added up, rather than by
    /// size (Pareto charts).
    pub by_category: bool,
    /// How wide a bin is; automatic without either.
    pub width: Option<f64>,
    /// Or how many there are.
    pub count: Option<u32>,
    /// All the values up to this are in one bin.
    pub underflow: Option<f64>,
    /// All the values above this are in one bin.
    pub overflow: Option<f64>,
    /// A bin has the value it starts at rather than the one it ends at.
    pub closed_left: bool,
}

/// What a box and whisker chart shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoxOptions {
    /// The median counts to both halves when the quartiles are found.
    pub inclusive: bool,
    /// A line joins the means of a series.
    pub mean_line: bool,
    pub mean_marker: bool,
    /// The points between the whiskers' ends are marked.
    pub inner_points: bool,
    pub outliers: bool,
}

impl Default for BoxOptions {
    /// As Excel makes one.
    fn default() -> Self {
        Self {
            inclusive: false,
            mean_line: false,
            mean_marker: true,
            inner_points: false,
            outliers: true,
        }
    }
}

/// Where a treemap names the groups its rectangles are in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ParentLabels {
    None,
    /// In a band of their own above the group.
    Banner,
    /// In the group's corner.
    #[default]
    Overlapping,
}

impl Extended {
    /// How far apart its bars are, in widths of a bar.
    pub fn gap(&self) -> f32 {
        match self {
            Self::Waterfall { .. } => 0.5,
            Self::Funnel => 0.06,
            Self::BoxWhisker(_) => 1.,
            _ => 0.,
        }
    }

    /// Whether it has a value axis.
    pub fn has_value_axis(&self) -> bool {
        matches!(
            self,
            Self::Waterfall { .. } | Self::Histogram { .. } | Self::BoxWhisker(_)
        )
    }

    /// Whether it has a category axis.
    pub fn has_category_axis(&self) -> bool {
        self.has_value_axis() || *self == Self::Funnel
    }

    /// Whether its categories are levels, one in another.
    pub fn is_hierarchy(&self) -> bool {
        matches!(self, Self::Treemap { .. } | Self::Sunburst)
    }

    /// The numbered style Excel makes it in (`cs:chartStyle`), without
    /// whose part beside the chart it does not open the file.
    pub fn style(&self) -> u32 {
        match self {
            Self::Waterfall { .. } => 395,
            Self::Funnel => 419,
            Self::Histogram { .. } => 366,
            Self::BoxWhisker(_) => 406,
            Self::Treemap { .. } => 410,
            Self::Sunburst => 381,
        }
    }
}

/// The options of the plot of an extended chart.
pub(super) fn of(chart: &Chart) -> Option<&Extended> {
    match &chart.plots.first()?.kind {
        PlotKind::Extended(kind) => Some(kind),
        _ => None,
    }
}

type Measure<'a> = &'a dyn Fn(&str, f32, bool) -> f32;

/// The margin round what the chart shows.
const EDGE: f32 = 7.7;
/// The room between an axis' labels and what is beside them.
const GAP: f32 = 7.7;
/// The room a row takes: of the legend, of the category labels, of the
/// title of the category axis, and one more row of labels.
const LEGEND_ROOM: f32 = 38.;
const FOOT: f32 = 22.6;
const FOOT_TITLE: f32 = 23.;
const SECOND_ROW: f32 = 25.;
/// The room the title of a value axis takes beside its labels.
const SIDE_TITLE: f32 = 18.;
/// A legend's key, from its start to the name, and the room between
/// entries.
const KEY: f32 = 9.;
const TO_NAME: f32 = 14.6;
const APART: f32 = 11.;
/// The room Excel leaves between the rectangles of a treemap and the
/// pieces of a sunburst.
const PARTED: f32 = 1.72;
const PARTED_RING: f32 = 1.9;
/// Text on a colour, and on a light one.
const ON_COLOR: u32 = 0xFFFFFF;
const ON_LIGHT: u32 = 0x262626;

/// Lays out the title, the legend and the plot of an extended chart.
pub(super) fn layout(
    chart: &Chart,
    data: &ChartData,
    (w, h): (f32, f32),
    measure: Measure<'_>,
    marks: &mut Vec<Mark>,
) {
    let (Some(kind), Some(plot)) = (of(chart), chart.plots.first()) else {
        return;
    };
    let empty = Vec::new();
    let series = data.plots.first().unwrap_or(&empty);
    let look = chart.look();
    let mut area = (EDGE, EDGE, w - 9., h - EDGE);
    if let Some(title) = &data.title {
        let middle = 6.7 + look.title.size * 0.68;
        marks.push(centered(&look.title, w / 2., middle, title));
        if !chart.title_overlay {
            area.1 = 11. + look.title.size * 1.34;
        }
    }
    let tree = if kind.is_hierarchy() {
        series.first().map(tree).unwrap_or_default()
    } else {
        Vec::new()
    };
    legend(
        chart,
        plot,
        kind,
        series,
        &tree,
        (w, h),
        &mut area,
        measure,
        marks,
    );
    if area.2 - area.0 < 16. || area.3 - area.1 < 16. {
        return;
    }
    let look = chart.look();
    if let Extended::Treemap { .. } | Extended::Sunburst | Extended::Funnel = kind {
        let ground = look.area.fill.color(0xFFFFFF).unwrap_or(0xFFFFFF);
        let place = (area.0, area.1, area.2 - area.0, area.3 - area.1);
        look::paint_rect(place, &look.plot, ground, marks);
    }
    let (Some(spec), Some(first)) = (plot.series.first(), series.first()) else {
        return;
    };
    match kind {
        Extended::Funnel => funnel(chart, spec, first, area, measure, marks),
        Extended::Treemap { parents } => {
            let right = w - 8.8;
            let place = (area.0, area.1 - 0.4, right.min(area.2 + 0.2), area.3);
            treemap(chart, spec, first, &tree, *parents, place, measure, marks);
        }
        Extended::Sunburst => sunburst(chart, spec, first, &tree, area, measure, marks),
        _ => upright(chart, data, kind, plot, series, area, measure, marks),
    }
}

/// `text` with its middle at (`x`, `middle`).
fn centered(text: &Lettering, x: f32, middle: f32, what: &str) -> Mark {
    text.mark(x, middle - text.line() / 2., what, Align::Center)
}

/// Where a value axis of these kinds starts and ends, and its step. One
/// with values on both sides of zero counts the room it leaves beyond
/// them once in choosing the step, where the other charts' count it at
/// each end, and has a step more at most.
fn value_scale(lo: f64, hi: f64, axis: &AxisOptions, most: u32) -> (f64, f64, f64) {
    let plain = axis_scale(lo, hi, axis, 0.05, most);
    let set = axis.min.or(axis.max).or(axis.major_unit).is_some();
    if set || lo >= 0. || hi <= 0. {
        return plain;
    }
    let finer = AxisOptions {
        major_unit: Some(nice_step((hi - lo) * 1.05 / f64::from(most.max(1)))),
        ..axis.clone()
    };
    let finer = axis_scale(lo, hi, &finer, 0.05, most);
    match (finer.1 - finer.0) / finer.2 <= f64::from(most) + 1.5 {
        true => finer,
        false => plain,
    }
}

/// How a point, or a series, is painted: `automatic` when the file gives
/// it no colour.
fn body(chart: &Chart, series: &Series, point: Option<u32>, automatic: u32) -> Surface {
    let own = point.and_then(|p| {
        let fills = &series.point_fills;
        Some((p, fills.iter().find(|(i, _)| *i == p)?.1))
    });
    let (of, color) = match own {
        Some((p, color)) => (Some(p), color),
        None => (None, series.fill.unwrap_or(automatic)),
    };
    chart
        .look()
        .series
        .iter()
        .find(|l| l.index == series.index && l.point == of && l.color == Some(color))
        .map_or_else(|| Surface::solid(color), |l| l.body.clone())
}

/// The colour of the `n`th thing of `count` told apart by colour.
fn tone(chart: &Chart, n: usize, count: usize) -> u32 {
    chart
        .automatic_point_tone(n as u32, count as u32)
        .rgb(&chart.accents)
}

/// The names of a waterfall's three kinds of bar.
const STEPS: [&str; 3] = ["Increase", "Decrease", "Total"];

#[allow(clippy::too_many_arguments)]
fn legend(
    chart: &Chart,
    plot: &Plot,
    kind: &Extended,
    series: &[SeriesData],
    tree: &[Branch],
    (w, h): (f32, f32),
    area: &mut (f32, f32, f32, f32),
    measure: Measure<'_>,
    marks: &mut Vec<Mark>,
) {
    let Some(pos) = chart.legend else { return };
    let Some(spec) = plot.series.first() else {
        return;
    };
    let entries: Vec<(String, Surface)> = match kind {
        Extended::Waterfall { .. } => STEPS
            .iter()
            .enumerate()
            .map(|(n, name)| {
                (
                    (*name).to_owned(),
                    body(chart, spec, None, tone(chart, n, 3)),
                )
            })
            .collect(),
        Extended::Treemap { .. } | Extended::Sunburst => tree
            .iter()
            .enumerate()
            .map(|(n, b)| {
                let color = tone(chart, n, tree.len());
                (b.name.clone(), body(chart, spec, Some(b.point), color))
            })
            .collect(),
        _ => plot
            .series
            .iter()
            .zip(series)
            .enumerate()
            .map(|(n, (s, d))| {
                (
                    d.name.clone(),
                    body(chart, s, None, series_tone(chart, kind, s, n)),
                )
            })
            .collect(),
    };
    if entries.is_empty() {
        return;
    }
    let text = chart.look().legend;
    let ground = chart.look().area.fill.color(0xFFFFFF).unwrap_or(0xFFFFFF);
    let widths: Vec<f32> = entries
        .iter()
        .map(|(name, _)| TO_NAME + text.width(name, measure))
        .collect();
    let mut places: Vec<(f32, f32)> = Vec::new();
    match pos {
        LegendPos::Left | LegendPos::Right => {
            let pitch = text.size * 2.;
            let widest = widths.iter().copied().fold(0., f32::max).min(w * 0.4);
            let shown = (((area.3 - area.1) / pitch) as usize).clamp(1, entries.len());
            let top = (area.1 + area.3) / 2. - shown as f32 * pitch / 2.;
            let x = if pos == LegendPos::Right {
                area.2 -= widest + 25.;
                w - 14.8 - widest
            } else {
                area.0 += widest + 30.;
                18.7
            };
            places.extend((0..shown).map(|n| (x, top + pitch * (n as f32 + 0.5))));
        }
        LegendPos::Top | LegendPos::Bottom => {
            // As many on a line as there is room for.
            let mut lines: Vec<(usize, f32)> = Vec::new();
            for width in &widths {
                match lines.last_mut() {
                    Some((count, wide)) if *wide + APART + width <= w - 4. * EDGE => {
                        *count += 1;
                        *wide += APART + width;
                    }
                    _ => lines.push((1, *width)),
                }
            }
            let pitch = text.size * 1.6;
            lines.truncate((h * 0.4 / pitch).max(1.) as usize);
            let room = LEGEND_ROOM + pitch * (lines.len() - 1) as f32;
            let first = if pos == LegendPos::Top {
                area.1 += room;
                area.1 - room + 16.
            } else {
                area.3 -= room;
                area.3 + room - 15.3 - pitch * (lines.len() - 1) as f32
            };
            let mut n = 0;
            for (row, (count, wide)) in lines.iter().enumerate() {
                let mut x = (w - wide) / 2.;
                for width in &widths[n..n + count] {
                    places.push((x, first + pitch * row as f32));
                    x += width + APART;
                }
                n += count;
            }
        }
    }
    for ((name, paint), (x, middle)) in entries.iter().zip(places) {
        look::paint_rect(
            (x, middle - KEY / 2., KEY, KEY),
            &paint.flat(ground),
            ground,
            marks,
        );
        let y = middle - text.line() / 2.;
        marks.push(text.mark(x + TO_NAME, y, name, Align::Start));
    }
}

/// The automatic colour of series `n`, the first of a Pareto chart being
/// one of two with its line.
fn series_tone(chart: &Chart, kind: &Extended, series: &Series, n: usize) -> u32 {
    match kind {
        Extended::Histogram { pareto: true, .. } => tone(chart, n, 2),
        _ => chart.automatic_color(series.index),
    }
}

/// The middle of what each data label says: its parts, in Excel's order.
fn label_text(series: &Series, data: &SeriesData, category: &str, value: f64) -> Option<String> {
    let labels = series.labels()?;
    let mut parts: Vec<String> = Vec::new();
    if labels.series {
        parts.push(data.name.clone());
    }
    if labels.category {
        parts.push(category.to_owned());
    }
    if labels.value {
        let own = labels.format.as_deref().map(crate::NumberFormat::new);
        parts.push(match own.as_ref().or(data.format.as_ref()) {
            Some(f) if !f.is_general() => f.format(value),
            _ => format_general(value),
        });
    }
    Some(parts.join(labels.separator.as_deref().unwrap_or(", ")))
}

/// The text of the labels of a series.
fn label_look(chart: &Chart, series: &Series, default: u32) -> Lettering {
    let look = chart.look();
    look.series
        .iter()
        .find(|l| l.index == series.index && l.point.is_none())
        .and_then(|l| Some(l.labels.as_ref()?.0))
        .unwrap_or(Lettering {
            color: default,
            ..look.label
        })
}

/// The colour of text on a chart, which its labels have.
const TEXT: u32 = 0x595959;

// ---- Kinds with a value axis ---------------------------------------------

/// A bin, or one category of a Pareto chart, with how high it stands.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Bin {
    pub(super) name: String,
    pub(super) value: f64,
}

/// The bins of a histogram over `data`, as Excel makes them.
pub(super) fn binned(data: &SeriesData, options: &Bins, pareto: bool) -> Vec<Bin> {
    let mut out: Vec<Bin> = Vec::new();
    if options.by_category {
        // Sorted by the outermost level where there are several.
        let names = data.levels.first().unwrap_or(&data.categories);
        let mut places: HashMap<String, usize> = HashMap::new();
        for (n, value) in data.values.iter().enumerate() {
            // A gap has its name in the row like any other.
            let value = &value.unwrap_or(0.);
            if pareto && *value < 0. {
                continue;
            }
            let name = names.get(n).cloned().unwrap_or_default();
            match places.get(&name) {
                Some(&at) => out[at].value += value,
                None => {
                    places.insert(name.clone(), out.len());
                    out.push(Bin {
                        name,
                        value: *value,
                    });
                }
            }
        }
    } else {
        let mut values: Vec<f64> = data.values.iter().copied().flatten().collect();
        values.retain(|v| v.is_finite());
        out = bins(&values, options);
    }
    if pareto {
        out.sort_by(|a, b| b.value.total_cmp(&a.value));
    }
    out
}

/// The most bins that are drawn.
const MOST_BINS: usize = 1000;

fn bins(values: &[f64], options: &Bins) -> Vec<Bin> {
    if values.is_empty() {
        return Vec::new();
    }
    let least = values.iter().copied().fold(f64::INFINITY, f64::min);
    let most = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let from = options.underflow.unwrap_or(least);
    let to = options.overflow.unwrap_or(most).max(from);
    let ends = usize::from(options.underflow.is_some()) + usize::from(options.overflow.is_some());
    let set = options.width.filter(|w| *w > 0. && w.is_finite());
    let (width, count) = match (set, options.count.filter(|c| *c > 0)) {
        (Some(width), _) => (width, None),
        (None, Some(count)) => {
            // The ends are among those asked for.
            let count = (count as usize).saturating_sub(ends).clamp(1, MOST_BINS);
            ((to - from) / count as f64, Some(count))
        }
        (None, None) => (automatic_width(values), None),
    };
    // Clear of the dust that dividing leaves.
    let count = count.unwrap_or_else(|| {
        let bins = ((to - from) / width - 1e-9).ceil();
        if bins.is_finite() {
            (bins as usize).clamp(1, MOST_BINS)
        } else {
            1
        }
    });
    let edge = |n: usize| from + width * n as f64;
    let tidy = |v: f64| format_general((v * 1e10).round() / 1e10);
    let mut inner = vec![0usize; count];
    let (mut under, mut over) = (0usize, 0usize);
    for &v in values {
        let below = match options.closed_left {
            true => v < from,
            false => v <= from,
        };
        let above = match options.closed_left {
            true => v >= to,
            false => v > to,
        };
        if options.underflow.is_some() && below {
            under += 1;
        } else if options.overflow.is_some() && above {
            over += 1;
        } else {
            let at = if width > 0. { (v - from) / width } else { 0. };
            let n = match options.closed_left {
                true => (at + 1e-9).floor(),
                false => (at - 1e-9).ceil() - 1.,
            };
            inner[(n.max(0.) as usize).min(count - 1)] += 1;
        }
    }
    let mut out = Vec::new();
    if let Some(end) = options.underflow {
        let sign = if options.closed_left { "<" } else { "≤" };
        out.push(Bin {
            name: format!("{sign} {}", tidy(end)),
            value: under as f64,
        });
    }
    for (n, held) in inner.iter().enumerate() {
        // The first has the value it starts at, or the last the one it
        // ends at, unless a bin beyond it does.
        let open = if options.closed_left || (n == 0 && options.underflow.is_none()) {
            '['
        } else {
            '('
        };
        let close = if !options.closed_left || (n + 1 == count && options.overflow.is_none()) {
            ']'
        } else {
            ')'
        };
        out.push(Bin {
            name: format!("{open}{}, {}{close}", tidy(edge(n)), tidy(edge(n + 1))),
            value: *held as f64,
        });
    }
    if let Some(end) = options.overflow {
        let sign = if options.closed_left { "≥" } else { ">" };
        out.push(Bin {
            name: format!("{sign} {}", tidy(end)),
            value: over as f64,
        });
    }
    out
}

/// Scott's rule, to two digits, as Excel has it.
fn automatic_width(values: &[f64]) -> f64 {
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let spread = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>();
    let deviation = (spread / (n - 1.).max(1.)).sqrt();
    let width = 3.5 * deviation / n.cbrt();
    if width <= 0. || !width.is_finite() {
        return 1.;
    }
    let unit = 10f64.powf(width.log10().floor() - 1.);
    (width / unit).round() * unit
}

/// What one box shows.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Quartiles {
    /// The first quartile, the median and the third.
    pub(super) box_: [f64; 3],
    pub(super) whiskers: (f64, f64),
    pub(super) mean: f64,
    pub(super) inner: Vec<f64>,
    pub(super) outliers: Vec<f64>,
}

/// The box of `values`: `None` for none.
pub(super) fn quartiles(values: &[f64], inclusive: bool) -> Option<Quartiles> {
    let mut sorted: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    sorted.sort_by(f64::total_cmp);
    let (first, last) = (*sorted.first()?, *sorted.last()?);
    let n = sorted.len() as f64;
    let at = |share: f64| {
        let place = match inclusive {
            true => share * (n - 1.),
            false => (share * (n + 1.) - 1.).clamp(0., n - 1.),
        };
        let below = place.floor() as usize;
        let above = (below + 1).min(sorted.len() - 1);
        sorted[below] + (sorted[above] - sorted[below]) * place.fract()
    };
    let box_ = [at(0.25), at(0.5), at(0.75)];
    let reach = (box_[2] - box_[0]) * 1.5;
    let within = |v: &f64| *v >= box_[0] - reach && *v <= box_[2] + reach;
    let inside: Vec<f64> = sorted.iter().copied().filter(within).collect();
    let whiskers = (
        inside.first().copied().unwrap_or(first).min(box_[0]),
        inside.last().copied().unwrap_or(last).max(box_[2]),
    );
    Some(Quartiles {
        box_,
        whiskers,
        mean: sorted.iter().sum::<f64>() / n,
        inner: inside
            .into_iter()
            .filter(|v| *v > whiskers.0 && *v < whiskers.1)
            .collect(),
        outliers: sorted.iter().copied().filter(|v| !within(v)).collect(),
    })
}

/// A bar of a waterfall: where it starts and ends, and which of
/// [`STEPS`] it is.
pub(super) fn falls(values: &[Option<f64>], totals: &[u32]) -> Vec<(f64, f64, usize)> {
    let mut at = 0.;
    values
        .iter()
        .enumerate()
        .map(|(n, v)| {
            let v = v.unwrap_or(0.);
            let total = totals.contains(&(n as u32));
            let from = if total { 0. } else { at };
            at = from + v;
            let step = if total { 2 } else { usize::from(v < 0.) };
            (from, at, step)
        })
        .collect()
}

/// `text` cut short to `room`, with dots after it.
fn shortened(text: &str, room: f32, look: &Lettering, measure: Measure<'_>) -> String {
    if room <= 0. {
        return String::new();
    }
    if look.width(text, measure) <= room {
        return text.to_owned();
    }
    let mut kept: String = text.to_owned();
    while kept.pop().is_some() {
        let short = format!("{}...", kept.trim_end());
        if look.width(&short, measure) <= room {
            return short;
        }
    }
    String::new()
}

/// What stands over the categories of a chart with a value axis.
enum Columns {
    Falls(Vec<(f64, f64, usize)>),
    Bins(Vec<Bin>),
    /// By series, then by category.
    Boxes(Vec<Vec<Option<Quartiles>>>),
}

#[allow(clippy::too_many_arguments)]
fn upright(
    chart: &Chart,
    data: &ChartData,
    kind: &Extended,
    plot: &Plot,
    series: &[SeriesData],
    (mut l, t, mut r, mut b): (f32, f32, f32, f32),
    measure: Measure<'_>,
    marks: &mut Vec<Mark>,
) {
    let first = &series[0];
    let mut names: Vec<String>;
    let columns = match kind {
        Extended::Waterfall { totals, .. } => {
            names = (0..first.values.len())
                .map(|n| {
                    first
                        .categories
                        .get(n)
                        .cloned()
                        .unwrap_or_else(|| (n + 1).to_string())
                })
                .collect();
            Columns::Falls(falls(&first.values, totals))
        }
        Extended::Histogram { bins, pareto } => {
            let bins = binned(first, bins, *pareto);
            names = bins.iter().map(|b| b.name.clone()).collect();
            Columns::Bins(bins)
        }
        Extended::BoxWhisker(options) => {
            // The values of a category are wherever its name is, in the
            // order the names are first seen.
            names = Vec::new();
            let mut places: HashMap<&str, usize> = HashMap::new();
            for name in series.iter().flat_map(|s| &s.categories) {
                places.entry(name).or_insert_with(|| {
                    names.push(name.clone());
                    names.len() - 1
                });
            }
            if names.is_empty() {
                names.push("1".to_owned());
            }
            let of = |s: &SeriesData| {
                let mut values: Vec<Vec<f64>> = vec![Vec::new(); names.len()];
                for (n, v) in s.values.iter().enumerate() {
                    let Some(v) = *v else { continue };
                    match s.categories.get(n).and_then(|c| places.get(c.as_str())) {
                        Some(&at) => values[at].push(v),
                        // One without a name is in them all.
                        None => values.iter_mut().for_each(|of| of.push(v)),
                    }
                }
                let boxed = values.iter().map(|v| quartiles(v, options.inclusive));
                boxed.collect()
            };
            Columns::Boxes(series.iter().map(of).collect())
        }
        _ => return,
    };
    if names.is_empty() {
        return;
    }
    let pareto = matches!(kind, Extended::Histogram { pareto: true, .. });
    // What the value axis covers.
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut widen = |v: f64| (lo, hi) = (lo.min(v), hi.max(v));
    match &columns {
        Columns::Falls(falls) => falls.iter().for_each(|f| {
            widen(f.0);
            widen(f.1);
        }),
        Columns::Bins(bins) => bins.iter().for_each(|b| widen(b.value)),
        Columns::Boxes(boxes) => boxes.iter().flatten().flatten().for_each(|q| {
            widen(q.whiskers.0);
            widen(q.whiskers.1);
            q.outliers.iter().for_each(|v| widen(*v));
        }),
    }
    let looks = &chart.look().axes;
    let ground = chart.ground();
    let title = |n: usize| super::axis_title(chart, data, n);
    let (category, value) = (&chart.category_axis, &chart.value_axis);
    let far = pareto && !chart.secondary_value_axis.deleted;
    let top = t + 6.8;
    let foot_title = title(0);
    if foot_title.is_some() {
        b -= FOOT_TITLE;
    }
    let side_title = title(1);
    if let Some(title) = &side_title {
        let look = &looks[1].title;
        // Drawn once the plot's height is known.
        l += SIDE_TITLE;
        let foot = if category.deleted { b } else { b - FOOT };
        marks.push(look.turned(l - SIDE_TITLE + 8.3, (top + foot) / 2., title, -90.));
    }
    let far_title = title(2).filter(|_| pareto);
    if let Some(title) = &far_title {
        let look = &looks[2].title;
        let foot = if category.deleted { b } else { b - FOOT };
        marks.push(look.turned(r - 7., (top + foot) / 2., title, -90.));
        r -= SIDE_TITLE;
    }
    let format = data.value_format.clone().filter(|_| {
        !matches!(columns, Columns::Bins(_))
            || matches!(
                kind,
                Extended::Histogram {
                    bins: Bins {
                        by_category: true,
                        ..
                    },
                    ..
                }
            )
    });
    let percent = AxisOptions {
        min: chart.secondary_value_axis.min.or(Some(0.)),
        max: chart.secondary_value_axis.max.or(Some(1.)),
        ..chart.secondary_value_axis.clone()
    };
    // The labels beside the plot, and what is left for it; a second row of
    // category labels where the first has no room for them.
    let mut rows = 1;
    let scale = |b: f32| value_scale(lo, hi, value, steps_up(b - top));
    let share = |b: f32| axis_scale(0., 1., &percent, 0., steps_up(b - top));
    let labels = |b: f32| -> Vec<String> {
        let scale = scale(b);
        steps(scale)
            .into_iter()
            .map(|v| axis_label(value, format.as_ref(), scale.2, v))
            .collect()
    };
    let shares = |b: f32| -> Vec<String> {
        steps(share(b))
            .into_iter()
            .map(|v| match &percent.format {
                Some(f) => crate::NumberFormat::new(f).format(v),
                None => format!("{}%", (v * 100.).round()),
            })
            .collect()
    };
    let foot = |rows: usize| match category.deleted {
        true => 0.,
        false => FOOT + SECOND_ROW * (rows - 1) as f32,
    };
    let sides = |b: f32| {
        let left = match value.deleted {
            true => l,
            false => {
                l + looks[1].text.widest(&labels(b), measure) + GAP + if pareto { 8.6 } else { 0. }
            }
        };
        let right = match far {
            true => r - looks[2].text.widest(&shares(b), measure) - 15.,
            false => r,
        };
        (left, right)
    };
    let text = &looks[0].text;
    let (left, right) = sides(b - foot(1));
    let band = (right - left) / names.len() as f32;
    if !category.deleted && names.iter().any(|n| text.width(n, measure) > band - 2.) {
        rows = 2;
    }
    b -= foot(rows);
    let (left, right) = sides(b);
    (l, r) = (left, right);
    if r - l < 8. || b - top < 8. {
        return;
    }
    let (labels, shares) = (labels(b), shares(b));
    let (scale, share) = (scale(b), share(b));
    let band = (r - l) / names.len() as f32;
    let outside = chart.look().area.fill.color(0xFFFFFF).unwrap_or(0xFFFFFF);
    look::paint_rect((l, top, r - l, b - top), &chart.look().plot, outside, marks);
    let up = |(from, to, _): (f64, f64, f64), v: f64, reversed: bool| {
        let share = ((v - from) / (to - from)).clamp(0., 1.) as f32;
        if reversed {
            top + (b - top) * share
        } else {
            b - (b - top) * share
        }
    };
    let y = |v: f64| up(scale, v, value.reversed);
    let rule = |points: [(f32, f32); 2], line: &Stroke, marks: &mut Vec<Mark>| {
        look::stroke(&points, line, ground, marks);
    };
    if value.minor_gridlines {
        for v in minor_steps(scale) {
            rule([(l, y(v)), (r, y(v))], &looks[1].minor_gridlines, marks);
        }
    }
    for (v, label) in steps(scale).into_iter().zip(&labels) {
        if value.gridlines {
            rule([(l, y(v)), (r, y(v))], &looks[1].gridlines, marks);
        }
        if !value.deleted {
            let text = &looks[1].text;
            let x = l - GAP - if pareto { 1.2 } else { 0. };
            marks.push(text.mark(x, y(v) - text.line() / 2., label, Align::End));
        }
    }
    if far {
        let text = &looks[2].text;
        for (v, label) in steps(share).into_iter().zip(&shares) {
            let at = up(share, v, percent.reversed);
            if percent.gridlines {
                rule([(l, at), (r, at)], &looks[2].gridlines, marks);
            }
            marks.push(text.mark(r + 8.6, at - text.line() / 2., label, Align::Start));
        }
    }
    if category.gridlines {
        for n in 0..=names.len() {
            let x = l + band * n as f32;
            rule([(x, top), (x, b)], &looks[0].gridlines, marks);
        }
    }
    let middle = |n: usize| {
        let n = if category.reversed {
            names.len() - 1 - n
        } else {
            n
        };
        l + band * (n as f32 + 0.5)
    };
    let wide = band / (1. + category.gap.unwrap_or(kind.gap()).max(0.));
    let base = y(0f64.clamp(scale.0.min(scale.1), scale.1.max(scale.0)));
    match &columns {
        Columns::Falls(falls) => {
            let (spec, totals_join) = (
                &plot.series[0],
                matches!(
                    kind,
                    Extended::Waterfall {
                        connectors: true,
                        ..
                    }
                ),
            );
            let label = label_look(chart, spec, TEXT);
            if totals_join {
                // Over the points without a value, which have no bar.
                let there: Vec<usize> = (0..falls.len())
                    .filter(|n| first.values[*n].is_some())
                    .collect();
                for ends in there.windows(2) {
                    let (before, n) = (ends[0], ends[1]);
                    let (from, to) = (middle(before), middle(n));
                    let side = if to > from { wide / 2. } else { -wide / 2. };
                    // To where a total ends, whatever it adds up to.
                    let end = if falls[n].2 == 2 {
                        falls[n].1
                    } else {
                        falls[n].0
                    };
                    let line = Stroke::new(0xD9D9D9, 1.);
                    let points = [(from + side, y(falls[before].1)), (to - side, y(end))];
                    rule(points, &line, marks);
                }
            }
            for (n, (from, to, step)) in falls.iter().enumerate() {
                let Some(value) = first.values[n] else {
                    continue;
                };
                let (a, z) = (y(*from), y(*to));
                let paint = body(chart, spec, Some(n as u32), tone(chart, *step, 3));
                let x = middle(n);
                let place = (x - wide / 2., a.min(z), wide, (a - z).abs());
                look::paint_rect(place, &paint, ground, marks);
                if let Some(said) = label_text(spec, first, &names[n], value) {
                    let at = if value < 0. {
                        a.max(z) + 8.
                    } else {
                        a.min(z) - 7.3
                    };
                    marks.push(centered(&label, x, at, &said));
                }
            }
        }
        Columns::Bins(bins) => {
            let spec = &plot.series[0];
            let said_at = spec.labels().and_then(|l| l.position);
            let inside = matches!(
                said_at,
                Some(LabelPos::InsideEnd | LabelPos::InsideBase | LabelPos::Center)
            );
            let label = label_look(chart, spec, if inside { ON_COLOR } else { TEXT });
            let color = series_tone(chart, kind, spec, 0);
            for (n, bin) in bins.iter().enumerate() {
                let (x, z) = (middle(n), y(bin.value));
                let paint = body(chart, spec, Some(n as u32), color);
                let place = (x - wide / 2., z.min(base), wide, (z - base).abs());
                look::paint_rect(place, &paint, ground, marks);
                // Bars that touch are parted by a thin line.
                if n > 0 && wide > 4. {
                    let line = Stroke::new(outside, 0.7);
                    let before = y(bins[n - 1].value);
                    let edge = x - (middle(n) - middle(n - 1)) / 2.;
                    rule([(edge, z.max(before)), (edge, base)], &line, marks);
                }
                if let Some(said) = label_text(spec, first, &bin.name, bin.value) {
                    let at = match said_at {
                        Some(LabelPos::InsideEnd) => z + 8.,
                        Some(LabelPos::InsideBase) => base - 8.,
                        Some(LabelPos::Center) => (z + base) / 2.,
                        _ => z - 7.3,
                    };
                    marks.push(centered(&label, x, at, &said));
                }
            }
            if pareto {
                let whole: f64 = bins.iter().map(|b| b.value).sum();
                let mut sum = 0.;
                let points: Vec<(f32, f32)> = bins
                    .iter()
                    .enumerate()
                    .map(|(n, bin)| {
                        sum += bin.value;
                        let part = if whole > 0. { sum / whole } else { 0. };
                        (middle(n), up(share, part, percent.reversed))
                    })
                    .collect();
                if points.len() > 1 {
                    marks.push(Mark::Line {
                        points,
                        color: tone(chart, 1, 2),
                        width: 3.,
                    });
                }
            }
        }
        Columns::Boxes(boxes) => {
            let Extended::BoxWhisker(options) = kind else {
                return;
            };
            let slot = wide / boxes.len() as f32;
            let wide = if boxes.len() > 1 { slot * 0.935 } else { slot };
            let place =
                |s: usize, n: usize| middle(n) + slot * (s as f32 + 0.5 - boxes.len() as f32 / 2.);
            for (s, row) in boxes.iter().enumerate() {
                let spec = &plot.series[s];
                let paint = body(chart, spec, None, chart.automatic_color(spec.index));
                let color = paint.fill.color(ground).unwrap_or(ground);
                let edge = paint.line.unwrap_or(Stroke::new(darker(color), 1.));
                let boxed = Surface {
                    line: Some(edge),
                    ..paint.clone()
                };
                let label = label_look(chart, spec, TEXT);
                if options.mean_line {
                    let means: Vec<(f32, f32)> = row
                        .iter()
                        .enumerate()
                        .filter_map(|(n, q)| Some((place(s, n), y(q.as_ref()?.mean))))
                        .collect();
                    if means.len() > 1 {
                        marks.push(Mark::Line {
                            points: means,
                            color: edge.shade.over(ground),
                            width: 1.,
                        });
                    }
                }
                for (n, q) in row.iter().enumerate() {
                    let Some(q) = q else { continue };
                    let x = place(s, n);
                    let half = wide / 2.;
                    let cap = wide * 0.15;
                    let [low, median, high] = q.box_.map(&y);
                    for (from, to) in [(high, y(q.whiskers.1)), (low, y(q.whiskers.0))] {
                        if (from - to).abs() > 0.1 {
                            rule([(x, from), (x, to)], &edge, marks);
                            rule([(x - cap, to), (x + cap, to)], &edge, marks);
                        }
                    }
                    let inside = (x - half, low.min(high), wide, (low - high).abs());
                    look::paint_rect(inside, &boxed, ground, marks);
                    rule([(x - half, median), (x + half, median)], &edge, marks);
                    let dot = |v: f64, fill: u32, marks: &mut Vec<Mark>| {
                        let ring = super::circle((x, y(v)), 2.6);
                        marks.push(Mark::Polygon {
                            points: ring,
                            fill: edge.shade.over(ground),
                        });
                        marks.push(Mark::Polygon {
                            points: super::circle((x, y(v)), 1.7),
                            fill,
                        });
                    };
                    if options.inner_points {
                        q.inner.iter().for_each(|v| dot(*v, color, marks));
                    }
                    if options.outliers {
                        q.outliers.iter().for_each(|v| dot(*v, color, marks));
                    }
                    if options.mean_marker {
                        let (at, arm) = (y(q.mean), 3.6);
                        rule([(x - arm, at - arm), (x + arm, at + arm)], &edge, marks);
                        rule([(x - arm, at + arm), (x + arm, at - arm)], &edge, marks);
                    }
                    if spec.labels().is_some() {
                        let mut said = |v: f64, x: f32| {
                            if let Some(text) = label_text(spec, &series[s], &names[n], v) {
                                let top = y(v) - label.line() / 2.;
                                marks.push(label.mark(x, top, &text, Align::Start));
                            }
                        };
                        q.box_.iter().for_each(|v| said(*v, x + half));
                        said(q.whiskers.0, x + cap);
                        said(q.whiskers.1, x + cap);
                        if options.mean_marker {
                            said(q.mean, x + 4.5);
                        }
                        if options.outliers {
                            q.outliers.iter().for_each(|v| said(*v, x + 2.));
                        }
                    }
                }
            }
        }
    }
    // The axes over the bars that stand on them.
    if !category.deleted {
        if let Some(line) = &looks[0].line {
            rule([(l, b), (r, b)], line, marks);
        }
        for (n, name) in names.iter().enumerate() {
            let row = if rows == 2 { 1 - n % 2 } else { 0 };
            let room = band * rows as f32 - 4.;
            let at = b + 16.3 + SECOND_ROW * row as f32;
            let name = shortened(name, room, text, measure);
            if !name.is_empty() {
                marks.push(centered(text, middle(n), at, &name));
            }
        }
    }
    let pale = Stroke::new(0xD9D9D9, 1.);
    // How far an axis' tick marks reach out of the plot, from and to.
    let ticks = |axis: &AxisOptions| match axis.ticks {
        None | Some(TickMark::None) => None,
        Some(TickMark::Inside) => Some((-super::TICK, 0.)),
        Some(TickMark::Outside) => Some((0., super::TICK)),
        Some(TickMark::Cross) => Some((-super::TICK, super::TICK)),
    };
    if !value.deleted {
        let line = looks[1].line.unwrap_or(pale);
        rule([(l, top), (l, b)], &line, marks);
        if let Some((from, to)) = ticks(value) {
            for v in steps(scale) {
                rule([(l - from, y(v)), (l - to, y(v))], &line, marks);
            }
        }
    }
    if far {
        let line = looks[2].line.unwrap_or(pale);
        rule([(r, top), (r, b)], &line, marks);
        if let Some((from, to)) = ticks(&percent) {
            for v in steps(share) {
                let at = up(share, v, percent.reversed);
                rule([(r + from, at), (r + to, at)], &line, marks);
            }
        }
    }
    if let Some((from, to)) = ticks(category).filter(|_| !category.deleted) {
        let line = looks[0].line.unwrap_or(pale);
        for n in 0..=names.len() {
            let x = l + band * n as f32;
            rule([(x, b + from), (x, b + to)], &line, marks);
        }
    }
    if let Some(title) = foot_title {
        let below = b + foot(rows) + FOOT_TITLE - 7.;
        marks.push(centered(&looks[0].title, (l + r) / 2., below, &title));
    }
}

/// The colour of the lines of a box: three quarters as light.
fn darker(rgb: u32) -> u32 {
    super::palette::changed_by(rgb, &[super::palette::Change::LumMod(0.75)])
}

// ---- Funnel --------------------------------------------------------------

fn funnel(
    chart: &Chart,
    spec: &Series,
    data: &SeriesData,
    (mut l, t, r, b): (f32, f32, f32, f32),
    measure: Measure<'_>,
    marks: &mut Vec<Mark>,
) {
    let axis = &chart.category_axis;
    let look = &chart.look().axes[0];
    let count = data.values.len();
    if count == 0 {
        return;
    }
    let names: Vec<String> = (0..count)
        .map(|n| {
            data.categories
                .get(n)
                .cloned()
                .unwrap_or_else(|| (n + 1).to_string())
        })
        .collect();
    if let Some(title) = &axis.title {
        let title = title.input();
        marks.push(look.title.turned(l + 8.3, (t + b) / 2., &title, -90.));
        l += SIDE_TITLE;
    }
    if !axis.deleted {
        l += look.text.widest(&names, measure).min((r - l) * 0.4) + GAP;
    }
    let ground = chart.ground();
    let most = data.values.iter().flatten().copied().fold(0., f64::max);
    let band = (b - t) / count as f32;
    let high = band / (1. + axis.gap.unwrap_or(Extended::Funnel.gap()).max(0.));
    let label = label_look(chart, spec, ON_COLOR);
    for (n, value) in data.values.iter().enumerate() {
        let n_down = if axis.reversed { count - 1 - n } else { n };
        let middle = t + band * (n_down as f32 + 0.5);
        if !axis.deleted {
            let top = middle - look.text.line() / 2.;
            marks.push(look.text.mark(l - GAP, top, &names[n], Align::End));
        }
        let Some(value) = value else { continue };
        let share = if most > 0. {
            (value / most).max(0.) as f32
        } else {
            0.
        };
        let wide = (r - l) * share;
        let paint = body(
            chart,
            spec,
            Some(n as u32),
            chart.automatic_color(spec.index),
        );
        let place = ((l + r - wide) / 2., middle - high / 2., wide, high);
        look::paint_rect(place, &paint, ground, marks);
        // What has no bar has no label.
        if share > 0.
            && let Some(said) = label_text(spec, data, &names[n], *value)
        {
            marks.push(centered(&label, (l + r) / 2., middle, &said));
        }
    }
    if !axis.deleted {
        let line = look.line.unwrap_or(Stroke::new(0xD9D9D9, 1.));
        look::stroke(&[(l, t), (l, b)], &line, ground, marks);
    }
}

// ---- Hierarchies ---------------------------------------------------------

/// A name of a hierarchy, with what is in it.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Branch {
    pub(super) name: String,
    pub(super) value: f64,
    /// Its place among all the names, each before those in it: how a file
    /// counts the points that have colours of their own.
    pub(super) point: u32,
    pub(super) children: Vec<Branch>,
}

/// The hierarchy `data` makes: names that follow one another alike are
/// one, a blank goes on with the name above it, and a row whose deeper
/// levels are blank ends there. What is not above zero has a name and no
/// room. A row without a value is taken for the heading of those after it
/// that are in the same group, as Excel takes it.
pub(super) fn tree(data: &SeriesData) -> Vec<Branch> {
    fn insert(into: &mut Vec<Branch>, path: &[String], value: f64) {
        let Some((name, rest)) = path.split_first() else {
            return;
        };
        let goes_on = into
            .last()
            .is_some_and(|b| name.is_empty() || (b.name == *name && !rest.is_empty()));
        if !goes_on {
            into.push(Branch {
                name: name.clone(),
                ..Branch::default()
            });
        }
        let Some(branch) = into.last_mut() else {
            return;
        };
        branch.value += value;
        insert(&mut branch.children, rest, value);
    }
    fn number(branches: &mut [Branch], next: &mut u32) {
        for b in branches {
            b.point = *next;
            *next += 1;
            number(&mut b.children, next);
        }
    }
    let flat;
    let levels = if data.levels.is_empty() {
        flat = [data.categories.clone()];
        &flat[..]
    } else {
        &data.levels[..]
    };
    let mut out = Vec::new();
    // The path of the last row that had no value.
    let mut heading: Vec<String> = Vec::new();
    for (row, value) in data.values.iter().enumerate() {
        let size = value.filter(|v| *v > 0. && v.is_finite()).unwrap_or(0.);
        let mut path: Vec<String> = levels
            .iter()
            .map(|l| l.get(row).cloned().unwrap_or_default())
            .collect();
        while path.len() > 1 && path.last().is_some_and(String::is_empty) {
            path.pop();
        }
        let blank = path.iter().all(String::is_empty);
        if value.is_none() {
            // A row with nothing in it is none.
            if blank {
                continue;
            }
            heading.clone_from(&path);
        } else if let Some(name) = heading.last() {
            let group = heading.len() - 1;
            if path.len() == heading.len() && path[..group] == heading[..group] {
                path.insert(group, name.clone());
            } else {
                heading.clear();
            }
        }
        insert(&mut out, &path, size);
    }
    number(&mut out, &mut 0);
    out
}

/// How many levels `branches` have.
fn depth(branches: &[Branch]) -> usize {
    branches
        .iter()
        .map(|b| 1 + depth(&b.children))
        .max()
        .unwrap_or(0)
}

/// Where each branch is among `branches`, by its number.
fn places(branches: &[Branch]) -> HashMap<u32, usize> {
    let numbered = branches.iter().enumerate();
    numbered.map(|(n, b)| (b.point, n)).collect()
}

/// The branches from the largest to the smallest, but for those that take
/// no room.
fn by_size(branches: &[Branch]) -> Vec<&Branch> {
    let mut out: Vec<&Branch> = branches.iter().filter(|b| b.value > 0.).collect();
    out.sort_by(|a, b| b.value.total_cmp(&a.value));
    out
}

/// The same as a sunburst has them, where of branches alike in size the
/// last comes first.
fn around(branches: &[Branch]) -> Vec<&Branch> {
    let mut out: Vec<&Branch> = branches.iter().rev().filter(|b| b.value > 0.).collect();
    out.sort_by(|a, b| b.value.total_cmp(&a.value));
    out
}

type Box4 = (f32, f32, f32, f32);

/// Where rectangles as large as `values`, from the largest down, lie in
/// `area` (x, y, width, height): in columns where it is wider than high,
/// else in rows, each taking the next value as long as that makes the
/// one furthest from square no further from it.
pub(super) fn squares(values: &[f64], area: Box4) -> Vec<Box4> {
    let (mut x, mut y, mut w, mut h) = area;
    let mut out = Vec::with_capacity(values.len());
    let mut rest = values;
    while !rest.is_empty() {
        let whole: f64 = rest.iter().sum();
        let across = w >= h;
        let (long, short) = if across { (w, h) } else { (h, w) };
        // The run of the first `n`: how thick it is, and how far from
        // square the worst of them.
        let run = |n: usize| {
            let sum: f64 = rest[..n].iter().sum();
            let thick = long * (sum / whole) as f32;
            let worst = rest[..n]
                .iter()
                .map(|v| {
                    let side = short * (v / sum) as f32;
                    let (wide, high) = if across { (thick, side) } else { (side, thick) };
                    (wide / high - 1.).abs()
                })
                .fold(0., f32::max);
            (thick, sum, worst)
        };
        let mut n = 1;
        let mut held = run(1);
        while n < rest.len() {
            let next = run(n + 1);
            if next.2 > held.2 {
                break;
            }
            held = next;
            n += 1;
        }
        let (thick, sum, _) = held;
        let mut at = 0.;
        for v in &rest[..n] {
            let side = short * (v / sum) as f32;
            out.push(if across {
                (x, y + at, thick, side)
            } else {
                (x + at, y, side, thick)
            });
            at += side;
        }
        if across {
            x += thick;
            w -= thick;
        } else {
            y += thick;
            h -= thick;
        }
        rest = &rest[n..];
    }
    out
}

/// The height of a treemap's banner, and its colour.
const BANNER: f32 = 24.5;
const BANNER_FILL: u32 = 0xA6A6A6;

/// `text` broken wherever it has to be to fit `room`.
fn wrapped(text: &str, room: f32, look: &Lettering, measure: Measure<'_>) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_inclusive(' ') {
        let held = lines.last().cloned().unwrap_or_default();
        if look.width(format!("{held}{word}").trim_end(), measure) <= room {
            lines.last_mut().expect("there is one").push_str(word);
            continue;
        }
        if !held.is_empty() {
            lines.push(String::new());
        }
        for c in word.chars() {
            let line = lines.last_mut().expect("there is one");
            line.push(c);
            if line.chars().count() > 1 && look.width(line.trim_end(), measure) > room {
                line.pop();
                lines.push(c.to_string());
            }
        }
    }
    lines.iter().map(|l| l.trim_end().to_owned()).collect()
}

#[allow(clippy::too_many_arguments)]
fn treemap(
    chart: &Chart,
    spec: &Series,
    data: &SeriesData,
    tree: &[Branch],
    parents: ParentLabels,
    (l, t, r, b): (f32, f32, f32, f32),
    measure: Measure<'_>,
    marks: &mut Vec<Mark>,
) {
    let ground = chart.ground();
    let label = label_look(chart, spec, ON_COLOR);
    let shown = spec.labels().is_some();
    let deep = depth(tree) > 1;
    let cell = |(x, y, w, h): Box4| {
        let in_ = PARTED / 2.;
        (x + in_, y + in_, (w - PARTED).max(0.), (h - PARTED).max(0.))
    };
    struct Leaves<'a> {
        chart: &'a Chart,
        spec: &'a Series,
        data: &'a SeriesData,
        label: Lettering,
        ground: u32,
        measure: Measure<'a>,
    }
    fn lay(
        on: &Leaves<'_>,
        branch: &Branch,
        paint: &Surface,
        area: Box4,
        cell: &dyn Fn(Box4) -> Box4,
        marks: &mut Vec<Mark>,
    ) {
        let own = |b: &Branch| on.spec.point_fills.iter().any(|(i, _)| *i == b.point);
        let paint = &match own(branch) {
            true => body(on.chart, on.spec, Some(branch.point), 0),
            false => paint.clone(),
        };
        if !branch.children.is_empty() {
            let inside = by_size(&branch.children);
            let values: Vec<f64> = inside.iter().map(|b| b.value).collect();
            for (b, area) in inside.into_iter().zip(squares(&values, area)) {
                lay(on, b, paint, area, cell, marks);
            }
            return;
        }
        let (x, y, w, h) = cell(area);
        look::paint_rect((x, y, w, h), paint, on.ground, marks);
        let Some(said) = label_text(on.spec, on.data, &branch.name, branch.value) else {
            return;
        };
        let line = on.label.size * 1.22;
        if w < 12. || h < line + 2. {
            return;
        }
        let lines = wrapped(&said, w - 8., &on.label, on.measure);
        if h < line * lines.len() as f32 + 2. {
            return;
        }
        for (n, text) in lines.iter().enumerate() {
            let middle = y + h - 11.6 - line * (lines.len() - 1 - n) as f32;
            marks.push(
                on.label
                    .mark(x + 4., middle - on.label.line() / 2., text, Align::Start),
            );
        }
    }
    let on = Leaves {
        chart,
        spec,
        data,
        label,
        ground,
        measure,
    };
    let sorted = by_size(tree);
    let places = places(tree);
    let values: Vec<f64> = sorted.iter().map(|b| b.value).collect();
    for (branch, area) in sorted.iter().zip(squares(&values, (l, t, r - l, b - t))) {
        let n = places.get(&branch.point).copied().unwrap_or(0);
        let paint = body(chart, spec, Some(branch.point), tone(chart, n, tree.len()));
        let mut inside = area;
        let named = deep && shown && !branch.children.is_empty();
        if deep && parents == ParentLabels::Banner && !branch.children.is_empty() {
            let band = BANNER.min(area.3);
            inside = (area.0, area.1 + band, area.2, area.3 - band);
            let strip = cell((area.0, area.1, area.2, band));
            look::paint_rect(strip, &body(chart, spec, None, BANNER_FILL), ground, marks);
        }
        if inside.3 > 1. {
            lay(&on, branch, &paint, inside, &cell, marks);
        }
        if named && parents != ParentLabels::None {
            let (x, y, w, h) = cell(area);
            let name = shortened(&branch.name, w - 8., &label, measure);
            if h > label.line() && !name.is_empty() {
                let middle = y + 11.9;
                marks.push(label.mark(x + 4., middle - label.line() / 2., &name, Align::Start));
            }
        }
    }
}

fn light(rgb: u32) -> bool {
    let channel = |shift: u32| (rgb >> shift) & 0xff;
    channel(16) * 299 + channel(8) * 587 + channel(0) * 114 > 180_000
}

/// The piece of a ring from `from` to `to`, in turns clockwise from the
/// top, short of its sides by half of what parts it from the next.
fn arc(
    (cx, cy): (f32, f32),
    (inner, outer): (f32, f32),
    (from, to): (f32, f32),
) -> Vec<(f32, f32)> {
    let turn = std::f32::consts::TAU;
    let whole = to - from >= 0.9999;
    let side = |radius: f32| match whole || radius <= 0. {
        true => 0.,
        false => (PARTED_RING / 2. / radius / turn).min((to - from) / 2.),
    };
    let along = |radius: f32, back: bool| {
        let (from, to) = (from + side(radius), to - side(radius));
        let n = (((to - from) * 180.).ceil() as usize).max(1);
        (0..=n)
            .map(|i| {
                let share = i as f32 / n as f32;
                let share = if back { 1. - share } else { share };
                let (sin, cos) = ((from + (to - from) * share) * turn).sin_cos();
                (cx + radius * sin, cy - radius * cos)
            })
            .collect::<Vec<_>>()
    };
    let mut points = along(outer, false);
    points.extend(along(inner, true));
    points
}

fn sunburst(
    chart: &Chart,
    spec: &Series,
    data: &SeriesData,
    tree: &[Branch],
    (l, t, r, b): (f32, f32, f32, f32),
    measure: Measure<'_>,
    marks: &mut Vec<Mark>,
) {
    let whole: f64 = tree.iter().map(|b| b.value).sum();
    if whole <= 0. {
        return;
    }
    let ground = chart.ground();
    let middle = ((l + r) / 2., (t + b) / 2.);
    let radius = (r - l).min(b - t) / 2.;
    let thick = radius / (depth(tree) + 1) as f32;
    // Each with its level, where it starts and its group's paint.
    let places = places(tree);
    let mut queue: Vec<(&Branch, usize, f32, Surface)> = Vec::new();
    let mut at = 0.;
    for branch in around(tree) {
        let n = places.get(&branch.point).copied().unwrap_or(0);
        let paint = body(chart, spec, Some(branch.point), tone(chart, n, tree.len()));
        queue.push((branch, 0, at, paint));
        at += (branch.value / whole) as f32;
    }
    let mut labels = Vec::new();
    let mut last = vec![None; depth(tree)];
    while let Some((branch, level, from, paint)) = queue.pop() {
        let to = from + (branch.value / whole) as f32;
        let (inner, outer) = (thick * (level + 1) as f32, thick * (level + 2) as f32);
        // Those too thin to tell apart are drawn as one, with all in them.
        let ends = (f64::from(from), f64::from(to));
        let Some((from, to)) = thin::slice(&mut last[level], ends, outer) else {
            continue;
        };
        let (from, to) = (from as f32, to as f32);
        let paint = match spec.point_fills.iter().any(|(i, _)| *i == branch.point) {
            true => body(chart, spec, Some(branch.point), 0),
            false => paint,
        };
        let rings = (inner + PARTED_RING / 2., outer - PARTED_RING / 2.);
        let fill = paint.fill.color(ground);
        if let Some(fill) = fill {
            marks.push(Mark::Polygon {
                points: arc(middle, rings, (from, to)),
                fill,
            });
        }
        let along = (from + to) / 2.;
        let between = (inner + outer) / 2.;
        let look = label_look(
            chart,
            spec,
            if fill.is_some_and(light) {
                ON_LIGHT
            } else {
                ON_COLOR
            },
        );
        if let Some(said) = label_text(spec, data, &branch.name, branch.value)
            && (to - from) * std::f32::consts::TAU * between >= look.size * 1.5
            && look.width(&said, measure) <= thick - 4.
        {
            let (sin, cos) = (along * std::f32::consts::TAU).sin_cos();
            let (x, y) = (middle.0 + between * sin, middle.1 - between * cos);
            // Along the radius, whichever way is not upside down.
            let angle = along * 360. - if along < 0.5 { 90. } else { 270. };
            labels.push(look.turned(x, y, &said, angle));
        }
        let mut at = from;
        for child in around(&branch.children) {
            queue.push((child, level + 1, at, paint.clone()));
            at += (child.value / whole) as f32;
        }
    }
    marks.extend(labels);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(values: &[f64]) -> SeriesData {
        SeriesData {
            values: values.iter().map(|v| Some(*v)).collect(),
            ..SeriesData::default()
        }
    }

    fn named(bins: &[Bin]) -> Vec<(&str, f64)> {
        bins.iter().map(|b| (b.name.as_str(), b.value)).collect()
    }

    const SCORES: [f64; 20] = [
        12., 15., 18., 21., 22., 24., 25., 27., 28., 29., 31., 33., 34., 36., 38., 41., 44., 47.,
        52., 60.,
    ];

    #[test]
    fn automatic_bins_are_excels() {
        // As Excel draws the sheets of `make-chart-ex.ps1`.
        let auto = Bins::default();
        let bins = binned(&numbers(&SCORES), &auto, false);
        assert_eq!(
            named(&bins),
            [("[12, 28]", 9.), ("(28, 44]", 8.), ("(44, 60]", 3.)]
        );
        let small = [
            0.12, 0.5, 0.33, 0.71, 0.48, 0.92, 0.41, 0.55, 0.62, 0.37, 0.44,
        ];
        let bins = binned(&numbers(&small), &auto, false);
        assert_eq!(
            named(&bins),
            [
                ("[0.12, 0.45]", 5.),
                ("(0.45, 0.78]", 5.),
                ("(0.78, 1.11]", 1.)
            ]
        );
    }

    #[test]
    fn bins_have_the_width_the_count_and_the_ends_asked_for() {
        let of = |bins: Bins| binned(&numbers(&SCORES), &bins, false);
        let wide = of(Bins {
            width: Some(7.5),
            ..Bins::default()
        });
        assert_eq!(wide.len(), 7);
        assert_eq!(named(&wide)[0], ("[12, 19.5]", 3.));
        let counted = of(Bins {
            count: Some(6),
            ..Bins::default()
        });
        assert_eq!(counted.len(), 6);
        assert_eq!(counted[5].name, "(52, 60]");
        let ends = of(Bins {
            width: Some(10.),
            underflow: Some(20.),
            overflow: Some(50.),
            ..Bins::default()
        });
        assert_eq!(
            named(&ends),
            [
                ("≤ 20", 3.),
                ("(20, 30]", 7.),
                ("(30, 40]", 5.),
                ("(40, 50]", 3.),
                ("> 50", 2.)
            ]
        );
        let left = of(Bins {
            width: Some(16.),
            closed_left: true,
            ..Bins::default()
        });
        assert_eq!(
            named(&left),
            [("[12, 28)", 8.), ("[28, 44)", 8.), ("[44, 60]", 4.)]
        );
    }

    #[test]
    fn bins_of_odd_numbers_end() {
        for values in [&[][..], &[5.][..], &[5., 5.][..], &[-1e308, 1e308][..]] {
            for width in [None, Some(0.), Some(-1.), Some(1e-300), Some(f64::NAN)] {
                let bins = Bins {
                    width,
                    count: Some(u32::MAX),
                    ..Bins::default()
                };
                assert!(binned(&numbers(values), &bins, true).len() <= MOST_BINS);
            }
        }
    }

    #[test]
    fn an_axis_across_zero_steps_as_excels() {
        // Read off waterfalls Excel drew of just these ends.
        for (lo, hi, scale) in [
            (-50., 140., (-60., 160., 20.)),
            (-10., 181., (-50., 200., 50.)),
            (-95., 90., (-120., 100., 20.)),
            (-30., 61., (-40., 70., 10.)),
            (-1., 188., (-20., 200., 20.)),
            (-46., 46., (-60., 60., 20.)),
            (-60., 125., (-80., 140., 20.)),
            (-3., 18., (-5., 20., 5.)),
            (-1., 95., (-20., 100., 20.)),
            (0., 180., (0., 200., 20.)),
        ] {
            assert_eq!(value_scale(lo, hi, &AxisOptions::default(), 10), scale);
        }
    }

    #[test]
    fn a_paretos_words_are_summed_and_run_down() {
        let data = SeriesData {
            categories: ["Late", "Wrong", "Late", "Lost"].map(str::to_owned).into(),
            ..numbers(&[12., 30., 25., 8.])
        };
        let bins = Bins {
            by_category: true,
            ..Bins::default()
        };
        assert_eq!(
            named(&binned(&data, &bins, true)),
            [("Late", 37.), ("Wrong", 30.), ("Lost", 8.)]
        );
    }

    #[test]
    fn quartiles_leave_the_median_out_or_in() {
        let values = [3., 4., 4., 5., 7., 8., 10., 12., 13., 30.];
        let out = quartiles(&values, false).unwrap();
        assert_eq!(out.box_, [4., 7.5, 12.25]);
        assert_eq!(out.whiskers, (3., 13.));
        assert_eq!(out.outliers, [30.]);
        let within = quartiles(&values, true).unwrap();
        assert_eq!(within.box_, [4.25, 7.5, 11.5]);
        assert!(quartiles(&[], false).is_none());
        assert_eq!(quartiles(&[2.], false).unwrap().box_, [2.; 3]);
    }

    #[test]
    fn totals_start_from_nothing() {
        let steps = falls(&[100., 40., -30., 90.].map(Some), &[3]);
        assert_eq!(
            steps,
            [
                (0., 100., 0),
                (100., 140., 0),
                (140., 110., 1),
                (0., 90., 2)
            ]
        );
    }

    #[test]
    fn a_tree_goes_on_over_blanks_and_gives_no_room_to_what_is_not_above_zero() {
        let level = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect();
        let data = SeriesData {
            levels: vec![
                level(&["Europe", "", "Asia", "Europe", "Asia"]),
                level(&["Paris", "Lyon", "", "Madrid", "Tokyo"]),
            ],
            ..numbers(&[40., 18., 5., 25., -3.])
        };
        let made = tree(&data);
        let shape = |tree: &[Branch]| -> Vec<(String, f64, u32, usize)> {
            tree.iter()
                .map(|b| (b.name.clone(), b.value, b.point, b.children.len()))
                .collect()
        };
        assert_eq!(
            shape(&made),
            [
                ("Europe".to_owned(), 58., 0, 2),
                ("Asia".to_owned(), 5., 3, 0),
                ("Europe".to_owned(), 25., 4, 1),
                // It is in the legend, without room of its own.
                ("Asia".to_owned(), 0., 6, 1)
            ]
        );
        assert_eq!(by_size(&made).len(), 3);
        assert_eq!(depth(&made), 2);
        // The rows after one without a value are in it, up to the next.
        let mut data = SeriesData {
            categories: level(&["n1", "n2", "n3", "n4", "n5"]),
            ..numbers(&[10., 0., 5., 0., 7.])
        };
        data.values[1] = None;
        data.values[3] = None;
        assert_eq!(
            shape(&tree(&data)),
            [
                ("n1".to_owned(), 10., 0, 0),
                ("n2".to_owned(), 5., 1, 1),
                ("n4".to_owned(), 7., 3, 1)
            ]
        );
        // Alike in size, a treemap has them in order and a sunburst not.
        let alike = |n: u32| Branch {
            value: 5.,
            point: n,
            ..Branch::default()
        };
        let alike = [alike(0), alike(1)];
        assert_eq!(by_size(&alike)[0].point, 0);
        assert_eq!(around(&alike)[0].point, 1);
    }

    #[test]
    fn squares_fill_their_area() {
        let area = (10., 20., 300., 200.);
        let values = [60., 44., 31., 22., 17., 13., 9., 6., 4., 2.];
        let whole: f64 = values.iter().sum();
        let laid = squares(&values, area);
        assert_eq!(laid.len(), values.len());
        for ((x, y, w, h), v) in laid.iter().zip(values) {
            assert!((w * h - 60000. * (v / whole) as f32).abs() < 1.);
            assert!(*x >= 9.9 && *y >= 19.9 && x + w <= 310.1 && y + h <= 220.1);
        }
    }
}
