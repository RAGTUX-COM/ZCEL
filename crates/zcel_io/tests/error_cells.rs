//! Errors in cells are errors in the file, whether a constant, a value an
//! array spills or the result of a formula: Excel reads each back as an
//! error (`ISERROR`), where text of the same letters is none.

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::{Book, CellError, CellRef, CellValue, SheetId};

fn at(cell: &str) -> CellRef {
    cell.parse().unwrap()
}

/// Every error Excel has.
fn errors() -> Vec<CellError> {
    let all = CellError::ALL.into_iter();
    all.filter(|e| *e != CellError::Circular).collect()
}

/// `book` saved over a copy of `from`, or as a new file.
fn saved(book: &Book, from: Option<&Path>, name: &str) -> PathBuf {
    let dir = std::env::var_os("ZCEL_ORACLE_DIR").map_or_else(
        || Path::new(env!("CARGO_TARGET_TMPDIR")).to_owned(),
        PathBuf::from,
    );
    let out = dir.join(name);
    std::fs::remove_file(&out).ok();
    if let Some(from) = from {
        std::fs::copy(from, &out).unwrap();
    }
    zcel_io::save(book, book.first_sheet(), &out).unwrap();
    out
}

fn part(path: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
    out
}

/// The tag of a cell in the part of a sheet.
fn tag(xml: &str, cell: &str) -> String {
    let start = xml.find(&format!("<c r=\"{cell}\"")).expect(cell);
    xml[start..].split('>').next().unwrap().to_owned()
}

/// The errors down column A, and formulas that give some.
fn filled(mut book: Book, sheet: SheetId) -> Book {
    for (row, e) in errors().into_iter().enumerate() {
        let cell = CellRef::new(row as u32, 0);
        book.set_input(sheet, cell, e.as_str()).unwrap();
        assert_eq!(book.get(sheet, cell), Some(&CellValue::Error(e)));
    }
    for (cell, input) in [
        ("C1", "=FILTER({1,2},{0,0})"),
        ("D1", "=IF({1;0;0},1,NA())"),
        ("E1", "=1/0"),
        ("F1", "'#N/A"),
    ] {
        book.set_input(sheet, at(cell), input).unwrap();
    }
    book
}

fn check(path: &Path, sheet_part: &str, index: usize) {
    let xml = part(path, sheet_part);
    let read = zcel_io::load(path).unwrap().book;
    let sheet = read.sheet_ids()[index];
    for (row, e) in errors().into_iter().enumerate() {
        let cell = CellRef::new(row as u32, 0);
        let tag = tag(&xml, &cell.to_string());
        assert!(tag.contains(" t=\"e\""), "{e}: {tag}");
        assert_eq!(read.get(sheet, cell), Some(&CellValue::Error(e)));
        assert!(!read.is_formula(sheet, cell));
    }
    for cell in ["C1", "D2", "D3", "E1"] {
        let tag = tag(&xml, cell);
        assert!(tag.contains(" t=\"e\""), "{cell}: {tag}");
    }
    assert!(tag(&xml, "F1").contains(" t=\"s\""));
    assert_eq!(
        read.get(sheet, at("F1")),
        Some(&CellValue::Text("#N/A".into()))
    );
}

#[test]
fn every_error_is_saved_as_an_error() {
    let book = Book::new();
    let sheet = book.first_sheet();
    let book = filled(book, sheet);
    let sheet_part = "xl/worksheets/sheet1.xml";
    let path = saved(&book, None, "errors-new.xlsx");
    check(&path, sheet_part, 0);

    // Over the file, twice.
    let again = zcel_io::load(&path).unwrap().book;
    let over = saved(&again, Some(&path), "errors-over.xlsx");
    check(&over, sheet_part, 0);
    let again = zcel_io::load(&over).unwrap().book;
    let twice = saved(&again, Some(&over), "errors-twice.xlsx");
    check(&twice, sheet_part, 0);

    // With no newer error left, no cell leads to one.
    let mut plain = zcel_io::load(&twice).unwrap().book;
    let sheet = plain.first_sheet();
    for row in 0..errors().len() as u32 {
        plain
            .set_input(sheet, CellRef::new(row, 0), "#N/A")
            .unwrap();
    }
    plain.set_input(sheet, at("C1"), "").unwrap();
    let path = saved(&plain, Some(&twice), "errors-plain.xlsx");
    let xml = part(&path, sheet_part);
    assert!(!xml.contains(" vm=\""), "{xml}");
    assert_eq!(xml.matches("<v>#N/A</v>").count(), errors().len() + 2);
}

/// The rich values Excel wrote for its errors stay, and the cells lead to
/// them again.
#[test]
fn newer_errors_keep_the_values_of_the_file() {
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/corpus/functions2.xlsx");
    let mut book = zcel_io::load(&fixture).unwrap().book;
    let sheet = book.first_sheet();
    book.set_input(sheet, at("Z1"), "#CALC!").unwrap();
    let path = saved(&book, Some(&fixture), "errors-functions.xlsx");
    let values = "xl/richData/rdrichvalue.xml";
    assert_eq!(part(&path, values), part(&fixture, values));
    let xml = part(&path, "xl/worksheets/sheet1.xml");
    for (cell, vm) in [("G133", 1), ("G313", 2), ("Z1", 1)] {
        let tag = tag(&xml, cell);
        assert!(tag.contains(&format!(" vm=\"{vm}\"")), "{cell}: {tag}");
    }
    let read = zcel_io::load(&path).unwrap().book;
    let error = CellValue::Error(CellError::Calc);
    assert_eq!(read.get(read.first_sheet(), at("Z1")), Some(&error));

    // An error the file has no value for.
    book.set_input(sheet, at("Z2"), "#FIELD!").unwrap();
    let path = saved(&book, Some(&fixture), "errors-functions-field.xlsx");
    let read = zcel_io::load(&path).unwrap().book;
    let get = |cell| read.get(read.first_sheet(), at(cell)).cloned();
    assert_eq!(get("Z1"), Some(CellValue::Error(CellError::Calc)));
    assert_eq!(get("Z2"), Some(CellValue::Error(CellError::Field)));
    assert_eq!(get("G313"), Some(CellValue::Error(CellError::Spill)));
}

#[test]
fn errors_go_into_a_workbook_excel_made() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle/form-controls.xlsx");
    let book = zcel_io::load(&fixture).unwrap().book;
    let index = book
        .sheet_ids()
        .iter()
        .position(|s| book.sheet_name(*s) == "Controls")
        .unwrap();
    let sheet = book.sheet_ids()[index];
    let error = Some(CellValue::Error(CellError::NA));
    assert_eq!(book.get(sheet, at("K3")).cloned(), error);
    let path = saved(&book, Some(&fixture), "errors-controls.xlsx");
    let read = zcel_io::load(&path).unwrap().book;
    assert_eq!(read.get(read.sheet_ids()[index], at("K3")).cloned(), error);
    let xml = part(&path, &format!("xl/worksheets/sheet{}.xml", index + 1));
    assert!(tag(&xml, "K3").contains(" t=\"e\""));
}

/// The older formats have eight errors: the newer ones are `#VALUE!`
/// there, and that is what the question before saving says.
#[test]
fn the_other_formats_keep_errors_and_say_which_change() {
    let book = Book::new();
    let sheet = book.first_sheet();
    let newer = "errors such as #SPILL! and #CALC!, which become #VALUE!";
    let pictures = "pictures and data types in cells, which become errors";
    for name in ["errors.xlsb", "errors.ods"] {
        let book = filled(book.clone(), sheet);
        let path = saved(&book, None, name);
        let options = zcel_io::SaveOptions::default();
        let prepared = zcel_io::prepare_with(&book, sheet, &path, None, options).unwrap();
        assert!(prepared.left_out().contains(&newer), "{name}");
        assert!(!prepared.left_out().contains(&pictures), "{name}");

        let read = zcel_io::load(&path).unwrap().book;
        let first = read.first_sheet();
        for (row, e) in errors().into_iter().enumerate() {
            let got = read.get(first, CellRef::new(row as u32, 0));
            let same = Some(&CellValue::Error(e));
            assert!(
                got == same || got == Some(&CellValue::Error(CellError::Value)),
                "{name} {e}: {got:?}"
            );
        }
        let plain = read.get(first, at("A6"));
        assert_eq!(plain, Some(&CellValue::Error(CellError::NA)), "{name}");
    }

    let mut plain = Book::new();
    let sheet = plain.first_sheet();
    plain.set_input(sheet, at("A1"), "#N/A").unwrap();
    let options = zcel_io::SaveOptions::default();
    let prepared = zcel_io::prepare_with(&plain, sheet, Path::new("x.xlsb"), None, options);
    assert!(prepared.unwrap().left_out().is_empty());
}
