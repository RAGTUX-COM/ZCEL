//! Saving `.xltx` and `.xltm` templates and making books from them: the
//! package says it is a template, holds what the source held, and a book
//! made from one is an ordinary workbook again.

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::Book;
use zcel_io::{Format, SaveOptions};

fn fixture(name: &str) -> PathBuf {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures")).join(name)
}

fn entry(path: &Path, name: &str) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut entry = zip.by_name(name).ok()?;
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes).unwrap();
    Some(bytes)
}

fn types(path: &Path) -> String {
    String::from_utf8(entry(path, "[Content_Types].xml").unwrap()).unwrap()
}

/// Leaves the file in the folder `ZCEL_KEEP_TEMPLATES` names, if it does,
/// for Excel to open.
fn keep(path: &Path) {
    if let Ok(folder) = std::env::var("ZCEL_KEEP_TEMPLATES") {
        std::fs::copy(path, Path::new(&folder).join(path.file_name().unwrap())).unwrap();
    }
}

/// The content types Excel 365 gives the workbook part of each.
const TEMPLATE: &str =
    "\"application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml\"";
const MACRO_TEMPLATE: &str = "\"application/vnd.ms-excel.template.macroEnabled.main+xml\"";
const WORKBOOK: &str =
    "\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"";

#[test]
fn a_new_book_saves_as_a_template() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, "A1".parse().unwrap(), "=1+1")
        .unwrap();
    let path = dir.path().join("Budget.xltx");
    zcel_io::save(&book, sheet, &path).unwrap();
    let written = types(&path);
    assert!(written.contains(TEMPLATE), "{written}");
    assert!(!written.contains(WORKBOOK), "{written}");
    let loaded = zcel_io::load(&path).unwrap();
    assert_eq!(
        loaded
            .book
            .display(loaded.book.first_sheet(), "A1".parse().unwrap()),
        Some("2".to_owned())
    );
    keep(&path);
    // Saved again in place it stays one; saved as a workbook it is not.
    zcel_io::save(&loaded.book, loaded.book.first_sheet(), &path).unwrap();
    assert!(types(&path).contains(TEMPLATE));
    let plain = dir.path().join("Budget.xlsx");
    zcel_io::save_as(&loaded.book, loaded.book.first_sheet(), &plain, Some(&path)).unwrap();
    assert!(types(&plain).contains(WORKBOOK));
    assert!(!types(&plain).contains("template"));
}

#[test]
fn a_macro_enabled_template_keeps_the_macros() {
    let dir = tempfile::tempdir().unwrap();
    let source = fixture("corpus/macros.xlsm");
    let book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    let kept = dir.path().join("t.xltm");
    zcel_io::save_as(&book, sheet, &kept, Some(&source)).unwrap();
    assert!(types(&kept).contains(MACRO_TEMPLATE));
    assert_eq!(
        entry(&kept, "xl/vbaProject.bin"),
        entry(&source, "xl/vbaProject.bin")
    );
    let dropped = dir.path().join("t.xltx");
    zcel_io::save_as(&book, sheet, &dropped, Some(&source)).unwrap();
    assert!(types(&dropped).contains(TEMPLATE));
    assert_eq!(entry(&dropped, "xl/vbaProject.bin"), None);
    keep(&kept);
    keep(&dropped);
    // It may have none, as Excel's may.
    let none = dir.path().join("none.xltm");
    zcel_io::save(&Book::new(), Book::new().first_sheet(), &none).unwrap();
    assert!(types(&none).contains(MACRO_TEMPLATE));
    keep(&none);
}

#[test]
fn a_book_made_from_a_template_keeps_its_parts_after_the_template_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let template = dir.path().join("charts.xltx");
    let source = fixture("corpus/charts.xlsx");
    let book = zcel_io::load(&source).unwrap().book;
    zcel_io::save_as(&book, book.first_sheet(), &template, Some(&source)).unwrap();
    let book = zcel_io::load(&template).unwrap().book;
    let package = std::fs::read(&template).unwrap();
    std::fs::remove_file(&template).unwrap();
    let made = dir.path().join("charts1.xlsx");
    let options = SaveOptions::default();
    zcel_io::save_from(&book, book.first_sheet(), &made, &package, options).unwrap();
    assert!(types(&made).contains(WORKBOOK));
    keep(&made);
    assert_eq!(
        entry(&made, "xl/charts/chart1.xml"),
        entry(&source, "xl/charts/chart1.xml")
    );
}

#[test]
fn the_formats_say_what_they_are() {
    let of = |name: &str| Format::from_path(Path::new(name)).unwrap();
    assert_eq!(of("a.XLTX"), Format::Xltx);
    assert_eq!(of("a.xltm"), Format::Xltm);
    assert!(of("a.xltx").is_template() && of("a.xltm").is_template());
    assert!(
        !of("a.xlsm").is_template() && of("a.xlsm").keeps_macros() && of("a.xls").keeps_macros()
    );
    assert!(of("a.xltm").keeps_macros() && !of("a.xltx").keeps_macros());
}
