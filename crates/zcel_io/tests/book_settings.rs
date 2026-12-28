//! The settings a workbook keeps for all its cells: precision as
//! displayed, the R1C1 reference style and the 1904 date system, read from
//! Excel's files (tools/oracle/windows/make-book-settings.ps1) and saved.

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{Book, CellRange, CellRef, CellValue, DateSystem, NumberFormat, RefStyle};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn fixture(kind: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/settings/settings.{kind}"))
}

type Settings = (bool, RefStyle, DateSystem);

const PLAIN: Settings = (false, RefStyle::A1, DateSystem::From1900);
const ALL: Settings = (true, RefStyle::R1C1, DateSystem::From1904);

fn settings(book: &Book) -> Settings {
    (
        book.precision_as_displayed(),
        book.reference_style(),
        book.date_system(),
    )
}

fn put(book: &mut Book, (as_displayed, style, dates): Settings) {
    book.set_precision_as_displayed(as_displayed);
    book.set_reference_style(style);
    book.set_date_system(dates);
}

/// What the settings are after a save as `kind` and a load.
fn saved(book: &Book, dir: &Path, kind: &str, source: Option<&Path>) -> Book {
    let path = dir.join(format!("saved.{kind}"));
    zcel_io::save_as(book, book.first_sheet(), &path, source).unwrap();
    zcel_io::load(&path).unwrap().book
}

/// OpenDocument has no place for the reference style.
fn in_kind(kind: &str, (as_displayed, style, dates): Settings) -> Settings {
    let style = if kind == "ods" { RefStyle::A1 } else { style };
    (as_displayed, style, dates)
}

#[test]
fn excels_files_have_their_settings_and_the_numbers_as_displayed() {
    for kind in ["xlsx", "xlsb", "xls", "ods"] {
        let book = zcel_io::load(&fixture(kind)).unwrap().book;
        assert_eq!(settings(&book), in_kind(kind, ALL), "{kind}");
        let s = book.first_sheet();
        let number = |c: &str| book.get(s, at(c)).cloned();
        assert_eq!(number("A1"), Some(CellValue::Number(1.3)), "{kind}");
        // The sum is shown as 0.0 too, and so it is 2.6, not 2.56.
        assert_eq!(number("A3"), Some(CellValue::Number(2.6)), "{kind}");
        let date = book.display(s, at("A4"));
        assert_eq!(date.as_deref(), Some("2027-03-16"), "{kind}");
    }
}

#[test]
fn a_save_keeps_the_settings_and_takes_a_change_of_them() {
    let dir = tempfile::tempdir().unwrap();
    for kind in ["xlsx", "xlsb", "ods"] {
        let path = fixture(kind);
        let mut book = zcel_io::load(&path).unwrap().book;
        let again = saved(&book, dir.path(), kind, Some(&path));
        assert_eq!(settings(&again), in_kind(kind, ALL), "{kind} kept");
        put(&mut book, PLAIN);
        let again = saved(&book, dir.path(), kind, Some(&path));
        assert_eq!(settings(&again), PLAIN, "{kind} turned off");
    }
}

#[test]
fn a_new_workbook_is_saved_with_each_setting() {
    let dir = tempfile::tempdir().unwrap();
    let each = [
        PLAIN,
        (true, RefStyle::A1, DateSystem::From1900),
        (false, RefStyle::R1C1, DateSystem::From1900),
        (false, RefStyle::A1, DateSystem::From1904),
        ALL,
    ];
    for kind in ["xlsx", "xlsb", "ods"] {
        for set in each {
            let mut book = Book::new();
            let s = book.first_sheet();
            book.set_input(s, at("A1"), "1.26").unwrap();
            book.set_format(s, CellRange::single(at("A1")), NumberFormat::new("0.0"));
            put(&mut book, set);
            let again = saved(&book, dir.path(), kind, None);
            assert_eq!(settings(&again), in_kind(kind, set), "{kind}");
            let held = if set.0 { 1.3 } else { 1.26 };
            let cell = again.get(again.first_sheet(), at("A1"));
            assert_eq!(cell, Some(&CellValue::Number(held)), "{kind}");
        }
    }
}

/// The attributes are Excel's, and none is written for what is the rule.
#[test]
fn the_workbook_part_has_excels_attributes() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::new();
    let part = |book: &Book| {
        let path = dir.path().join("part.xlsx");
        zcel_io::save(book, book.first_sheet(), &path).unwrap();
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut xml = String::new();
        let mut entry = zip.by_name("xl/workbook.xml").unwrap();
        entry.read_to_string(&mut xml).unwrap();
        xml
    };
    let xml = part(&book);
    for word in ["fullPrecision", "refMode", "date1904=\"1\""] {
        assert!(!xml.contains(word), "{word}: {xml}");
    }
    put(&mut book, ALL);
    let xml = part(&book);
    for word in ["fullPrecision=\"0\"", "refMode=\"R1C1\"", "date1904=\"1\""] {
        assert!(xml.contains(word), "{word}: {xml}");
    }
}
