//! The errors a sheet says to ignore, through a save into a new file and
//! a save over the one they were read from.

use std::io::Read;
use std::path::Path;

use zcel_core::{Book, CellRange, ErrorCheck, ErrorCheckOptions, NumberFormat};

fn sheet_xml(path: &Path) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

#[test]
fn ignored_errors_round_trip() {
    let mut book = Book::new();
    let s = book.first_sheet();
    let at = |c: &str| c.parse().unwrap();
    for (cell, input) in [("A1", "'12"), ("A2", "'13"), ("B1", "=1/0")] {
        book.set_input(s, at(cell), input).unwrap();
    }
    let column = CellRange::new(at("A1"), at("A2"));
    book.ignore_error(s, column, ErrorCheck::NumberAsText);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ignored.xlsx");
    zcel_io::save(&book, s, &path).unwrap();
    let written =
        r#"<ignoredErrors><ignoredError sqref="A1:A2" numberStoredAsText="1"/></ignoredErrors>"#;
    let xml = sheet_xml(&path);
    assert!(xml.contains(written), "{xml}");

    let mut loaded = zcel_io::load(&path).unwrap().book;
    let s = loaded.first_sheet();
    let options = ErrorCheckOptions::default();
    assert_eq!(loaded.error_check(s, at("A1"), &options), None);
    assert_eq!(
        loaded.error_check(s, at("B1"), &options),
        Some(ErrorCheck::EvaluatesToError)
    );

    // Saved over the file: one more, then none.
    let one = CellRange::single(at("B1"));
    loaded.ignore_error(s, one, ErrorCheck::EvaluatesToError);
    zcel_io::save(&loaded, s, &path).unwrap();
    let xml = sheet_xml(&path);
    assert!(
        xml.contains(r#"<ignoredError sqref="B1" evalError="1"/>"#),
        "{xml}"
    );
    assert_eq!(xml.matches("<ignoredErrors>").count(), 1, "{xml}");
    // A misleading number format, in the namespace Excel 365 gives it.
    loaded.set_input(s, at("D1"), "45000").unwrap();
    loaded.set_format(
        s,
        CellRange::single(at("D1")),
        NumberFormat::new("m/d/yyyy"),
    );
    loaded.set_input(s, at("C1"), "=D1").unwrap();
    loaded.set_format(s, CellRange::single(at("C1")), NumberFormat::general());
    assert_eq!(
        loaded.error_check(s, at("C1"), &options),
        Some(ErrorCheck::MisleadingFormat)
    );
    loaded.ignore_error(s, CellRange::single(at("C1")), ErrorCheck::MisleadingFormat);
    zcel_io::save(&loaded, s, &path).unwrap();
    let xml = sheet_xml(&path);
    assert!(
        xml.contains(r#"<ignoredError sqref="C1" xmlns:x16r3="http://schemas.microsoft.com/office/spreadsheetml/2018/08/main" x16r3:misleadingFormat="1"/>"#),
        "{xml}"
    );
    // For a look at the file in Excel.
    if let Ok(keep) = std::env::var("ZCEL_KEEP_IGNORED") {
        std::fs::copy(&path, keep).unwrap();
    }
    let mut again = zcel_io::load(&path).unwrap().book;
    let s = again.first_sheet();
    assert_eq!(again.error_check(s, at("C1"), &options), None);
    assert!(
        again
            .ignored_errors(s)
            .iter()
            .any(|i| i.checks == [ErrorCheck::MisleadingFormat])
    );
    again.set_ignored_errors(s, Vec::new());
    zcel_io::save(&again, s, &path).unwrap();
    assert!(!sheet_xml(&path).contains("ignoredError"));
}
