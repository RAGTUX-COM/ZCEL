//! Signature lines (Insert > Signature Line): read from a file Excel 365
//! made (`fixtures/excel-oracle/signature-lines.xlsx`), changed, written
//! and read again. What Excel says of zcel's own files is told by
//! `tools/oracle/windows/make-signature-lines.ps1 -Check`.

use std::collections::BTreeMap;
use std::io::{Read, Write};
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
fn a_binary_workbook_keeps_them_and_others_say_they_do_not() {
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
    for name in ["lines.ods", "lines.xls"] {
        let path = folder.file(name);
        let made = zcel_io::prepare_with(&book, sheet, &path, None, options()).unwrap();
        assert_eq!(made.left_out(), ["signature lines"], "{name}");
    }
}

/// The fixture with `change` made to its part `name`.
fn fixture_with(dir: &Path, name: &str, change: impl Fn(&str) -> String) -> PathBuf {
    let mut all = parts(&fixture());
    let was = String::from_utf8(all[name].clone()).unwrap();
    let now = change(&was);
    assert_ne!(was, now);
    all.insert(name.to_owned(), now.into_bytes());
    let path = dir.join("changed.xlsx");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for (name, bytes) in &all {
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(name.as_str(), options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
    path
}

/// A `>` may stand as it is in an attribute, and is no end of its tag.
#[test]
fn a_line_whose_text_has_a_greater_than_is_changed_too() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture_with(dir.path(), "xl/drawings/vmlDrawing1.vml", |xml| {
        xml.replacen(&format!("alt=\"{DESCRIPTION}\""), "alt=\"a > b\"", 1)
    });
    let mut book = open(&from);
    let sheet = book.first_sheet();
    let (mut line, _) = lines(&book, sheet)[0].clone();
    assert_eq!(line.description.as_deref(), Some("a > b"));
    line.name = "Named".to_owned();
    line.description = Some("c > d".to_owned());
    line.hidden = true;
    book.set_drawing(sheet, line.clone());
    let path = dir.path().join("saved.xlsx");
    zcel_io::save_as(&book, sheet, &path, Some(&from)).unwrap();
    let (now, _) = lines(&open(&path), sheet)[0].clone();
    assert_eq!(now.name, line.name);
    assert_eq!(now.description, line.description);
    assert!(now.hidden);
}

/// Other programs give the elements of a sheet a prefix. The lines were
/// not read then, and a save took them for deleted.
#[test]
fn lines_of_a_sheet_whose_elements_have_a_prefix_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture_with(dir.path(), "xl/worksheets/sheet1.xml", |xml| {
        let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        let new = format!("<x:legacyDrawing xmlns:x=\"{main}\" ");
        xml.replace("<legacyDrawing ", &new)
    });
    let mut book = open(&from);
    let sheet = book.first_sheet();
    assert_eq!(lines(&book, sheet).len(), 3);
    book.set_input(sheet, CellRef::new(0, 1), "1").unwrap();
    let path = dir.path().join("saved.xlsx");
    zcel_io::save_as(&book, sheet, &path, Some(&from)).unwrap();
    assert_eq!(vml(&path).matches("<o:signatureline").count(), 3);
}

/// XML has no way to say most control characters, which text pasted into
/// the setup may have.
#[test]
fn a_setup_is_written_without_what_xml_cannot_say() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let setup = SignatureSetup {
        signer: "A\u{b}da\u{1}".to_owned(),
        title: "tab\there".to_owned(),
        instructions: "x\u{0}\ny\u{ffff}".to_owned(),
        ..Default::default()
    };
    let kind = DrawingKind::Signature(Arc::new(SignatureLine::new(setup)));
    let at = anchor((3, 1), (9, 5), Follows::Move);
    book.add_drawing(sheet, at, kind, None).unwrap();
    let path = dir.path().join("saved.xlsx");
    zcel_io::save(&book, sheet, &path).unwrap();
    let is_bad = |c: char| c == '\u{ffff}' || (c < ' ' && !matches!(c, '\n' | '\r' | '\t'));
    assert!(!vml(&path).contains(is_bad));
    let setup = lines(&open(&path), sheet)[0].1.setup.clone();
    assert_eq!(setup.signer, "Ada");
    assert_eq!(setup.title, "tab\there");
    assert_eq!(setup.instructions, "x\ny");
}

/// The three kinds of shapes share the one legacy drawing of a sheet.
#[test]
fn lines_notes_and_controls_live_on_one_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture().with_file_name("form-controls.xlsx");
    let count = |book: &Book, sheet: SheetId| {
        let controls = |d: &&Drawing| matches!(d.kind, DrawingKind::Control(_));
        let notes = [1, 2].map(|row| book.note_at(sheet, CellRef::new(row, 1)).is_some());
        (
            book.drawings(sheet).filter(controls).count(),
            lines(book, sheet).len(),
            notes.iter().filter(|n| **n).count(),
        )
    };
    let save = |book: &Book, from: &Path, name: &str| {
        let path = dir.path().join(name);
        zcel_io::save_as(book, book.first_sheet(), &path, Some(from)).unwrap();
        assert_whole(&path);
        (open(&path), path)
    };
    let note = |text: &str| {
        Some(Note {
            text: text.to_owned(),
            ..Note::default()
        })
    };
    let mut book = open(&from);
    let sheet = book.first_sheet();
    for row in [3, 13] {
        let line = SignatureLine::new(SignatureSetup::default());
        let at = anchor((row, 12), (row + 6, 16), Follows::Move);
        book.add_drawing(sheet, at, DrawingKind::Signature(Arc::new(line)), None)
            .unwrap();
    }
    book.set_note(sheet, CellRef::new(1, 1), note("one"));
    book.set_note(sheet, CellRef::new(2, 1), note("two"));
    let (all, path) = save(&book, &from, "all.xlsx");
    assert_eq!(count(&all, sheet), (25, 2, 2));

    // A copied sheet has each of its own.
    let mut copied = all.clone();
    copied.duplicate_sheet(sheet).unwrap();
    let (copied, _) = save(&copied, &path, "copied.xlsx");
    for sheet in copied.sheet_ids() {
        assert_eq!(count(&copied, sheet), (25, 2, 2));
    }

    // The last note goes, then the last line, and the lines come back.
    let mut without = all.clone();
    without.set_note(sheet, CellRef::new(1, 1), None);
    without.set_note(sheet, CellRef::new(2, 1), None);
    let (no_notes, path) = save(&without, &path, "no-notes.xlsx");
    assert_eq!(count(&no_notes, sheet), (25, 2, 0));
    let mut without = no_notes.clone();
    for (line, _) in lines(&no_notes, sheet) {
        without.remove_drawing(sheet, line.id);
    }
    let (no_lines, path) = save(&without, &path, "no-lines.xlsx");
    assert_eq!(count(&no_lines, sheet), (25, 0, 0));
    let (back, _) = save(&no_notes, &path, "back.xlsx");
    assert_eq!(count(&back, sheet), (25, 2, 0));
}
