//! The cells the Watch Window lists, through a save into a new file and
//! a save over the one they were read from.

use std::io::Read;
use std::path::Path;

use zcel_core::{Book, CellRef};

fn sheet_xml(path: &Path, sheet: usize) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name(&format!("xl/worksheets/sheet{sheet}.xml"))
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

#[test]
fn watches_round_trip() {
    let mut book = Book::new();
    let first = book.first_sheet();
    let second = book.add_sheet(None, None).unwrap();
    let at = |c: &str| -> CellRef { c.parse().unwrap() };
    book.set_input(first, at("A1"), "5").unwrap();
    book.set_input(first, at("A2"), "=A1*2").unwrap();
    book.set_input(second, at("B2"), "=1+1").unwrap();
    book.set_watches(first, vec![at("A2"), at("A1")]);
    book.set_watches(second, vec![at("B2")]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("watches.xlsx");
    zcel_io::save(&book, first, &path).unwrap();
    // What Excel 365 writes for the same watches, after the margins.
    let xml = sheet_xml(&path, 1);
    let written = r#"<cellWatches><cellWatch r="A2"/><cellWatch r="A1"/></cellWatches>"#;
    assert!(xml.contains(written), "{xml}");
    assert!(
        xml.find("<pageMargins").unwrap() < xml.find("<cellWatches>").unwrap(),
        "{xml}"
    );
    assert!(sheet_xml(&path, 2).contains(r#"<cellWatches><cellWatch r="B2"/></cellWatches>"#));
    // For a look at the file in Excel.
    if let Ok(keep) = std::env::var("ZCEL_KEEP_WATCHES") {
        std::fs::copy(&path, keep).unwrap();
    }

    let mut loaded = zcel_io::load(&path).unwrap().book;
    let sheets = loaded.sheet_ids();
    assert_eq!(loaded.watches(sheets[0]), [at("A2"), at("A1")]);
    assert_eq!(loaded.watches(sheets[1]), [at("B2")]);

    // Saved over the file: one more on the first sheet, none on the
    // second.
    loaded.set_watches(sheets[0], vec![at("A2"), at("A1"), at("C7")]);
    loaded.set_watches(sheets[1], Vec::new());
    zcel_io::save(&loaded, sheets[0], &path).unwrap();
    let xml = sheet_xml(&path, 1);
    assert!(
        xml.contains(r#"<cellWatch r="C7"/></cellWatches>"#),
        "{xml}"
    );
    assert_eq!(xml.matches("<cellWatches>").count(), 1, "{xml}");
    assert!(!sheet_xml(&path, 2).contains("cellWatch"));
    let again = zcel_io::load(&path).unwrap().book;
    let sheets = again.sheet_ids();
    assert_eq!(again.watches(sheets[0]), [at("A2"), at("A1"), at("C7")]);
    assert!(again.watches(sheets[1]).is_empty());
}

/// A file Excel 365 saved with watches on two sheets keeps them through
/// zcel.
#[test]
fn excels_watches_are_read_and_kept() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/watches.xlsx");
    let loaded = zcel_io::load(&path).unwrap().book;
    let at = |c: &str| -> CellRef { c.parse().unwrap() };
    let sheets = loaded.sheet_ids();
    assert_eq!(loaded.watches(sheets[0]), [at("A2"), at("A1")]);
    assert_eq!(loaded.watches(sheets[1]), [at("B2")]);
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.xlsx");
    std::fs::copy(&path, &out).unwrap();
    zcel_io::save(&loaded, sheets[0], &out).unwrap();
    assert!(
        sheet_xml(&out, 1)
            .contains(r#"<cellWatches><cellWatch r="A2"/><cellWatch r="A1"/></cellWatches>"#)
    );
    assert!(sheet_xml(&out, 2).contains(r#"<cellWatches><cellWatch r="B2"/></cellWatches>"#));
}
