//! What a chart draws over its series: error bars, trendlines and data
//! labels, placed as Excel 365 places them.

use super::{
    Align, Chart, ChartData, DataLabels, DataTable, ErrorBars, GRID, Grouping, LABEL_SIZE, LINE,
    LabelPos, Mark, Plot, PlotKind, SeriesData, Span, TEXT, TrendKind, Trendline, error_extents,
    fit, fit::Fit, series_color,
};
use crate::{NumberFormat, format_general};

/// The colour of data label text: Excel's text at 75%.
const LABEL_TEXT: u32 = 0x404040;
/// Error bars are drawn in Excel's text colour at 65%.
const ERROR_BAR: u32 = 0x595959;
/// Data labels and trendline labels are 9pt, as Excel's.
const SIZE: f32 = 12.;

/// The plot area of a chart with axes, and where values fall in it.
pub(super) struct Frame {
    pub horizontal: bool,
    pub scatter: bool,
    pub l: f32,
    pub r: f32,
    pub top: f32,
    pub b: f32,
    /// Each value axis, primary then secondary: where it starts and ends,
    /// and whether it runs the other way.
    pub values: [(f64, f64, bool); 2],
    /// A scatter chart's x axis: where it starts and ends.
    pub x_scale: Option<(f64, f64)>,
    pub count: usize,
    pub category_reversed: bool,
}

impl Frame {
    /// The width of a category along its axis.
    pub fn band(&self) -> f32 {
        let length = if self.horizontal {
            self.b - self.top
        } else {
            self.r - self.l
        };
        length / self.count.max(1) as f32
    }

    /// Where the bar of a series (by its place among `count`) in a category
    /// starts along the category axis, and how wide it is: the bars of a
    /// category run the way the categories do.
    pub fn bars(
        &self,
        count: usize,
        gap: f32,
        overlap: f32,
    ) -> impl Fn(usize, usize) -> (f32, f32) {
        let step = 1. - overlap.clamp(-1., 1.);
        let bars = 1. + (count.max(1) - 1) as f32 * step;
        let width = self.band() / (bars + gap.max(0.));
        let inset = (self.band() - width * bars) / 2.;
        let starts: Vec<f32> = (0..self.count).map(|i| self.band_start(i)).collect();
        let reversed = self.category_reversed;
        move |i, n| {
            let slot = if reversed { count - 1 - n } else { n };
            (starts[i] + inset + width * step * slot as f32, width)
        }
    }

    /// Where `v` falls along value axis `group`.
    pub fn value_at(&self, group: usize, v: f64) -> f32 {
        let (v0, v1, reversed) = self.values[group];
        let mut share = ((v - v0) / (v1 - v0)) as f32;
        if reversed {
            share = 1. - share;
        }
        if self.horizontal {
            self.l + share * (self.r - self.l)
        } else {
            self.b - share * (self.b - self.top)
        }
    }

    /// `v` held to value axis `group`.
    pub fn clamp(&self, group: usize, v: f64) -> f64 {
        let (v0, v1, _) = self.values[group];
        v.clamp(v0.min(v1), v0.max(v1))
    }

    fn in_range(&self, group: usize, v: f64) -> bool {
        let (v0, v1, _) = self.values[group];
        let slack = (v1 - v0).abs() * 1e-9;
        v >= v0.min(v1) - slack && v <= v0.max(v1) + slack
    }

    /// Where category `i` (from 0) starts along its axis. Bars run top to
    /// bottom from the last category, as Excel draws them.
    pub fn band_start(&self, i: usize) -> f32 {
        let i = if self.category_reversed {
            self.count - 1 - i
        } else {
            i
        };
        let start = if self.horizontal { self.top } else { self.l };
        start + self.band() * i as f32
    }

    /// The middle of category `x`, counting from 1, and between two.
    pub fn category_at(&self, x: f64) -> f32 {
        let mut i = x - 1.;
        if self.category_reversed {
            i = (self.count as f64 - 1.) - i;
        }
        let start = if self.horizontal { self.top } else { self.l };
        start + self.band() * (i as f32 + 0.5)
    }

    /// Where `x` falls along a scatter chart's x axis.
    pub fn x_at(&self, x: f64) -> f32 {
        let (x0, x1) = self.x_scale.unwrap_or((0., 1.));
        self.l + ((x - x0) / (x1 - x0)) as f32 * (self.r - self.l)
    }

    fn x_in_range(&self, x: f64) -> bool {
        self.x_scale.is_none_or(|(x0, x1)| {
            let slack = (x1 - x0).abs() * 1e-9;
            x >= x0 - slack && x <= x1 + slack
        })
    }

    /// A point by its place along the category (or x) axis, counting
    /// categories from 1, and its value on axis `group`.
    fn point(&self, group: usize, x: f64, v: f64) -> (f32, f32) {
        let along = if self.scatter {
            self.x_at(x)
        } else {
            self.category_at(x)
        };
        let across = self.value_at(group, v);
        if self.horizontal {
            (across, along)
        } else {
            (along, across)
        }
    }
}

/// Where a point of a series was drawn, for its label and error bars.
pub(super) enum Anchor {
    /// A bar from `base` to `end` along the value axis, centred on
    /// `across`, all in pixels.
    Bar { base: f32, end: f32, across: f32 },
    /// A point; an area's is labelled at its middle (`centred`).
    Point { x: f32, y: f32, centred: bool },
}

pub(super) struct Placed {
    pub plot: usize,
    pub series: usize,
    pub point: usize,
    pub anchor: Anchor,
}

/// A trendline fitted to a series, and the x it runs over.
pub(super) struct TrendDraw {
    pub plot: usize,
    pub series: usize,
    /// Which of the series' trendlines.
    pub trend: usize,
    pub fit: Fit,
    pub from: f64,
    pub to: f64,
}

impl TrendDraw {
    /// Points along the trendline, `(x, value)`.
    pub fn samples(&self) -> Vec<(f64, f64)> {
        match self.fit.kind {
            TrendKind::MovingAverage(_) => self.fit.points.clone(),
            TrendKind::Linear => [self.from, self.to]
                .into_iter()
                .filter_map(|x| Some((x, self.fit.at(x)?)))
                .collect(),
            _ => {
                let steps = 64;
                (0..=steps)
                    .filter_map(|i| {
                        let x = self.from + (self.to - self.from) * f64::from(i) / f64::from(steps);
                        Some((x, self.fit.at(x)?))
                    })
                    .collect()
            }
        }
    }
}

/// The points of series `d`: x (the category's number from 1, or the x
/// value of a scatter point) and value.
fn points(d: &SeriesData, scatter: bool) -> Vec<(f64, f64)> {
    d.values
        .iter()
        .enumerate()
        .filter_map(|(i, y)| {
            let x = match d.xs.get(i) {
                Some(x) if scatter => (*x)?,
                _ => (i + 1) as f64,
            };
            Some((x, (*y)?))
        })
        .collect()
}

/// The trendlines of each series that has them and can draw them: not on
/// a stacked plot, which Excel does not allow either.
pub(super) fn trend_fits(chart: &Chart, data: &ChartData, scatter: bool) -> Vec<TrendDraw> {
    let mut out = Vec::new();
    for (p, (plot, series)) in chart.plots.iter().zip(&data.plots).enumerate() {
        if plot.kind.grouping() != Grouping::Standard || matches!(plot.kind, PlotKind::Pie { .. }) {
            continue;
        }
        for (s, (spec, d)) in plot.series.iter().zip(series).enumerate() {
            let shown = spec.extras.trendlines as usize;
            if shown == 0 || spec.detail.trendlines.is_empty() {
                continue;
            }
            let points = points(d, scatter);
            let (lo, hi) = points
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                    (lo.min(p.0), hi.max(p.0))
                });
            for (k, trend) in spec.detail.trendlines.iter().take(shown).enumerate() {
                let Some(fit) = fit(trend, &points) else {
                    continue;
                };
                out.push(TrendDraw {
                    plot: p,
                    series: s,
                    trend: k,
                    fit,
                    from: lo - trend.backward.max(0.),
                    to: hi + trend.forward.max(0.),
                });
            }
        }
    }
    out
}

/// Error bars as drawn: for each point, where the bar stands (its value,
/// or its x for bars along x) and the two ends.
pub(super) struct ErrorDraw {
    pub plot: usize,
    pub series: usize,
    /// Which of the series' error bars.
    pub bars: usize,
    pub along_x: bool,
    pub points: Vec<(usize, f64, f64, f64)>,
}

/// The error bars of each series, where they reach. A stacked bar's
/// stand on its top; percent-stacked plots and pies have none drawn.
pub(super) fn error_ends(
    chart: &Chart,
    data: &ChartData,
    spans: &[Vec<Vec<Span>>],
    scatter: bool,
) -> Vec<ErrorDraw> {
    let mut out = Vec::new();
    for (p, (plot, series)) in chart.plots.iter().zip(&data.plots).enumerate() {
        if plot.kind.grouping() == Grouping::PercentStacked
            || matches!(plot.kind, PlotKind::Pie { .. } | PlotKind::Other(_))
        {
            continue;
        }
        for (s, (spec, d)) in plot.series.iter().zip(series).enumerate() {
            let (mut along_values, mut along_x) = (0, 0);
            for (k, bars) in spec.detail.error_bars.iter().enumerate() {
                let x_bars = bars.along_x && scatter;
                // Those the kind no longer has are not drawn.
                let seen = if x_bars {
                    &mut along_x
                } else {
                    &mut along_values
                };
                *seen += 1;
                let allowed = if x_bars {
                    spec.extras.x_error_bars
                } else {
                    spec.extras.error_bars
                };
                if *seen > allowed {
                    continue;
                }
                let empty = (Vec::new(), Vec::new());
                let custom = d.errors.get(k).unwrap_or(&empty);
                let xs: Vec<Option<f64>> = (0..d.values.len())
                    .map(|i| match d.xs.get(i) {
                        Some(x) => *x,
                        None => Some((i + 1) as f64),
                    })
                    .collect();
                let measured = if x_bars { &xs } else { &d.values };
                let reach = error_extents(&bars.amount, measured, custom);
                let points = reach
                    .iter()
                    .enumerate()
                    .filter_map(|(i, reach)| {
                        let (down, up) = (*reach)?;
                        // A value stands where its bar or point ends.
                        let stands = if x_bars {
                            xs.get(i).copied().flatten()?
                        } else {
                            spans[p][s].get(i).copied().flatten().map(|(_, to)| to)?
                        };
                        let lo = if bars.minus { stands - down } else { stands };
                        let hi = if bars.plus { stands + up } else { stands };
                        Some((i, stands, lo, hi))
                    })
                    .collect();
                out.push(ErrorDraw {
                    plot: p,
                    series: s,
                    bars: k,
                    along_x: x_bars,
                    points,
                });
            }
        }
    }
    out
}

/// A straight line between two points.
fn segment(a: (f32, f32), b: (f32, f32), color: u32, width: f32) -> Mark {
    Mark::Line {
        points: vec![a, b],
        color,
        width,
    }
}

/// Pixels from a width in points.
fn pixels(points: f32) -> f32 {
    points.clamp(0.25, 12.) * 96. / 72.
}

/// The error bars, with their caps.
pub(super) fn draw_error_bars(
    frame: &Frame,
    chart: &Chart,
    errors: &[ErrorDraw],
    placed: &[Placed],
    group_of: &dyn Fn(usize) -> usize,
    marks: &mut Vec<Mark>,
) {
    for e in errors {
        let spec: &ErrorBars = &chart.plots[e.plot].series[e.series].detail.error_bars[e.bars];
        let color = spec.color.unwrap_or(ERROR_BAR);
        let width = spec.width.map_or(1., pixels);
        let group = group_of(e.plot);
        let cap = 3.5;
        for &(i, stands, lo, hi) in &e.points {
            let Some(anchor) = placed
                .iter()
                .find(|a| (a.plot, a.series, a.point) == (e.plot, e.series, i))
                .map(|a| &a.anchor)
            else {
                continue;
            };
            // Where the point is.
            let (ax, ay) = match *anchor {
                Anchor::Bar { across, end, .. } => {
                    if frame.horizontal {
                        (end, across)
                    } else {
                        (across, end)
                    }
                }
                Anchor::Point { x, y, .. } => (x, y),
            };
            // Along x (a scatter's x bars, or bars lying down), or up.
            let sideways = e.along_x || frame.horizontal;
            let at = |v: f64| -> f32 {
                if e.along_x {
                    let (x0, x1) = frame.x_scale.unwrap_or((0., 1.));
                    frame.x_at(v.clamp(x0.min(x1), x0.max(x1)))
                } else {
                    frame.value_at(group, frame.clamp(group, v))
                }
            };
            let place = |along: f32| if sideways { (along, ay) } else { (ax, along) };
            let (from, to) = (at(lo), at(hi));
            if (from - to).abs() < 0.01 {
                continue;
            }
            marks.push(segment(place(from), place(to), color, width));
            if spec.no_end_cap {
                continue;
            }
            for (end, value) in [(from, lo), (to, hi)] {
                if value == stands {
                    continue;
                }
                let (cx, cy) = place(end);
                marks.push(if sideways {
                    segment((cx, cy - cap), (cx, cy + cap), color, width)
                } else {
                    segment((cx - cap, cy), (cx + cap, cy), color, width)
                });
            }
        }
    }
}

/// The fills Excel gives up and down bars with the lines round them, and
/// the colours of high-low lines, and of drop and series lines.
const UP_BAR: (u32, u32) = (0xFFFFFF, 0xD9D9D9);
const DOWN_BAR: (u32, u32) = (0x595959, 0x595959);
const HIGH_LOW_LINE: u32 = 0x404040;
const DROP_LINE: u32 = 0xA6A6A6;

/// A plot's drop lines, high-low lines, up/down bars and series lines.
pub(super) fn draw_plot_lines(
    frame: &Frame,
    group: usize,
    plot: &Plot,
    spans: &[Vec<Span>],
    marks: &mut Vec<Mark>,
) {
    let lines = &plot.lines;
    let line_like = matches!(plot.kind, PlotKind::Line { .. } | PlotKind::Stock);
    let drop = lines.drop && (line_like || matches!(plot.kind, PlotKind::Area { .. }));
    let at = |v: f64| frame.value_at(group, frame.clamp(group, v));
    for i in 0..frame.count {
        let x = frame.band_start(i) + frame.band() / 2.;
        let ends = || spans.iter().filter_map(|s| Some(s.get(i).copied()??.1));
        let high = ends().fold(f64::NEG_INFINITY, f64::max);
        let low = ends().fold(f64::INFINITY, f64::min);
        if !high.is_finite() {
            continue;
        }
        if drop {
            // To the axis, which is where the values cross zero.
            marks.push(segment((x, at(high)), (x, at(0.)), DROP_LINE, 1.));
        }
        if line_like && lines.high_low && high > low {
            marks.push(segment((x, at(high)), (x, at(low)), HIGH_LOW_LINE, 1.));
        }
        if let Some(bars) = lines.up_down.as_ref().filter(|_| line_like)
            && spans.len() > 1
            && let (Some(Some((_, first))), Some(Some((_, last)))) = (
                spans.first().and_then(|s| s.get(i)),
                spans.last().and_then(|s| s.get(i)),
            )
        {
            let w = frame.band() / (1. + bars.gap.max(0.));
            let (a, z) = (at(*first), at(*last));
            marks.push(Mark::Rect {
                x: x - w / 2.,
                y: a.min(z),
                w,
                h: (a - z).abs().max(1.),
                fill: Some(if last >= first {
                    bars.up.unwrap_or(UP_BAR.0)
                } else {
                    bars.down.unwrap_or(DOWN_BAR.0)
                }),
                stroke: Some((if last >= first { UP_BAR.1 } else { DOWN_BAR.1 }, 1.)),
            });
        }
    }
    if let PlotKind::Bar { gap, overlap, .. } = plot.kind
        && lines.series
    {
        let bars = frame.bars(spans.len(), gap, overlap);
        for (n, span) in spans.iter().enumerate() {
            for i in 1..span.len() {
                let (Some((_, before)), Some((_, after))) = (span[i - 1], span[i]) else {
                    continue;
                };
                // Between the sides of the two bars that face each other.
                let (a, z) = (bars(i - 1, n), bars(i, n));
                let (a, z) = if a.0 < z.0 {
                    (a.0 + a.1, z.0)
                } else {
                    (a.0, z.0 + z.1)
                };
                let point = |along: f32, v: f64| {
                    if frame.horizontal {
                        (at(v), along)
                    } else {
                        (along, at(v))
                    }
                };
                marks.push(segment(point(a, before), point(z, after), DROP_LINE, 1.));
            }
        }
    }
}

/// Draws the data table under the plot: the categories, then a row of
/// values for each series, named at the left from `edge` on. Text wider
/// than its cell is left out. The first row is at `top`; each is `row`
/// high.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_table(
    frame: &Frame,
    chart: &Chart,
    data: &ChartData,
    categories: &[String],
    table: DataTable,
    (edge, top, row): (f32, f32, f32),
    measure: &dyn Fn(&str, f32, bool) -> f32,
    marks: &mut Vec<Mark>,
) {
    let mut series: Vec<_> = chart
        .plots
        .iter()
        .zip(&data.plots)
        .flat_map(|(plot, series)| plot.series.iter().zip(series).map(move |p| (plot, p)))
        .collect();
    // Bars side by side have theirs in the order they are drawn, from the
    // top down.
    if frame.horizontal
        && series
            .iter()
            .all(|(plot, _)| plot.kind.grouping() == Grouping::Standard)
    {
        series.reverse();
    }
    let right = frame.r;
    let cell = (frame.r - frame.l) / frame.count.max(1) as f32;
    let bottom = top + row * (series.len() + 1) as f32;
    let mut rule = |from: (f32, f32), to: (f32, f32)| marks.push(segment(from, to, GRID, 1.));
    for n in 0..=series.len() + 1 {
        let y = top + row * n as f32;
        // The names have no cell above them.
        let from = if n == 0 { frame.l } else { edge };
        rule((from, y), (right, y));
    }
    rule((edge, top + row), (edge, bottom));
    for i in 0..=frame.count {
        let x = frame.l + cell * i as f32;
        rule((x, top), (x, bottom));
    }
    let text = |x: f32, n: usize, text: String, align: Align| Mark::Text {
        x,
        y: top + row * n as f32 + 2.,
        text,
        size: LABEL_SIZE,
        bold: false,
        color: TEXT,
        align,
    };
    let fits = |t: &str| !t.is_empty() && measure(t, LABEL_SIZE, false) <= cell;
    let middle = |i: usize| {
        let i = if chart.category_axis.reversed {
            frame.count - 1 - i
        } else {
            i
        };
        frame.l + cell * (i as f32 + 0.5)
    };
    for (i, name) in categories.iter().enumerate().take(frame.count) {
        if fits(name) {
            marks.push(text(middle(i), 0, name.clone(), Align::Center));
        }
    }
    for (n, (plot, (s, d))) in series.iter().enumerate() {
        let mut x = edge + 4.;
        if table.keys {
            marks.push(Mark::Rect {
                x,
                y: top + row * (n + 1) as f32 + row / 2. - 4.,
                w: 8.,
                h: 8.,
                fill: Some(super::series_color(chart, plot, s)),
                stroke: None,
            });
            x += 12.;
        }
        marks.push(text(x, n + 1, d.name.clone(), Align::Start));
        for (i, v) in d.values.iter().enumerate().take(frame.count) {
            let Some(v) = v else { continue };
            let shown = match &d.format {
                Some(f) => f.format(*v),
                None => format_general(*v),
            };
            if fits(&shown) {
                marks.push(text(middle(i), n + 1, shown, Align::Center));
            }
        }
    }
}

/// `points` cut into dashes `on` long with gaps `off` long.
fn dashes(points: &[(f32, f32)], on: f32, off: f32) -> Vec<Vec<(f32, f32)>> {
    let mut out = Vec::new();
    let mut current: Vec<(f32, f32)> = Vec::new();
    // How far into the current dash or gap, and which.
    let (mut into, mut drawing) = (0., true);
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let at = |d: f32| {
            let k = if length > 0. { d / length } else { 0. };
            (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k)
        };
        let mut done = 0.;
        while done < length {
            let whole = if drawing { on } else { off };
            let step = (whole - into).min(length - done);
            if drawing {
                if current.is_empty() {
                    current.push(at(done));
                }
                current.push(at(done + step));
            }
            done += step;
            into += step;
            if into >= whole - 1e-4 {
                if drawing && current.len() > 1 {
                    out.push(std::mem::take(&mut current));
                }
                current.clear();
                drawing = !drawing;
                into = 0.;
            }
        }
    }
    if current.len() > 1 {
        out.push(current);
    }
    out
}

/// The name a trendline goes by in the legend, as Excel names it.
pub(super) fn trend_name(trend: &Trendline, series: &str) -> String {
    if let Some(name) = &trend.name {
        return name.clone();
    }
    let kind = match trend.kind {
        TrendKind::Linear => "Linear".to_owned(),
        TrendKind::Exponential => "Expon.".to_owned(),
        TrendKind::Logarithmic => "Log.".to_owned(),
        TrendKind::Polynomial(_) => "Poly.".to_owned(),
        TrendKind::Power => "Power".to_owned(),
        TrendKind::MovingAverage(n) => format!("{n} per. Mov. Avg."),
    };
    format!("{kind} ({series})")
}

/// The colour of a trendline: its own, or its series'.
pub(super) fn trend_color(chart: &Chart, plot: usize, series: usize, trend: &Trendline) -> u32 {
    let plot_spec = &chart.plots[plot];
    trend
        .color
        .unwrap_or_else(|| series_color(chart, plot_spec, &plot_spec.series[series]))
}

/// The trendlines, and the labels of those that show their equation or
/// R², above the end of the line.
pub(super) fn draw_trendlines(
    frame: &Frame,
    chart: &Chart,
    fits: &[TrendDraw],
    group_of: &dyn Fn(usize) -> usize,
    measure: &dyn Fn(&str, f32, bool) -> f32,
    marks: &mut Vec<Mark>,
) {
    for f in fits {
        let spec = &chart.plots[f.plot].series[f.series].detail.trendlines[f.trend];
        let color = trend_color(chart, f.plot, f.series, spec);
        let width = spec.width.map_or(2., pixels);
        let group = group_of(f.plot);
        // Runs of the line inside the plot area.
        let mut runs: Vec<Vec<(f32, f32)>> = vec![Vec::new()];
        for (x, v) in f.samples() {
            if frame.in_range(group, v) && frame.x_in_range(x) {
                runs.last_mut()
                    .expect("never empty")
                    .push(frame.point(group, x, v));
            } else if !runs.last().is_some_and(Vec::is_empty) {
                runs.push(Vec::new());
            }
        }
        runs.retain(|r| r.len() > 1);
        for run in &runs {
            if spec.dashed {
                for dash in dashes(run, width * 1.5, width * 1.5) {
                    marks.push(Mark::Line {
                        points: dash,
                        color,
                        width,
                    });
                }
            } else {
                marks.push(Mark::Line {
                    points: run.clone(),
                    color,
                    width,
                });
            }
        }
        if !(spec.equation || spec.r_squared) || matches!(f.fit.kind, TrendKind::MovingAverage(_)) {
            continue;
        }
        let Some(&end) = runs.last().and_then(|r| r.last()) else {
            continue;
        };
        let format = spec.format.as_deref().map(NumberFormat::new);
        let mut lines: Vec<Vec<(String, bool)>> = Vec::new();
        if spec.equation {
            lines.push(f.fit.equation(format.as_ref()));
        }
        if spec.r_squared {
            lines.push(vec![(f.fit.r_squared_text(format.as_ref()), false)]);
        }
        let raised = SIZE * 0.7;
        let width_of = |line: &Vec<(String, bool)>| -> f32 {
            line.iter()
                .map(|(t, up)| measure(t, if *up { raised } else { SIZE }, false))
                .sum()
        };
        let height = SIZE * LINE;
        let block = height * lines.len() as f32;
        let widest = lines.iter().map(width_of).fold(0., f32::max);
        // Above the end of the line and to its left, inside the plot.
        let right = end.0.clamp(frame.l + widest, frame.r.max(frame.l + widest));
        let mut y = (end.1 - 4. - block).clamp(frame.top, (frame.b - block).max(frame.top));
        for line in &lines {
            let mut x = right - width_of(line);
            for (text, up) in line {
                let size = if *up { raised } else { SIZE };
                marks.push(Mark::Text {
                    x,
                    y: if *up { y - 1. } else { y },
                    text: text.clone(),
                    size,
                    bold: false,
                    color: LABEL_TEXT,
                    align: Align::Start,
                });
                x += measure(text, size, false);
            }
            y += height;
        }
    }
}

/// Where a label of a plot of `kind` goes: where the file says if the
/// kind allows it, else the kind's default, as Excel falls back.
pub(crate) fn label_position(kind: &PlotKind, given: Option<LabelPos>) -> LabelPos {
    use LabelPos::{Above, Below, BestFit, Center, InsideBase, InsideEnd, Left, OutsideEnd, Right};
    let (allowed, default): (&[LabelPos], LabelPos) = match kind {
        PlotKind::Bar {
            grouping: Grouping::Standard,
            ..
        } => (&[Center, InsideEnd, InsideBase, OutsideEnd], OutsideEnd),
        PlotKind::Bar { .. } => (&[Center, InsideEnd, InsideBase], Center),
        PlotKind::Line { .. }
        | PlotKind::Scatter { .. }
        | PlotKind::Bubble { .. }
        | PlotKind::Stock => (&[Center, Left, Right, Above, Below], Right),
        PlotKind::Radar { .. } => (&[], Above),
        PlotKind::Pie { hole, .. } if *hole > 0. => (&[], Center),
        PlotKind::Pie { .. } => (&[Center, InsideEnd, OutsideEnd, BestFit], BestFit),
        PlotKind::Area { .. } | PlotKind::Surface { .. } | PlotKind::Other(_) => (&[], Center),
    };
    given.filter(|p| allowed.contains(p)).unwrap_or(default)
}

/// The lines of point `i`'s label: the series name, the category, the
/// value and the share of the whole (`share`, pies), in Excel's order.
/// `None` for a point with no value or whose label is deleted.
pub(super) fn label_text(
    labels: &DataLabels,
    d: &SeriesData,
    i: usize,
    share: Option<f64>,
    pie: bool,
) -> Option<Vec<String>> {
    if labels.hidden.contains(&(i as u32)) {
        return None;
    }
    let value = d.values.get(i).copied().flatten()?;
    let format = labels
        .format
        .as_deref()
        .map(NumberFormat::new)
        .or_else(|| d.format.clone())
        .filter(|f| !f.is_general());
    let mut parts: Vec<String> = Vec::new();
    if labels.series {
        parts.push(d.name.clone());
    }
    if labels.category {
        parts.push(d.categories.get(i).cloned().unwrap_or_default());
    }
    if labels.value {
        parts.push(match &format {
            Some(f) => f.format(value),
            None => format_general(value),
        });
    }
    if labels.percent
        && let Some(share) = share
    {
        parts.push(match &format {
            Some(f) if f.code().contains('%') && !labels.value => f.format(share),
            _ => format!("{}%", (share * 100.).round()),
        });
    }
    if parts.is_empty() {
        return None;
    }
    // Excel's own separator is a new line on a pie, else a comma.
    let separator = labels
        .separator
        .clone()
        .unwrap_or_else(|| if pie { "\n" } else { ", " }.to_owned());
    Some(
        parts
            .join(&separator)
            .split('\n')
            .map(|l| l.trim_end_matches('\r').to_owned())
            .collect(),
    )
}

/// Draws the lines of a label: `x` and `align` as for one line of text,
/// `y` the top of the first.
fn draw_label(lines: &[String], x: f32, y: f32, align: Align, marks: &mut Vec<Mark>) {
    for (n, text) in lines.iter().enumerate() {
        marks.push(Mark::Text {
            x,
            y: y + n as f32 * SIZE * LINE,
            text: text.clone(),
            size: SIZE,
            bold: false,
            color: LABEL_TEXT,
            align,
        });
    }
}

/// The data labels of a chart with axes, by the points they label.
pub(super) fn draw_labels(
    horizontal: bool,
    chart: &Chart,
    data: &ChartData,
    placed: &[Placed],
    marks: &mut Vec<Mark>,
) {
    for at in placed {
        let plot = &chart.plots[at.plot];
        let Some(labels) = &plot.series[at.series].detail.labels else {
            continue;
        };
        let d = &data.plots[at.plot][at.series];
        let Some(lines) = label_text(labels, d, at.point, None, false) else {
            continue;
        };
        let height = SIZE * LINE * lines.len() as f32;
        let position = label_position(&plot.kind, labels.position);
        let gap = 3.;
        let (x, y, align) = match at.anchor {
            Anchor::Bar { base, end, across } if horizontal => {
                // Rightwards for a positive value, unless reversed: the
                // far end is `end` that way, the near one `base`.
                let sign = if end >= base { 1. } else { -1. };
                let outward = if sign > 0. { Align::Start } else { Align::End };
                let inward = if sign > 0. { Align::End } else { Align::Start };
                let (x, align) = match position {
                    LabelPos::OutsideEnd => (end + sign * gap, outward),
                    LabelPos::InsideEnd => (end - sign * gap, inward),
                    LabelPos::InsideBase => (base + sign * gap, outward),
                    _ => ((base + end) / 2., Align::Center),
                };
                (x, across - height / 2., align)
            }
            Anchor::Bar { base, end, across } => {
                // Upwards for a positive value, unless reversed.
                let up = end <= base;
                let y = match (position, up) {
                    (LabelPos::OutsideEnd, true) => end - gap - height,
                    (LabelPos::OutsideEnd, false) => end + gap,
                    (LabelPos::InsideEnd, true) => end + gap,
                    (LabelPos::InsideEnd, false) => end - gap - height,
                    (LabelPos::InsideBase, true) => base - gap - height,
                    (LabelPos::InsideBase, false) => base + gap,
                    _ => (base + end) / 2. - height / 2.,
                };
                (across, y, Align::Center)
            }
            Anchor::Point { x, y, centred } => {
                let away = 6.;
                match if centred { LabelPos::Center } else { position } {
                    LabelPos::Right => (x + away, y - height / 2., Align::Start),
                    LabelPos::Left => (x - away, y - height / 2., Align::End),
                    LabelPos::Above => (x, y - away - height, Align::Center),
                    LabelPos::Below => (x, y + away, Align::Center),
                    _ => (x, y - height / 2., Align::Center),
                }
            }
        };
        draw_label(&lines, x, y, align, marks);
    }
}

/// The labels of the slices of series `n` of a pie; `slices` gives each slice's index and
/// the angle of its middle, clockwise from the top.
#[allow(clippy::too_many_arguments)]
pub(super) fn pie_labels(
    chart: &Chart,
    n: usize,
    d: &SeriesData,
    total: f64,
    (cx, cy): (f32, f32),
    (radius, inner): (f32, f32),
    slices: &[(usize, f64)],
    measure: &dyn Fn(&str, f32, bool) -> f32,
    marks: &mut Vec<Mark>,
) {
    let plot = &chart.plots[0];
    let Some(labels) = plot.series.get(n).and_then(|s| s.detail.labels.as_ref()) else {
        return;
    };
    let position = label_position(&plot.kind, labels.position);
    for &(i, angle) in slices {
        let share = d.values.get(i).copied().flatten().map(|v| v.abs() / total);
        let Some(lines) = label_text(labels, d, i, share, true) else {
            continue;
        };
        let height = SIZE * LINE * lines.len() as f32;
        let (sin, cos) = (angle.sin() as f32, angle.cos() as f32);
        let at = |r: f32| (cx + r * sin, cy - r * cos);
        if position == LabelPos::OutsideEnd {
            // Beside the edge, leaning away from the middle.
            let (x, y) = at(radius + 6.);
            let align = if sin.abs() < 0.2 {
                Align::Center
            } else if sin > 0. {
                Align::Start
            } else {
                Align::End
            };
            draw_label(&lines, x, y - height / 2. - cos * height / 2., align, marks);
            continue;
        }
        let r = match position {
            _ if inner > 0. => (radius + inner) / 2.,
            LabelPos::Center => radius / 2.,
            LabelPos::InsideEnd => {
                let widest = lines
                    .iter()
                    .map(|t| measure(t, SIZE, false))
                    .fold(0., f32::max);
                (radius - widest.max(height) / 2. - 4.).max(radius / 2.)
            }
            // Best fit: inside, two thirds of the way out, where Excel
            // puts a label that fits there.
            _ => radius * 0.65,
        };
        let (x, y) = at(r);
        draw_label(&lines, x, y - height / 2., Align::Center, marks);
    }
}
