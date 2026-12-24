//! Copied drawings through a save: pictures, charts, shapes and groups
//! pasted on another sheet and in another book, with the parts of their
//! file they name, each written as a drawing of its own.

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{Anchor, Book, Drawing, DrawingKind, Follows, Marker, SheetId};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn parts(path: &Path) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut entry = zip.by_index(i).unwrap();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            (entry.name().unwrap().into_owned(), bytes)
        })
        .collect()
}

fn text(parts: &[(String, Vec<u8>)], name: &str) -> String {
    let found = parts.iter().find(|(n, _)| n == name);
    String::from_utf8(found.unwrap_or_else(|| panic!("no {name}")).1.clone()).unwrap()
}

fn count(parts: &[(String, Vec<u8>)], start: &str) -> usize {
    parts.iter().filter(|(n, _)| n.starts_with(start)).count()
}

/// Every relationship in the package names a part it has, and every
/// number of a drawing part is given once.
fn assert_whole(parts: &[(String, Vec<u8>)]) {
    let names: HashSet<&str> = parts.iter().map(|(n, _)| n.as_str()).collect();
    let types = text(parts, "[Content_Types].xml");
    for (name, bytes) in parts {
        let xml = String::from_utf8_lossy(bytes);
        if let Some((dir, _)) = name.split_once("_rels/") {
            for rel in xml.split("<Relationship ").skip(1) {
                let rel = &rel[..rel.find('>').unwrap()];
                let target = rel.split("Target=\"").nth(1).unwrap();
                let target = &target[..target.find('"').unwrap()];
                if rel.contains("External") {
                    continue;
                }
                let mut at: Vec<&str> = match target.starts_with('/') {
                    true => Vec::new(),
                    false => dir.split('/').filter(|s| !s.is_empty()).collect(),
                };
                for step in target.split('/').filter(|s| !s.is_empty()) {
                    match step {
                        ".." => _ = at.pop(),
                        step => at.push(step),
                    }
                }
                assert!(names.contains(at.join("/").as_str()), "{name}: {target}");
            }
        }
        if name.starts_with("xl/charts/") && !name.contains("_rels") {
            assert!(types.contains(&format!("PartName=\"/{name}\"")), "{name}");
        }
        if name.starts_with("xl/drawings/drawing") {
            let mut seen = HashSet::new();
            // A wrapped object is in its choice and in its fallback.
            if !xml.contains("AlternateContent") {
                for tag in xml.split("cNvPr id=\"").skip(1) {
                    let id = &tag[..tag.find('"').unwrap()];
                    assert!(seen.insert(id.to_owned()), "{name}: {id} twice");
                }
            }
        }
    }
}

fn below(row: u32) -> Anchor {
    Anchor::TwoCell {
        from: Marker::new(1, 0, row, 0),
        to: Marker::new(6, 0, row + 10, 0),
        follows: Follows::MoveAndSize,
        size: None,
    }
}

/// Copies every drawing of the first sheet of `book`, read from `package`,
/// onto `to`, one below the other.
fn copy_all(book: &Book, package: &[u8], from: SheetId, onto: &mut Book, to: SheetId) -> usize {
    let copies: Vec<Drawing> = book
        .drawings(from)
        .filter_map(|d| zcel_io::copied_drawing(book, from, d, Some(package)))
        .collect();
    let many = copies.len();
    assert_eq!(many, book.drawings(from).count());
    for (n, mut copy) in copies.into_iter().enumerate() {
        assert!(copy.source.is_some(), "{}", copy.name);
        copy.anchor = below(40 + 12 * n as u32);
        onto.paste_drawing(to, copy).unwrap();
    }
    many
}

#[test]
fn copies_on_another_sheet_and_in_another_book_have_their_parts() {
    let dir = tempfile::tempdir().unwrap();
    for name in [
        "corpus/images.xlsx",
        "corpus/charts.xlsx",
        "excel-oracle/shapes.xlsx",
    ] {
        let source = fixture(name);
        let package = std::fs::read(&source).unwrap();
        let mut book = zcel_io::load(&source).unwrap().book;
        let read = book.clone();
        let first = book.sheet_ids()[0];
        let kinds = |book: &Book, sheet| -> Vec<DrawingKind> {
            book.drawings(sheet).map(|d| d.kind.clone()).collect()
        };
        let had = kinds(&book, first);
        // On the sheet itself, on a new one, and in a new book.
        let many = copy_all(&read, &package, first, &mut book, first);
        let sheet = book.add_sheet(None, None).unwrap();
        copy_all(&read, &package, first, &mut book, sheet);
        let mut other = Book::new();
        let there = other.sheet_ids()[0];
        copy_all(&read, &package, first, &mut other, there);

        let out = dir.path().join("book.xlsx");
        zcel_io::save_as(&book, first, &out, Some(&source)).unwrap();
        let saved = parts(&out);
        assert_whole(&saved);
        // Copies of an image show the image there is.
        let media = |parts: &[(String, Vec<u8>)]| count(parts, "xl/media/");
        assert_eq!(media(&saved), media(&parts(&source)), "{name}");
        let back = zcel_io::load(&out).unwrap().book;
        let ids = back.sheet_ids();
        assert_eq!(back.drawings(ids[0]).count(), 2 * many, "{name}");
        let copied = *ids.last().unwrap();
        for sheet in [ids[0], copied] {
            let now = kinds(&back, sheet);
            let now = &now[now.len() - many..];
            for (now, had) in now.iter().zip(&had) {
                assert_same(now, had, name);
            }
        }
        let names: HashSet<_> = back.drawings(ids[0]).map(|d| d.name.clone()).collect();
        // Copies of numbered ones are numbered on.
        assert!(names.len() > many || name.ends_with("shapes.xlsx"));

        // Saved again, nothing is written twice.
        let again = dir.path().join("again.xlsx");
        std::fs::copy(&out, &again).unwrap();
        zcel_io::save_as(&book, first, &again, Some(&again)).unwrap();
        let resaved = parts(&again);
        assert_whole(&resaved);
        let names = |parts: &[(String, Vec<u8>)]| {
            // A sheet the file did not have gets a new part each time.
            let names = parts.iter().map(|(n, _)| n.clone());
            let mut names: Vec<String> = names.filter(|n| !n.contains("worksheets")).collect();
            names.sort();
            names
        };
        assert_eq!(names(&resaved), names(&saved), "{name}");

        let out = dir.path().join("other.xlsx");
        zcel_io::save_as(&other, there, &out, None).unwrap();
        assert_whole(&parts(&out));
        let back = zcel_io::load(&out).unwrap().book;
        let now = kinds(&back, back.sheet_ids()[0]);
        assert_eq!(now.len(), many);
        for (now, had) in now.iter().zip(&had) {
            assert_same(now, had, name);
        }
    }
}

/// The two are the same but for where a file puts them.
fn assert_same(now: &DrawingKind, had: &DrawingKind, file: &str) {
    match (now, had) {
        (DrawingKind::Shape(now), DrawingKind::Shape(had)) => {
            // Its size on the sheet is the anchor's.
            let mut now = zcel_core::shape::Object::clone(now);
            now.place = had.place;
            assert_eq!(&now.kind, &had.kind, "{file}: {}", had.name);
        }
        (DrawingKind::Chart(now), DrawingKind::Chart(had)) => {
            assert_eq!(now.formulas(), had.formulas(), "{file}");
            assert_eq!(now.form(), had.form(), "{file}");
            assert_eq!(now.title, had.title, "{file}");
        }
        (now, had) => assert_eq!(now, had, "{file}"),
    }
}

/// A copy changed since leaves the chart it is of as it was, on its sheet
/// and moved on to another.
#[test]
fn a_changed_copy_leaves_its_chart_alone() {
    let dir = tempfile::tempdir().unwrap();
    let source = fixture("corpus/charts.xlsx");
    let package = std::fs::read(&source).unwrap();
    let mut book = zcel_io::load(&source).unwrap().book;
    let first = book.sheet_ids()[0];
    let is_chart = |d: &&Drawing| matches!(d.kind, DrawingKind::Chart(_));
    let old = book.drawings(first).find(is_chart).unwrap().clone();
    let copy = zcel_io::copied_drawing(&book, first, &old, Some(&package)).unwrap();
    let DrawingKind::Chart(chart) = &copy.kind else {
        unreachable!()
    };
    let mut chart = zcel_core::chart::Chart::clone(chart);
    chart.set_title("A copy");
    let id = book.paste_drawing(first, copy).unwrap();
    book.set_chart(first, id, chart.clone());
    // As Move Chart does it.
    let sheet = book.add_sheet(None, None).unwrap();
    let kind = DrawingKind::Chart(std::sync::Arc::new(chart));
    let moved = book.add_drawing(sheet, below(2), kind, None).unwrap();
    book.carry_drawing((first, id), (sheet, moved));

    let out = dir.path().join("book.xlsx");
    zcel_io::save_as(&book, first, &out, Some(&source)).unwrap();
    assert_whole(&parts(&out));
    let back = zcel_io::load(&out).unwrap().book;
    let titles = |sheet| -> Vec<String> {
        let charts = back.drawings(sheet).filter_map(|d| match &d.kind {
            DrawingKind::Chart(chart) => Some(chart.title_input()),
            _ => None,
        });
        charts.collect()
    };
    let DrawingKind::Chart(old) = &old.kind else {
        unreachable!()
    };
    let here = titles(back.sheet_ids()[0]);
    assert_eq!(here[0], old.title_input());
    assert_eq!(here.last().unwrap(), "A copy");
    assert_eq!(titles(*back.sheet_ids().last().unwrap()), ["A copy"]);
}

/// Without its file a picture and a chart are written from what the book
/// holds of them.
#[test]
fn a_copy_without_its_file_is_written_from_the_book() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["corpus/images.xlsx", "corpus/charts.xlsx"] {
        let book = zcel_io::load(&fixture(name)).unwrap().book;
        let from = book.sheet_ids()[0];
        let mut other = Book::new();
        let to = other.sheet_ids()[0];
        for drawing in book.drawings(from) {
            let copy = zcel_io::copied_drawing(&book, from, drawing, None).unwrap();
            assert!(copy.source.is_none() && copy.carried.is_none());
            other.paste_drawing(to, copy).unwrap();
        }
        let out = dir.path().join("out.xlsx");
        zcel_io::save_as(&other, to, &out, None).unwrap();
        assert_whole(&parts(&out));
        let back = zcel_io::load(&out).unwrap().book;
        let count = back.drawings(back.sheet_ids()[0]).count();
        assert_eq!(count, book.drawings(from).count(), "{name}");
    }
}

/// A name the user gave stays with a copy; a numbered one goes on
/// counting.
#[test]
fn copies_are_named_as_excel_names_them() {
    let source = fixture("corpus/images.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.sheet_ids()[0];
    let first = book.drawings(sheet).next().unwrap().clone();
    let id = book.paste_drawing(sheet, first.clone()).unwrap();
    assert_eq!(book.drawing(sheet, id).unwrap().name, "Picture 3");
    let id = book.paste_drawing(
        sheet,
        Drawing {
            name: "Logo".into(),
            ..first
        },
    );
    assert_eq!(book.drawing(sheet, id.unwrap()).unwrap().name, "Logo");
}

/// Files for Excel to open (`open-check.ps1`), in `ZCEL_ORACLE_DIR`: each
/// file's drawings copied beside themselves, on a new sheet and into a new
/// book.
#[test]
#[ignore = "writes files for Excel"]
fn write_files_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    for (name, file) in [
        ("images", "corpus/images.xlsx"),
        ("charts", "corpus/charts.xlsx"),
        ("shapes", "excel-oracle/shapes.xlsx"),
        ("chart-ex", "excel-oracle/chart-ex.xlsx"),
    ] {
        let source = fixture(file);
        let package = std::fs::read(&source).unwrap();
        let read = zcel_io::load(&source).unwrap().book;
        let mut book = read.clone();
        let sheet = book.add_sheet(None, None).unwrap();
        let mut other = Book::new();
        for from in read.sheet_ids() {
            copy_all(&read, &package, from, &mut book, from);
            copy_all(&read, &package, from, &mut book, sheet);
            let there = other.first_sheet();
            copy_all(&read, &package, from, &mut other, there);
        }
        let path = out.join(format!("copied-{name}.xlsx"));
        zcel_io::save_as(&book, sheet, &path, Some(&source)).unwrap();
        let path = out.join(format!("copied-{name}-other.xlsx"));
        zcel_io::save_as(&other, other.first_sheet(), &path, None).unwrap();
    }
}
