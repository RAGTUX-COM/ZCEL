//! Excel's charts of `tests/fixtures/excel-oracle/chart-draw.xlsx` (made by
//! `tools/oracle/windows/make-chart-draw.ps1`) as zcel reads and draws
//! them: data labels, trendlines, error bars and a secondary axis, with
//! what Excel showed for them when it made the file.

use std::path::Path;

use zcel_core::chart::{self, Chart, DataLabels, ErrorAmount, LabelPos, Mark, PlotKind, TrendKind};
use zcel_core::{Book, DrawingKind, SheetId};

fn book() -> (Book, SheetId) {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/chart-draw.xlsx");
    let book = zcel_io::load(&path).unwrap().book;
    let sheet = book.sheet_by_name("Data").unwrap();
    (book, sheet)
}

/// The chart titled `title`.
fn chart<'a>(book: &'a Book, sheet: SheetId, title: &str) -> &'a Chart {
    book.drawings(sheet)
        .find_map(|d| match &d.kind {
            DrawingKind::Chart(c) if book.chart_data(sheet, c).title.as_deref() == Some(title) => {
                Some(&**c)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("no chart {title}"))
}

/// The text of a chart drawn at Excel's size (360 by 220 points), each
/// mark's text in order; runs of a line laid out together are joined.
fn texts(book: &Book, sheet: SheetId, chart: &Chart) -> Vec<String> {
    let measure = |t: &str, size: f32, _| t.chars().count() as f32 * size * 0.5;
    let marks = chart::layout(
        chart,
        &book.chart_data(sheet, chart),
        (480., 293.),
        &measure,
    );
    let mut out: Vec<(String, f32, f32)> = Vec::new();
    for m in &marks {
        if let Mark::Text {
            text, x, y, size, ..
        } = m
        {
            // A raised run goes on the run before it on its line.
            if let Some(last) = out.last_mut()
                && (last.2 - y).abs() <= 1.
                && (last.1 - x).abs() < 0.01
            {
                last.0.push_str(text);
                last.1 = x + text.chars().count() as f32 * size * 0.5;
                continue;
            }
            out.push((
                text.clone(),
                x + text.chars().count() as f32 * size * 0.5,
                *y,
            ));
        }
    }
    out.into_iter().map(|t| t.0).collect()
}

#[test]
fn excels_labels_are_read_and_drawn_as_excel_shows_them() {
    let (book, sheet) = book();
    let labels = chart(&book, sheet, "Labels");
    let series = &labels.plots[0].series;
    assert_eq!(
        series[0].detail.labels,
        Some(DataLabels {
            value: true,
            ..DataLabels::default()
        })
    );
    let south = series[1].detail.labels.as_ref().unwrap();
    assert!(south.value && south.category);
    assert_eq!(south.position, Some(LabelPos::InsideEnd));
    let shown = texts(&book, sheet, labels);
    // The values in their cells' format (#,##0); category and value
    // after a comma, as Excel's own separator is.
    for label in ["45", "Jan, 30", "Jun, 33"] {
        assert!(shown.iter().any(|t| t == label), "{label} in {shown:?}");
    }

    let line = chart(&book, sheet, "Line labels");
    let shown = texts(&book, sheet, line);
    assert!(shown.iter().any(|t| t == "North, 10"), "{shown:?}");

    // On a pie, category and share on lines of their own: Jan is 10 of
    // 185, which Excel shows as 5%.
    let pie = chart(&book, sheet, "Pie");
    let shown = texts(&book, sheet, pie);
    for (category, share) in [("Jan", "5%"), ("Feb", "22%"), ("May", "24%")] {
        let at = shown.iter().rposition(|t| t == category).unwrap();
        assert_eq!(shown[at + 1], share, "{shown:?}");
    }

    // A secondary value axis with Excel's scale and the cells' format.
    let secondary = chart(&book, sheet, "Secondary");
    assert!(secondary.plots[1].secondary);
    assert_eq!(secondary.secondary_value_axis.min, Some(0.1));
    assert_eq!(secondary.secondary_value_axis.max, Some(0.4));
    let shown = texts(&book, sheet, secondary);
    for label in ["10%", "40%", "12%", "33%", "50"] {
        assert!(shown.iter().any(|t| t == label), "{label} in {shown:?}");
    }
}

/// The equations and R² Excel's trendline labels showed when it made the
/// file (`Trendline.DataLabel.Text`).
#[test]
fn excels_trendlines_are_fitted_and_labelled_as_excel_labels_them() {
    let (book, sheet) = book();
    let linear = chart(&book, sheet, "Linear");
    let trends = &linear.plots[0].series[0].detail.trendlines;
    assert_eq!(trends.len(), 2);
    assert_eq!(
        (trends[0].kind, trends[0].forward, trends[0].backward),
        (TrendKind::Linear, 1., 0.5)
    );
    assert!(trends[0].equation && trends[0].r_squared && trends[0].dashed);
    assert_eq!(trends[1].kind, TrendKind::Polynomial(2));
    let shown = texts(&book, sheet, linear);
    for label in [
        "y = 6.1714x - 6.9333",
        "R² = 0.9139",
        "y = 1.2679x2 - 2.7036x + 4.9",
        "Linear (Y)",
        "Poly. (Y)",
    ] {
        assert!(shown.iter().any(|t| t == label), "{label} in {shown:?}");
    }
    // The line reaches back to x = 0.5, below zero: the axis goes to -10,
    // and forward to 7, so the x axis runs to 8, as in Excel's chart.
    for label in ["-10", "8"] {
        assert!(shown.iter().any(|t| t == label), "{label} in {shown:?}");
    }

    let curves = chart(&book, sheet, "Curves");
    let shown = texts(&book, sheet, curves);
    for label in [
        "y = 1.9119e0.4906x",
        "y = 15.662ln(x) - 2.507",
        "y = 2.4122x1.3539",
    ] {
        assert!(shown.iter().any(|t| t == label), "{label} in {shown:?}");
    }

    let column = chart(&book, sheet, "Column trend");
    let shown = texts(&book, sheet, column);
    for label in [
        "y = 3.5714x + 18.333",
        "y = 0.2315x3 - 4.6627x2 + 26.534x - 8.3333",
        "3 per. Mov. Avg. (North)",
    ] {
        assert!(shown.iter().any(|t| t == label), "{label} in {shown:?}");
    }
}

#[test]
fn excels_error_bars_are_read_with_their_amounts() {
    let (book, sheet) = book();
    let bars = chart(&book, sheet, "Error bars");
    let series = &bars.plots[0].series;
    let first = |i: usize| &series[i].detail.error_bars[0];
    assert_eq!(first(0).amount, ErrorAmount::Fixed(5.));
    assert!(first(0).plus && first(0).minus);
    assert_eq!(first(1).amount, ErrorAmount::Percent(20.));
    assert!(first(1).plus && !first(1).minus);
    assert_eq!(first(2).amount, ErrorAmount::StdDev(1.));
    assert_eq!(first(3).amount, ErrorAmount::StdErr);
    assert!(first(3).no_end_cap && !first(3).plus);
    // North's 45 and 5 more need an axis to 60, as Excel's has.
    let shown = texts(&book, sheet, bars);
    assert!(shown.iter().any(|t| t == "60"), "{shown:?}");

    let scatter = chart(&book, sheet, "Scatter errors");
    assert!(matches!(scatter.plots[0].kind, PlotKind::Scatter { .. }));
    let s = &scatter.plots[0].series[0];
    assert!(s.detail.error_bars[0].along_x);
    assert!(matches!(
        s.detail.error_bars[1].amount,
        ErrorAmount::Custom { .. }
    ));
    let data = book.chart_data(sheet, scatter);
    let spread = [2., 4., 3., 5., 2., 3.].map(Some);
    assert_eq!(
        data.plots[0][0].errors[1],
        (spread.to_vec(), spread.to_vec())
    );
}
