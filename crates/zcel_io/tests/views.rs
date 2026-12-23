//! How sheets are viewed: `excel-oracle/views.xlsx`, whose sheets Excel
//! 365 for Windows was told to show without zeros, headings and
//! gridlines and at other zooms (`tools/oracle/windows/make-views.ps1`).

use std::path::PathBuf;

use zcel_core::Book;
use zcel_io::{load, save};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/views.xlsx")
}

/// Each sheet's name, and whether it shows gridlines, headings, zeros and
/// formulas, and its zoom.
fn settings(book: &Book) -> Vec<(String, [bool; 4], Option<u16>)> {
    book.sheet_ids()
        .into_iter()
        .map(|s| {
            let shows = [
                book.show_gridlines(s),
                book.show_headings(s),
                book.show_zeros(s),
                book.show_formulas(s),
            ];
            (book.sheet_name(s).to_owned(), shows, book.sheet_zoom(s))
        })
        .collect()
}

#[test]
fn excels_view_settings_are_read_and_kept() {
    let expected = vec![
        ("One".to_owned(), [false, true, false, false], Some(70)),
        ("Two it".to_owned(), [true, false, true, true], Some(150)),
        ("Three".to_owned(), [true, true, true, false], None),
    ];
    let book = load(&fixture()).unwrap().book;
    assert_eq!(settings(&book), expected);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("views.xlsx");
    save(&book, book.first_sheet(), &path).unwrap();
    assert_eq!(settings(&load(&path).unwrap().book), expected);
}
