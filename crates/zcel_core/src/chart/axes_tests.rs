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

/// The chart of two series, `rows` of a value of each, as `kind`.
fn piled(kind: PlotKind, rows: &[(f64, f64)], set: impl Fn(&mut Chart)) -> Vec<Mark> {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (row, (a, b)) in rows.iter().enumerate() {
        for (col, v) in [(1, a), (2, b)] {
            let at = CellRef::new(row as u32, col);
            book.set_input(sheet, at, &v.to_string()).unwrap();
        }
    }
    let last = rows.len();
    let series = [("B", FILL), ("C", FILL + 1)].map(|(col, fill)| Series {
        values: Some(Source::reading(format!("Sheet1!${col}$1:${col}${last}"))),
        fill: Some(fill),
        line: Some(fill),
        ..Series::default()
    });
    let mut chart = Chart {
        plots: vec![Plot {
            kind,
            series: series.into(),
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

/// The labels of the values, from the foot up.
fn shares(marks: &[Mark]) -> Vec<String> {
    let mut all = texts(marks);
    all.retain(|t| t.0.ends_with('%'));
    all.sort_by(|a, b| b.2.total_cmp(&a.2));
    all.into_iter().map(|t| t.0).collect()
}

fn piles(grouping: Grouping) -> PlotKind {
    PlotKind::Bar {
        horizontal: false,
        grouping,
        gap: 1.,
        overlap: 1.,
    }
}

const MIXED: [(f64, f64); 4] = [(10., -30.), (1., 99.), (25., -5.), (35., 20.)];

/// The axis of shares goes as far as they do, as any other's, but with no
/// room beyond them.
#[test]
fn an_axis_of_shares_goes_as_far_as_they_do() {
    let percent = Grouping::PercentStacked;
    let plain = piled(piles(percent), &MIXED, |_| ());
    let all = shares(&plain);
    assert_eq!((&*all[0], &*all[1]), ("-80%", "-60%"));
    assert_eq!(all.last().unwrap(), "100%");
    // Lines go on from one another, up or down.
    let markers = false;
    let grouping = percent;
    let lines = piled(PlotKind::Line { grouping, markers }, &MIXED, |_| ());
    assert_eq!(shares(&lines)[0], "-60%");
    let near = [(95., 5.), (97., 3.), (92., 8.), (96., 4.)];
    let all = shares(&piled(piles(percent), &near, |_| ()));
    assert_eq!((&*all[0], &*all[1]), ("88%", "90%"));
    // And as it is told to.
    let told = piled(piles(percent), &MIXED, |c| {
        (c.value_axis.min, c.value_axis.max) = (Some(0.), Some(0.5));
        c.value_axis.major_unit = Some(0.25);
        c.value_axis.format = Some("0.00%".to_owned());
    });
    assert_eq!(shares(&told), ["0.00%", "25.00%", "50.00%"]);
}

/// On a logarithmic axis the shares are drawn by their powers, a pile
/// standing on the end of the axis however low that is.
#[test]
fn shares_and_piles_stand_on_the_end_of_a_logarithmic_axis() {
    let log = |c: &mut Chart| c.value_axis.log = Some(10.);
    let marks = piled(piles(Grouping::PercentStacked), &MIXED, log);
    assert_eq!(shares(&marks), ["1%", "10%", "100%"]);
    let at = |text: &str| {
        let all = texts(&marks);
        all.iter().find(|t| t.0 == text).unwrap().2 + 6. * LINE
    };
    let (foot, tenth, top) = (at("1%"), at("10%"), at("100%"));
    let all = bars(&marks);
    // 10 of 40, 1 of 100, 25 of 30 and 35 of 55; those below zero have no
    // place, the others go on from there to the whole.
    let up = |share: f32| foot + (top - foot) * (share.log10() + 2.) / 2.;
    assert!(near(tenth, up(0.1)));
    for (bar, share) in all.iter().zip([0.25, 0.01, 25. / 30., 35. / 55.]) {
        assert!(near(bar.0, up(share)) && near(bar.1, foot), "{bar:?}");
    }
    let last = all.last().unwrap();
    assert!(near(last.0, top) && near(last.1, up(35. / 55.)), "{last:?}");
    // Values below one, too, where the axis is crossed above its foot.
    let small = [(0.2, 0.3), (40., 60.)];
    let marks = piled(piles(Grouping::Stacked), &small, log);
    let all = bars(&marks);
    assert!(near(all[0].1, all[1].1) && all[0].0 < all[0].1, "{all:?}");
    // In three dimensions as well.
    let solid = piled(piles(Grouping::PercentStacked), &MIXED, |c| {
        log(c);
        c.view = ChartForm::Percent3dColumn.view();
    });
    assert_eq!(shares(&solid), ["1%", "10%", "100%"]);
}
