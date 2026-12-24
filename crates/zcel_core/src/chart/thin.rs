//! Charts of very many points, drawn with no more marks than their size
//! can show: a line of a hundred thousand points in a few hundred pixels
//! is as good as one through the highest and the lowest of each pixel,
//! and the window cannot draw one of so many corners at all.

use super::Mark;

/// Lines and shapes of fewer corners, and runs of fewer bars, stay as
/// they are.
const MANY: usize = 2000;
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
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{ChartForm, layout};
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
