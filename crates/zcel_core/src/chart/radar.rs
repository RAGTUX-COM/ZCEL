//! Radar charts: the categories around a middle, each series a line (or
//! a filled shape) through its values on them.

use super::decor::{self, Anchor, Placed};
use super::{
    Align, Chart, ChartData, GRID, LABEL_SIZE, LINE, Mark, PlotKind, TEXT, axis_label, axis_scale,
    dot, line_width, runs, series_color, steps,
};

/// Draws a radar chart in a box: rings of gridlines, a corner for each
/// category, the series over them and the values up the first category.
pub(super) fn draw(
    chart: &Chart,
    data: &ChartData,
    (l, t, r, b): (f32, f32, f32, f32),
    measure: &dyn Fn(&str, f32, bool) -> f32,
    marks: &mut Vec<Mark>,
) {
    let all = || data.plots.iter().flatten();
    let empty = Vec::new();
    let categories = all()
        .map(|s| &s.categories)
        .max_by_key(|c| c.len())
        .unwrap_or(&empty);
    let count = all()
        .map(|s| s.values.len())
        .max()
        .unwrap_or(0)
        .max(categories.len());
    if count == 0 {
        return;
    }
    let (lo, hi) = all()
        .flat_map(|s| s.values.iter().flatten())
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(*v), hi.max(*v))
        });
    // The rings end at the last value's step: no room is left above it.
    let scale = axis_scale(lo, hi, &chart.value_axis, 0.);
    let (v0, v1, step) = scale;

    let line = LABEL_SIZE * LINE;
    let labelled = !chart.category_axis.deleted;
    let widest = if labelled {
        categories
            .iter()
            .map(|c| measure(c, LABEL_SIZE, false))
            .fold(0., f32::max)
            .min((r - l) * 0.3)
    } else {
        0.
    };
    let around = if labelled { line + 4. } else { 2. };
    let radius = ((r - l) / 2. - widest - 8.).min((b - t) / 2. - around);
    if radius < 4. {
        return;
    }
    let (cx, cy) = ((l + r) / 2., (t + b) / 2.);
    // Clockwise from the top, as Excel goes round.
    let at = |i: usize, share: f32| {
        let angle = i as f32 / count as f32 * std::f32::consts::TAU;
        (
            cx + radius * share * angle.sin(),
            cy - radius * share * angle.cos(),
        )
    };
    let share = |v: f64| (((v - v0) / (v1 - v0)) as f32).clamp(0., 1.);
    let ring = |share: f32| -> Vec<(f32, f32)> { (0..=count).map(|i| at(i, share)).collect() };

    let ticks = steps(scale);
    if chart.value_axis.gridlines {
        for v in ticks.iter().skip(1) {
            marks.push(Mark::Line {
                points: ring(share(*v)),
                color: GRID,
                width: 1.,
            });
        }
    }
    if labelled {
        for (i, text) in categories.iter().enumerate().filter(|(_, t)| !t.is_empty()) {
            let (x, y) = at(i, 1.);
            let (dx, dy) = ((x - cx) / radius, (y - cy) / radius);
            let align = if dx.abs() < 0.05 {
                Align::Center
            } else if dx > 0. {
                Align::Start
            } else {
                Align::End
            };
            marks.push(Mark::Text {
                x: x + dx * 6.,
                y: y + dy * (line / 2. + 3.) - line / 2.,
                text: text.clone(),
                size: LABEL_SIZE,
                bold: false,
                color: TEXT,
                align,
            });
        }
    }

    let mut placed = Vec::new();
    for (p, (plot, series)) in chart.plots.iter().zip(&data.plots).enumerate() {
        let PlotKind::Radar { markers, filled } = plot.kind else {
            continue;
        };
        for (n, (s, d)) in plot.series.iter().zip(series).enumerate() {
            let color = series_color(chart, plot, s);
            let point = |i: usize, v: f64| at(i, share(v));
            placed.extend(d.values.iter().enumerate().filter_map(|(i, v)| {
                let (x, y) = point(i, (*v)?);
                Some(Placed {
                    plot: p,
                    series: n,
                    point: i,
                    anchor: Anchor::Point {
                        x,
                        y,
                        centred: false,
                    },
                })
            }));
            if filled {
                // A category with no value is one at the middle.
                marks.push(Mark::Polygon {
                    points: (0..count)
                        .map(|i| point(i, d.values.get(i).copied().flatten().unwrap_or(v0)))
                        .collect(),
                    fill: color,
                });
                continue;
            }
            let spans: Vec<_> = (0..count)
                .map(|i| d.values.get(i).copied().flatten().map(|v| (0., v)))
                .collect();
            let whole = spans.iter().all(Option::is_some);
            for run in runs(&spans) {
                let mut points: Vec<(f32, f32)> =
                    run.iter().map(|&(i, (_, v))| point(i, v)).collect();
                if s.markers.unwrap_or(markers) {
                    marks.extend(points.iter().map(|at| dot(*at, 3.5, color)));
                }
                // Round to where it started, unless a value is missing.
                if whole {
                    points.extend(points.first().copied());
                }
                if !s.no_line && points.len() > 1 {
                    marks.push(Mark::Line {
                        points,
                        color,
                        width: line_width(s),
                    });
                }
            }
        }
    }
    if !chart.value_axis.deleted {
        for v in &ticks {
            let (x, y) = at(0, share(*v));
            marks.push(Mark::Text {
                x: x - 8.,
                y: y - line / 2.,
                text: axis_label(&chart.value_axis, data.value_format.as_ref(), step, *v),
                size: LABEL_SIZE,
                bold: false,
                color: TEXT,
                align: Align::End,
            });
        }
    }
    decor::draw_labels(false, chart, data, &placed, marks);
}
