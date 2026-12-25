//! Radar charts: the categories around a middle, each series a line (or
//! a filled shape) through its values on them.

use super::Face;
use super::decor::{self, Anchor, Placed};
use super::parts::{self, Part};
use super::{
    Align, Blanks, Chart, ChartData, Mark, PlotKind, as_zero, axis_label, axis_scale, look,
    runs_joined, steps, steps_up,
};

/// Draws a radar chart in a box: rings of gridlines, a corner for each
/// category, the series over them and the values up the first category.
pub(super) fn draw(
    chart: &Chart,
    data: &ChartData,
    (l, t, r, b): (f32, f32, f32, f32),
    measure: &dyn Fn(&str, f32, Face) -> f32,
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
    let [text, value_look, ..] = &chart.look().axes;
    let ground = chart.ground();
    let line = text.text.line();
    let labelled = !chart.category_axis.deleted;
    let widest = if labelled {
        text.text.widest(categories, measure).min((r - l) * 0.3)
    } else {
        0.
    };
    let around = if labelled { line + 4. } else { 2. };
    let radius = ((r - l) / 2. - widest - 8.).min((b - t) / 2. - around);
    if radius < 4. {
        return;
    }
    let scale = axis_scale(lo, hi, &chart.value_axis, 0., steps_up(radius));
    let (v0, v1, step) = scale;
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

    let around = (cx - radius, cy - radius, radius * 2., radius * 2.);
    parts::note_box(Part::PlotArea, around);
    let ticks = steps(scale);
    if chart.value_axis.gridlines {
        let part = Part::Gridlines {
            axis: 1,
            minor: false,
        };
        for v in ticks.iter().skip(1) {
            look::stroke(&ring(share(*v)), &value_look.gridlines, ground, marks);
            parts::note_line(part, &ring(share(*v)), value_look.gridlines.width);
        }
    }
    if labelled {
        for (i, name) in categories.iter().enumerate().filter(|(_, t)| !t.is_empty()) {
            let (x, y) = at(i, 1.);
            let (dx, dy) = ((x - cx) / radius, (y - cy) / radius);
            let align = if dx.abs() < 0.05 {
                Align::Center
            } else if dx > 0. {
                Align::Start
            } else {
                Align::End
            };
            let top = y + dy * (line / 2. + 3.) - line / 2.;
            marks.push(text.text.mark(x + dx * 6., top, name, align));
        }
    }

    let mut placed = Vec::new();
    for (p, (plot, series)) in chart.plots.iter().zip(&data.plots).enumerate() {
        let PlotKind::Radar { markers, filled } = plot.kind else {
            continue;
        };
        for (n, (s, d)) in plot.series.iter().zip(series).enumerate() {
            let body = chart.body(plot, s);
            let point = |i: usize, v: f64| at(i, share(v));
            placed.extend(d.values.iter().enumerate().filter_map(|(i, v)| {
                let (x, y) = point(i, (*v)?);
                parts::note_dot(s.index, i, (x, y), 3.5);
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
                let points: Vec<(f32, f32)> = (0..count)
                    .map(|i| point(i, d.values.get(i).copied().flatten().unwrap_or(v0)))
                    .collect();
                look::paint(&points, &body, ground, marks);
                parts::note(Part::Series(s.index), || parts::Shape::Area {
                    corners: Vec::new(),
                    points: points.clone(),
                });
                continue;
            }
            let zero = as_zero(chart, &plot.kind).then_some(0.);
            let spans: Vec<_> = (0..count)
                .map(|i| d.values.get(i).copied().flatten().or(zero))
                .map(|v| v.map(|v| (0., v)))
                .collect();
            let whole = spans.iter().all(Option::is_some) || chart.blanks == Blanks::Joined;
            let mut all = runs_joined(&spans, chart.blanks == Blanks::Joined);
            // The last goes on to the first, round the top.
            if !whole
                && all.len() > 1
                && spans.first().is_some_and(Option::is_some)
                && spans.last().is_some_and(Option::is_some)
            {
                let mut last = all.pop().unwrap_or_default();
                last.append(&mut all[0]);
                all[0] = last;
            }
            for run in all {
                let points: Vec<(f32, f32)> = run.iter().map(|&(i, (_, v))| point(i, v)).collect();
                // Round to where it started, unless a value is missing.
                let mut path = points.clone();
                if whole {
                    path.extend(points.first().copied());
                }
                look::cast_line(&path, &body, ground, marks);
                look::paint_line(&path, &body, ground, marks);
                parts::note_line(Part::Series(s.index), &path, 3.);
                if let Some(marker) = chart.marker(plot, s, markers) {
                    for at in &points {
                        look::paint_marker(*at, &marker, ground, marks);
                    }
                }
            }
        }
    }
    if !chart.value_axis.deleted {
        for v in &ticks {
            let (x, y) = at(0, share(*v));
            let label = axis_label(&chart.value_axis, data.value_format.as_ref(), step, *v);
            let text = &value_look.text;
            marks.push(text.mark(x - 8., y - text.line() / 2., &label, Align::End));
            parts::note_text(Part::Axis(1), marks, (2., 0.), measure);
        }
    }
    decor::draw_labels(false, chart, data, &placed, measure, marks);
}
