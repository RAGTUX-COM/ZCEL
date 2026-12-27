//! What a chart draws over its series: error bars, trendlines and data
//! labels, placed as Excel 365 places them.

use super::Face;
use super::dates::Dates;
use super::look::{self, Lettering, Stroke, Surface};
use super::parts::{self, Part};
use super::places::Place;
use super::{
    Align, Chart, ChartData, DataLabels, DataTable, ErrorBars, Grouping, LabelField, LabelPiece,
    LabelPos, Mark, Plot, PlotKind, SeriesData, Span, TrendKind, Trendline, error_extents, fit,
    fit::Fit, of_point, series_color,
};
use crate::{NumberFormat, format_general};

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
    /// A logarithmic axis is in powers of its base.
    pub values: [(f64, f64, bool); 2],
    pub logs: [Option<f64>; 2],
    /// A scatter chart's x axis: where it starts and ends.
    pub x_scale: Option<(f64, f64)>,
    pub x_log: Option<f64>,
    /// How many places a category axis has: one for each category, or
    /// those of [`Self::dates`].
    pub count: usize,
    /// Where each category is, on an axis of dates.
    pub dates: Option<Dates>,
    /// Whether the categories of each group run the other way.
    pub category_reversed: [bool; 2],
    /// The first and last categories are on the edges of the plot, as an
    /// area chart's are, not half a category in.
    pub edges: bool,
}

/// `v` on an axis' own scale: the power of `log` it is.
fn powers(v: f64, log: Option<f64>) -> f64 {
    match log {
        Some(_) if v <= 0. => f64::MIN,
        Some(base) => v.log(base),
        None => v,
    }
}

/// `v` held to an axis from `v0` to `v1` on its own scale.
fn held(v: f64, (v0, v1): (f64, f64), log: Option<f64>) -> f64 {
    let (least, most) = (v0.min(v1), v0.max(v1));
    match log {
        Some(base) => v.clamp(base.powf(least), base.powf(most)),
        None => v.clamp(least, most),
    }
}

impl Frame {
    /// The width of a category along its axis.
    pub fn band(&self) -> f32 {
        let length = if self.horizontal {
            self.b - self.top
        } else {
            self.r - self.l
        };
        length / (self.count - usize::from(self.edges)).max(1) as f32
    }

    /// Where the bar of a series (by its place among `count`) in a category
    /// starts along the category axis, and how wide it is: the bars of a
    /// category run the way the categories do.
    pub fn bars(
        &self,
        group: usize,
        count: usize,
        gap: f32,
        overlap: f32,
    ) -> impl Fn(usize, usize) -> (f32, f32) {
        let step = 1. - overlap.clamp(-1., 1.);
        let bars = 1. + (count.max(1) - 1) as f32 * step;
        let width = self.band() / (bars + gap.max(0.));
        let inset = (self.band() - width * bars) / 2.;
        let starts: Vec<f32> = (0..self.points())
            .map(|i| self.band_start(group, i))
            .collect();
        let reversed = self.category_reversed[group];
        move |i, n| {
            let slot = if reversed { count - 1 - n } else { n };
            (starts[i] + inset + width * step * slot as f32, width)
        }
    }

    /// Where `v` falls along value axis `group`.
    pub fn value_at(&self, group: usize, v: f64) -> f32 {
        self.scaled_at(group, powers(v, self.logs[group]))
    }

    /// [`Self::value_at`], of a place on the axis' own scale.
    pub fn scaled_at(&self, group: usize, v: f64) -> f32 {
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
        held(v, (v0, v1), self.logs[group])
    }

    fn in_range(&self, group: usize, v: f64) -> bool {
        let (v0, v1, _) = self.values[group];
        let v = powers(v, self.logs[group]);
        let slack = (v1 - v0).abs() * 1e-9;
        v >= v0.min(v1) - slack && v <= v0.max(v1) + slack
    }

    /// How many categories there are.
    pub fn points(&self) -> usize {
        self.dates.as_ref().map_or(self.count, |d| d.places.len())
    }

    /// Where category `i` (from 0) starts along its axis.
    pub fn band_start(&self, group: usize, i: usize) -> f32 {
        let place = self.dates.as_ref().map_or(i as i64, |d| d.places[i]);
        self.slot_start(group, place)
    }

    /// Whether category `i` is on the axis, whose bounds may leave it out.
    pub fn shows(&self, i: usize) -> bool {
        self.dates.as_ref().is_none_or(|d| d.shows(i))
    }

    /// `points` of a line, or of a shape when `closed`, as far as they are
    /// between the ends of an axis of dates.
    pub fn cut(&self, points: Vec<(f32, f32)>, closed: bool) -> Vec<(f32, f32)> {
        let Some(dates) = &self.dates else {
            return points;
        };
        if (0..dates.places.len()).all(|i| dates.shows(i)) {
            return points;
        }
        let (from, to) = (self.l.min(self.r), self.l.max(self.r));
        let mut points = points;
        for (edge, side) in [(from, 1.), (to, -1.)] {
            let within = |p: (f32, f32)| (p.0 - edge) * side >= -0.01;
            let mut out = Vec::with_capacity(points.len() + 2);
            let mut before = points.last().copied().filter(|_| closed);
            for &p in &points {
                if let Some(q) = before.filter(|q| within(*q) != within(p)) {
                    let share = (edge - q.0) / (p.0 - q.0);
                    out.push((edge, q.1 + (p.1 - q.1) * share));
                }
                if within(p) {
                    out.push(p);
                }
                before = Some(p);
            }
            points = out;
        }
        points
    }

    /// Where place `i` (from 0) starts along a category axis. Bars run top
    /// to bottom from the last category, as Excel draws them.
    pub fn slot_start(&self, group: usize, i: i64) -> f32 {
        let i = if self.category_reversed[group] {
            self.count as i64 - 1 - i
        } else {
            i
        };
        self.start() + self.band() * i as f32
    }

    /// Where the first place along the category axis starts.
    fn start(&self) -> f32 {
        let start = if self.horizontal { self.top } else { self.l };
        start - if self.edges { self.band() / 2. } else { 0. }
    }

    /// The middle of category `x`, counting from 1, or of the day `x` on an
    /// axis of dates, and between two.
    pub fn category_at(&self, group: usize, x: f64) -> f32 {
        let mut i = self.dates.as_ref().map_or(x - 1., |d| d.place(x));
        if self.category_reversed[group] {
            i = (self.count as f64 - 1.) - i;
        }
        self.start() + self.band() * (i as f32 + 0.5)
    }

    /// Where `x` falls along a scatter chart's x axis.
    pub fn x_at(&self, x: f64) -> f32 {
        self.x_scaled_at(powers(x, self.x_log))
    }

    /// `x` held to the x axis.
    fn x_clamp(&self, x: f64) -> f64 {
        held(x, self.x_scale.unwrap_or((0., 1.)), self.x_log)
    }

    /// [`Self::x_at`], of a place on the axis' own scale.
    pub fn x_scaled_at(&self, x: f64) -> f32 {
        let (x0, x1) = self.x_scale.unwrap_or((0., 1.));
        self.l + ((x - x0) / (x1 - x0)) as f32 * (self.r - self.l)
    }

    fn x_in_range(&self, x: f64) -> bool {
        if let Some(dates) = &self.dates {
            return (-0.5..self.count as f64 - 0.5).contains(&dates.place(x));
        }
        self.x_scale.is_none_or(|(x0, x1)| {
            let x = powers(x, self.x_log);
            let slack = (x1 - x0).abs() * 1e-9;
            x >= x0 - slack && x <= x1 + slack
        })
    }

    /// A point by its place along the category (or x) axis, counting
    /// categories from 1 or by their days, and its value on axis `group`.
    fn point(&self, group: usize, x: f64, v: f64) -> (f32, f32) {
        let along = if self.scatter {
            self.x_at(x)
        } else {
            self.category_at(group, x)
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

/// The points of series `d`: x (the category's number from 1, its day on
/// an axis of dates, or the x value of a scatter point) and value.
fn points(d: &SeriesData, scatter: bool, dates: Option<&Dates>) -> Vec<(f64, f64)> {
    let mut points: Vec<(f64, f64)> = d
        .values
        .iter()
        .enumerate()
        .filter_map(|(i, y)| {
            let x = match (d.xs.get(i), dates) {
                (Some(x), _) if scatter => (*x)?,
                (_, Some(dates)) => dates.day(i)?,
                _ => (i + 1) as f64,
            };
            Some((x, (*y)?))
        })
        .collect();
    if dates.is_some() {
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    points
}

/// The trendlines of each series that has them and can draw them: not on
/// a stacked plot, which Excel does not allow either.
pub(super) fn trend_fits(
    chart: &Chart,
    data: &ChartData,
    scatter: bool,
    dates: Option<&Dates>,
) -> Vec<TrendDraw> {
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
            let points = points(d, scatter, dates);
            let (lo, hi) = points
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                    (lo.min(p.0), hi.max(p.0))
                });
            let past = |x: f64, by: f64| match dates {
                Some(dates) if by != 0. => dates.after(x, by),
                _ => x + by,
            };
            for (k, trend) in spec.detail.trendlines.iter().take(shown).enumerate() {
                let Some(fit) = fit(trend, &points) else {
                    continue;
                };
                out.push(TrendDraw {
                    plot: p,
                    series: s,
                    trend: k,
                    fit,
                    from: past(lo, -trend.backward.max(0.)),
                    to: past(hi, trend.forward.max(0.)),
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

/// The error bars, with their caps.
pub(super) fn draw_error_bars(
    frame: &Frame,
    chart: &Chart,
    errors: &[ErrorDraw],
    placed: &[Placed],
    group_of: &dyn Fn(usize) -> usize,
    marks: &mut Vec<Mark>,
) {
    if errors.is_empty() {
        return;
    }
    let anchors: std::collections::HashMap<_, _> = placed
        .iter()
        .map(|a| ((a.plot, a.series, a.point), &a.anchor))
        .collect();
    for e in errors {
        let spec: &ErrorBars = &chart.plots[e.plot].series[e.series].detail.error_bars[e.bars];
        let part = Part::ErrorBars {
            series: chart.plots[e.plot].series[e.series].index,
            along_x: e.along_x,
        };
        let Some(Some(line)) = chart.detail_line(part) else {
            continue;
        };
        let width = line.width;
        let ground = chart.ground();
        let group = group_of(e.plot);
        let cap = 3.5;
        for &(i, stands, lo, hi) in &e.points {
            let Some(anchor) = anchors.get(&(e.plot, e.series, i)) else {
                continue;
            };
            // Where the point is.
            let (ax, ay) = match **anchor {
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
                    frame.x_at(frame.x_clamp(v))
                } else {
                    frame.value_at(group, frame.clamp(group, v))
                }
            };
            let place = |along: f32| if sideways { (along, ay) } else { (ax, along) };
            let (from, to) = (at(lo), at(hi));
            if (from - to).abs() < 0.01 {
                continue;
            }
            look::stroke(&[place(from), place(to)], &line, ground, marks);
            parts::note_line(part, &[place(from), place(to)], width);
            if spec.no_end_cap {
                continue;
            }
            for (end, value) in [(from, lo), (to, hi)] {
                if value == stands {
                    continue;
                }
                let (cx, cy) = place(end);
                let ends = if sideways {
                    [(cx, cy - cap), (cx, cy + cap)]
                } else {
                    [(cx - cap, cy), (cx + cap, cy)]
                };
                // A cap is too short for dashes.
                let cap = Stroke { dash: None, ..line };
                look::stroke(&ends, &cap, ground, marks);
            }
        }
    }
}

/// A plot's drop lines, high-low lines, up/down bars and series lines, on
/// value axis `group`, which the category axis crosses at `base`.
pub(super) fn draw_plot_lines(
    frame: &Frame,
    (group, base): (usize, f32),
    chart: &Chart,
    plot: &Plot,
    spans: &[Vec<Span>],
    marks: &mut Vec<Mark>,
) {
    let lines = &plot.lines;
    let (look, ground) = (chart.look(), chart.ground());
    let line_like = matches!(plot.kind, PlotKind::Line { .. } | PlotKind::Stock);
    let drop = lines.drop && (line_like || matches!(plot.kind, PlotKind::Area { .. }));
    let at = |v: f64| frame.value_at(group, frame.clamp(group, v));
    for i in (0..frame.points()).filter(|i| frame.shows(*i)) {
        let x = frame.band_start(group, i) + frame.band() / 2.;
        let ends = || spans.iter().filter_map(|s| Some(s.get(i).copied()??.1));
        let high = ends().fold(f64::NEG_INFINITY, f64::max);
        let low = ends().fold(f64::INFINITY, f64::min);
        if !high.is_finite() {
            continue;
        }
        if drop {
            // To the axis.
            look::stroke(&[(x, at(high)), (x, base)], &look.drop, ground, marks);
            parts::note_line(
                Part::DropLines,
                &[(x, at(high)), (x, base)],
                look.drop.width,
            );
        }
        if line_like && lines.high_low && high > low {
            look::stroke(
                &[(x, at(high)), (x, at(low))],
                &look.high_low,
                ground,
                marks,
            );
            let ends = [(x, at(high)), (x, at(low))];
            parts::note_line(Part::HighLowLines, &ends, look.high_low.width);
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
            let up = last >= first;
            let (body, color) = if up {
                (&look.up, bars.up)
            } else {
                (&look.down, bars.down)
            };
            // In a colour given since the chart was read, that alone.
            let mut body = body.clone();
            if let Some(color) = color.filter(|c| body.fill.color(ground) != Some(*c))
                && matches!(body.fill, look::Paint::Solid(_))
            {
                body.fill = look::Paint::Solid(look::Shade::solid(color));
            }
            let place = (x - w / 2., a.min(z), w, (a - z).abs().max(1.));
            look::paint_rect(place, &body, ground, marks);
            parts::note_box(if up { Part::UpBars } else { Part::DownBars }, place);
        }
    }
    if let PlotKind::Bar { gap, overlap, .. } = plot.kind
        && lines.series
    {
        let bars = frame.bars(group, spans.len(), gap, overlap);
        for (n, span) in spans.iter().enumerate() {
            for i in 1..span.len() {
                let (Some((_, before)), Some((_, after))) = (span[i - 1], span[i]) else {
                    continue;
                };
                if !frame.shows(i - 1) || !frame.shows(i) {
                    continue;
                }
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
                look::stroke(
                    &[point(a, before), point(z, after)],
                    &look.drop,
                    ground,
                    marks,
                );
                let ends = [point(a, before), point(z, after)];
                parts::note_line(Part::SeriesLines, &ends, look.drop.width);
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
    measure: &dyn Fn(&str, f32, Face) -> f32,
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
    let (lettering, line) = chart.look().table;
    let ground = chart.ground();
    let body = chart.look().body_of(Part::DataTable);
    if body.fill != look::Paint::None {
        let body = Surface { line: None, ..body };
        // The names have no cell above them.
        let names = (edge, top + row, frame.l - edge, bottom - top - row);
        let cells = (frame.l, top, right - frame.l, bottom - top);
        look::paint_rect(names, &body, ground, marks);
        look::paint_rect(cells, &body, ground, marks);
    }
    let mut rule =
        |from: (f32, f32), to: (f32, f32)| look::stroke(&[from, to], &line, ground, marks);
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
    let text = |x: f32, n: usize, text: String, align: Align| {
        let y = top + row * (n as f32 + 0.5) - lettering.line() / 2.;
        lettering.mark(x, y, &text, align)
    };
    let fits = |t: &str| !t.is_empty() && lettering.width(t, measure) <= cell;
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
            let y = top + row * (n + 1) as f32 + row / 2. - 4.;
            let mut body = chart.body(plot, s);
            if plot.kind.is_lined() {
                body = Surface::solid(super::series_color(chart, plot, s));
            }
            (body.shadow, body.glow) = (None, None);
            look::paint_rect((x, y, 8., 8.), &body, ground, marks);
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

/// The most dashes a line is cut into: one longer than any window, or of
/// dashes too short to be seen, is drawn whole.
const MOST_DASHES: f32 = 20_000.;

/// `points` cut into dashes `on` long with gaps `off` long.
pub(super) fn dashes(points: &[(f32, f32)], on: f32, off: f32) -> Vec<Vec<(f32, f32)>> {
    let length: f32 = points
        .windows(2)
        .map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1))
        .sum();
    // Not so either of a length that is no number.
    let few = length / (on + off) < MOST_DASHES;
    if !few || on <= 0. || off <= 0. {
        return vec![points.to_vec()];
    }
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
pub fn trend_name(trend: &Trendline, series: &str) -> String {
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
    measure: &dyn Fn(&str, f32, Face) -> f32,
    marks: &mut Vec<Mark>,
) {
    let ground = chart.ground();
    for f in fits {
        let spec = &chart.plots[f.plot].series[f.series].detail.trendlines[f.trend];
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
        let (series, n) = (chart.plots[f.plot].series[f.series].index, f.trend as u32);
        if let Some(Some(line)) = chart.detail_line(Part::Trendline { series, n }) {
            for run in &runs {
                parts::note_line(Part::Trendline { series, n }, run, line.width);
                look::stroke(run, &line, ground, marks);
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
        let part = Part::TrendlineLabel { series, n };
        let (text, around) = chart.trend_label(part);
        let raised = Lettering {
            size: text.size * 0.7,
            ..text
        };
        let set = |up: bool| if up { raised } else { text };
        let width_of = |line: &Vec<(String, bool)>| -> f32 {
            line.iter().map(|(t, up)| set(*up).width(t, measure)).sum()
        };
        let height = text.line();
        let block = height * lines.len() as f32;
        let widest = lines.iter().map(width_of).fold(0., f32::max);
        // Above the end of the line and to its left, inside the plot.
        let right = end.0.clamp(frame.l + widest, frame.r.max(frame.l + widest));
        let mut y = (end.1 - 4. - block).clamp(frame.top, (frame.b - block).max(frame.top));
        let mut right = right;
        if let Some(own) = chart.place(part) {
            let (left, top) = own.from((right - widest - PAD.0, y - PAD.1));
            (right, y) = (left + widest + PAD.0, top + PAD.1);
        }
        let place = (
            right - widest - PAD.0,
            y - PAD.1,
            widest + PAD.0 * 2.,
            block + PAD.1 * 2.,
        );
        parts::note_box(part, place);
        if around != Surface::NONE {
            look::paint_rect(place, &around, ground, marks);
        }
        for line in &lines {
            let mut x = right - width_of(line);
            for (words, up) in line {
                let set = set(*up);
                let top = if *up { y - 1. } else { y };
                marks.push(set.mark(x, top, words, Align::Start));
                x += set.width(words, measure);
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
        PlotKind::Area { .. }
        | PlotKind::Surface { .. }
        | PlotKind::Extended(_)
        | PlotKind::Other(_) => (&[], Center),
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
    if labels.hidden.binary_search(&(i as u32)).is_ok() {
        return None;
    }
    let value = d.values.get(i).copied().flatten()?;
    let format = labels
        .format
        .as_deref()
        .map(NumberFormat::new)
        .or_else(|| d.format.clone())
        .filter(|f| !f.is_general());
    let says = |field: LabelField| {
        Some(match field {
            LabelField::Cells => d.notes.get(i).filter(|t| !t.is_empty())?.clone(),
            LabelField::Series => d.name.clone(),
            LabelField::Category => d.categories.get(i).cloned().unwrap_or_default(),
            LabelField::Value => match &format {
                Some(f) => f.format(value),
                None => format_general(value),
            },
            LabelField::Percent => match &format {
                Some(f) if f.code().contains('%') && !labels.value => f.format(share?),
                _ => format!("{}%", (share? * 100.).round()),
            },
        })
    };
    let said = match of_point(&labels.own, i as u32) {
        Some(own) => own
            .iter()
            .map(|piece| match piece {
                LabelPiece::Text(text) => text.clone(),
                LabelPiece::Field(field) => says(*field).unwrap_or_default(),
            })
            .collect(),
        None => {
            let parts: Vec<String> = labels.fields().filter_map(says).collect();
            if parts.is_empty() {
                return None;
            }
            // Excel's own separator is a new line on a pie, else a comma.
            let separator = labels
                .separator
                .clone()
                .unwrap_or_else(|| if pie { "\n" } else { ", " }.to_owned());
            parts.join(&separator)
        }
    };
    Some(
        said.split('\n')
            .map(|l| l.trim_end_matches('\r').to_owned())
            .collect(),
    )
}

impl Chart {
    /// What the label of `point` of the series of `index` says, its lines
    /// after one another; `None` for a point with none.
    pub fn label_says(&self, data: &ChartData, index: u32, point: u32) -> Option<String> {
        let (plot, at) = self.series_at(index)?;
        let labels = self.plots[plot].series[at].labels()?;
        let d = data.plots.get(plot)?.get(at)?;
        let pie = matches!(self.plots[plot].kind, PlotKind::Pie { .. });
        let share = pie.then(|| {
            let whole: f64 = d.values.iter().flatten().map(|v| v.abs()).sum();
            let own = d.values.get(point as usize).copied().flatten();
            own.unwrap_or(0.).abs() / whole
        });
        label_text(labels, d, point as usize, share, pie).map(|lines| lines.join("\n"))
    }
}

/// How wide and high the lines of a label are, turned as they are.
fn label_size(
    lines: &[String],
    text: &Lettering,
    measure: &dyn Fn(&str, f32, Face) -> f32,
) -> (f32, f32) {
    let flat = (
        text.widest(lines, measure),
        text.line() * lines.len() as f32,
    );
    Lettering::turned_box(flat, text.turn.unwrap_or(0.))
}

/// Draws the lines of a label: `x` and `align` as for one line of text,
/// `y` the top of the first; with the box round them if they have one.
/// Turned lines take the place their box has.
#[allow(clippy::too_many_arguments)]
fn draw_label(
    lines: &[String],
    x: f32,
    y: f32,
    align: Align,
    (text, surface): &(Lettering, Surface),
    ground: u32,
    measure: &dyn Fn(&str, f32, Face) -> f32,
    marks: &mut Vec<Mark>,
    part: Part,
    own: Option<&Place>,
    // What the box points at, if it does.
    tip: Option<(f32, f32)>,
) {
    let (w, h) = label_size(lines, text, measure);
    let left = match align {
        Align::Start => x,
        Align::Center => x - w / 2.,
        Align::End => x - w,
    };
    let (x, y, left) = match own {
        Some(own) => {
            let (to, top) = own.from((left - PAD.0, y - PAD.1));
            (x + to + PAD.0 - left, top + PAD.1, to + PAD.0)
        }
        None => (x, y, left),
    };
    let place = (left - PAD.0, y - PAD.1, w + PAD.0 * 2., h + PAD.1 * 2.);
    parts::note_box(part, place);
    let pointed = tip.and_then(|tip| wedge(place, tip));
    if let Some(corners) = pointed {
        look::paint(&corners, surface, ground, marks);
    } else if *surface != Surface::NONE {
        look::paint_rect(place, surface, ground, marks);
    }
    let turn = text.turn.unwrap_or(0.);
    if turn != 0. {
        // The lines one after another across the way they run.
        let (sin, cos) = turn.to_radians().sin_cos();
        let (mx, my) = (left + w / 2., y + h / 2.);
        for (n, line) in lines.iter().enumerate() {
            let off = (n as f32 - (lines.len() - 1) as f32 / 2.) * text.line();
            marks.push(text.turned(mx - sin * off, my + cos * off, line, turn));
        }
        return;
    }
    for (n, line) in lines.iter().enumerate() {
        marks.push(text.mark(x, y + n as f32 * text.line(), line, align));
    }
}

/// The corners of the box `(x, y, w, h)` with a wedge from its side to
/// `tip`, as `wedgeRectCallout` has them; `None` for a tip inside it.
fn wedge((x, y, w, h): (f32, f32, f32, f32), tip: (f32, f32)) -> Option<Vec<(f32, f32)>> {
    let (dx, dy) = (tip.0 - (x + w / 2.), tip.1 - (y + h / 2.));
    if w <= 0. || h <= 0. || (dx.abs() <= w / 2. && dy.abs() <= h / 2.) {
        return None;
    }
    let (r, b) = (x + w, y + h);
    // It leaves the half of a side that is nearer to the tip.
    let foot = |from: f32, length: f32, on: bool| {
        let start = if on { 7. } else { 2. };
        [start, start + 3.].map(|n| from + length * n / 12.)
    };
    let [left, right] = foot(x, w, dx > 0.);
    let [upper, lower] = foot(y, h, dy > 0.);
    let upright = dy.abs() * w > dx.abs() * h;
    let mut out = vec![(x, y)];
    if upright && dy < 0. {
        out.extend([(left, y), tip, (right, y)]);
    }
    out.push((r, y));
    if !upright && dx > 0. {
        out.extend([(r, upper), tip, (r, lower)]);
    }
    out.push((r, b));
    if upright && dy > 0. {
        out.extend([(right, b), tip, (left, b)]);
    }
    out.push((x, b));
    if !upright && dx <= 0. {
        out.extend([(x, lower), tip, (x, upper)]);
    }
    Some(out)
}

/// The room between a label's text and its box.
const PAD: (f32, f32) = (4., 1.5);

/// The data labels of a chart with axes, by the points they label.
pub(super) fn draw_labels(
    horizontal: bool,
    chart: &Chart,
    data: &ChartData,
    placed: &[Placed],
    measure: &dyn Fn(&str, f32, Face) -> f32,
    marks: &mut Vec<Mark>,
) {
    let ground = chart.ground();
    for at in placed {
        let plot = &chart.plots[at.plot];
        let Some(labels) = &plot.series[at.series].detail.labels else {
            continue;
        };
        let d = &data.plots[at.plot][at.series];
        let Some(lines) = label_text(labels, d, at.point, None, false) else {
            continue;
        };
        let look = chart.label_look(plot, &plot.series[at.series], at.point);
        let height = label_size(&lines, &look.0, measure).1;
        let position = label_position(&plot.kind, labels.position);
        // The room at the ends of a label's lines is wider than that over
        // them, and is what lies next to the bar once it is turned.
        let turn = look.0.turn.unwrap_or(0.).to_radians();
        // A callout's box is clear of what it points at.
        let clear = if labels.callout { 3. } else { 0. };
        let gap = 3. + 4.5 * turn.sin().abs() + clear;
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
                let away = 6. + clear * 4. / 3.;
                match if centred { LabelPos::Center } else { position } {
                    LabelPos::Right => (x + away, y - height / 2., Align::Start),
                    LabelPos::Left => (x - away, y - height / 2., Align::End),
                    LabelPos::Above => (x, y - away - height, Align::Center),
                    LabelPos::Below => (x, y + away, Align::Center),
                    _ => (x, y - height / 2., Align::Center),
                }
            }
        };
        let part = Part::DataLabel {
            series: plot.series[at.series].index,
            point: at.point as u32,
        };
        let own = chart.place(part);
        // As far into a bar as the box is high, but no further than its
        // middle; and a point itself.
        let high = height + PAD.1 * 2.;
        let into = |base: f32, end: f32| end + (base - end).clamp(-high * 2., high * 2.) / 2.;
        let tip = match at.anchor {
            Anchor::Bar { base, end, across } if horizontal => (into(base, end), across),
            Anchor::Bar { base, end, across } => (across, into(base, end)),
            Anchor::Point { x, y, .. } => (x, y),
        };
        let tip = labels.callout.then_some(tip);
        draw_label(
            &lines, x, y, align, &look, ground, measure, marks, part, own, tip,
        );
    }
}

/// The labels of the slices of series `n` of a pie; `slices` gives each slice's index and
/// the angle of its middle, clockwise from the top; `squash` is how high
/// the pie is for its width, 1 unless it is seen from the side.
#[allow(clippy::too_many_arguments)]
pub(super) fn pie_labels(
    chart: &Chart,
    n: usize,
    d: &SeriesData,
    total: f64,
    (cx, cy): (f32, f32),
    (radius, inner): (f32, f32),
    squash: f32,
    slices: &[(usize, f64, f32)],
    room: (f32, f32, f32, f32),
    measure: &dyn Fn(&str, f32, Face) -> f32,
    marks: &mut Vec<Mark>,
) {
    let plot = &chart.plots[0];
    let Some(labels) = plot.series.get(n).and_then(|s| s.detail.labels.as_ref()) else {
        return;
    };
    let ground = chart.ground();
    let position = label_position(&plot.kind, labels.position);
    let mut around: Vec<PieLabel> = Vec::new();
    // Those put somewhere by hand.
    let mut put: Vec<PieLabel> = Vec::new();
    for &(i, angle, out) in slices {
        let share = d.values.get(i).copied().flatten().map(|v| v.abs() / total);
        let Some(lines) = label_text(labels, d, i, share, true) else {
            continue;
        };
        let look = chart.label_look(plot, &plot.series[n], i);
        let (wide, high) = label_size(&lines, &look.0, measure);
        let half = (wide / 2. + PAD.0, high / 2. + PAD.1);
        let dir = (angle.sin() as f32, -angle.cos() as f32);
        // The middle of a slice pulled out goes with it.
        let (cx, cy) = (cx + out * dir.0, cy + out * dir.1 * squash);
        // How far out a label inside the edge has its middle.
        let within = radius - half.0.hypot(half.1);
        let r = match position {
            _ if inner > 0. => Some((radius + inner) / 2.),
            LabelPos::Center => Some(radius / 2.),
            LabelPos::InsideEnd => Some(within.max(radius / 3.)),
            LabelPos::OutsideEnd => None,
            // Best fit: inside the edge where the slice is wide enough.
            _ => {
                let sweep = share.unwrap_or(0.) as f32 * std::f32::consts::TAU;
                let across = half.0 * dir.1.abs() + half.1 * dir.0.abs();
                let wide = if sweep >= std::f32::consts::PI {
                    f32::MAX
                } else {
                    within * (sweep / 2.).tan()
                };
                (within > radius / 3. && wide > across * 0.8).then_some(within)
            }
        };
        // What the label's box lies on: its slice, or the chart.
        let ground = match r {
            Some(_) => chart
                .point_body(plot, &plot.series[n], i, d.values.len(), true)
                .fill
                .color(ground)
                .unwrap_or(ground),
            None => ground,
        };
        let label = PieLabel {
            dir,
            out,
            middle: match r {
                Some(r) => (cx + r * dir.0, cy + r * dir.1 * squash),
                None => (
                    cx + (radius + 3.5) * dir.0 + half.0 * (dir.0 * 3.3).clamp(-1., 1.),
                    cy + (radius * squash + 3.5) * dir.1 + half.1 * dir.1,
                ),
            },
            half,
            tip: labels
                .callout
                .then_some((cx + radius * dir.0, cy + radius * dir.1 * squash)),
            lines,
            look,
            part: Part::DataLabel {
                series: plot.series[n].index,
                point: i as u32,
            },
        };
        if chart.place(label.part).is_some() {
            put.push(label);
        } else if r.is_none() && position != LabelPos::OutsideEnd {
            around.push(label);
        } else {
            label.draw(ground, measure, marks);
        }
    }
    // A line to its slice for a label that is away from `home`.
    let lead = |label: &PieLabel, home: (f32, f32), marks: &mut Vec<Mark>| {
        let moved = (label.middle.0 - home.0).hypot(label.middle.1 - home.1);
        if moved > 10. && label.tip.is_none() {
            let far = radius + label.out;
            let edge = (cx + far * label.dir.0, cy + far * label.dir.1);
            // To the side of the label nearest the slice.
            let (mx, my) = label.middle;
            let side = if (mx - edge.0).abs() > label.half.0 {
                (mx - label.half.0 * (mx - edge.0).signum(), my)
            } else {
                (mx, my - label.half.1 * (my - edge.1).signum())
            };
            look::stroke(&[edge, side], &chart.look().leader, ground, marks);
        }
    };
    // Those outside keep clear of one another.
    let mut taken: Vec<PieLabel> = Vec::new();
    for mut label in around {
        let home = label.middle;
        label.middle = clear_place(&label, &taken, (cx, cy), radius, room);
        lead(&label, home, marks);
        label.draw(ground, measure, marks);
        taken.push(label);
    }
    for mut label in put {
        let home = label.middle;
        if let Some(place) = chart.place(label.part) {
            let corner = (home.0 - label.half.0, home.1 - label.half.1);
            let (x, y) = place.from(corner);
            label.middle = (x + label.half.0, y + label.half.1);
        }
        // Over its slice it needs none.
        let (dx, dy) = (label.middle.0 - cx, (label.middle.1 - cy) / squash);
        let outside = dx.hypot(dy) > radius + label.out;
        if outside {
            lead(&label, home, marks);
        }
        let ground = if outside {
            ground
        } else {
            look::seen(marks, label.middle, ground)
        };
        label.draw(ground, measure, marks);
    }
}

/// A label of a slice (its place in the series, which way it is and how
/// far it is pulled out): which way from the middle of the pie the slice is,
/// where the label's middle is and how far its box reaches from there.
struct PieLabel {
    dir: (f32, f32),
    /// How far the slice is pulled out.
    out: f32,
    middle: (f32, f32),
    half: (f32, f32),
    /// Where a callout points: the edge of its slice.
    tip: Option<(f32, f32)>,
    lines: Vec<String>,
    look: (Lettering, Surface),
    part: Part,
}

impl PieLabel {
    fn draw(&self, ground: u32, measure: &dyn Fn(&str, f32, Face) -> f32, marks: &mut Vec<Mark>) {
        let (x, y) = (self.middle.0, self.middle.1 - self.half.1 + PAD.1);
        draw_label(
            &self.lines,
            x,
            y,
            Align::Center,
            &self.look,
            ground,
            measure,
            marks,
            self.part,
            None,
            self.tip,
        );
    }
}

/// The place nearest a label's own where it meets none of `taken`, nor
/// the pie, inside `(l, t, r, b)`.
fn clear_place(
    label: &PieLabel,
    taken: &[PieLabel],
    (cx, cy): (f32, f32),
    radius: f32,
    (l, t, r, b): (f32, f32, f32, f32),
) -> (f32, f32) {
    let free = |(x, y): (f32, f32)| {
        let nearest = (
            (cx - x).clamp(-label.half.0, label.half.0) + x - cx,
            (cy - y).clamp(-label.half.1, label.half.1) + y - cy,
        );
        nearest.0.hypot(nearest.1) >= radius
            && taken.iter().all(|t| {
                (t.middle.0 - x).abs() >= t.half.0 + label.half.0
                    || (t.middle.1 - y).abs() >= t.half.1 + label.half.1
            })
    };
    let home = label.middle;
    if free(home) {
        return home;
    }
    // Of so many none could be read.
    if taken.len() > 60 {
        return home;
    }
    let mut best: Option<(f32, (f32, f32))> = None;
    let step = 7.;
    for across in -40i32..=40 {
        for down in -24i32..=24 {
            let (dx, dy) = (across as f32 * step, down as f32 * step);
            let (x, y) = (home.0 + dx, home.1 + dy);
            // Better further away than on another side of the pie, where
            // its line would cross the others'.
            let (ox, oy) = (x - cx, y - cy);
            let turned = (ox * label.dir.0 + oy * label.dir.1) / ox.hypot(oy).max(1.);
            let far = dx.hypot(dy) + turned.clamp(-1., 1.).acos() * radius * 2.;
            let inside = x - label.half.0 >= l
                && x + label.half.0 <= r
                && y - label.half.1 >= t
                && y + label.half.1 <= b;
            if inside && best.is_none_or(|(d, _)| far < d) && free((x, y)) {
                best = Some((far, (x, y)));
            }
        }
    }
    best.map_or(home, |(_, place)| place)
}
