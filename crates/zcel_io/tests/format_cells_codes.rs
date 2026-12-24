//! The number format codes Excel's Format Cells writes, which zcel's
//! writes too: language-tagged currency symbols, Excel's system date and
//! time, and an accounting code that ends in a space. Each comes back from
//! the file as it went in, and shows a number as before. Its deepest
//! indent, 250, comes back too.

use zcel_core::{Book, CellRange, CellRef, DateSystem, NumberFormat};

const CODES: [&str; 8] = [
    "#,##0.00 [$€-407];[Red]-#,##0.00 [$€-407]",
    "[$€-2] #,##0.00_);([$€-2] #,##0.00)",
    r#"_ * #,##0.00_) [$€-1]_ ;_ * (#,##0.00) [$€-1]_ ;_ * "-"??_) [$€-1]_ ;_ @_ "#,
    r#"_ [$¥-804]* #,##0.00_ ;_ [$¥-804]* -#,##0.00_ ;_ [$¥-804]* "-"??_ ;_ @_ "#,
    "[$-F800]dddd, mmmm dd, yyyy",
    "[$-409]d-mmm-yy;@",
    // The fractions with numbers of their own, 12 and 13.
    "# ?/?",
    "# ??/??",
];

#[test]
fn excels_format_cells_codes_round_trip() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (row, code) in CODES.iter().enumerate() {
        let at = CellRef::new(row as u32, 0);
        book.apply(&[(sheet, at, "45000.5".to_string())]);
        book.set_format(
            sheet,
            CellRange::new(at, at),
            NumberFormat::new((*code).to_owned()),
        );
    }

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("codes.xlsx");
    zcel_io::save(&book, sheet, &path).unwrap();
    let again = zcel_io::load(&path).unwrap().book;
    let s = again.first_sheet();
    for (row, code) in CODES.iter().enumerate() {
        let at = CellRef::new(row as u32, 0);
        let format = again.format_at(s, at).expect("a format");
        assert_eq!(
            zcel_core::canonical_format(format.code()),
            zcel_core::canonical_format(code)
        );
        assert_eq!(
            format.format_in(45000.5, DateSystem::default()),
            NumberFormat::new((*code).to_owned()).format_in(45000.5, DateSystem::default()),
            "{code}"
        );
    }
}

/// Format Cells indents up to 250, as Excel does in an xlsx book.
#[test]
fn an_indent_of_250_round_trips() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let a1 = CellRef::new(0, 0);
    let patch = zcel_core::StylePatch {
        indent: Some(250),
        ..zcel_core::StylePatch::default()
    };
    book.set_style(sheet, CellRange::new(a1, a1), patch);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("indent.xlsx");
    zcel_io::save(&book, sheet, &path).unwrap();
    let again = zcel_io::load(&path).unwrap().book;
    assert_eq!(again.style_at(again.first_sheet(), a1).indent, 250);
}
