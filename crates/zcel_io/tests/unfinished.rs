//! What a file has for formulas that take more than a calculation may is
//! kept, for the reader and for the next save.

use rust_xlsxwriter::{Formula, Workbook};
use zcel_core::{CellRef, SheetId};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

/// Wants more memory than a formula may take, at once.
const TOO_MUCH: &str = "=SUM(MMULT(Other!A:XFD,Other!A:XFD))";

#[test]
fn a_value_worked_out_by_excel_outlives_a_save() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("much.xlsx");
    let mut made = Workbook::new();
    let sheet = made.add_worksheet();
    let much = Formula::new(TOO_MUCH).set_result("42");
    sheet.write_formula(0, 0, much).unwrap();
    let reads = Formula::new("=A1+1").set_result("43");
    sheet.write_formula(1, 0, reads).unwrap();
    made.add_worksheet().set_name("Other").unwrap();
    made.save(&path).unwrap();

    // Once from Excel's file, and once from zcel's.
    for _ in 0..2 {
        let mut book = zcel_io::load(&path).unwrap().book;
        let sheet: SheetId = book.first_sheet();
        let shown = |book: &zcel_core::Book| {
            ["A1", "A2"].map(|cell| book.display(sheet, at(cell)).unwrap())
        };
        assert_eq!(shown(&book), ["42", "43"]);
        assert!(book.is_unfinished(sheet, at("A1")));
        assert_eq!(book.unfinished_formulas(), 1);
        book.calculate_all();
        assert_eq!(shown(&book), ["42", "43"]);
        assert_eq!(book.unfinished_formulas(), 1);
        zcel_io::save(&book, sheet, &path).unwrap();
    }
}

/// Esc while a file is opened: its cells show what it has for them, and a
/// save keeps that and what is still to be done.
#[test]
fn a_file_whose_calculation_is_stopped_has_its_values() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("stopped.xlsx");
    let mut made = Workbook::new();
    let sheet = made.add_worksheet();
    sheet.write_number(0, 0, 1).unwrap();
    for row in 1..100 {
        let next = Formula::new(format!("=A{row}+1")).set_result("7");
        sheet.write_formula(row, 0, next).unwrap();
    }
    made.save(&path).unwrap();

    let run = zcel_core::CalcRun::new();
    run.stop();
    let mut book = run.watch(|| zcel_io::load(&path)).unwrap().book;
    let sheet = book.first_sheet();
    let shown = |book: &zcel_core::Book, cell: &str| book.display(sheet, at(cell)).unwrap();
    assert!(book.has_calculation_left());
    assert_eq!(shown(&book, "A1"), "1");
    assert_eq!(shown(&book, "A100"), "7");
    let again = folder.path().join("again.xlsx");
    zcel_io::save(&book, sheet, &again).unwrap();
    book.calculate_now();
    assert_eq!(shown(&book, "A100"), "100");
    assert!(!book.has_pending_calculation());
    // Opened again, it is calculated.
    let book = zcel_io::load(&again).unwrap().book;
    assert_eq!(shown(&book, "A100"), "100");
}
