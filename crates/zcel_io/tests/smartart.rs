//! SmartArt diagrams changed (`smartart.xlsx`, made by Excel): what is
//! saved in their data and their drawing, and that nothing else changes.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::diagram::{Entry, Outline};
use zcel_core::{Anchor, Book, Diagram, Drawing, DrawingKind, Marker};
use zcel_io::diagrams::{DiagramError, OwnLayout, new_diagram, with_outline};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/smartart.xlsx")
}

fn load() -> (Book, Vec<u8>) {
    let bytes = std::fs::read(fixture()).unwrap();
    (read(&bytes), bytes)
}

fn read(bytes: &[u8]) -> Book {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("in.xlsx");
    std::fs::write(&path, bytes).unwrap();
    zcel_io::load(&path).unwrap().book
}

/// The file after a save over `source`.
fn saved(book: &Book, source: &[u8]) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let (from, to) = (dir.path().join("from.xlsx"), dir.path().join("to.xlsx"));
    std::fs::write(&from, source).unwrap();
    zcel_io::save_as(book, book.first_sheet(), &to, Some(&from)).unwrap();
    std::fs::read(to).unwrap()
}

/// The parts of a file by name.
fn parts(bytes: &[u8]) -> HashMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = HashMap::new();
    for n in 0..zip.len() {
        let mut file = zip.by_index(n).unwrap();
        let name = file.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        out.insert(name, bytes);
    }
    out
}

/// The parts of diagrams that say `text`.
fn saying(parts: &HashMap<String, Vec<u8>>, text: &str) -> Vec<String> {
    let mut out: Vec<String> = parts
        .iter()
        .filter(|(name, _)| name.contains("diagrams/"))
        .filter(|(_, bytes)| String::from_utf8_lossy(bytes).contains(&format!(">{text}<")))
        .map(|(name, _)| name.clone())
        .collect();
    out.sort();
    out
}

fn named(book: &Book, name: &str) -> Drawing {
    let mut all = book.drawings(book.first_sheet());
    all.find(|d| d.name == name).unwrap().clone()
}

fn diagram(drawing: &Drawing) -> &Arc<Diagram> {
    match &drawing.kind {
        DrawingKind::Diagram(diagram) => diagram,
        other => panic!("{other:?}"),
    }
}

fn changed(book: &Book, drawing: &Drawing, outline: &Outline) -> Result<Drawing, DiagramError> {
    let measure = zcel_io::FontBook::system();
    with_outline(book, book.first_sheet(), drawing, outline, measure)
}

fn line(level: usize, text: &str) -> Entry {
    Entry {
        level,
        text: text.to_owned(),
        ..Entry::default()
    }
}

fn texts(outline: &Outline) -> Vec<(usize, &str)> {
    outline.iter().map(|e| (e.level, e.text.as_str())).collect()
}

/// The values of an attribute of the tags called `tag` in `xml`.
fn values(xml: &str, tag: &str, key: &str) -> Vec<String> {
    xml.split('<')
        .filter(|t| t.split([' ', '/', '>']).next() == Some(tag))
        .filter_map(|t| {
            let (_, rest) = t.split_once(&format!(" {key}=\""))?;
            Some(rest.split('"').next()?.to_owned())
        })
        .collect()
}

/// That the data and the drawing of a diagram name only points there are.
fn assert_ties(drawing: &Drawing) {
    let of = |end: &str| {
        let rels = &diagram(drawing).parts;
        let rel = rels.rels.iter().find(|r| r.kind.ends_with(end)).unwrap();
        let zcel_core::CarriedTarget::Part(at) = rel.target else {
            panic!("{rel:?}");
        };
        String::from_utf8(rels.parts[at].bytes.to_vec()).unwrap()
    };
    let (data, drawn) = (of("/diagramData"), of("/diagramDrawing"));
    let ids = values(&data, "dgm:pt", "modelId");
    let known: HashSet<&String> = ids.iter().collect();
    assert_eq!(known.len(), ids.len());
    for key in ["srcId", "destId", "parTransId", "sibTransId"] {
        let all = values(&data, "dgm:cxn", key);
        assert!(all.iter().all(|id| known.contains(id)), "{key}");
    }
    let ties = values(&data, "dgm:cxn", "modelId");
    let mut ways = values(&data, "dgm:pt", "cxnId");
    ways.retain(|id| !ties.contains(id));
    assert_eq!(ways, [""; 0]);
    let shown = values(&data, "dgm:prSet", "presAssocID");
    assert!(shown.iter().all(|id| known.contains(id)));
    let drawn = values(&drawn, "dsp:sp", "modelId");
    assert!(!drawn.is_empty() && drawn.iter().all(|id| known.contains(id)));
}

#[test]
fn a_diagram_says_its_lines() {
    let (book, _) = load();
    let list = named(&book, "default");
    let lines = texts(&diagram(&list).outline);
    let said = ["One", "Two", "Three", "Four", "Five"];
    assert_eq!(lines, said.map(|t| (0, t)));
    let chart = book.drawings(book.first_sheet());
    let deepest = chart
        .flat_map(|d| diagram(d).outline.iter().map(|e| e.level))
        .max();
    assert!(deepest > Some(0));
}

#[test]
fn a_line_retyped_is_saved_in_the_data_and_the_drawing() {
    let (mut book, bytes) = load();
    let sheet = book.first_sheet();
    let names: Vec<String> = book.drawings(sheet).map(|d| d.name.clone()).collect();
    for name in &names {
        let was = named(&book, name);
        let mut outline = diagram(&was).outline.clone();
        outline[0].text = "Bread & <butter>".to_owned();
        let new = changed(&book, &was, &outline).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_ties(&new);
        assert_eq!(diagram(&new).outline, outline);
        assert!(book.set_drawing(sheet, new));
    }
    let after = saved(&book, &bytes);
    let all = parts(&after);
    // Once in the data and once in the drawing of each.
    let found = saying(&all, "Bread &amp; &lt;butter&gt;");
    assert_eq!(found.len(), 2 * names.len(), "{found:?}");
    let again = read(&after);
    for name in &names {
        let (was, now) = (named(&book, name), named(&again, name));
        assert_eq!(now.kind, was.kind, "{name}");
        assert_eq!(now.anchor, was.anchor);
    }
    // No part of the diagrams as they were is left.
    let count = |bytes: &[u8]| {
        let all = parts(bytes);
        all.keys().filter(|n| n.contains("diagrams/data")).count()
    };
    assert_eq!(count(&after), count(&bytes));
    // Saved again without a change, all stays as it is.
    let twice = parts(&saved(&again, &after));
    for (name, bytes) in all.iter().filter(|(n, _)| n.contains("diagrams/")) {
        assert_eq!(twice.get(name), Some(bytes), "{name}");
    }
}

#[test]
fn lines_added_moved_and_taken_out_are_laid_out() {
    let (mut book, bytes) = load();
    let sheet = book.first_sheet();
    let was = named(&book, "default");
    let old = diagram(&was).outline.clone();
    let new = vec![
        old[2].clone(),
        Entry {
            level: 1,
            ..old[0].clone()
        },
        line(0, "Six"),
        line(1, "of one\nhalf a dozen"),
        old[4].clone(),
    ];
    let new = changed(&book, &was, &new).unwrap();
    assert_ties(&new);
    let expected = [
        (0, "Three"),
        (1, "One"),
        (0, "Six"),
        (1, "of one\nhalf a dozen"),
        (0, "Five"),
    ];
    assert_eq!(texts(&diagram(&new).outline), expected);
    // The same point still, with what it had.
    assert_eq!(diagram(&new).outline[0].id, old[2].id);
    assert!(book.set_drawing(sheet, new));
    let after = saved(&book, &bytes);
    let again = read(&after);
    assert_eq!(texts(&diagram(&named(&again, "default")).outline), expected);
    assert_eq!(named(&again, "default").kind, named(&book, "default").kind);
    let all = parts(&after);
    assert_eq!(saying(&all, "Six").len(), 2);
    // The others are as they were, and Two is no longer said.
    let others = |book: &Book| -> Vec<DrawingKind> {
        let all = book.drawings(book.first_sheet());
        let all = all.filter(|d| d.name != "default");
        all.map(|d| d.kind.clone()).collect()
    };
    assert_eq!(others(&again), others(&book));
    let before = saying(&parts(&bytes), "Two").len();
    assert_eq!(saying(&all, "Two").len() + 2, before);
}

#[test]
fn a_diagram_put_back_after_a_save_is_whole() {
    let (mut book, bytes) = load();
    let sheet = book.first_sheet();
    let was = named(&book, "default");
    let before = book.drawing_snapshot();
    book.remove_drawing(sheet, was.id).unwrap();
    let without = saved(&book, &bytes);
    let count = |bytes: &[u8]| {
        let all = parts(bytes);
        all.keys().filter(|n| n.contains("diagrams/")).count()
    };
    // Its five parts went.
    assert_eq!(count(&without) + 5, count(&bytes));
    let _ = book.restore_drawings(before);
    let back = saved(&book, &without);
    let again = read(&back);
    assert_eq!(count(&back), count(&bytes));
    assert_eq!(named(&again, "default").kind, was.kind);
    assert_ties(&named(&again, "default"));
}

#[test]
fn a_copied_sheet_has_its_diagrams_whole() {
    let (mut book, bytes) = load();
    let sheet = book.first_sheet();
    let other = book.duplicate_sheet(sheet).unwrap();
    let mut outline = diagram(&named(&book, "default")).outline.clone();
    outline[1].text = "Second".to_owned();
    let new = changed(&book, &named(&book, "default"), &outline).unwrap();
    assert!(book.set_drawing(sheet, new));
    let again = read(&saved(&book, &bytes));
    let kinds = |book: &Book, sheet| -> Vec<DrawingKind> {
        book.drawings(sheet).map(|d| d.kind.clone()).collect()
    };
    assert_eq!(kinds(&again, sheet), kinds(&book, sheet));
    let name = book.sheet_name(other);
    let there = again.sheet_by_name(name).unwrap();
    assert_eq!(kinds(&again, there), kinds(&book, other));
}

/// A new book with a diagram of each of zcel's layouts, one below the
/// other, that say `lines`.
fn with_own(lines: &Outline) -> Book {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (n, layout) in OwnLayout::ALL.into_iter().enumerate() {
        let from = Marker {
            col: 1,
            row: 20 * n as u32 + 1,
            ..Marker::default()
        };
        let anchor = Anchor::OneCell {
            from,
            size: (310 * 12_700, 220 * 12_700),
        };
        let measure = zcel_io::FontBook::system();
        let named = (layout.name().to_owned(), anchor);
        let new = new_diagram(&book, sheet, layout, lines, named, measure).unwrap();
        assert_ties(&new);
        book.paste_drawing(sheet, new).unwrap();
    }
    book
}

fn some_lines() -> Outline {
    vec![
        line(0, "Plan"),
        line(1, "Ask"),
        line(1, "Listen"),
        line(0, "Build"),
        line(1, "Measure"),
        line(0, "Ship"),
    ]
}

#[test]
fn a_new_diagram_is_saved_whole_and_can_be_changed() {
    let lines = some_lines();
    let book = with_own(&lines);
    let sheet = book.first_sheet();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new.xlsx");
    zcel_io::save(&book, sheet, &path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let mut again = read(&bytes);
    for (n, layout) in OwnLayout::ALL.into_iter().enumerate() {
        let drawing = named(&again, layout.name());
        assert_eq!(drawing.kind, named(&book, layout.name()).kind);
        assert_eq!(texts(&diagram(&drawing).outline), texts(&lines));
        assert_ties(&drawing);
        // Every shape is in the diagram.
        let zcel_core::shape::ObjectKind::Group { members, .. } = &diagram(&drawing).object.kind
        else {
            panic!("no shapes");
        };
        let shapes = [3, 3, 5, 6, 9][n];
        assert_eq!(members.len(), shapes, "{layout:?}");
        for member in members {
            let p = member.place;
            let within = p.x >= -1. && p.y >= -1.;
            let within = within && p.x + p.w <= 3_937_001. && p.y + p.h <= 2_794_001.;
            assert!(within, "{layout:?}: {p:?}");
        }
        let mut more = diagram(&drawing).outline.clone();
        more.push(line(0, "Rest"));
        let new = changed(&again, &drawing, &more).unwrap();
        assert_ties(&new);
        assert!(again.set_drawing(again.first_sheet(), new));
    }
    let last = read(&saved(&again, &bytes));
    for layout in OwnLayout::ALL {
        let now = named(&last, layout.name());
        assert_eq!(now.kind, named(&again, layout.name()).kind);
        assert_eq!(diagram(&now).outline.len(), 7);
    }
}

/// How far to the right and down the shapes of a diagram go.
fn reach(drawing: &Drawing) -> (f64, f64) {
    let zcel_core::shape::ObjectKind::Group { members, .. } = &diagram(drawing).object.kind else {
        panic!("no shapes");
    };
    members.iter().fold((0., 0.), |(x, y), m| {
        let p = m.place;
        (f64::max(x, p.x + p.w), f64::max(y, p.y + p.h))
    })
}

#[test]
fn a_diagram_that_was_sized_is_laid_out_in_its_new_size() {
    let book = with_own(&some_lines());
    let was = named(&book, "Block List");
    let mut wide = was.clone();
    let Anchor::OneCell { size, .. } = &mut wide.anchor else {
        panic!("{:?}", wide.anchor);
    };
    *size = (size.0 * 2, size.1 * 2);
    let mut lines = diagram(&was).outline.clone();
    lines[0].text = "Retyped".into();
    // In the size it had, nothing moves far; in twice that, it all grows.
    let ((w, h), kept) = (reach(&was), reach(&changed(&book, &was, &lines).unwrap()));
    assert!((kept.0 / w - 1.).abs() < 0.02 && (kept.1 / h - 1.).abs() < 0.02);
    let grown = reach(&changed(&book, &wide, &lines).unwrap());
    assert!((grown.0 / w - 2.).abs() < 0.05, "{grown:?} of {w}");
    assert!(grown.1 > h * 1.5, "{grown:?} of {h}");
}

#[test]
fn a_new_diagram_may_say_nothing() {
    let book = with_own(&vec![line(0, "")]);
    assert_eq!(book.drawings(book.first_sheet()).count(), 5);
    let many = vec![line(0, "x"); 1001];
    let none = Outline::new();
    for (lines, error) in [
        (&many, DiagramError::TooLarge),
        (&none, DiagramError::Empty),
    ] {
        let was = named(&book, "Process");
        assert_eq!(changed(&book, &was, lines).unwrap_err(), error);
    }
}

/// Every diagram of the file `DIAGRAMS`, or of the fixture, with lines
/// changed, for Excel to open (`tools/oracle/windows/open-check.ps1`).
#[test]
#[ignore = "writes files for Excel"]
fn write_files_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    let source = std::env::var("DIAGRAMS").map_or_else(|_| fixture(), PathBuf::from);
    let book = with_own(&some_lines());
    let to = out.join("smartart-own.xlsx");
    zcel_io::save(&book, book.first_sheet(), &to).unwrap();
    for way in ["retyped", "relined"] {
        let mut book = zcel_io::load(&source).unwrap().book;
        let sheet = book.first_sheet();
        let all: Vec<Drawing> = book.drawings(sheet).cloned().collect();
        for drawing in all {
            let mut outline = diagram(&drawing).outline.clone();
            if way == "retyped" {
                outline[0].text = "Retyped here".to_owned();
            } else {
                outline.push(line(0, "New at the end"));
                outline.push(line(1, "Under it"));
                outline.remove(0);
            }
            match changed(&book, &drawing, &outline) {
                Ok(new) => assert!(book.set_drawing(sheet, new)),
                Err(e) => println!("{way} {}: {e:?}", drawing.name),
            }
        }
        let to = out.join(format!("smartart-{way}.xlsx"));
        zcel_io::save_as(&book, sheet, &to, Some(&source)).unwrap();
    }
}
