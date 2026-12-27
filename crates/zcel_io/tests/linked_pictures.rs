//! Linked pictures, pictures of cells that follow them: read from
//! `linked-pictures.xlsx`, which Excel 365 made
//! (`tools/oracle/windows/make-linked-pictures.ps1`), and written as Excel
//! writes them.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::{Anchor, Book, Drawing, DrawingKind, Follows, Marker, Note, Picture, SheetId};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/linked-pictures.xlsx")
}

fn names(path: &Path) -> Vec<String> {
    let zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut names: Vec<_> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
    names.sort();
    names
}

fn bytes(path: &Path, name: &str) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = Vec::new();
    let mut part = zip.by_name(name).unwrap();
    part.read_to_end(&mut out).unwrap();
    out
}

fn text(path: &Path, name: &str) -> String {
    String::from_utf8(bytes(path, name)).unwrap()
}

fn load(path: &Path) -> Book {
    let loaded = zcel_io::load(path).unwrap();
    assert!(loaded.report.summary().is_none(), "all of it is read");
    loaded.book
}

fn only(book: &Book, sheet: SheetId) -> Drawing {
    let mut all = book.drawings(sheet);
    let first = all.next().unwrap().clone();
    assert!(all.next().is_none());
    first
}

fn dot() -> Arc<Picture> {
    let png = include_bytes!("../examples/data/dot.png").to_vec();
    Arc::new(Picture::from_bytes(png, None).unwrap())
}

fn linked(cells: &str) -> DrawingKind {
    let mut kind = DrawingKind::picture(dot());
    kind.set_pictured_cells(Some(cells.to_owned()));
    kind
}

fn somewhere(col: u32) -> Anchor {
    Anchor::TwoCell {
        from: Marker::new(col, 0, 1, 0),
        to: Marker::new(col + 2, 0, 4, 0),
        follows: Follows::Move,
        size: Some((1_219_200, 571_500)),
    }
}

/// What the shape of the picture in the legacy drawing says of its cells.
fn shape_cells(path: &Path, part: &str) -> Vec<String> {
    let vml = text(path, part);
    let after = vml.split("<x:FmlaPict>").skip(1);
    after
        .map(|t| t.split('<').next().unwrap().to_owned())
        .collect()
}

#[test]
fn excels_linked_pictures_are_read_and_kept() {
    let mut book = load(&fixture());
    let sheets = book.sheet_ids();
    let first = only(&book, sheets[0]);
    assert_eq!(first.kind.pictured_cells(), Some("$A$1:$B$3"));
    let (sheet, range) = book.pictured_range(sheets[0], &first).unwrap();
    assert_eq!((sheet, range.to_string().as_str()), (sheets[0], "A1:B3"));
    let second = only(&book, sheets[1]);
    assert_eq!(second.kind.pictured_cells(), Some("Block"));
    let (sheet, range) = book.pictured_range(sheets[1], &second).unwrap();
    assert_eq!((sheet, range.to_string().as_str()), (sheets[0], "A1:B2"));

    // Something else changed leaves both parts of them as they were.
    book.set_input(sheets[1], "A9".parse().unwrap(), "9")
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let saved = dir.path().join("kept.xlsx");
    zcel_io::save_as(&book, sheets[0], &saved, Some(&fixture())).unwrap();
    let mut was = names(&fixture());
    was.retain(|n| n != "xl/calcChain.xml");
    assert_eq!(names(&saved), was);
    for part in names(&saved) {
        if part.starts_with("xl/drawings/") || part.starts_with("xl/media/") {
            assert_eq!(bytes(&saved, &part), bytes(&fixture(), &part), "{part}");
        }
    }
}

#[test]
fn the_cells_of_a_linked_picture_move_with_rows_and_names() {
    let mut book = load(&fixture());
    let sheets = book.sheet_ids();
    let insert = zcel_core::LineEdit::insert(zcel_core::Axis::Rows, 0, 1);
    book.edit_lines(sheets[0], insert).unwrap();
    let picture = only(&book, sheets[0]);
    assert_eq!(picture.kind.pictured_cells(), Some("$A$2:$B$4"));
    // Drawn anew, it has another image.
    book.redraw_linked_picture(sheets[0], picture.id, dot(), picture.anchor);
    let dir = tempfile::tempdir().unwrap();
    let saved = dir.path().join("moved.xlsx");
    zcel_io::save_as(&book, sheets[0], &saved, Some(&fixture())).unwrap();
    let drawing = text(&saved, "xl/drawings/drawing1.xml");
    assert!(
        drawing.contains(r#"<a14:cameraTool"#)
            && drawing.contains(r#"cellRange="$A$2:$B$4" spid="_x0000_s1025"/>"#),
        "{drawing}"
    );
    assert_eq!(
        shape_cells(&saved, "xl/drawings/vmlDrawing1.vml"),
        ["$A$2:$B$4"]
    );
    // The images it had are gone, the other picture's are there.
    let media: Vec<_> = names(&saved)
        .into_iter()
        .filter(|n| n.starts_with("xl/media/"))
        .collect();
    assert_eq!(media.len(), 4, "{media:?}");
    let pngs = media.iter().filter(|n| n.ends_with(".png")).count();
    assert_eq!(pngs, 2, "{media:?}");
    let again = load(&saved);
    let picture = only(&again, again.sheet_ids()[0]);
    assert_eq!(picture.kind.pictured_cells(), Some("$A$2:$B$4"));
    assert_eq!(picture.kind.image(), Some(&dot()));
}

#[test]
fn a_new_linked_picture_is_written_in_both_places() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.add_drawing(sheet, somewhere(3), linked("$A$1:$B$3"), None);
    book.add_drawing(sheet, somewhere(7), linked("Sheet1!$A$1"), None);
    // One beside them that is not linked.
    book.add_drawing(sheet, somewhere(12), DrawingKind::picture(dot()), None);
    let dir = tempfile::tempdir().unwrap();
    let saved = dir.path().join("new.xlsx");
    zcel_io::save_as(&book, sheet, &saved, None).unwrap();
    let vml = "xl/drawings/vmlDrawing1.vml";
    assert_eq!(shape_cells(&saved, vml), ["$A$1:$B$3", "Sheet1!$A$1"]);
    let drawing = text(&saved, "xl/drawings/drawing1.xml");
    for number in [1025, 1026] {
        let id = format!("_x0000_s{number}\"");
        assert!(drawing.contains(&id), "{drawing}");
        assert!(text(&saved, vml).contains(&id));
    }
    assert_eq!(drawing.matches("a14:cameraTool").count(), 2);
    assert_eq!(drawing.matches("<mc:Fallback/>").count(), 2);

    // Saved over itself, the shapes are those that are there.
    let over = dir.path().join("over.xlsx");
    zcel_io::save_as(&book, sheet, &over, Some(&saved)).unwrap();
    assert_eq!(names(&over), names(&saved));
    assert_eq!(bytes(&over, vml), bytes(&saved, vml));
    let mut read = load(&over);
    let sheet = read.first_sheet();
    let all: Vec<_> = read.drawings(sheet).cloned().collect();
    let cells: Vec<_> = all.iter().map(|d| d.kind.pictured_cells()).collect();
    assert_eq!(cells, [Some("$A$1:$B$3"), Some("Sheet1!$A$1"), None]);
    assert!(all.iter().all(|d| d.kind.image() == Some(&dot())));

    // One linked no more, and then the other deleted: no shape is left.
    let mut kind = all[0].kind.clone();
    kind.set_pictured_cells(None);
    read.set_drawing_kind(sheet, all[0].id, kind);
    let one = dir.path().join("one.xlsx");
    zcel_io::save_as(&read, sheet, &one, Some(&over)).unwrap();
    assert_eq!(shape_cells(&one, vml), ["Sheet1!$A$1"]);
    let drawing = text(&one, "xl/drawings/drawing1.xml");
    assert_eq!(drawing.matches("cameraTool").count(), 1, "{drawing}");
    read.remove_drawing(sheet, all[1].id);
    let none = dir.path().join("none.xlsx");
    zcel_io::save_as(&read, sheet, &none, Some(&one)).unwrap();
    assert!(!names(&none).iter().any(|n| n.ends_with(".vml")));
    let sheet_xml = text(&none, "xl/worksheets/sheet1.xml");
    assert!(!sheet_xml.contains("legacyDrawing"), "{sheet_xml}");
    assert_eq!(load(&none).drawings(sheet).count(), 2);
}

#[test]
fn a_linked_picture_stands_beside_notes_and_on_copies_of_its_sheet() {
    let mut book = load(&fixture());
    let sheets = book.sheet_ids();
    book.set_note(
        sheets[0],
        "D9".parse().unwrap(),
        Some(Note::new("a note", Some("zcel"))),
    );
    let copy = book.duplicate_sheet(sheets[0]).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let saved = dir.path().join("copied.xlsx");
    zcel_io::save_as(&book, sheets[0], &saved, Some(&fixture())).unwrap();
    let again = load(&saved);
    let ids = again.sheet_ids();
    for sheet in [ids[0], ids[1]] {
        let picture = only(&again, sheet);
        assert_eq!(picture.kind.pictured_cells(), Some("$A$1:$B$3"));
        assert_eq!(again.pictured_range(sheet, &picture).unwrap().0, sheet);
    }
    assert!(book.contains_sheet(copy));
    let shapes: usize = names(&saved)
        .iter()
        .filter(|n| n.ends_with(".vml"))
        .map(|n| shape_cells(&saved, n).len())
        .sum();
    assert_eq!(shapes, 3);
    // Each number is of one shape: Excel would show a picture twice whose
    // shape it has to number anew.
    let mut numbers: Vec<_> = names(&saved)
        .iter()
        .filter(|n| n.starts_with("xl/drawings/drawing"))
        .map(|n| text(&saved, n))
        .map(|xml| xml.split("spid=\"").nth(1).unwrap()[..13].to_owned())
        .collect();
    numbers.sort();
    assert_eq!(
        numbers,
        ["_x0000_s1025\"", "_x0000_s2049\"", "_x0000_s3073\""]
    );
}

/// Writes what `make-linked-pictures.ps1 -Check` has Excel read, into the
/// folder `ZCEL_ORACLE_DIR` names.
#[test]
#[ignore = "writes files for Excel to open"]
fn write_linked_pictures_for_excel() {
    let dir = PathBuf::from(std::env::var_os("ZCEL_ORACLE_DIR").unwrap());
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (at, value) in [("A1", "Name"), ("B1", "Sum"), ("B2", "12.5")] {
        book.set_input(sheet, at.parse().unwrap(), value).unwrap();
    }
    book.add_drawing(sheet, somewhere(3), linked("$A$1:$B$3"), None);
    book.add_drawing(sheet, somewhere(7), linked("Sheet1!$A$1"), None);
    zcel_io::save_as(&book, sheet, &dir.join("made.xlsx"), None).unwrap();
    let mut book = load(&fixture());
    let sheets = book.sheet_ids();
    book.edit_lines(
        sheets[0],
        zcel_core::LineEdit::insert(zcel_core::Axis::Rows, 0, 1),
    )
    .unwrap();
    book.set_note(
        sheets[0],
        "D9".parse().unwrap(),
        Some(Note::new("a note", Some("zcel"))),
    );
    book.duplicate_sheet(sheets[0]).unwrap();
    let edited = dir.join("edited.xlsx");
    zcel_io::save_as(&book, sheets[0], &edited, Some(&fixture())).unwrap();
}

/// Excel read the formulas and sizes back from such a file.
#[test]
fn an_xlsb_file_has_it_in_the_drawing_with_the_notes() {
    let book = load(&fixture());
    let sheet = book.first_sheet();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("linked.xlsb");
    zcel_io::save_as(&book, sheet, &path, None).unwrap();
    let vml = "xl/drawings/vmlDrawing1.vml";
    assert_eq!(shape_cells(&path, vml), ["$A$1:$B$3"]);
}
