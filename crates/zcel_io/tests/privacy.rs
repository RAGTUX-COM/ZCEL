//! What a save must not leave in the file: the names of people in a
//! workbook that is to hold none, and the parts of what was deleted.
//! `ZCEL_KEEP_PRIVACY` names a folder to leave the files in, for Excel to
//! open.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::print::HeaderFooter;
use zcel_core::{Book, CellRange, DocProperties, MAX_ROWS, NO_ONE};

fn fixtures() -> Vec<PathBuf> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/excel-oracle");
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "xlsx"))
        .collect();
    files.sort();
    files
}

fn fixture(name: &str) -> PathBuf {
    let all = fixtures();
    let found = all.iter().find(|p| p.file_name().unwrap() == name);
    found.unwrap().clone()
}

fn parts(path: &Path) -> BTreeMap<String, String> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut entry = zip.by_index(i).unwrap();
            let name = entry.name().unwrap().into_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            (name, String::from_utf8_lossy(&bytes).into_owned())
        })
        .collect()
}

/// The parts no relationship names, by their file names: enough to tell
/// what was left behind.
fn unnamed(parts: &BTreeMap<String, String>) -> BTreeSet<String> {
    let rels: String = parts
        .iter()
        .filter(|(name, _)| name.ends_with(".rels"))
        .map(|(_, xml)| xml.as_str())
        .collect();
    parts
        .keys()
        .filter(|n| !n.ends_with(".rels") && *n != "[Content_Types].xml")
        .filter(|n| !rels.contains(n.rsplit('/').next().unwrap()))
        .cloned()
        .collect()
}

fn saved(book: &Book, source: &Path, dir: &Path, name: &str) -> BTreeMap<String, String> {
    let path = dir.join(name);
    zcel_io::save_as(book, book.first_sheet(), &path, Some(source)).unwrap();
    if let Ok(folder) = std::env::var("ZCEL_KEEP_PRIVACY") {
        std::fs::copy(&path, Path::new(&folder).join(name)).unwrap();
    }
    parts(&path)
}

/// The fixtures' people are all "Excel User".
#[test]
fn a_workbook_that_keeps_no_personal_information_names_no_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut seen = 0;
    for source in fixtures() {
        let before = parts(&source);
        let names = |parts: &BTreeMap<String, String>| -> Vec<String> {
            let named = parts.iter().filter(|(_, xml)| xml.contains("Excel User"));
            named.map(|(name, _)| name.clone()).collect()
        };
        // The few large files say nothing the others do not.
        if names(&before).len() < 2 || std::fs::metadata(&source).unwrap().len() > 200_000 {
            continue;
        }
        seen += 1;
        let mut book = zcel_io::load(&source).unwrap().book;
        let mut properties = book.properties().clone();
        properties.remove_personal = true;
        properties.last_modified_by = "Excel User".into();
        book.set_properties(properties);
        let name = source.file_name().unwrap().to_string_lossy().into_owned();
        let after = saved(&book, &source, dir.path(), &format!("private-{name}"));
        assert_eq!(names(&after), Vec::<String>::new(), "{name}");
    }
    assert!(seen > 5, "{seen}");
}

#[test]
fn threads_by_no_one_are_read_and_saved_again() {
    let dir = tempfile::tempdir().unwrap();
    let source = fixture("threads-src.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    book.set_properties(DocProperties {
        remove_personal: true,
        ..DocProperties::default()
    });
    saved(&book, &source, dir.path(), "threads.xlsx");
    let path = dir.path().join("threads.xlsx");
    let mut again = zcel_io::load(&path).unwrap().book;
    let sheet = again.first_sheet();
    let was = book.notes(sheet).unwrap().clone();
    let is = again.notes(sheet).unwrap().clone();
    assert_eq!(was.len(), is.len());
    assert!(was.values().any(|n| !n.replies.is_empty()));
    for (at, note) in &is {
        assert_eq!(note.author.as_deref(), Some(NO_ONE), "{at}");
        assert_eq!(note.text, was[at].text);
        assert_eq!(note.replies.len(), was[at].replies.len());
        assert_eq!(note.unsigned(), None);
    }
    // A comment written since is by no one in the file as well.
    let at = "J9".parse().unwrap();
    assert!(again.start_thread(sheet, at, "Ann", "new", "2026-12-24T10:00:00.00"));
    let after = saved(&again, &path, dir.path(), "threads-2.xlsx");
    let named: Vec<&String> = after
        .iter()
        .filter(|(_, xml)| xml.contains("Ann"))
        .map(|(name, _)| name)
        .collect();
    assert!(named.is_empty(), "{named:?}");
}

#[test]
fn comments_all_deleted_leave_no_one_in_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let source = fixture("threads-src.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    for sheet in book.sheet_ids() {
        book.take_notes(sheet, CellRange::rows_span(0, MAX_ROWS - 1));
    }
    let after = saved(&book, &source, dir.path(), "uncommented.xlsx");
    let left: Vec<&String> = after
        .keys()
        .filter(|n| n.contains("omment") || n.contains("person") || n.contains("vml"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    assert!(!after["xl/_rels/workbook.xml.rels"].contains("person"));
}

#[test]
fn a_header_removed_takes_its_picture_along() {
    let dir = tempfile::tempdir().unwrap();
    let source = fixture("header-picture.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    let mut page = book.page_setup(sheet).clone();
    page.header_footer = HeaderFooter::default();
    book.set_page_setup(sheet, page);
    let after = saved(&book, &source, dir.path(), "headless.xlsx");
    let left: Vec<&String> = after.keys().filter(|n| n.contains("media")).collect();
    assert!(left.is_empty(), "{left:?}");
    assert!(!after["xl/worksheets/sheet1.xml"].contains("legacyDrawingHF"));
    // The note and its box stay.
    assert!(after["xl/worksheets/sheet1.xml"].contains("<legacyDrawing "));
    assert!(after.keys().any(|n| n.contains("comments")));
}

/// Every sheet but one deleted, and every drawing of the one left: what
/// they had to themselves is gone too.
#[test]
fn what_is_deleted_leaves_no_part_behind() {
    let dir = tempfile::tempdir().unwrap();
    let mut seen = 0;
    for source in fixtures() {
        if std::fs::metadata(&source).unwrap().len() > 200_000 {
            continue;
        }
        let name = source.file_name().unwrap().to_string_lossy().into_owned();
        let before = parts(&source);
        let mut book = zcel_io::load(&source).unwrap().book;
        let last = *book.visible_sheet_ids().last().unwrap();
        for sheet in book.sheet_ids() {
            if sheet != last {
                book.remove_sheet(sheet).unwrap();
            }
        }
        let drawings: Vec<_> = book.drawings(last).map(|d| d.id).collect();
        for id in drawings {
            book.remove_drawing(last, id);
        }
        let after = saved(&book, &source, dir.path(), &format!("less-{name}"));
        if after.len() < before.len() {
            seen += 1;
        }
        let left: Vec<String> = unnamed(&after)
            .difference(&unnamed(&before))
            .cloned()
            .collect();
        assert!(left.is_empty(), "{name}: {left:?}");
        // What is gone is not spoken of either.
        for part in before.keys().filter(|p| !after.contains_key(*p)) {
            let types = &after["[Content_Types].xml"];
            assert!(!types.contains(&format!("\"/{part}\"")), "{name}: {part}");
        }
        zcel_io::load(&dir.path().join(format!("less-{name}"))).unwrap();
    }
    assert!(seen > 20, "{seen}");
}

/// Properties of the makers' own (Advanced Properties > Custom), which
/// zcel keeps, go with the others; the mark of a final workbook is none.
#[test]
fn custom_properties_go_when_they_are_told_to() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base.xlsx");
    let mut book = Book::new();
    book.set_properties(DocProperties {
        is_final: true,
        ..DocProperties::default()
    });
    zcel_io::save(&book, book.first_sheet(), &base).unwrap();
    let source = dir.path().join("source.xlsx");
    let mut out = zip::ZipWriter::new(std::fs::File::create(&source).unwrap());
    for (name, mut xml) in parts(&base) {
        if name == "docProps/custom.xml" {
            xml = xml.replace(
                "</Properties>",
                "<property fmtid=\"{D5CDD505-2E9C-101B-9397-08002B2CF9AE}\" pid=\"9\" \
                 name=\"Client\"><vt:lpwstr>Secret</vt:lpwstr></property></Properties>",
            );
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(xml.as_bytes()).unwrap();
    }
    out.finish().unwrap();
    let mut book = zcel_io::load(&source).unwrap().book;
    assert_eq!(book.properties().custom, 1);
    assert!(book.properties().is_final);
    let kept = saved(&book, &source, dir.path(), "custom-kept.xlsx");
    assert!(kept["docProps/custom.xml"].contains("Secret"));
    let mut properties = book.properties().clone();
    properties.custom = 0;
    book.set_properties(properties.clone());
    let after = saved(&book, &source, dir.path(), "custom-final.xlsx");
    assert!(!after["docProps/custom.xml"].contains("Secret"));
    assert!(after["docProps/custom.xml"].contains("_MarkAsFinal"));
    properties.is_final = false;
    book.set_properties(properties);
    let after = saved(&book, &source, dir.path(), "custom-gone.xlsx");
    assert!(!after.contains_key("docProps/custom.xml"));
}
