//! Form controls and the macros objects run, in .xls: Excel's own file
//! (`tools/oracle/windows/make-xls-controls.ps1`) and what it reads of it,
//! and what zcel writes read again.

mod saved;

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;

use saved::fixture;
use zcel_core::control::Control;
use zcel_core::{Anchor, Book, CellRef, DrawingKind};

/// What each control is and does, with its text and the cells it is over,
/// by its sheet and its name.
fn controls(path: &Path) -> BTreeMap<String, String> {
    let book = zcel_io::load(path).unwrap().book;
    let mut out = BTreeMap::new();
    for sheet in book.sheet_ids() {
        for drawing in book.drawings(sheet) {
            let DrawingKind::Control(control) = &drawing.kind else {
                continue;
            };
            let Anchor::TwoCell {
                from, to, follows, ..
            } = &drawing.anchor
            else {
                panic!("{}", drawing.name);
            };
            let text = control.look.text.as_ref().map(|body| {
                let runs = body.paragraphs.iter().flat_map(|p| &p.runs);
                runs.map(|run| run.text.as_str()).collect::<String>()
            });
            let plain = Control {
                look: Default::default(),
                ..(**control).clone()
            };
            let name = format!("{sheet:?} {}", drawing.name);
            let said = format!(
                "{plain:?} {text:?} {:?} {} {:?} {:?} {follows:?}",
                drawing.description,
                drawing.hidden,
                (from.col, from.row),
                (to.col, to.row),
            );
            assert!(out.insert(name, said).is_none());
        }
    }
    out
}

/// What a save of `from` as `to` leaves out.
fn save(book: &Book, from: &Path, to: &Path) -> Vec<&'static str> {
    let options = zcel_io::SaveOptions::default();
    let made = zcel_io::prepare_with(book, book.first_sheet(), to, Some(from), options).unwrap();
    let lost = made.left_out().to_vec();
    zcel_io::save_as(book, book.first_sheet(), to, Some(from)).unwrap();
    lost
}

fn converted(from: &Path, to: &Path) -> Vec<&'static str> {
    save(&zcel_io::load(from).unwrap().book, from, to)
}

/// The parts of a package whose names start with `start`, joined.
fn parts(path: &Path, start: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = String::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        if entry.name().unwrap().starts_with(start) {
            entry.read_to_string(&mut out).unwrap();
        }
    }
    out
}

/// `from` with what `change` makes of the text of each of its parts.
fn changed(from: &Path, to: &Path, change: impl Fn(&str, String) -> String) {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(from).unwrap()).unwrap();
    let mut out = zip::ZipWriter::new(std::fs::File::create(to).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        out.start_file(&*name, options).unwrap();
        match String::from_utf8(data) {
            Ok(text) => out.write_all(change(&name, text).as_bytes()).unwrap(),
            Err(data) => out.write_all(data.as_bytes()).unwrap(),
        }
    }
    out.finish().unwrap();
}

#[test]
fn excel_s_two_files_have_the_same_controls() {
    let old = controls(&fixture("twins/controls.xls"));
    let new = controls(&fixture("twins/controls.xls.xlsx"));
    // The two in a group are kept, and not read as controls.
    assert_eq!(old.len(), 31, "{old:#?}");
    for (name, control) in &new {
        assert_eq!(old.get(name), Some(control), "{name}");
    }
    assert_eq!(old.len(), new.len());
}

#[test]
fn controls_come_back() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["twins/controls.xls", "twins/controls.xls.xlsx"] {
        let from = fixture(name);
        let to = dir.path().join("a.xls");
        assert_eq!(converted(&from, &to), Vec::<&str>::new(), "{name}");
        assert_eq!(controls(&to), controls(&from), "{name}");
    }
}

/// One cell changed and the file saved in its place.
#[test]
fn controls_stay_through_a_save_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xls");
    std::fs::copy(fixture("twins/controls.xls"), &path).unwrap();
    let before = controls(&path);
    for turn in 0..3 {
        let mut book = zcel_io::load(&path).unwrap().book;
        let sheet = book.first_sheet();
        book.set_input(sheet, CellRef::new(40, 0), &format!("{turn}"))
            .unwrap();
        save(&book, &path, &path);
        assert_eq!(controls(&path), before, "save {turn}");
    }
}

/// The macros of controls, of those in a group, of a shape and of a chart
/// are names, here and in another workbook, there and back.
#[test]
fn what_objects_run_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let runs = |path: &Path| {
        let mut out = Vec::new();
        for start in ["xl/worksheets/sheet", "xl/drawings/drawing"] {
            let xml = parts(path, start);
            let mut found: Vec<String> = xml
                .split(" macro=\"")
                .skip(1)
                .filter_map(|rest| rest.split('"').next())
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect();
            found.sort();
            out.push(found);
        }
        out
    };
    let twin = runs(&fixture("twins/controls.xls.xlsx"));
    assert_eq!(twin[0].len(), 5, "{twin:?}");
    assert_eq!(twin[1], ["say_hello", "say_hello"]);
    let first = dir.path().join("a.xlsx");
    converted(&fixture("twins/controls.xls"), &first);
    assert_eq!(runs(&first), twin);
    let old = dir.path().join("b.xls");
    converted(&fixture("twins/controls.xls.xlsx"), &old);
    let back = dir.path().join("c.xlsx");
    converted(&old, &back);
    assert_eq!(runs(&back), twin);
}

/// The shapes of two sheets have numbers of their own, those of notes
/// beside controls too: Excel shows one twice whose number is another's.
#[test]
fn the_shapes_of_each_sheet_have_their_own_numbers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xls");
    let mut book = zcel_io::load(&fixture("twins/controls.xls")).unwrap().book;
    for sheet in book.sheet_ids() {
        let note = zcel_core::Note {
            text: "a note".into(),
            ..Default::default()
        };
        book.set_note(sheet, CellRef::new(30, 5), Some(note));
    }
    save(&book, &fixture("twins/controls.xls"), &path);
    let to = dir.path().join("b.xlsx");
    converted(&path, &to);
    let shapes = parts(&to, "xl/drawings/vmlDrawing");
    let mut numbers: Vec<&str> = shapes
        .split("_x0000_s")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    let all = numbers.len();
    numbers.sort_unstable();
    numbers.dedup();
    assert_eq!((all, numbers.len()), (35, 35), "{shapes}");
    assert_eq!(controls(&to).len(), 31);
}

/// A record has room for so many lines; what is chosen of the cells of a
/// longer list likewise.
#[test]
fn long_lists_are_cut_and_named() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("a.xlsx");
    let items: String = (0..5000)
        .map(|n| format!(r#"<item val="line {n}"/>"#))
        .collect();
    changed(&fixture("twins/controls.xls.xlsx"), &from, |_, text| {
        let Some((head, rest)) = text.split_once("<item val=\"one\"/>") else {
            return text;
        };
        let (_, tail) = rest.split_once("</itemLst>").unwrap();
        format!("{head}{items}</itemLst>{tail}")
    });
    let to = dir.path().join("a.xls");
    assert_eq!(converted(&from, &to), ["the last lines of long lists"]);
    let book = zcel_io::load(&to).unwrap().book;
    let items = book.sheet_ids().into_iter().flat_map(|s| {
        book.drawings(s)
            .filter_map(|d| match &d.kind {
                DrawingKind::Control(c) if d.name == "Listed" => Some(c.items.len()),
                _ => None,
            })
            .collect::<Vec<_>>()
    });
    let items: Vec<usize> = items.collect();
    assert!(matches!(items[..], [600..1000]), "{items:?}");
}

/// The controls of an .xlsb, and those Excel 2007 wrote, are only in the
/// drawing with the notes' boxes, which .xls has no place for.
#[test]
fn controls_only_an_old_drawing_has_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture("twins/controls.xls");
    let [binary, whole, old] = ["a.xlsb", "a.xlsx", "a.xls"].map(|n| dir.path().join(n));
    assert_eq!(converted(&from, &binary), Vec::<&str>::new());
    assert_eq!(converted(&binary, &whole), Vec::<&str>::new());
    for path in [&binary, &whole] {
        assert_eq!(converted(path, &old), ["form controls"], "{path:?}");
    }
    // The link of which no values are kept has no list of them, with which
    // Excel refuses the file.
    let link = parts(&whole, "xl/externalLinks/");
    assert!(link.contains("<externalBook") && !link.contains("<sheetDataSet"));
    // Notes are no controls.
    let notes = fixture("twins/objects.xlsb");
    assert!(!converted(&notes, &old).contains(&"form controls"));
}

/// A workbook that was never saved is a name and no place, there and back.
#[test]
fn a_book_without_a_place_stays_without() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("a.xlsx");
    let missing =
        "http://schemas.microsoft.com/office/2006/relationships/xlExternalLinkPath/xlPathMissing";
    changed(
        &fixture("twins/controls.xls.xlsx"),
        &from,
        |name, text| match name {
            "xl/externalLinks/_rels/externalLink1.xml.rels" => format!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{missing}" Target="Sheet1" TargetMode="External"/></Relationships>"#
            ),
            _ => text,
        },
    );
    let (old, new) = (
        dir.path().join("a.xls"),
        dir.path().join("elsewhere/b.xlsx"),
    );
    converted(&from, &old);
    // As Excel writes it, without the mark an address starts with.
    let address = [&[1, 0, 6, 0, 0], &b"Sheet1"[..]].concat();
    let bytes = std::fs::read(&old).unwrap();
    assert!(bytes.windows(address.len()).any(|w| w == address));
    converted(&old, &old);
    std::fs::create_dir(new.parent().unwrap()).unwrap();
    converted(&old, &new);
    let link = parts(&new, "xl/externalLinks/_rels/");
    assert!(
        link.contains(missing) && link.contains(r#"Target="Sheet1""#),
        "{link}"
    );
    for path in [&from, &old, &new] {
        let book = zcel_io::load(path).unwrap().book;
        let places: Vec<&str> = book.external_books().iter().map(|b| &*b.path).collect();
        assert_eq!(places, ["Sheet1"], "{}", path.display());
    }
}

/// The cells of a list named from the last to the first are the same ones.
#[test]
fn cells_of_a_list_named_backwards_are_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("a.xlsx");
    let to = dir.path().join("a.xls");
    let twin = fixture("twins/controls.xls.xlsx");
    changed(&twin, &from, |_, text| {
        text.replace("$Z$1:$Z$10", "$Z$10:$Z$1")
    });
    assert_eq!(converted(&from, &to), Vec::<&str>::new());
    assert_eq!(controls(&to).len(), 31);
}

/// Controls of kinds no sheet has, ones whose parts are gone, and many
/// that are one: named, and no more is written than is there.
#[test]
fn controls_that_are_none_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("a.xlsx");
    let to = dir.path().join("a.xls");
    let twin = fixture("twins/controls.xls.xlsx");
    changed(&twin, &from, |_, text| {
        text.replace(r#"objectType="Spin""#, r#"objectType="EditBox""#)
    });
    assert_eq!(converted(&from, &to), ["form controls"]);
    assert_eq!(controls(&to).len(), 30);
    // Cells that are none.
    changed(&twin, &from, |_, text| {
        text.replace(r#"fmlaLink="$K$1""#, r#"fmlaLink="$K$1:(""#)
    });
    assert_eq!(
        converted(&from, &to),
        ["some cells form controls are linked to"]
    );
    // All stand for the first.
    changed(&twin, &from, |name, text| {
        if !name.starts_with("xl/drawings/drawing1") {
            return text;
        }
        let mut out = text;
        for n in 1026..1050 {
            out = out.replace(&format!(r#"spid="_x0000_s{n}""#), r#"spid="_x0000_s1025""#);
        }
        out
    });
    assert_eq!(converted(&from, &to), ["form controls"]);
}
