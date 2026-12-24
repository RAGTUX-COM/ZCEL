//! What Review's checks put right, through a save and a load: the
//! alternative text of pictures and charts, those of the file and new
//! ones, and formatting cleared from cells that had no use for it.
//!
//! The last test is ignored: it writes the same files for Excel to open
//! into `ZCEL_ORACLE_DIR/zcel`, which `open-check.ps1` then checks (see
//! tools/oracle/README.md):
//!
//! `ZCEL_ORACLE_DIR=dir cargo test -p zcel_io --test checks -- --ignored`

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::{
    Anchor, Book, CellRange, CellRef, Color, DrawingKind, Follows, Marker, Picture, SheetId,
    StylePatch,
};

const WORDS: &str = "Sales \"up\" & <rising>";
const FILES: [&str; 2] = ["images.xlsx", "charts.xlsx"];

fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/corpus")
        .join(name)
}

fn drawing_part(path: &Path) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    let mut part = zip.by_name("xl/drawings/drawing1.xml").unwrap();
    part.read_to_string(&mut text).unwrap();
    text
}

fn first(book: &Book) -> SheetId {
    book.sheet_ids()[0]
}

fn load(path: &Path) -> Book {
    zcel_io::load(path).unwrap().book
}

/// The text and the mark of each drawing of the first sheet.
fn shown(book: &Book) -> Vec<(Option<String>, bool)> {
    book.drawings(first(book))
        .map(|d| (d.description.clone(), d.decorative))
        .collect()
}

/// Saves the file `name` to `out` with its first object described, its
/// second marked as decorative, and two new pictures alike.
fn describe(name: &str, out: &Path) {
    let source = corpus(name);
    let mut book = load(&source);
    let sheet = first(&book);
    let mut ids: Vec<_> = book.drawings(sheet).map(|d| d.id).collect();
    assert_eq!(ids.len(), 2, "{name}");
    let dot = include_bytes!("../examples/data/dot.png").to_vec();
    let dot = Arc::new(Picture::from_bytes(dot, None).unwrap());
    for row in [20, 30] {
        let anchor = Anchor::TwoCell {
            from: Marker::new(6, 9525, row, 0),
            to: Marker::new(7, 0, row + 2, 19050),
            follows: Follows::Move,
            size: Some((600_000, 400_000)),
        };
        let kind = DrawingKind::Picture(dot.clone());
        ids.extend(book.add_drawing(sheet, anchor, kind, None));
    }
    for pair in ids.chunks(2) {
        assert!(book.set_alt_text(sheet, pair[0], Some(WORDS.to_owned()), false));
        assert!(book.set_alt_text(sheet, pair[1], None, true));
    }
    zcel_io::save_as(&book, sheet, out, Some(&source)).unwrap();
}

#[test]
fn alternative_text_is_written_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    for name in FILES {
        let out = dir.path().join(name);
        describe(name, &out);
        let mut again = load(&out);
        let pair = [(Some(WORDS.to_owned()), false), (None, true)];
        assert_eq!(shown(&again), [pair.clone(), pair].concat(), "{name}");
        // The mark and the text come off again.
        let sheet = first(&again);
        let ids: Vec<_> = again.drawings(sheet).map(|d| d.id).collect();
        for id in ids {
            assert!(again.set_alt_text(sheet, id, None, false));
        }
        let plain = dir.path().join(format!("plain-{name}"));
        zcel_io::save_as(&again, sheet, &plain, Some(&out)).unwrap();
        assert_eq!(shown(&load(&plain)), vec![(None, false); 4], "{name}");
        let xml = drawing_part(&plain);
        assert!(!xml.contains("decorative") && !xml.contains("descr="));
    }
}

/// Saves a file of shapes, groups or form controls to `out` with every
/// object of its first sheet with any described.
fn describe_all(name: &str, out: &Path) -> (Vec<String>, SheetId) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle")
        .join(name);
    let mut book = load(&source);
    let sheets = book.sheet_ids();
    let holds = |s: &&SheetId| book.drawings(**s).count() > 0;
    let sheet = *sheets.iter().find(holds).unwrap();
    let drawings: Vec<_> = book
        .drawings(sheet)
        .map(|d| (d.id, d.name.clone()))
        .collect();
    for (id, _) in &drawings {
        book.set_alt_text(sheet, *id, Some(WORDS.to_owned()), false);
    }
    zcel_io::save_as(&book, sheet, out, Some(&source)).unwrap();
    (drawings.into_iter().map(|(_, name)| name).collect(), sheet)
}

#[test]
fn shapes_groups_and_controls_are_described_too() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["shapes.xlsx", "form-controls.xlsx"] {
        let out = dir.path().join(name);
        let (names, sheet) = describe_all(name, &out);
        let again = load(&out);
        let read: Vec<_> = again.drawings(sheet).map(|d| d.name.clone()).collect();
        assert_eq!(read, names, "{name}");
        for d in again.drawings(sheet) {
            assert_eq!(d.description.as_deref(), Some(WORDS), "{name}: {}", d.name);
        }
    }
}

/// Saves a book with formatting far from its data, as it is and cleared.
fn clear(full: &Path, cleared: &Path) {
    let mut book = Book::new();
    let sheet = first(&book);
    let at = |cell: &str| -> CellRef { cell.parse().unwrap() };
    book.set_input(sheet, at("A1"), "1").unwrap();
    let red = StylePatch {
        fill: Some(Some(Color::rgb(0xFF0000))),
        ..StylePatch::default()
    };
    for range in ["A1:B1", "D100:F120"] {
        let (a, b) = range.split_once(':').unwrap();
        book.set_style(sheet, CellRange::new(at(a), at(b)), red.clone());
    }
    zcel_io::save_as(&book, sheet, full, None).unwrap();
    // From the file, as someone would who opens it.
    let mut book = load(full);
    let sheet = first(&book);
    let found = book.excess_formatting(sheet);
    assert!(book.clear_excess(sheet, &found).is_some());
    zcel_io::save_as(&book, sheet, cleared, Some(full)).unwrap();
}

#[test]
fn cleared_formatting_is_not_in_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let (full, cleared) = (
        dir.path().join("full.xlsx"),
        dir.path().join("cleared.xlsx"),
    );
    clear(&full, &cleared);
    let fill = |book: &Book, cell: &str| {
        let style = book.style_at(first(book), cell.parse().unwrap());
        style.fill.is_some()
    };
    assert!(fill(&load(&full), "E110"));
    let book = load(&cleared);
    assert!(fill(&book, "A1") && !fill(&book, "E110"));
    assert!(book.excess_formatting(first(&book)).is_empty());
}

#[test]
#[ignore = "writes files for Excel to open"]
fn write_for_excel() {
    let dir = std::env::var_os("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR");
    let dir = Path::new(&dir).join("zcel");
    std::fs::create_dir_all(&dir).unwrap();
    for name in FILES {
        describe(name, &dir.join(format!("alt-{name}")));
    }
    for name in ["shapes.xlsx", "form-controls.xlsx"] {
        describe_all(name, &dir.join(format!("alt-{name}")));
    }
    clear(
        &dir.join("excess-full.xlsx"),
        &dir.join("excess-cleared.xlsx"),
    );
}
