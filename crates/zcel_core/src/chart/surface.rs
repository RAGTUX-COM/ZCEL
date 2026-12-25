//! Surface charts seen from above: the values of the series as heights
//! over a grid of categories and series, coloured in bands between the
//! value axis' steps (a contour), or only the lines between the bands and
//! those of the grid (a wireframe).

use super::Face;
use super::{Align, Chart, ChartData, Mark, PlotKind, axis_label, axis_scale, look, steps};

/// The most cells drawn across: a chart is not wider than so many it can
/// show apart.
const CELLS: usize = 200;

/// A point of the surface: where it is and how high.
type Point = ((f32, f32), f64);

/// The value axis of a surface: where it starts and ends and the step
/// between its bands.
fn scale(chart: &Chart, data: &ChartData) -> (f64, f64, f64) {
    scale_in(chart, data, 7)
}

/// [`scale`] in `most` steps or fewer.
pub(super) fn scale_in(chart: &Chart, data: &ChartData, most: u32) -> (f64, f64, f64) {
    let (lo, hi) = data
        .plots
        .iter()
        .flatten()
        // Excel takes a blank cell as zero.
        .flat_map(|s| s.values.iter().map(|v| v.unwrap_or(0.)))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(v), hi.max(v))
        });
    axis_scale(lo, hi, &chart.value_axis, 0., most)
}

/// The colour of band `n` of `count`: the palette's for a point of its
/// place, as Excel writes them.
pub(super) fn band_color(chart: &Chart, n: usize, count: usize) -> u32 {
    chart
        .automatic_point_tone(n as u32, count as u32)
        .rgb(&chart.accents)
}

/// The bands of a surface chart for its legend: the values each covers
/// ("0-10") and its colour.
pub(super) fn bands(chart: &Chart, data: &ChartData) -> Vec<(String, u32)> {
    let scale = scale(chart, data);
    let ticks = steps(scale);
    let label = |v| axis_label(&chart.value_axis, data.value_format.as_ref(), scale.2, v);
    let count = ticks.len() - 1;
    ticks
        .windows(2)
        .enumerate()
        .map(|(n, pair)| {
            (
                format!("{}-{}", label(pair[0]), label(pair[1])),
                band_color(chart, n, count),
            )
        })
        .collect()
}

/// The part of the shape `points` whose heights are at least `from`.
fn above(points: &[Point], from: f64) -> Vec<Point> {
    let mut out = Vec::new();
    for (i, &a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        if a.1 >= from {
            out.push(a);
        }
        if (a.1 >= from) != (b.1 >= from) {
            out.push((crossing(a, b, from), from));
        }
    }
    out
}

/// Where the line from `a` to `b` is `v` high.
fn crossing(a: Point, b: Point, v: f64) -> (f32, f32) {
    let k = ((v - a.1) / (b.1 - a.1)) as f32;
    (a.0.0 + (b.0.0 - a.0.0) * k, a.0.1 + (b.0.1 - a.0.1) * k)
}

/// Draws a surface chart in a box: categories along the bottom, series
/// up the right side, the first at the bottom.
pub(super) fn draw(
    chart: &Chart,
    data: &ChartData,
    (l, t, r, b): (f32, f32, f32, f32),
    measure: &dyn Fn(&str, f32, Face) -> f32,
    marks: &mut Vec<Mark>,
) {
    let PlotKind::Surface { wireframe } = chart.plots[0].kind else {
        return;
    };
    let series = &data.plots[0];
    let empty = Vec::new();
    let categories = series
        .iter()
        .map(|s| &s.categories)
        .max_by_key(|c| c.len())
        .unwrap_or(&empty);
    let count = series.iter().map(|s| s.values.len()).max().unwrap_or(0);
    // A surface lies between points: one line of them has none.
    if series.len() < 2 || count < 2 {
        return;
    }
    let looks = &chart.look().axes;
    let text = looks[0].text;
    let line = text.line();
    let names = series
        .iter()
        .map(|s| text.width(&s.name, measure))
        .fold(0., f32::max)
        .min((r - l) * 0.3);
    let labelled = !chart.category_axis.deleted;
    let (l, r) = (l + 16., r - names - 14.);
    let (t, b) = (t + line / 2., if labelled { b - line - 8. } else { b - 4. });
    if r - l < 8. || b - t < 8. {
        return;
    }
    // Categories and series are as far apart as each other, as Excel's
    // floor of the chart has them.
    let wide = ((b - t) * count as f32 / series.len() as f32).min(r - l);
    let middle = (l + r) / 2.;
    let (l, r) = (middle - wide / 2., middle + wide / 2.);
    let x_at = |i: usize| l + (r - l) * i as f32 / (count - 1) as f32;
    let y_at = |n: usize| b - (b - t) * n as f32 / (series.len() - 1) as f32;
    let scale = scale(chart, data);
    let (v0, v1, _) = scale;
    let ticks = steps(scale);
    let bands = ticks.len() - 1;
    let color = |n: usize| band_color(chart, n.min(bands - 1), bands);
    let point = |i: usize, n: usize| -> Point {
        let v = series[n].values.get(i).copied().flatten().unwrap_or(0.);
        ((x_at(i), y_at(n)), v.clamp(v0.min(v1), v0.max(v1)))
    };

    // The points across, fewer than there are when they are too many to
    // tell apart, and the last always.
    let every = count.div_ceil(CELLS).max(1);
    let mut across: Vec<usize> = (0..count).step_by(every).collect();
    if across.last() != Some(&(count - 1)) {
        across.push(count - 1);
    }
    let mut contours = Vec::new();
    for n in 1..series.len() {
        for pair in across.windows(2) {
            let (low, high) = (point(pair[0], n - 1), point(pair[1], n - 1));
            let (top, far) = (point(pair[0], n), point(pair[1], n));
            // Each cell is two flat triangles, folded along its higher
            // diagonal, as Excel folds them.
            let triangles = if low.1 + far.1 > high.1 + top.1 {
                [[low, high, far], [low, far, top]]
            } else {
                [[low, high, top], [high, far, top]]
            };
            for triangle in triangles {
                for (k, tick) in ticks.iter().enumerate().take(bands) {
                    let part = if k == 0 {
                        triangle.to_vec()
                    } else {
                        above(&triangle, *tick)
                    };
                    if part.len() < 3 {
                        continue;
                    }
                    if !wireframe {
                        let mut points: Vec<(f32, f32)> = part.iter().map(|p| p.0).collect();
                        marks.push(Mark::Polygon {
                            points: points.clone(),
                            fill: color(k),
                        });
                        // Its edge too, so that no ground shows between
                        // it and the next.
                        points.push(points[0]);
                        marks.push(Mark::Line {
                            points,
                            color: color(k),
                            width: 0.75,
                        });
                    } else if k > 0 {
                        // The edge between two bands, in the lower one's
                        // colour.
                        let ends: Vec<(f32, f32)> = (0..3)
                            .filter_map(|e| {
                                let (a, b) = (triangle[e], triangle[(e + 1) % 3]);
                                ((a.1 >= *tick) != (b.1 >= *tick)).then(|| crossing(a, b, *tick))
                            })
                            .collect();
                        if ends.len() == 2 && ends[0] != ends[1] {
                            contours.push(Mark::Line {
                                points: ends,
                                color: color(k - 1),
                                width: 1.,
                            });
                        }
                    }
                }
            }
        }
    }
    if wireframe {
        // The grid's lines, each stretch in the colour of its band.
        let mut stretch = |a: Point, b: Point| {
            let mut cuts = vec![a];
            let mut inner: Vec<f64> = ticks
                .iter()
                .copied()
                .filter(|v| *v > a.1.min(b.1) && *v < a.1.max(b.1))
                .collect();
            if a.1 > b.1 {
                inner.reverse();
            }
            cuts.extend(inner.into_iter().map(|v| (crossing(a, b, v), v)));
            cuts.push(b);
            for pair in cuts.windows(2) {
                let middle = (pair[0].1 + pair[1].1) / 2.;
                let band = ticks[1..bands].iter().filter(|t| middle >= **t).count();
                marks.push(Mark::Line {
                    points: vec![pair[0].0, pair[1].0],
                    color: color(band),
                    width: 1.,
                });
            }
        };
        for n in 0..series.len() {
            for pair in across.windows(2) {
                stretch(point(pair[0], n), point(pair[1], n));
            }
        }
        for n in 1..series.len() {
            for &i in &across {
                stretch(point(i, n - 1), point(i, n));
            }
        }
        marks.append(&mut contours);
    }

    let frame = [(l, t), (l, b), (r, b), (r, t), (l, t)];
    look::stroke(&frame, &looks[1].gridlines, chart.ground(), marks);
    if labelled {
        let widest = text.widest(categories, measure);
        let every = every_fitting(widest + 6., (r - l) / (count - 1) as f32);
        for (i, name) in categories.iter().enumerate().take(count).step_by(every) {
            if name.is_empty() {
                continue;
            }
            marks.push(text.mark(x_at(i), b + 6., name, Align::Center));
        }
    }
    let every = every_fitting(line, (b - t) / (series.len() - 1) as f32);
    for (n, s) in series.iter().enumerate().step_by(every) {
        marks.push(text.mark(r + 6., y_at(n) - line / 2., &s.name, Align::Start));
    }
}

/// Which labels fit, `room` long each, with `apart` between them: every
/// one, every second...
fn every_fitting(room: f32, apart: f32) -> usize {
    ((room / apart).ceil() as usize).max(1)
}
