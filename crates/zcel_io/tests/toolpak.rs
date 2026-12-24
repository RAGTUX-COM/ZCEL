//! What the Analysis ToolPak's tools write (`zcel_core::toolpak`), through
//! a save and a load: the table, its looks and its charts.

use std::sync::Arc;

use zcel_core::chart::Chart;
use zcel_core::toolpak::{Input, Place, Regression, Report, Tool};
use zcel_core::{
    Anchor, Book, CellRange, CellRef, CellValue, DrawingKind, Follows, Marker, SheetId,
};

fn at(cell: &str) -> CellRef {
    cell.parse().unwrap()
}

/// Two columns of numbers under their names.
fn data() -> Book {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let rows = ["size price", "3 10.5", "5 12.25", "8 9", "2 14", "9 11"];
    for (row, line) in rows.into_iter().enumerate() {
        for (col, text) in line.split(' ').enumerate() {
            let at = CellRef::new(row as u32, col as u32);
            book.set_input(sheet, at, text).unwrap();
        }
    }
    book
}

/// A regression with all three kinds of its plots.
fn regression(sheet: SheetId) -> Tool {
    let input = |from: &str, to: &str| Input {
        sheet,
        range: CellRange::new(at(from), at(to)),
    };
    Tool::Regression(Regression {
        y: input("B1", "B6"),
        x: input("A1", "A6"),
        labels: true,
        zero_constant: false,
        confidence: 95.,
        residuals: true,
        standardized: true,
        residual_plots: true,
        line_plots: true,
        probability_plot: true,
    })
}

fn write(book: &mut Book, sheet: SheetId, report: &Report) {
    let edits = report.edits(book, sheet);
    book.apply_batch(sheet, edits).unwrap();
    for placed in &report.charts {
        let marker = |col: u32, row: u32| Marker {
            col,
            row,
            ..Marker::default()
        };
        let anchor = Anchor::TwoCell {
            from: marker(placed.at.col, placed.at.row),
            to: marker(placed.at.col + 6, placed.at.row + 10),
            follows: Follows::MoveAndSize,
            size: None,
        };
        let kind = DrawingKind::Chart(Arc::new(placed.chart.clone()));
        book.add_drawing(sheet, anchor, kind, None).unwrap();
    }
}

fn charts(book: &Book, sheet: SheetId) -> Vec<Arc<Chart>> {
    book.drawings(sheet)
        .filter_map(|d| match &d.kind {
            DrawingKind::Chart(chart) => Some(chart.clone()),
            _ => None,
        })
        .collect()
}

fn kept(book: &Book, sheet: SheetId, report: &Report) {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("report.xlsx");
    zcel_io::save(book, sheet, &out).unwrap();
    let again = zcel_io::load(&out).unwrap().book;
    let read = again.first_sheet();
    for (cell, _) in &report.cells {
        // Opening a file keeps fifteen digits of a number.
        match (again.get(read, *cell), book.get(sheet, *cell)) {
            (Some(CellValue::Number(a)), Some(CellValue::Number(b))) => {
                assert!((a - b).abs() <= b.abs() * 1e-14, "{cell:?}: {a} for {b}");
            }
            (a, b) => assert_eq!(a, b, "{cell:?}"),
        }
        assert_eq!(
            again.style_at(read, *cell),
            book.style_at(sheet, *cell),
            "{cell:?}"
        );
    }
    let (before, after) = (charts(book, sheet), charts(&again, read));
    assert_eq!((before.len(), after.len()), (3, 3));
    for (before, after) in before.iter().zip(&after) {
        assert_eq!(after.all_series().count(), before.all_series().count());
        for (a, b) in after.all_series().zip(before.all_series()) {
            for (a, b) in [(&a.categories, &b.categories), (&a.values, &b.values)] {
                let (Some(a), Some(b)) = (a, b) else {
                    assert_eq!(a.is_some(), b.is_some());
                    continue;
                };
                assert_eq!(a.formula, b.formula);
                // Without cells to read, the values are all there is.
                if b.formula.is_none() {
                    assert_eq!(a.cached, b.cached);
                    assert_eq!(a.cached.len(), 5);
                }
            }
        }
        assert_eq!(after.plots[0].kind, before.plots[0].kind);
    }
}

#[test]
fn a_report_with_charts_survives_a_save() {
    let mut book = data();
    let sheet = book.first_sheet();
    let report = regression(sheet)
        .run(&book, Place::Sheet("Sheet1", at("D1")))
        .unwrap();
    write(&mut book, sheet, &report);
    kept(&book, sheet, &report);
}

/// The charts of a report in another workbook hold the input's values,
/// for its cells are not there to read.
#[test]
fn a_report_in_a_workbook_of_its_own_survives_a_save() {
    let source = data();
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let report = regression(source.first_sheet())
        .run(&source, Place::Book("Sheet1"))
        .unwrap();
    write(&mut book, sheet, &report);
    kept(&book, sheet, &report);
}
