//! Signature lines (Insert > Signature Line): read from a file Excel 365
//! made (`fixtures/excel-oracle/signature-lines.xlsx`), changed, written
//! and read again. What Excel says of zcel's own files is told by
//! `tools/oracle/windows/make-signature-lines.ps1 -Check`.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::signature::{DESCRIPTION, INSTRUCTIONS, SignatureLine, SignatureSetup};
use zcel_core::{
    Anchor, Book, CellRef, Drawing, DrawingKind, EMU_PER_PIXEL, Follows, Marker, Note,
    PictureFormat, SheetId,
};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle")
        .join("signature-lines.xlsx")
}

fn open(path: &Path) -> Book {
    let loaded = zcel_io::load(path).unwrap();
    assert!(loaded.report.is_empty(), "{:?}", loaded.report);
    loaded.book
}

fn lines(book: &Book, sheet: SheetId) -> Vec<(Drawing, SignatureLine)> {
    let line = |d: &Drawing| match &d.kind {
        DrawingKind::Signature(line) => Some((d.clone(), (**line).clone())),
        _ => None,
    };
    book.drawings(sheet).filter_map(line).collect()
}

fn parts(path: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut file = zip.by_index(i).unwrap();
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).unwrap();
            (file.name().unwrap().into_owned(), bytes)
        })
        .collect()
}

fn vml(path: &Path) -> String {
    let parts = parts(path);
    String::from_utf8(parts["xl/drawings/vmlDrawing1.vml"].clone()).unwrap()
}

/// Every id the relationships of a part name has a part, and every image
/// is named by one.
fn assert_whole(path: &Path) {
    let parts = parts(path);
    let mut named = Vec::new();
    for (name, bytes) in &parts {
        if !name.contains("drawings/_rels/") {
            continue;
        }
        let rels = String::from_utf8_lossy(bytes);
        for target in rels.split("Target=\"../").skip(1) {
            let part = format!("xl/{}", target.split('"').next().unwrap());
            assert!(parts.contains_key(&part), "{name} names {part}");
            named.push(part);
        }
    }
    for part in parts.keys().filter(|n| n.starts_with("xl/media/")) {
        assert!(named.contains(part), "nothing names {part}");
    }
    let types = String::from_utf8_lossy(&parts["[Content_Types].xml"]);
    for part in &named {
        let extension = part.rsplit('.').next().unwrap();
        assert!(types.contains(&format!("Extension=\"{extension}\"")));
    }
}

struct Folder(tempfile::TempDir);

impl Folder {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    /// The book saved into `from` as `name`, and read again.
    fn saved(&self, book: &Book, from: Option<&Path>, name: &str) -> (Book, PathBuf) {
        let path = self.file(name);
        zcel_io::save_as(book, book.first_sheet(), &path, from).unwrap();
        assert_whole(&path);
        (open(&path), path)
    }
}

fn anchor(at: (u32, u32), to: (u32, u32), follows: Follows) -> Anchor {
    Anchor::TwoCell {
        from: Marker::new(at.1, 5 * EMU_PER_PIXEL, at.0, 3 * EMU_PER_PIXEL),
        to: Marker::new(to.1, 0, to.0, 0),
        follows,
        size: None,
    }
}

#[test]
fn excels_lines_are_read() {
    let book = open(&fixture());
    let sheet = book.first_sheet();
    let all = lines(&book, sheet);
    let names: Vec<&str> = all.iter().map(|(d, _)| &*d.name).collect();
    assert_eq!(names, ["Picture 2", "Picture 3", "My line"]);
    let hidden: Vec<bool> = all.iter().map(|(d, _)| d.hidden).collect();
    assert_eq!(hidden, [false, false, true]);
    let locked: Vec<bool> = all.iter().map(|(d, _)| d.is_locked()).collect();
    assert_eq!(locked, [true, true, false]);
    let (first, line) = &all[0];
    assert_eq!(first.description.as_deref(), Some(DESCRIPTION));
    assert_eq!(
        line.setup,
        SignatureSetup {
            signer: "Ada Example".to_owned(),
            title: "Head of \"Tests\" & <more>".to_owned(),
            email: "ada@example.com".to_owned(),
            instructions: "Read it first.\nThen sign.".to_owned(),
            comments: true,
            date: false,
        }
    );
    assert!(line.is_own());
    let picture = line.picture.as_ref().expect("Excel's picture of it");
    assert_eq!(picture.format, PictureFormat::Emf);
    let Anchor::TwoCell { from, follows, .. } = first.anchor else {
        panic!("it follows the cells");
    };
    assert_eq!((from.col, from.row, follows), (3, 7, Follows::Move));
    assert_eq!(all[1].1.setup, SignatureSetup::default());
    assert_eq!(all[1].1.setup.instructions, INSTRUCTIONS);
    assert_eq!(all[2].1.setup.signer, "Nobody");
}

#[test]
fn a_file_of_excels_keeps_its_lines_as_they_were() {
    let folder = Folder::new();
    let mut book = open(&fixture());
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(0, 1), "changed")
        .unwrap();
    let (_, path) = folder.saved(&book, Some(&fixture()), "kept.xlsx");
    let (was, is) = (parts(&fixture()), parts(&path));
    for (name, bytes) in &was {
        if name.contains("drawings/") || name.contains("media/") {
            assert_eq!(bytes, &is[name], "{name}");
        }
    }
    // Neither do the notes, written afresh into the same drawing.
    let note = |text: &str| Note {
        text: text.to_owned(),
        ..Note::default()
    };
    book.set_note(sheet, CellRef::new(1, 0), Some(note("Another")));
    let (again, _) = folder.saved(&book, Some(&fixture()), "noted.xlsx");
    assert_eq!(lines(&again, sheet), lines(&book, sheet));
}

#[test]
fn what_is_changed_of_a_line_is_written() {
    let folder = Folder::new();
    let mut book = open(&fixture());
    let sheet = book.first_sheet();
    let ids: Vec<_> = lines(&book, sheet).iter().map(|(d, _)| d.id).collect();
    let before = book.drawing_snapshot();
    let setup = SignatureSetup {
        signer: "Grace <G> \"H\"".to_owned(),
        instructions: String::new(),
        ..SignatureSetup::default()
    };
    assert!(book.set_signature_setup(sheet, ids[0], setup.clone()));
    let mut drawing = book.drawing(sheet, ids[1]).unwrap().clone();
    drawing.anchor = anchor((30, 1), (36, 5), Follows::MoveAndSize);
    "Zeile_1".clone_into(&mut drawing.name);
    drawing.description = Some("Sign \"here\"".to_owned());
    (drawing.rules.prints, drawing.rules.locked) = (false, false);
    book.set_drawing(sheet, drawing);
    let mut drawing = book.drawing(sheet, ids[2]).unwrap().clone();
    drawing.hidden = false;
    book.set_drawing(sheet, drawing);

    let (again, path) = folder.saved(&book, Some(&fixture()), "changed.xlsx");
    let all = lines(&again, sheet);
    let was = lines(&book, sheet);
    for ((is, line), (was, had)) in all.iter().zip(&was) {
        assert_eq!((&is.name, &is.description), (&was.name, &was.description));
        assert_eq!((is.hidden, is.rules), (was.hidden, was.rules));
        assert_eq!(is.anchor, was.anchor, "{}", is.name);
        assert_eq!((&line.id, &line.setup), (&had.id, &had.setup));
    }
    // The one set up again has a picture of ours, the others Excel's.
    let formats: Vec<_> = all
        .iter()
        .map(|(_, l)| l.picture.as_ref().unwrap().format)
        .collect();
    use PictureFormat::{Emf, Png};
    assert_eq!(formats, [Png, Emf, Emf]);
    let media = |path: &Path| {
        let parts = parts(path);
        parts.keys().filter(|n| n.contains("media/")).count()
    };
    assert_eq!(media(&path), 3);

    // Saved a second time nothing is made anew.
    let (_, second) = folder.saved(&book, Some(&path), "second.xlsx");
    assert_eq!(vml(&second), vml(&path));
    // Undone after the save, it is as it was: with Excel's picture.
    book.restore_drawings(before);
    let (undone, path) = folder.saved(&book, Some(&path), "undone.xlsx");
    let same = |book: &Book| -> Vec<_> {
        let all = lines(book, sheet).into_iter();
        all.map(|(d, l)| {
            (
                d.name, d.hidden, d.rules, d.anchor, l.id, l.setup, l.picture,
            )
        })
        .collect()
    };
    assert_eq!(same(&undone), same(&open(&fixture())));
    assert_eq!(media(&path), 3);
}

#[test]
fn deleted_lines_go_with_their_pictures_and_come_back() {
    let folder = Folder::new();
    let mut book = open(&fixture());
    let sheet = book.first_sheet();
    let before = book.drawing_snapshot();
    let ids: Vec<_> = lines(&book, sheet).iter().map(|(d, _)| d.id).collect();
    for id in ids {
        book.remove_drawing(sheet, id);
    }
    let (none, path) = folder.saved(&book, Some(&fixture()), "none.xlsx");
    assert!(lines(&none, sheet).is_empty());
    assert!(none.note_at(sheet, CellRef::new(1, 0)).is_some());
    assert!(!vml(&path).contains("signatureline"));
    assert!(parts(&path).keys().all(|n| !n.contains("media/")));
    // Undone after that save, they are written from what was read.
    book.restore_drawings(before);
    let (back, _) = folder.saved(&book, Some(&path), "back.xlsx");
    let same = |book: &Book| -> Vec<_> {
        let all = lines(book, sheet).into_iter();
        all.map(|(d, l)| (d.name, d.hidden, d.rules, l.id, l.setup, l.picture))
            .collect()
    };
    assert_eq!(same(&back), same(&book));
}

/// A book with two new lines on the sheet that is copied, and a note.
fn made() -> Book {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(0, 0), "Contract")
        .unwrap();
    let setup = SignatureSetup {
        signer: "Ada Example".to_owned(),
        title: "Head of \"Tests\" & <more>".to_owned(),
        email: "ada@example.com".to_owned(),
        instructions: "Read it first.\nThen sign.".to_owned(),
        comments: true,
        date: false,
    };
    for (row, setup) in [(3, setup), (12, SignatureSetup::default())] {
        let kind = DrawingKind::Signature(Arc::new(SignatureLine::new(setup)));
        let at = anchor((row, 1), (row + 6, 5), Follows::Move);
        book.add_drawing(sheet, at, kind, Some(DESCRIPTION.to_owned()))
            .unwrap();
    }
    book.duplicate_sheet(sheet).unwrap();
    book
}

#[test]
fn new_lines_are_written_as_excel_reads_them() {
    let folder = Folder::new();
    let book = made();
    let (again, path) = folder.saved(&book, None, "new.xlsx");
    let mut ids = Vec::new();
    for sheet in book.sheet_ids() {
        let index = book.sheet_index(sheet).unwrap();
        let (was, is) = (lines(&book, sheet), lines(&again, again.sheet_ids()[index]));
        assert_eq!(is.len(), 2);
        for ((is, line), (was, had)) in is.iter().zip(&was) {
            assert_eq!((&is.name, &is.description), (&was.name, &was.description));
            assert_eq!(is.anchor, was.anchor);
            assert_eq!((&line.id, &line.setup), (&had.id, &had.setup));
            assert_eq!(
                line.picture.as_ref().unwrap().pixel_size(),
                Some((768, 384))
            );
            ids.push(line.id.clone());
        }
    }
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 4, "each line is another one to sign");
    // Saved over, the file stays as it is.
    let (_, second) = folder.saved(&book, Some(&path), "again.xlsx");
    assert_eq!(vml(&second), vml(&path));
    // And one more is numbered after them.
    let mut book = again;
    let sheet = book.first_sheet();
    let kind = DrawingKind::Signature(Arc::new(SignatureLine::new(SignatureSetup::default())));
    let at = anchor((40, 1), (46, 5), Follows::Stay);
    book.add_drawing(sheet, at, kind, None).unwrap();
    let (more, _) = folder.saved(&book, Some(&path), "more.xlsx");
    assert_eq!(lines(&more, sheet).len(), 3);
    assert_eq!(lines(&more, sheet)[2].0.anchor, at);
}

#[test]
fn a_binary_workbook_keeps_them_and_an_ods_says_it_does_not() {
    let folder = Folder::new();
    let book = made();
    let sheet = book.first_sheet();
    let path = folder.file("lines.xlsb");
    let options = zcel_io::SaveOptions::default;
    let made = zcel_io::prepare_with(&book, sheet, &path, None, options()).unwrap();
    assert!(made.left_out().is_empty());
    made.write(&path).unwrap();
    let again = open(&path);
    let setups = |book: &Book| -> Vec<_> {
        let all = lines(book, book.first_sheet()).into_iter();
        all.map(|(_, l)| (l.id, l.setup)).collect()
    };
    assert_eq!(setups(&again), setups(&book));
    let path = folder.file("lines.ods");
    let made = zcel_io::prepare_with(&book, sheet, &path, None, options()).unwrap();
    assert_eq!(made.left_out(), ["signature lines"]);
}
