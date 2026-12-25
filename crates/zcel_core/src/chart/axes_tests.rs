//! How axes run and cross, where their labels are, and what a blank cell
//! is drawn as: as Excel draws the same charts.

use super::*;
use crate::CellRef;

/// A book of `rows` in column B beside names, charted as `kind`.
fn drawn(kind: PlotKind, rows: &[&str], set: impl Fn(&mut Chart)) -> Vec<Mark> {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (row, text) in rows.iter().enumerate() {
        let row = row as u32;
        let name = format!("n{}", row + 1);
        book.set_input(sheet, CellRef::new(row, 0), &name).unwrap();
        book.set_input(sheet, CellRef::new(row, 1), text).unwrap();
    }
    let last = rows.len();
    let mut chart = Chart {
        plots: vec![Plot {
            kind,
            series: vec![Series {
                categories: Some(Source::reading(format!("Sheet1!$A$1:$A${last}"))),
                values: Some(Source::reading(format!("Sheet1!$B$1:$B${last}"))),
                fill: Some(FILL),
                ..Series::default()
            }],
            vary_colors: false,
            secondary: false,
            lines: Default::default(),
        }],
        ..Chart::default()
    };
    set(&mut chart);
    let measure = |text: &str, size: f32, _: bool| text.chars().count() as f32 * size * 0.5;
    layout(&chart, &book.chart_data(sheet, &chart), SIZE, &measure)
}

const FILL: u32 = 0x123456;
const SIZE: (f32, f32) = (400., 300.);

fn columns() -> PlotKind {
    PlotKind::Bar {
        horizontal: false,
        grouping: Grouping::Standard,
        gap: 1.,
        overlap: 0.,
    }
}

/// The bars, each as its top and its foot.
fn bars(marks: &[Mark]) -> Vec<(f32, f32)> {
    marks
        .iter()
        .filter_map(|m| match *m {
            Mark::Rect {
                y,
                h,
                w,
                fill: Some(_),
                ..
            } if w < SIZE.0 / 2. => Some((y, y + h)),
            _ => None,
        })
        .collect()
}

/// The texts, each with its place.
fn texts(marks: &[Mark]) -> Vec<(String, f32, f32)> {
    marks
        .iter()
        .filter_map(|m| match m {
            Mark::Text { x, y, text, .. } => Some((text.clone(), *x, *y)),
            _ => None,
        })
        .collect()
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.6
}

#[test]
fn a_logarithmic_axis_runs_in_powers_from_one_or_below() {
    let marks = drawn(columns(), &["0.5", "10", "1000", "-4", "0"], |c| {
        c.value_axis.log = Some(10.);
    });
    // The axis of Excel's: 0.1 to 1000, bars standing on 1.
    let texts = texts(&marks);
    let level = |label: &str| {
        let found = texts.iter().filter(|(text, ..)| text == label);
        found.map(|t| t.2).fold(f32::NAN, f32::max)
    };
    for (n, label) in ["0.1", "1", "10", "100", "1000"].into_iter().enumerate() {
        let step = level("10") - level("100");
        assert!(step > 10.);
        assert!(
            near(level("0.1") - level(label), step * n as f32),
            "{label}"
        );
    }
    let bars = bars(&marks);
    assert_eq!(bars.len(), 3, "none for what is not above zero");
    assert!(near(bars[1].1, bars[2].1), "they stand on one level");
    assert!(near(bars[0].0, bars[1].1), "and 0.5 hangs from it");
    let up = |n: usize| bars[n].1 - bars[n].0;
    assert!(near(up(2), up(1) * 3.));
}

#[test]
fn axes_cross_where_the_file_says() {
    let rows = ["4", "9", "-3", "12"];
    let at = |crosses| {
        let marks = drawn(columns(), &rows, |c| c.category_axis.crosses = crosses);
        bars(&marks)
    };
    // Bars stand on the crossing: above it upwards, below it down.
    let five = at(Crossing::At(5.));
    assert!(near(five[1].1, five[3].1) && near(five[0].0, five[1].1));
    assert!(near(five[2].0, five[1].1));
    let low = at(Crossing::Min);
    assert!(low.iter().all(|b| near(b.1, low[0].1)));
    let high = at(Crossing::Max);
    assert!(high.iter().all(|b| near(b.0, high[0].0)));
    // The value axis crosses the categories at the far side, with its
    // labels there.
    let x = |set: &dyn Fn(&mut Chart)| {
        let texts = texts(&drawn(columns(), &rows, set));
        texts.iter().find(|t| t.0 == "10").map(|t| t.1).unwrap()
    };
    assert!(x(&|_| ()) < 50.);
    assert!(x(&|c| c.value_axis.crosses = Crossing::Max) > 350.);
    assert!(x(&|c| c.value_axis.labels = LabelSide::High) > 350.);
}

#[test]
fn category_labels_sit_by_the_axis_or_along_a_side() {
    let level = |side| {
        let marks = drawn(columns(), &["4", "-9"], |c| c.category_axis.labels = side);
        let texts = texts(&marks);
        texts
            .iter()
            .filter(|t| t.0 == "n1" || t.0 == "n2")
            .map(|t| t.2)
            .next()
    };
    let near = level(LabelSide::Near).unwrap();
    assert!(near < level(LabelSide::Low).unwrap() - 40.);
    assert!(near > level(LabelSide::High).unwrap() + 40.);
    assert_eq!(level(LabelSide::None), None);
}

#[test]
fn a_blank_cell_is_a_gap_a_zero_or_passed_over() {
    let lines = |kind: PlotKind, blanks| -> Vec<usize> {
        drawn(kind, &["4", "6", "", "12", "7"], |c| {
            c.blanks = blanks;
            c.value_axis.gridlines = false;
            c.value_axis.max = Some(20.);
        })
        .iter()
        .filter_map(|m| match m {
            Mark::Line {
                points,
                color: FILL,
                ..
            } => Some(points.len()),
            _ => None,
        })
        .collect()
    };
    let line = || PlotKind::Line {
        grouping: Grouping::Standard,
        markers: false,
    };
    let scatter = || PlotKind::Scatter {
        lines: true,
        markers: false,
    };
    for kind in [line, scatter] {
        assert_eq!(lines(kind(), Blanks::Gap), [2, 2]);
        assert_eq!(lines(kind(), Blanks::Zero), [5]);
        assert_eq!(lines(kind(), Blanks::Joined), [4]);
    }
}

/// The names of an axis that crosses among the bars are read over them.
#[test]
fn what_an_axis_says_is_over_the_bars() {
    let marks = drawn(columns(), &["-10", "-20"], |_| {});
    let last_bar = marks
        .iter()
        .rposition(|m| {
            matches!(
                m,
                Mark::Rect {
                    fill: Some(FILL),
                    ..
                }
            )
        })
        .unwrap();
    let first_name = marks
        .iter()
        .position(|m| matches!(m, Mark::Text { text, .. } if text == "n1"))
        .unwrap();
    assert!(last_bar < first_name);
}

/// Whether every mark has a place.
fn placed(marks: &[Mark]) -> bool {
    let all = |values: &[f32]| values.iter().all(|v| v.is_finite());
    marks.iter().all(|m| match m {
        Mark::Rect { x, y, w, h, .. } => all(&[*x, *y, *w, *h]),
        Mark::Line { points, .. } | Mark::Polygon { points, .. } => {
            points.iter().all(|p| all(&[p.0, p.1]))
        }
        Mark::Text { x, y, .. } | Mark::Turned { x, y, .. } => all(&[*x, *y]),
    })
}

/// A file can give a crossing that is no number and a base no logarithm
/// has: the chart is drawn as if it said neither.
#[test]
fn a_crossing_and_a_base_that_are_no_numbers_are_passed_over() {
    let rows = ["1e308", "5", "-1e308"];
    let plain = drawn(columns(), &rows, |_| {});
    assert!(placed(&plain));
    let odd = drawn(columns(), &rows, |c| {
        c.value_axis.crosses = Crossing::At(f64::NAN);
        c.category_axis.crosses = Crossing::At(f64::INFINITY);
    });
    assert_eq!(odd, plain);
    let odd = drawn(columns(), &rows, |c| {
        c.value_axis.log = Some(1.000_000_000_000_000_2);
    });
    assert_eq!(odd, plain);
}

/// Bubbles at or below zero have no place on a logarithmic axis, as the
/// points of a scatter chart have none.
#[test]
fn bubbles_not_above_zero_are_left_off_a_logarithmic_axis() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (r, row) in ["0 3 1", "-2 4 2", "10 5 3", "100 0 4"].iter().enumerate() {
        for (c, text) in row.split(' ').enumerate() {
            let at = CellRef::new(r as u32, c as u32);
            book.set_input(sheet, at, text).unwrap();
        }
    }
    let range = crate::CellRange::new(CellRef::new(0, 0), CellRef::new(3, 2));
    let mut chart = book
        .chart_from_range(sheet, range, ChartForm::Bubble)
        .unwrap();
    let measure = |text: &str, size: f32, _: bool| text.chars().count() as f32 * size * 0.5;
    let circles = |chart: &Chart| {
        let marks = layout(chart, &book.chart_data(sheet, chart), SIZE, &measure);
        assert!(placed(&marks));
        let round = |m: &&Mark| matches!(m, Mark::Polygon { points, .. } if points.len() > 8);
        marks.iter().filter(round).count()
    };
    assert_eq!(circles(&chart), 4);
    chart.category_axis.log = Some(10.);
    assert_eq!(circles(&chart), 2);
    chart.value_axis.log = Some(10.);
    assert_eq!(circles(&chart), 1);
}
