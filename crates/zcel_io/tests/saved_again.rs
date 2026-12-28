//! A workbook saved more than once without being read again between: what
//! its drawings are made of is in the file it was read from, and that file
//! is another after the first save.

mod saved;

use std::path::Path;

use saved::fixture;
use zcel_core::shape::{Object, ObjectKind};
use zcel_core::{Book, CellRef, DrawingKind, Note, SheetId};
use zcel_io::SaveOptions;

/// What each drawing of a sheet shows, by its name: the images in it, and
/// what a chart draws.
fn shown(book: &Book, sheet: SheetId) -> Vec<String> {
    fn images(object: &Object, out: &mut Vec<usize>) {
        if let Some(fill) = object.picture() {
            out.push(fill.picture.bytes.iter().map(|b| usize::from(*b)).sum());
        }
        if let ObjectKind::Group { members, .. } = &object.kind {
            members.iter().for_each(|m| images(m, out));
        }
    }
    let told = |drawing: &zcel_core::Drawing| {
        let mut all = Vec::new();
        let kind = match &drawing.kind {
            DrawingKind::Chart(chart) => {
                let values = chart.all_series().filter_map(|s| s.values.as_ref());
                let values: Vec<_> = values.map(|v| v.formula.clone()).collect();
                format!(
                    "chart {:?} {values:?}",
                    chart.plots.first().map(|p| &p.kind)
                )
            }
            kind => {
                kind.object().iter().for_each(|o| images(o, &mut all));
                if let Some(picture) = kind.image() {
                    all.push(picture.bytes.iter().map(|b| usize::from(*b)).sum());
                }
                all.dedup();
                "shape".to_owned()
            }
        };
        format!("{}: {kind} {all:?}", drawing.name)
    };
    book.drawings(sheet).map(told).collect()
}

fn read(path: &Path) -> Vec<Vec<String>> {
    let book = zcel_io::load(path).unwrap().book;
    let sheets = book.sheet_ids();
    sheets.iter().map(|s| shown(&book, *s)).collect()
}

/// Saves as the app does, which goes on with the book after it.
fn save(book: &mut Book, path: &Path, source: &Path) {
    let sheet = book.first_sheet();
    let options = SaveOptions::default();
    let file = zcel_io::prepare_with(book, sheet, path, Some(source), options).unwrap();
    file.write(path).unwrap();
    file.remember_in(book);
    book.remember_saved_notes(book.note_snapshot());
}

/// Pictures keep their images, and charts what they draw, whichever were
/// deleted, wherever the workbook came from.
#[test]
fn drawings_stay_what_they_are_through_saves() {
    let dir = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    for name in [
        "pictures",
        "shapes",
        "old-shapes",
        "chart-draw",
        "format-pane",
    ] {
        for kind in ["xls", "ods", "xlsb", "xlsx"] {
            for first in ["xlsx", kind]
                .into_iter()
                .skip(usize::from(name != "pictures"))
            {
                let from = fixture(&format!("excel-oracle/{name}.xlsx"));
                let start = dir.path().join(format!("{name}-start.{first}"));
                let read_first = zcel_io::load(&from).unwrap().book;
                zcel_io::save_as(&read_first, read_first.first_sheet(), &start, Some(&from))
                    .unwrap();
                let mut book = zcel_io::load(&start).unwrap().book;
                let sheet = book.first_sheet();
                let path = dir.path().join(format!("{name}.{kind}"));
                let mut source = start;
                for round in 0..3 {
                    save(&mut book, &path, &source);
                    source = path.clone();
                    let (now, was) = (read(&path), shown(&book, sheet));
                    if now[0] != was {
                        let pairs = now[0].iter().zip(&was).filter(|(a, b)| a != b).take(2);
                        wrong.push(format!(
                            "{name} {first} {kind} {round}: {} for {}, {:?}",
                            now[0].len(),
                            was.len(),
                            pairs.collect::<Vec<_>>()
                        ));
                    }
                    let gone = book.drawings(sheet).next().unwrap().id;
                    book.remove_drawing(sheet, gone).unwrap();
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const KINDS: [&str; 4] = ["xlsx", "xlsb", "xls", "ods"];

/// `name`, saved as a file of `kind` and read from it.
fn opened(name: &str, kind: &str, dir: &Path) -> (Book, std::path::PathBuf) {
    let from = fixture(&format!("excel-oracle/{name}.xlsx"));
    let path = dir.join(format!("{name}.{kind}"));
    let book = zcel_io::load(&from).unwrap().book;
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(&from)).unwrap();
    (zcel_io::load(&path).unwrap().book, path)
}

/// What a sheet shows by the name it has in the file.
fn sheet_in(path: &Path, name: &str) -> Vec<String> {
    let book = zcel_io::load(path).unwrap().book;
    let mut sheets = book.sheet_ids().into_iter();
    let sheet = sheets.find(|s| book.sheet_name(*s) == name);
    shown(&book, sheet.unwrap())
}

/// A copy of a sheet keeps its drawings when the original is deleted and the
/// workbook saved more than once.
#[test]
fn a_copy_outlives_its_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    for kind in KINDS {
        for name in ["old-shapes", "pictures", "chart-draw"] {
            let (mut book, path) = opened(name, kind, dir.path());
            let first = book.first_sheet();
            let copy = book.duplicate_sheet(first).unwrap();
            let title = book.sheet_name(copy).to_owned();
            let was = shown(&book, copy);
            save(&mut book, &path, &path);
            book.remove_sheet(first).unwrap();
            for round in 0..3 {
                save(&mut book, &path, &path);
                let now = sheet_in(&path, &title);
                if now != was {
                    wrong.push(format!(
                        "{name} {kind} {round}: {} of {}",
                        now.len(),
                        was.len()
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// So does a sheet deleted, and put back by Undo after a save without it,
/// and its notes.
#[test]
fn a_sheet_put_back_after_a_save_is_whole() {
    let dir = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    for kind in KINDS {
        for name in ["old-shapes", "pictures", "chart-draw"] {
            let (mut book, path) = opened(name, kind, dir.path());
            let first = book.first_sheet();
            let title = book.sheet_name(first).to_owned();
            let at = CellRef::new(40, 1);
            book.set_note(first, at, Some(Note::new("kept", None)));
            save(&mut book, &path, &path);
            book.add_sheet(Some("Other"), None).unwrap();
            let was = shown(&book, first);
            let gone = book.take_sheet(first).unwrap();
            save(&mut book, &path, &path);
            book.restore_sheet(gone);
            for round in 0..3 {
                save(&mut book, &path, &path);
                let now = sheet_in(&path, &title);
                if now != was {
                    wrong.push(format!(
                        "{name} {kind} {round}: {} of {}",
                        now.len(),
                        was.len()
                    ));
                }
                let read = zcel_io::load(&path).unwrap().book;
                let mut sheets = read.sheet_ids().into_iter();
                let sheet = sheets.find(|s| read.sheet_name(*s) == title);
                if read.note_at(sheet.unwrap(), at).is_none() {
                    wrong.push(format!("{name} {kind} {round}: no note"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A chart deleted and put back after a save is the one it was, though
/// another took its place in the file between.
#[test]
fn a_chart_put_back_after_a_save_is_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    for kind in KINDS {
        let (mut book, path) = opened("chart-draw", kind, dir.path());
        let sheet = book.first_sheet();
        let whole = part_of_charts(&path);
        let was = shown(&book, sheet);
        let before = book.drawing_snapshot();
        let first = book.drawings(sheet).next().unwrap().id;
        book.remove_drawing(sheet, first).unwrap();
        save(&mut book, &path, &path);
        let again = book.restore_drawings(before);
        drop(again);
        for round in 0..2 {
            save(&mut book, &path, &path);
            if sheet_in(&path, book.sheet_name(sheet)) != was {
                wrong.push(format!("{kind} {round}"));
            }
            if kind == "xlsx" && part_of_charts(&path) != whole {
                wrong.push(format!("{kind} {round}: a chart's part is another"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The chart parts of a package, whatever they are called.
fn part_of_charts(path: &Path) -> Vec<String> {
    let bytes = std::fs::read(path).unwrap();
    let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else {
        return Vec::new();
    };
    let names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
    let mut out = Vec::new();
    for name in names {
        if name.starts_with("xl/charts/chart") {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut zip.by_name(&name).unwrap(), &mut text).unwrap();
            out.push(text);
        }
    }
    out.sort();
    out
}

/// A sheet moved to another place, or whose neighbour is gone, has its own
/// drawings and notes at every save.
#[test]
fn a_sheet_moved_keeps_what_is_on_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    for kind in KINDS {
        let (mut book, path) = opened("old-shapes", kind, dir.path());
        let first = book.first_sheet();
        let copy = book.duplicate_sheet(first).unwrap();
        let some = book.drawings(copy).next().unwrap().id;
        book.remove_drawing(copy, some).unwrap();
        let note = |text| Some(Note::new(text, None));
        book.set_note(first, CellRef::new(40, 1), note("first"));
        book.set_note(copy, CellRef::new(40, 1), note("second"));
        let names = [first, copy].map(|s| book.sheet_name(s).to_owned());
        save(&mut book, &path, &path);
        let mut book = zcel_io::load(&path).unwrap().book;
        let find = |book: &Book, name: &str| {
            let mut sheets = book.sheet_ids().into_iter();
            sheets.find(|s| book.sheet_name(*s) == name).unwrap()
        };
        let was = names.clone().map(|n| shown(&book, find(&book, &n)));
        let second = find(&book, &names[1]);
        book.move_sheet(second, 0);
        for round in 0..3 {
            save(&mut book, &path, &path);
            let read = zcel_io::load(&path).unwrap().book;
            for (i, name) in names.iter().enumerate() {
                let sheet = find(&read, name);
                if shown(&read, sheet) != was[i] {
                    wrong.push(format!("{kind} {round}: {name}'s drawings"));
                }
                let note = read.note_at(sheet, CellRef::new(40, 1));
                let text = note.map(|n| n.text.clone());
                if text.as_deref() != Some(["first", "second"][i]) {
                    wrong.push(format!("{kind} {round}: {name}'s note is {text:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
