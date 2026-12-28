//! The pictures and shapes of an .xls file: read as Excel reads them, and
//! written so that they come back.

mod saved;

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use saved::{fixture, part};
use zcel_core::shape::{Fill, Object, ObjectKind};
use zcel_core::{Book, CellRef, DrawingKind};

/// What an object is, for one read in two ways: its place to the pixel.
fn told(object: &Object, name: &str, out: &mut Vec<String>) {
    let turned = object.place;
    let kind = match &object.kind {
        ObjectKind::Shape(shape) => {
            let picture = object.picture().map(|fill| {
                let cut = fill.crop.map(|side| (side * 100.).round());
                (fill.picture.format, fill.picture.bytes.len(), cut)
            });
            let text = shape.text.as_ref().map(|t| t.plain());
            let form = match &shape.geometry {
                zcel_core::shape::geometry::Geometry::Preset { name, .. } => name.as_str(),
                zcel_core::shape::geometry::Geometry::Custom(_) => "drawn",
            };
            format!("{form} {picture:?} {:?}", text.unwrap_or_default())
        }
        ObjectKind::Group { members, .. } => {
            for member in members {
                told(member, &format!("{name}/{}", member.name), out);
            }
            "group".to_owned()
        }
        ObjectKind::Unknown(what) => format!("unknown {what}"),
    };
    out.push(format!(
        "{name}: {kind} turned {:.0} flipped {} {}",
        turned.turn, turned.flip_h, turned.flip_v
    ));
}

fn objects(path: &Path) -> Vec<String> {
    let book = zcel_io::load(path).unwrap().book;
    let mut out = Vec::new();
    for drawing in book.drawings(book.first_sheet()) {
        let object = drawing.kind.object().unwrap_or_else(|| {
            panic!("{}: {:?}", drawing.name, drawing.kind);
        });
        told(object, &drawing.name, &mut out);
        let last = out.last_mut().unwrap();
        *last += &format!(" about {:?} hidden {}", drawing.description, drawing.hidden);
    }
    out
}

/// `path` saved again as `name`, after a cell of it changed.
fn saved_as(path: &Path, to: &Path) -> Book {
    let mut book = zcel_io::load(path).unwrap().book;
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(30, 0), "changed")
        .unwrap();
    zcel_io::save_as(&book, sheet, to, Some(path)).unwrap();
    book
}

/// A copy of an .xls whose shapes have only what Excel 2003 knew of them:
/// their newer form is under a number nothing knows.
fn older(from: &Path, to: &Path) {
    let mut bytes = std::fs::read(from).unwrap();
    let mut found = 0;
    for i in 0..bytes.len() - 1 {
        if bytes[i..].starts_with(&[0xA9, 0xC3]) {
            bytes[i] = 0xAE;
            found += 1;
        }
    }
    assert!(found > 5, "{found}");
    std::fs::write(to, bytes).unwrap();
}

/// Excel draws a picture turned by a quarter anew when it saves an .xls.
fn but_the_turned(mut all: Vec<String>) -> Vec<String> {
    all.retain(|line| !line.starts_with("turned:"));
    all
}

/// A form the older programs have no name for is drawn out in them, and
/// a picture is not cut to one.
fn as_older(line: &str) -> String {
    line.replace("pie: pie ", "pie: drawn ")
        .replace("oval: ellipse ", "oval: rect ")
}

#[test]
fn excel_s_two_files_have_the_same_objects() {
    let new = objects(&fixture("excel-oracle/old-shapes.xlsx"));
    let old = objects(&fixture("excel-oracle/old-shapes.xls"));
    assert_eq!(new.len(), 17, "{new:#?}");
    assert_eq!(old.len(), new.len());
    assert_eq!(but_the_turned(old), but_the_turned(new));
}

/// Files of programs older than Excel 2007 have no newer form beside.
#[test]
fn shapes_are_read_from_what_older_programs_write() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xls");
    older(&fixture("excel-oracle/old-shapes.xls"), &path);
    let mut new = but_the_turned(objects(&fixture("excel-oracle/old-shapes.xlsx")));
    for line in &mut new {
        *line = as_older(line);
    }
    let mut old = but_the_turned(objects(&path));
    // The image of that has its look in it, and is of another size.
    old.retain(|line| !line.starts_with("oval:"));
    new.retain(|line| !line.starts_with("oval:"));
    assert_eq!(old, new);
}

#[test]
fn what_is_written_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture("excel-oracle/old-shapes.xlsx");
    let to = dir.path().join("a.xls");
    saved_as(&from, &to);
    assert_eq!(objects(&to), objects(&from));
    // Also for a program that reads only the older form.
    let bare = dir.path().join("b.xls");
    older(&to, &bare);
    let mut new = objects(&from);
    for line in &mut new {
        *line = as_older(line);
    }
    assert_eq!(objects(&bare), new);
}

/// Opened, changed and saved in place, twice.
#[test]
fn an_old_file_keeps_its_objects_when_it_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xls");
    let from = fixture("excel-oracle/old-shapes.xls");
    std::fs::copy(&from, &path).unwrap();
    for _ in 0..2 {
        let book = zcel_io::load(&path).unwrap().book;
        let options = zcel_io::SaveOptions::default();
        let made =
            zcel_io::prepare_with(&book, book.first_sheet(), &path, Some(&path), options).unwrap();
        assert_eq!(made.left_out(), Vec::<&str>::new());
        drop(made);
        saved_as(&path, &path);
        assert_eq!(objects(&path), objects(&from));
    }
    let book = zcel_io::load(&path).unwrap().book;
    let sheet = book.first_sheet();
    assert!(book.note_at(sheet, CellRef::new(19, 1)).is_some());
}

/// Where objects lead, what a connector joins and a picture's bytes are in
/// the package zcel makes of the file.
#[test]
fn links_and_joints_come_back() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["old-shapes.xls", "old-shapes.xlsx"] {
        let old = dir.path().join("a.xls");
        saved_as(&fixture(&format!("excel-oracle/{name}")), &old);
        let new = dir.path().join("a.xlsx");
        saved_as(&old, &new);
        let xml = part(&new, "xl/drawings/drawing1.xml");
        assert!(xml.contains(r#"tooltip="a tip""#), "{xml}");
        assert!(xml.contains("<a:stCxn "), "{xml}");
        assert!(xml.contains("<a:endCxn "), "{xml}");
        let rels = part(&new, "xl/drawings/_rels/drawing1.xml.rels");
        assert!(rels.contains("https://example.com/picture"), "{rels}");
        assert!(rels.contains("#Sheet1!B5"), "{rels}");
    }
}

/// The place in the file of each byte of its workbook stream that is in a
/// drawing: a copy with some of them changed.
fn damaged(from: &Path, to: &Path, change: &mut dyn FnMut(&mut [u8])) {
    std::fs::copy(from, to).unwrap();
    let mut file = cfb::open_rw(to).unwrap();
    let mut stream = file.open_stream("/Workbook").unwrap();
    let mut data = Vec::new();
    stream.read_to_end(&mut data).unwrap();
    let mut at = 0;
    while let Some(head) = data[at..].first_chunk::<4>() {
        let [a, b, c, d] = *head;
        let len = usize::from(u16::from_le_bytes([c, d]));
        let body = at + 4..at + 4 + len;
        if matches!(
            u16::from_le_bytes([a, b]),
            0x00EB | 0x00EC | 0x003C | 0x005D | 0x01B6
        ) {
            change(&mut data[body.clone()]);
        }
        at = body.end;
    }
    stream.seek(SeekFrom::Start(0)).unwrap();
    stream.write_all(&data).unwrap();
}

/// Whatever is in the records of drawings, the file opens, its cells are
/// there, and it can be saved again.
#[test]
fn damaged_drawings_do_no_harm() {
    let dir = tempfile::tempdir().unwrap();
    let newer = fixture("excel-oracle/old-shapes.xls");
    let bare: PathBuf = dir.path().join("bare.xls");
    older(&newer, &bare);
    let path = dir.path().join("a.xls");
    // The same numbers in every run.
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for round in 0..60 {
        let from = if round % 2 == 0 { &newer } else { &bare };
        damaged(from, &path, &mut |body| {
            for _ in 0..=body.len() / 400 {
                let at = next() as usize % body.len().max(1);
                if let Some(byte) = body.get_mut(at) {
                    *byte = [0, 0xFF, 0x7F, next() as u8][next() as usize % 4];
                }
            }
        });
        let book = zcel_io::load(&path)
            .unwrap_or_else(|e| panic!("{round}: {e}"))
            .book;
        let to = dir.path().join("b.xls");
        zcel_io::save_as(&book, book.first_sheet(), &to, Some(&path))
            .unwrap_or_else(|e| panic!("{round}: {e}"));
        zcel_io::load(&to).unwrap_or_else(|e| panic!("{round}: {e}"));
    }
}

/// Pictures of a kind the format has no room for are written as one it
/// has, and none is written twice.
#[test]
fn a_picture_used_twice_is_written_once() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("a.xls");
    saved_as(&fixture("excel-oracle/old-shapes.xlsx"), &to);
    let mut file = cfb::open(&to).unwrap();
    let mut data = Vec::new();
    file.open_stream("/Workbook")
        .unwrap()
        .read_to_end(&mut data)
        .unwrap();
    let pictures = data
        .windows(8)
        .filter(|w| *w == b"\x89PNG\r\n\x1a\n")
        .count();
    // Beside it, only the tile of a pattern.
    assert!(pictures <= 2, "{pictures}");
    let book = zcel_io::load(&to).unwrap().book;
    let shown = book.drawings(book.first_sheet());
    let shown = shown.filter(|d| matches!(d.kind, DrawingKind::Picture(_)));
    assert_eq!(shown.count(), 4);
}

/// Styles, corrections and colours of pictures, the forms they are cut to
/// and the shadows of shapes come back whole.
#[test]
fn pictures_keep_their_looks() {
    let looks = |path: &Path| -> Vec<String> {
        let book = zcel_io::load(path).unwrap().book;
        let sheets = book.sheet_ids().into_iter();
        let all = sheets.flat_map(|sheet| book.drawings(sheet));
        all.filter_map(|d| Some((&d.name, d.kind.object()?)))
            .filter_map(|(name, object)| {
                let ObjectKind::Shape(shape) = &object.kind else {
                    return None;
                };
                let picture = object
                    .picture()
                    .map(|p| (p.crop, p.alpha, &p.tones, p.effects.len()));
                // The rest of a line may be said or be the usual.
                let line = &shape.line;
                let fill = line.fill.as_ref().filter(|f| **f != Fill::None);
                let line = format!("{:?} {fill:?}", line.width);
                Some(format!(
                    "{name}: {picture:?} {:?} {:?} {line}",
                    shape.geometry, shape.effects
                ))
            })
            .collect()
    };
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("a.xls");
    for name in [
        "old-shapes",
        "pictures",
        "picture-adjustments",
        "picture-colors",
        "picture-styles",
    ] {
        let from = fixture(&format!("excel-oracle/{name}.xlsx"));
        saved_as(&from, &to);
        let (new, old) = (looks(&from), looks(&to));
        assert_eq!(new.len(), old.len(), "{name}");
        for (new, old) in new.iter().zip(&old) {
            assert_eq!(old, new, "{name}");
        }
    }
    // Also as Excel writes them.
    let shown = looks(&fixture("excel-oracle/old-shapes.xls"));
    let oval = shown.iter().find(|line| line.starts_with("oval:")).unwrap();
    assert!(
        oval.contains("ellipse") && oval.contains("shadow: Some"),
        "{oval}"
    );
}
