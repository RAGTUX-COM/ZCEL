//! Reads a workbook saved by Microsoft Excel (16.114, macOS), so interop is
//! checked against Excel's own output rather than only our writer's.
//!
//! The fixture has a "Budget" sheet (currency and date formats, SUM, a
//! formula reading the "Q1 Data" sheet, CONCAT stored as `_xlfn.CONCAT`,
//! and column A widened) and a "Q1 Data" sheet with two numbers.

use std::path::Path;

use zcel_core::{CellRef, CellValue};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn fixture() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/excel-made.xlsx"
    ))
}

#[test]
fn reads_an_excel_workbook() {
    let book = zcel_io::load(fixture()).unwrap();
    let names: Vec<&str> = book
        .sheet_ids()
        .iter()
        .map(|s| book.sheet_name(*s))
        .collect();
    assert_eq!(names, ["Budget", "Q1 Data"]);

    let budget = book.first_sheet();
    let shown = |cell: &str| book.display(budget, at(cell)).unwrap_or_default();
    assert_eq!(shown("A1"), "Item");
    assert_eq!(book.get(budget, at("B2")), Some(&CellValue::Number(1200.5)));
    // Excel turns the typed "007" into the number 7.
    assert_eq!(book.get(budget, at("A5")), Some(&CellValue::Number(7.0)));

    // Formulas are re-parsed and recalculated, including across sheets and
    // functions Excel stores with a `_xlfn.` prefix.
    assert_eq!(book.input(budget, at("B4")), Some("=SUM(B2:B3)"));
    assert_eq!(
        book.get(budget, at("B4")),
        Some(&CellValue::Number(1545.75))
    );
    assert_eq!(
        book.input(budget, at("D1")),
        Some("='Q1 Data'!A1+'Q1 Data'!A2")
    );
    assert_eq!(shown("D1"), "42");
    assert_eq!(book.input(budget, at("D2")), Some("=CONCAT(A2,\"!\")"));
    assert_eq!(shown("D2"), "Rent!");
    assert_eq!(shown("C2"), "2026-12-01");

    // Column A was set to 25 characters in Excel.
    let widths: Vec<(u32, f32)> = book.col_widths(budget).collect();
    assert_eq!(widths.len(), 1);
    assert_eq!(widths[0].0, 0);
    assert!((170.0..=190.0).contains(&widths[0].1), "{widths:?}");
}

#[test]
fn excel_workbook_survives_a_round_trip_through_zcel() {
    let book = zcel_io::load(fixture()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("resaved.xlsx");
    zcel_io::save(&book, book.first_sheet(), &path).unwrap();
    let again = zcel_io::load(&path).unwrap();

    for sheet in book.sheet_ids() {
        let name = book.sheet_name(sheet);
        let other = again.sheet_by_name(name).expect("sheet kept");
        let used = book.used_range(sheet).unwrap();
        for (cell, input) in book.inputs_in(sheet, used) {
            assert_eq!(again.input(other, cell), Some(input), "{name}!{cell}");
            assert_eq!(
                again.display(other, cell),
                book.display(sheet, cell),
                "{name}!{cell}"
            );
        }
        assert_eq!(
            again.col_widths(other).collect::<Vec<_>>(),
            book.col_widths(sheet).collect::<Vec<_>>()
        );
    }
}
