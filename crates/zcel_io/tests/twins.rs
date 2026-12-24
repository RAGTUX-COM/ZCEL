//! Workbooks Excel saved as .xlsx and again in the older and the binary
//! formats (`tools/oracle/windows/make-other-formats.ps1`): each loads
//! into the book its .xlsx twin does. The books are compared as zcel
//! writes them, part by part, which holds everything zcel keeps.

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::Book;

fn twin(name: &str) -> PathBuf {
    std::env::var_os("ZCEL_TWINS")
        .map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/twins"),
            PathBuf::from,
        )
        .join(name)
}

fn load(name: &str) -> Book {
    let loaded = zcel_io::load(&twin(name)).unwrap();
    println!("{name}: {:?}", loaded.report.warnings());
    loaded.book
}

/// The parts of the workbook zcel writes for `book` from nothing, without
/// what the file it came from holds beside.
fn parts(book: &Book) -> Vec<(String, String)> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.xlsx");
    zcel_io::save_from(
        book,
        book.first_sheet(),
        &path,
        &[],
        zcel_io::SaveOptions::default(),
    )
    .unwrap();
    parts_of(&path)
}

fn parts_of(path: &Path) -> Vec<(String, String)> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        // The document's properties hold when it was saved.
        if !name.starts_with("docProps/") {
            // Excel ends a note's lines with two characters in .xlsx, which
            // XML reads as one.
            let mut xml = String::from_utf8_lossy(&data).replace("\r\n", "\n");
            xml = xml.replace(
                r#" xmlns:xr9="http://schemas.microsoft.com/office/spreadsheetml/2016/revision9""#,
                "",
            );
            // Excel places a note's box anew for each file, a pixel off.
            while let Some(start) = xml.find("<x:Anchor>") {
                let end = xml[start..].find("</x:Anchor>").unwrap() + 11;
                xml.replace_range(start..start + end, "");
            }
            // The .xlsx files' authors were given another name nobody has
            // (`scrub.py`), which a binary file has no room for.
            if name.starts_with("xl/comments") {
                let start = xml.find("<authors>").unwrap();
                let end = xml.find("</authors>").unwrap();
                xml.replace_range(start..end, "");
                xml = xml.replace(r#" authorId="0""#, "");
                xml = xml.replace(r#" authorId="1""#, "");
            }
            out.push((name, xml));
        }
    }
    out.sort();
    out
}

/// The elements of `a` and `b` from their first difference on.
fn difference(a: &str, b: &str) -> Option<String> {
    let split = |s: &str| -> Vec<String> { s.split_inclusive('>').map(str::to_owned).collect() };
    let (a, b) = (split(a), split(b));
    let at = (0..a.len().max(b.len())).find(|&i| a.get(i) != b.get(i))?;
    let piece = |v: &[String]| v[at.saturating_sub(4).min(v.len())..(at + 6).min(v.len())].concat();
    Some(format!("  xlsx: {}\n  twin: {}", piece(&a), piece(&b)))
}

/// Every part in which the book of `name` differs from the .xlsx one's.
fn differences(name: &str) -> Vec<String> {
    let stem = name.split('.').next().unwrap();
    let ours = parts(&load(&format!("{stem}.xlsx")));
    let theirs = parts(&load(name));
    let names =
        |parts: &[(String, String)]| -> Vec<String> { parts.iter().map(|p| p.0.clone()).collect() };
    let mut out = Vec::new();
    if names(&ours) != names(&theirs) {
        out.push(format!("{:?}\n{:?}", names(&ours), names(&theirs)));
    }
    for (part, xml) in &ours {
        if let Some((_, other)) = theirs.iter().find(|p| p.0 == *part)
            && let Some(difference) = difference(xml, other)
        {
            out.push(format!("{part}\n{difference}"));
        }
    }
    out
}

fn assert_twin(name: &str) {
    let differences = differences(name);
    assert!(differences.is_empty(), "{name}\n{}", differences.join("\n"));
}

#[test]
fn an_xlsb_workbooks_looks_are_its_xlsx_twins() {
    assert_twin("looks.xlsb");
}

#[test]
fn an_xlsb_workbooks_rules_and_page_are_its_xlsx_twins() {
    assert_twin("rules.xlsb");
    assert_authors("rules.xlsb");
}

/// The notes are by the name Excel writes for nobody's.
fn assert_authors(name: &str) {
    let book = load(name);
    let notes = book.notes(book.first_sheet()).unwrap();
    assert!(!notes.is_empty(), "{name}");
    for note in notes.values() {
        assert_eq!(note.author.as_deref(), Some("Author"), "{name}");
    }
}

#[test]
fn an_xlsb_workbooks_formulas_are_its_xlsx_twins() {
    assert_twin("formulas.xlsb");
}

#[test]
fn an_xlsb_workbooks_chart_and_picture_are_its_xlsx_twins() {
    assert_twin("objects.xlsb");
}

/// Saving the binary workbook as .xlsx keeps what zcel does not model, as
/// saving the .xlsx one does.
#[test]
fn an_xlsb_workbook_saved_as_xlsx_keeps_its_drawings() {
    let dir = tempfile::tempdir().unwrap();
    let saved = |name: &str| {
        let book = load(name);
        let path = dir.path().join(format!("{name}.xlsx"));
        zcel_io::save_as(&book, book.first_sheet(), &path, Some(&twin(name))).unwrap();
        parts_of(&path)
    };
    let (ours, theirs) = (saved("objects.xlsx"), saved("objects.xlsb"));
    for part in [
        "xl/charts/chart1.xml",
        "xl/drawings/drawing1.xml",
        "xl/media/image1.png",
        "xl/theme/theme1.xml",
    ] {
        let of = |parts: &[(String, String)]| parts.iter().find(|p| p.0 == part).cloned();
        assert!(of(&theirs).is_some(), "{part}");
        assert_eq!(of(&ours), of(&theirs), "{part}");
    }
    assert!(!theirs.iter().any(|(name, _)| name.ends_with(".bin")));
}

/// Prints how each workbook in `ZCEL_TWINS` differs from its .xlsx twin.
#[test]
#[ignore = "for looking at more files by hand"]
fn every_twin_in_the_folder() {
    let mut names: Vec<String> = std::fs::read_dir(twin(""))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| {
            let only = std::env::var("ZCEL_TWINS_ONLY");
            match only {
                Ok(end) => n.ends_with(&end),
                Err(_) => [".xlsb", ".xls", ".ods"].iter().any(|e| n.ends_with(e)),
            }
        })
        .collect();
    names.sort();
    for name in names {
        if let Err(e) = zcel_io::load(&twin(&name)) {
            println!("== {name}: {e}");
            continue;
        }
        let differences = differences(&name);
        println!(
            "== {name}: {}\n{}",
            differences.len(),
            differences.join("\n")
        );
    }
}
