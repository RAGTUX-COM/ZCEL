//! The cell formats a load and save used to drop (ROADMAP.md, 0.4-B),
//! through Excel's own file: `cell-formats.xlsx`, made by
//! `tools/oracle/windows/make-cell-formats.ps1`. Each is read into the
//! book, written back into the file and read again.

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{Book, CellRef, SheetId};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle")
        .join(name)
}

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn entry(path: &Path, name: &str) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name(name).ok()?.read_to_string(&mut text).unwrap();
    Some(text)
}

/// The elements directly inside the first `<list>` of `xml`, each as
/// written: `<xf .../>` or `<xf ...>...</xf>`.
fn items(xml: &str, list: &str, item: &str) -> Vec<String> {
    let open = format!("<{list}");
    let start = xml.find(&open).unwrap_or_else(|| panic!("no {list}"));
    let end = xml[start..]
        .find(&format!("</{list}>"))
        .map_or(xml.len(), |e| start + e);
    let mut rest = &xml[xml[start..].find('>').unwrap() + start + 1..end];
    let mut out = Vec::new();
    let (tag, close) = (format!("<{item}"), format!("</{item}>"));
    while let Some(i) = rest.find(&tag) {
        let head_end = rest[i..].find('>').unwrap() + i;
        let stop = if rest[..head_end].ends_with('/') {
            head_end + 1
        } else {
            rest[i..].find(&close).unwrap() + i + close.len()
        };
        out.push(rest[i..stop].to_owned());
        rest = &rest[stop..];
    }
    out
}

fn attr(element: &str, name: &str) -> Option<String> {
    let head = &element[..element.find('>').unwrap()];
    let key = format!(" {name}=\"");
    let start = head.find(&key)? + key.len();
    Some(head[start..start + head[start..].find('"')?].to_owned())
}

/// The cell format (`cellXfs` entry) of a cell of the package at `path`,
/// by the sheet's part and the cell's address.
fn xf_of(path: &Path, sheet: &str, cell: &str) -> String {
    let xml = entry(path, sheet).unwrap();
    let key = format!("<c r=\"{cell}\"");
    let start = xml.find(&key).unwrap_or_else(|| panic!("no {cell}"));
    let s: usize = attr(&xml[start..], "s").map_or(0, |s| s.parse().unwrap());
    items(&entry(path, "xl/styles.xml").unwrap(), "cellXfs", "xf")[s].clone()
}

fn loaded(path: &Path) -> Book {
    zcel_io::load(path).unwrap().book
}

fn sheet(book: &Book, name: &str) -> SheetId {
    book.sheet_by_name(name).unwrap()
}

/// The fixture saved into a copy of itself, untouched.
fn resaved(dir: &Path) -> PathBuf {
    let source = fixture("cell-formats.xlsx");
    let book = loaded(&source);
    let out = dir.join("resaved.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &out, Some(&source)).unwrap();
    out
}

#[test]
fn dbnum_and_locale_general_number_formats_survive() {
    let dir = tempfile::tempdir().unwrap();
    let source = fixture("cell-formats.xlsx");
    let out = resaved(dir.path());
    let want = [
        "[DBNum1][$-411]General",
        "[DBNum2][$-804]General",
        "[DBNum3][$-411]0",
        "[$-412]General",
        "[$-411]ggge\"年\"m\"月\"d\"日\"",
    ];
    for path in [&source, &out] {
        let book = loaded(path);
        let s = sheet(&book, "Numbers");
        for (row, code) in want.iter().enumerate() {
            let cell = CellRef::new(row as u32, 0);
            assert_eq!(
                book.format_at(s, cell).map(|f| f.code()),
                Some(*code),
                "A{}",
                row + 1
            );
        }
    }
    let styles = entry(&out, "xl/styles.xml").unwrap();
    for (row, code) in want.iter().enumerate() {
        let xf = xf_of(&out, "xl/worksheets/sheet3.xml", &format!("A{}", row + 1));
        let id = attr(&xf, "numFmtId").unwrap();
        let written = items(&styles, "numFmts", "numFmt")
            .iter()
            .find(|f| attr(f, "numFmtId").as_deref() == Some(&id))
            .and_then(|f| attr(f, "formatCode"))
            .unwrap();
        assert_eq!(written.replace("&quot;", "\""), *code);
    }
    // General itself is still no format at all.
    let book = loaded(&out);
    assert_eq!(book.format_at(sheet(&book, "Styles"), at("A5")), None);
}
