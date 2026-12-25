//! Charts of very many points, drawn with no more marks than their size
//! can show: a line of a hundred thousand points in a few hundred pixels
//! is as good as one through the highest and the lowest of each pixel,
//! and the window cannot draw one of so many corners at all.

use super::{Mark, Span};

/// Lines and shapes of fewer corners, and runs of fewer bars, stay as
/// they are.
pub(super) const MANY: usize = 2000;
/// The most corners one line has; a longer one is drawn in pieces.
const LONGEST: usize = 8000;
/// Pixels in which corners and bars count as one place. The marks are
/// drawn larger than laid out at a zoom above 100%.
const PLACE: f32 = 0.25;

fn place(v: f32) -> i32 {
    (v / PLACE).floor() as i32
}

/// `points` with at most four of each run in one upright strip: the first,
/// the lowest, the highest and the last, in their order.
fn corners(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    for run in points.chunk_by(|a, b| place(a.0) == place(b.0)) {
        let by_height =
            |a: &(usize, &(f32, f32)), b: &(usize, &(f32, f32))| a.1.1.total_cmp(&b.1.1);
        let lowest = run.iter().enumerate().min_by(by_height);
        let highest = run.iter().enumerate().max_by(by_height);
        let mut kept: Vec<usize> = [lowest, highest]
            .into_iter()
            .flatten()
            .map(|(n, _)| n)
            .chain([0, run.len() - 1])
            .collect();
        kept.sort_unstable();
        kept.dedup();
        out.extend(kept.into_iter().map(|n| run[n]));
    }
    out
}

/// The bar both of two make when they are narrower than a place and stand
/// (`true`) or lie in the same one.
fn joined(a: &Mark, b: &Mark) -> Option<Mark> {
    let plain = |m: &Mark| match *m {
        Mark::Rect {
            x,
            y,
            w,
            h,
            fill: Some(fill),
            stroke: None,
        } => Some((x, y, w, h, fill)),
        _ => None,
    };
    let (a, b) = (plain(a)?, plain(b)?);
    let stand = a.2 < PLACE && b.2 < PLACE && place(a.0) == place(b.0);
    let lie = a.3 < PLACE && b.3 < PLACE && place(a.1) == place(b.1);
    if a.4 != b.4 || !(stand || lie) {
        return None;
    }
    let (x, y) = (a.0.min(b.0), a.1.min(b.1));
    Some(Mark::Rect {
        x,
        y,
        w: (a.0 + a.2).max(b.0 + b.2) - x,
        h: (a.1 + a.3).max(b.1 + b.3) - y,
        fill: Some(a.4),
        stroke: None,
    })
}

/// From where to where the slice from `from` to `to` of a whole turn is
/// drawn, `radius` round its middle: as it is; the whole of the place it
/// is in, where that is no wider than an eye can tell; and not at all in
/// the place of the one before, which is in `last`.
pub(super) fn slice(
    last: &mut Option<i64>,
    (from, to): (f64, f64),
    radius: f32,
) -> Option<(f64, f64)> {
    let places = std::f64::consts::TAU * f64::from(radius / PLACE);
    if (to - from) * places >= 1. || places <= 0. {
        *last = None;
        return Some((from, to));
    }
    let at = (from * places).floor();
    if last.replace(at as i64) == Some(at as i64) {
        return None;
    }
    Some((at / places, to.max((at + 1.) / places).min(1.)))
}

/// The least of a chart one of very many pieces of its piles takes, in
/// square pixels: with less, none of them can be told from the next.
const PIECE: f32 = 4.;

/// The pieces of piles, `spans` being those of each series category by
/// category, with those too low to see by themselves in one with the next
/// or, at the end of a pile, with the one before. A category is `wide`
/// pixels, and `at` is where a value is along the pile. Few stay as they
/// are.
pub(super) fn piles(spans: &[Vec<Span>], wide: f32, at: impl Fn(f64) -> f32) -> Vec<Vec<Span>> {
    let count = spans.first().map_or(0, Vec::len);
    if count * spans.len() <= MANY {
        return spans.to_vec();
    }
    let least = (PIECE / wide.max(0.01)).clamp(0.5, PIECE);
    let mut out = vec![vec![None; count]; spans.len()];
    for i in 0..count {
        // Each way from the foot: where the piece not yet drawn starts and
        // ends and whose it is, and which series the last one drawn is.
        let mut open: [Option<(f64, f64, usize)>; 2] = [None; 2];
        let mut drawn = [None; 2];
        for (n, series) in spans.iter().enumerate() {
            let Some((from, to)) = series.get(i).copied().flatten() else {
                continue;
            };
            let way = usize::from(to < from);
            let from = open[way].map_or(from, |o| o.0);
            if (at(to) - at(from)).abs() < least {
                open[way] = Some((from, to, n));
            } else {
                open[way] = None;
                drawn[way] = Some(n);
                out[n][i] = Some((from, to));
            }
        }
        for (open, drawn) in open.into_iter().zip(drawn) {
            let Some((from, to, n)) = open else { continue };
            match drawn {
                Some(last) => {
                    let piece: &mut Span = &mut out[last][i];
                    *piece = piece.map(|(from, _)| (from, to));
                }
                None => out[n][i] = Some((from, to)),
            }
        }
    }
    out
}

/// Of bars beside or behind one another, a category's each `strip` pixels
/// after the one before, those that reach furthest either way of each half
/// a pixel.
pub(super) fn rows(spans: &[Vec<Span>], strip: f32) -> Vec<Vec<Span>> {
    let many = (0.5 / strip.max(1e-4)).max(1.) as usize;
    if many == 1 {
        return spans.to_vec();
    }
    let count = spans.first().map_or(0, Vec::len);
    let mut out = vec![vec![None; count]; spans.len()];
    for from in (0..spans.len()).step_by(many) {
        let group = from..(from + many).min(spans.len());
        for i in 0..count {
            let ends = || group.clone().filter_map(|n| Some((n, spans[n][i]?.1)));
            let first = ends().min_by(|a, b| a.1.total_cmp(&b.1));
            let last = ends().max_by(|a, b| a.1.total_cmp(&b.1));
            // The lowest shows by itself where it is below the axis.
            for (n, _) in last.into_iter().chain(first.filter(|f| f.1 < 0.)) {
                out[n][i] = spans[n][i];
            }
        }
    }
    out
}

/// Cells to the pixel, each way, in which a shape hides another.
const CELLS: f32 = 2.;
/// A shape or a line of more corners hides nothing and is not hidden.
const OUTLINE: usize = 80;
/// Pixels in which one text is drawn, of very many.
const TEXT_PLACE: f32 = 3.;

/// One cell past the last of the largest chart [`seen`] looks at.
const FURTHEST: i32 = 8192 + 1;

/// The cell `v` is in, from one before the first to one past the last.
fn cell(v: f32) -> i32 {
    (v.floor() as i32).clamp(-1, FURTHEST)
}

/// The cells from `a` to `b` have their middles in, or the one between
/// them where none has.
fn span(a: f32, b: f32) -> std::ops::Range<i32> {
    let (a, b) = (a.min(b) * CELLS, a.max(b) * CELLS);
    // Past the largest chart there is one cell, which nothing covers.
    let held = |v: f32| ((v - 0.5).ceil() as i32).clamp(-1, FURTHEST);
    let (from, to) = (held(a), held(b));
    if from < to {
        from..to
    } else {
        let at = cell((a + b) / 2.);
        at..at + 1
    }
}

/// The cells `mark` covers, as runs along rows into `runs`; none for what
/// does not hide what is under it.
fn cells(mark: &Mark, runs: &mut Vec<(i32, std::ops::Range<i32>)>) {
    runs.clear();
    match mark {
        Mark::Rect {
            x,
            y,
            w,
            h,
            fill: Some(_),
            ..
        } => {
            let along = span(*x, x + w);
            runs.extend(span(*y, y + h).map(|row| (row, along.clone())));
        }
        Mark::Polygon { points, .. } if points.len() <= OUTLINE => {
            let ends = |of: fn(&(f32, f32)) -> f32| {
                let least = points.iter().map(of).fold(f32::INFINITY, f32::min);
                let most = points.iter().map(of).fold(f32::NEG_INFINITY, f32::max);
                (least, most)
            };
            let (top, foot) = ends(|p| p.1);
            if !(foot - top).is_finite() {
                return;
            }
            // Where each row's middle crosses the sides, side by side.
            let mut cuts: Vec<(i32, f32)> = Vec::new();
            for n in 0..points.len() {
                let (a, b) = (points[n], points[(n + 1) % points.len()]);
                let (high, low) = if a.1 <= b.1 { (a, b) } else { (b, a) };
                let held = |y: f32| ((y * CELLS - 0.5).ceil() as i32).clamp(-1, FURTHEST);
                let (from, to) = (held(high.1), held(low.1));
                cuts.extend((from..to).map(|row| {
                    let y = (row as f32 + 0.5) / CELLS;
                    let share = (y - high.1) / (low.1 - high.1);
                    (row, high.0 + (low.0 - high.0) * share)
                }));
            }
            cuts.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
            runs.extend(
                cuts.as_chunks::<2>()
                    .0
                    .iter()
                    .map(|[a, b]| (a.0, span(a.1, b.1))),
            );
            if runs.is_empty() {
                let (left, right) = ends(|p| p.0);
                let middle = (left + right) / 2.;
                runs.push((span(top, top).start, span(middle, middle)));
            }
        }
        Mark::Line { points, width, .. } if points.len() <= OUTLINE => {
            let half = width / 2.;
            for ends in points.windows(2) {
                let (a, b) = (ends[0], ends[1]);
                if a.1 == b.1 {
                    let along = span(a.0, b.0);
                    runs.extend(span(a.1 - half, a.1 + half).map(|r| (r, along.clone())));
                } else if a.0 == b.0 {
                    let across = span(a.0 - half, a.0 + half);
                    runs.extend(span(a.1, b.1).map(|r| (r, across.clone())));
                } else {
                    let far = (a.0 - b.0).abs().max((a.1 - b.1).abs()) * CELLS;
                    let steps = far.clamp(1., 1e4).ceil();
                    runs.extend((0..=steps as usize).map(|n| {
                        let share = n as f32 / steps;
                        let at = |a: f32, b: f32| cell((a + (b - a) * share) * CELLS);
                        let x = at(a.0, b.0);
                        (at(a.1, b.1), x..x + 1)
                    }));
                }
            }
        }
        _ => {}
    }
}

/// The cells of a chart that shapes drawn later cover, a bit each.
struct Covered {
    wide: i32,
    high: i32,
    words: usize,
    bits: Vec<u64>,
}

impl Covered {
    fn new(wide: i32, high: i32) -> Self {
        let words = (wide as usize).div_ceil(64);
        Self {
            wide,
            high,
            words,
            bits: vec![0; words * high as usize],
        }
    }

    /// Does `with` to each word a run lies in, with the bits of the run.
    fn each(
        &mut self,
        (row, along): &(i32, std::ops::Range<i32>),
        mut with: impl FnMut(&mut u64, u64),
    ) {
        let (a, z) = (along.start.max(0), along.end.min(self.wide));
        if *row < 0 || *row >= self.high || a >= z {
            return;
        }
        let from = *row as usize * self.words;
        let (a, z) = (a as usize, z as usize);
        for word in a / 64..=(z - 1) / 64 {
            let start = a.max(word * 64) - word * 64;
            let end = z.min(word * 64 + 64) - word * 64;
            let bits = (u64::MAX >> (64 - (end - start))) << start;
            with(&mut self.bits[from + word], bits);
        }
    }

    /// Whether the run is all on the chart.
    fn holds(&self, (row, along): &(i32, std::ops::Range<i32>)) -> bool {
        (0..self.high).contains(row) && along.start >= 0 && along.end <= self.wide
    }
}

/// `marks` without those that others drawn after them lie over, and with
/// one text of those that begin in one place. Of a small shape, a point's
/// marker, a sliver may show: the next one to show more has it.
fn seen(marks: Vec<Mark>) -> Vec<Mark> {
    // As large as a chart gets, and more is not worth its memory.
    const MOST: f32 = 8192.;
    const SMALL: i64 = 1024;
    let mut ends = (0f32, 0f32);
    let mut texts = 0;
    for mark in &marks {
        match mark {
            Mark::Rect { x, y, w, h, .. } => {
                ends = (ends.0.max(*x).max(x + w), ends.1.max(*y).max(y + h));
            }
            Mark::Polygon { points, .. } | Mark::Line { points, .. } => {
                for (x, y) in points {
                    ends = (ends.0.max(*x), ends.1.max(*y));
                }
            }
            Mark::Text { .. } => texts += 1,
            Mark::Turned { .. } => {}
        }
    }
    let size = |end: f32| (end * CELLS + 4.).min(MOST) as i32;
    let mut covered = Covered::new(size(ends.0), size(ends.1));
    let mut runs = Vec::new();
    let mut said = std::collections::HashSet::new();
    let mut out: Vec<Mark> = Vec::new();
    for mark in marks.into_iter().rev() {
        if let Mark::Text { x, y, .. } = &mark {
            let at = |v: &f32| (v / TEXT_PLACE).floor() as i32;
            if texts <= MANY || said.insert((at(x), at(y))) {
                out.push(mark);
            }
            continue;
        }
        cells(&mark, &mut runs);
        // A shape of many corners goes over the same cells many times.
        let long = |along: &std::ops::Range<i32>| i64::from(along.end - along.start);
        let all: i64 = runs.iter().map(|(_, along)| long(along)).sum();
        let spared = if all <= SMALL { all / 8 } else { 0 };
        let mut open = 0i64;
        let hidden = !runs.is_empty()
            && runs.iter().all(|run| {
                covered.each(run, |word, bits| {
                    open += i64::from((bits & !*word).count_ones());
                });
                open <= spared && covered.holds(run)
            });
        if !hidden {
            for run in &runs {
                covered.each(run, |word, bits| *word |= bits);
            }
            out.push(mark);
        }
    }
    out.reverse();
    out
}

/// `marks` with what no eye can tell apart drawn once.
pub(super) fn thinned(marks: Vec<Mark>) -> Vec<Mark> {
    let many = marks.len() > MANY;
    let mut out: Vec<Mark> = Vec::with_capacity(marks.len().min(MANY));
    for mark in marks {
        match mark {
            Mark::Line {
                points,
                color,
                width,
            } if points.len() > MANY => {
                let points = corners(&points);
                let mut from = 0;
                while from + 1 < points.len() {
                    let to = (from + LONGEST).min(points.len());
                    out.push(Mark::Line {
                        points: points[from..to].to_vec(),
                        color,
                        width,
                    });
                    from = to - 1;
                }
            }
            Mark::Polygon { points, fill } if points.len() > MANY => out.push(Mark::Polygon {
                points: corners(&points),
                fill,
            }),
            mark => match out.last().filter(|_| many).and_then(|l| joined(l, &mark)) {
                Some(both) => {
                    out.pop();
                    out.push(both);
                }
                None => out.push(mark),
            },
        }
    }
    if out.len() > MANY { seen(out) } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{ChartForm, layout, solid::BarShape};
    use crate::{Book, CellRange, CellRef, SheetId};

    fn drawn(form: ChartForm) -> Vec<Mark> {
        const ROWS: u32 = 30_000;
        let mut book = Book::new();
        let sheet: SheetId = book.first_sheet();
        for row in 0..ROWS {
            // One value stands out.
            let value = if row == 17_321 {
                5000
            } else {
                row * 7919 % 100
            };
            let at = CellRef::new(row, 0);
            book.set_input(sheet, at, &value.to_string()).unwrap();
        }
        let range = CellRange::new(CellRef::new(0, 0), CellRef::new(ROWS - 1, 0));
        let chart = book.chart_from_range(sheet, range, form).unwrap();
        let data = book.chart_data(sheet, &chart);
        layout(&chart, &data, (480., 288.), &|t, s, _| {
            t.len() as f32 * s / 2.
        })
    }

    #[test]
    fn a_line_of_very_many_points_is_short_enough_to_draw_and_keeps_its_peak() {
        let marks = drawn(ChartForm::Line);
        let lines: Vec<&Vec<(f32, f32)>> = marks
            .iter()
            .filter_map(|m| match m {
                Mark::Line { points, .. } if points.len() > 100 => Some(points),
                _ => None,
            })
            .collect();
        assert!(!lines.is_empty());
        assert!(lines.iter().all(|l| l.len() <= LONGEST));
        let heights = || lines.iter().flat_map(|l| l.iter().map(|p| p.1));
        let top = heights().fold(f32::INFINITY, f32::min);
        let foot = heights().fold(f32::NEG_INFINITY, f32::max);
        assert!(foot - top > 100., "the peak is there");
    }

    #[test]
    fn very_many_bars_are_drawn_as_the_chart_is_wide() {
        for form in [ChartForm::ClusteredColumn, ChartForm::ClusteredBar] {
            let marks = drawn(form);
            assert!(marks.len() < 5000, "{form:?}: {}", marks.len());
        }
    }

    /// Pies, funnels, waterfalls and points marked one by one, too.
    #[test]
    fn very_many_points_of_any_kind_are_drawn_as_the_chart_is_large() {
        for form in [
            ChartForm::LineMarkers,
            ChartForm::Scatter,
            ChartForm::Pie,
            ChartForm::Doughnut,
            ChartForm::Waterfall,
            ChartForm::Funnel,
            ChartForm::Sunburst,
        ] {
            let marks = drawn(form);
            assert!(marks.len() < 9000, "{form:?}: {}", marks.len());
        }
    }

    /// Piles of very many pieces, flat and in three dimensions, are of no
    /// more than can be told apart, and end where they did.
    #[test]
    fn piles_of_very_many_pieces_are_drawn_in_as_many_as_can_be_seen() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for row in 0..300u32 {
            for col in 0..255 {
                let value = 1 + (row * 7919 + col * 31) % 100;
                let at = CellRef::new(row, col);
                book.set_input(sheet, at, &value.to_string()).unwrap();
            }
        }
        let range = CellRange::new(CellRef::new(0, 0), CellRef::new(299, 254));
        for (form, shape) in [
            ChartForm::StackedColumn,
            ChartForm::PercentBar,
            ChartForm::Stacked3dColumn,
            ChartForm::Percent3dBar,
            ChartForm::Clustered3dColumn,
        ]
        .into_iter()
        .flat_map(|form| {
            [BarShape::Box, BarShape::Cylinder, BarShape::ConeToMax].map(|s| (form, s))
        }) {
            let mut chart = book.chart_from_range(sheet, range, form).unwrap();
            match &mut chart.view {
                Some(view) => view.shape = shape,
                None if shape == BarShape::Box => {}
                None => continue,
            }
            assert_eq!(chart.plots[0].series.len(), 255);
            chart.legend = None;
            let data = book.chart_data(sheet, &chart);
            let size = (480., 288.);
            let marks = layout(&chart, &data, size, &|t, s, _| t.len() as f32 * s / 2.);
            assert!(marks.len() < 40_000, "{form:?} {shape:?}: {}", marks.len());
        }
        let pile: Vec<Vec<Span>> = (0..3000)
            .map(|n| vec![Some((f64::from(n), f64::from(n + 1)))])
            .collect();
        let drawn = piles(&pile, 8., |v| v as f32 / 100.);
        let pieces: Vec<(f64, f64)> = drawn.iter().filter_map(|s| s[0]).collect();
        assert!(pieces.len() < 62 && pieces.windows(2).all(|p| p[0].1 == p[1].0));
        assert_eq!((pieces[0].0, pieces.last().unwrap().1), (0., 3000.));
        // Of ten bars in one half pixel, the highest and the lowest.
        let bars: Vec<Vec<Span>> = [3., 9., -4., 5., 1., -7., 2., 8., 6., 4.]
            .map(|to| vec![Some((0., to))])
            .to_vec();
        let drawn = rows(&bars, 0.05);
        let kept: Vec<usize> = (0..10).filter(|n| drawn[*n][0].is_some()).collect();
        assert_eq!(kept, [1, 5]);
    }

    #[test]
    fn what_lies_under_others_is_left_out() {
        let square = |x: f32, color: u32| Mark::Polygon {
            points: vec![(x, 10.), (x + 7., 10.), (x + 7., 17.), (x, 17.)],
            fill: color,
        };
        let marks = vec![square(3., 1), square(20., 2), square(3., 3), square(5., 4)];
        // The first is under the third, which the fourth covers in part.
        assert_eq!(seen(marks.clone()), marks[1..]);
    }

    /// A mark that reaches far past the chart costs no more than one
    /// that ends at its edge, and is still drawn.
    #[test]
    fn a_mark_far_larger_than_the_chart_is_looked_at_as_far_as_the_chart_goes() {
        let dot = |n: usize| Mark::Rect {
            x: (n % 100) as f32,
            y: (n / 100) as f32,
            w: 1.,
            h: 1.,
            fill: Some(n as u32),
            stroke: None,
        };
        let mut marks: Vec<Mark> = (0..MANY + 10).map(dot).collect();
        let huge = Mark::Rect {
            x: -1e30,
            y: -1e30,
            w: 2e30,
            h: 2e30,
            fill: Some(7),
            stroke: None,
        };
        let stroke = Mark::Line {
            points: vec![(5., -3e9), (5., 3e9)],
            color: 0,
            width: 1.,
        };
        let shape = Mark::Polygon {
            points: vec![(0., -2e9), (50., 2e9), (-50., 2e9)],
            fill: 9,
        };
        marks.insert(0, shape.clone());
        marks.insert(0, stroke.clone());
        marks.insert(0, huge.clone());
        let seen = seen(marks);
        assert!(seen.contains(&huge) && seen.contains(&stroke) && seen.contains(&shape));
    }

    /// Nothing that counts cells runs over, however large what is drawn.
    #[test]
    fn shapes_of_any_size_are_counted() {
        let dot = |n: usize| Mark::Rect {
            x: (n % 100) as f32,
            y: (n / 100) as f32,
            w: 1.,
            h: 1.,
            fill: Some(n as u32),
            stroke: None,
        };
        let line = |points: Vec<(f32, f32)>| Mark::Line {
            points,
            color: 0,
            width: 1.,
        };
        // Over the whole of the largest chart forty times.
        let folds = (0..OUTLINE)
            .map(|n| ([-1e6, 1e6, 1e6, -1e6][n % 4], [-1e6, -1e6, 1e6, 1e6][n % 4]))
            .collect();
        let mut marks: Vec<Mark> = (0..MANY + 10).map(dot).collect();
        marks.extend([
            Mark::Polygon {
                points: folds,
                fill: 9,
            },
            line(vec![(0., 0.), (3e9, 4e9)]),
            line(vec![(3e9, 0.), (3e9, 5.)]),
            line(vec![(0., 3e9), (5., 3e9)]),
        ]);
        assert!(seen(marks).len() > 3);
    }

    /// Every kind of chart, at sizes no window has but a file can give.
    #[test]
    fn a_chart_of_any_kind_is_laid_out_at_any_size() {
        let mut book = Book::new();
        let sheet: SheetId = book.first_sheet();
        for row in 0..1200u32 {
            let value = (row * 7919 % 1000).to_string();
            for col in 0..4 {
                let at = CellRef::new(row, col);
                book.set_input(sheet, at, &value).unwrap();
            }
        }
        let many = [
            ChartForm::Histogram,
            ChartForm::ClusteredBar,
            ChartForm::LineMarkers,
            ChartForm::Area3d,
        ];
        for (rows, forms) in [(6, &ChartForm::ALL[..]), (1200, &many)] {
            let range = CellRange::new(CellRef::new(0, 0), CellRef::new(rows - 1, 3));
            for &form in forms {
                let Some(chart) = book.chart_from_range(sheet, range, form) else {
                    continue;
                };
                let data = book.chart_data(sheet, &chart);
                for size in [(1e6, 1e6), (1e9, 300.), (300., 1e9), (1e30, 1e30)] {
                    layout(&chart, &data, size, &|t, s, _| t.len() as f32 * s / 2.);
                }
            }
        }
    }

    #[test]
    fn what_is_not_many_stays_as_it_is() {
        let line = Mark::Line {
            points: vec![(0., 0.), (0.01, 5.), (0.02, 1.)],
            color: 0,
            width: 1.,
        };
        assert_eq!(thinned(vec![line.clone()]), [line]);
    }
}
