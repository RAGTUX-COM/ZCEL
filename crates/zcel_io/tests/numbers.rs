//! Very large and very small numbers in every place a workbook has them:
//! Excel refuses a file with one written out in all its digits. `ZCEL_ORACLE_DIR` names a folder for
//! [`write_files_for_excel`] to leave the files in, for Excel to open.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::chart::{ChartChoice, ChartForm, ChartType};
use zcel_core::{
    Anchor, AxisBound, Book, CellRange, CellRef, CellValue, Color, Comparison, ConditionalRule,
    DataValidation, DrawingKind, Follows, Marker, Rule, Sparkline, SparklineGroup, SparklineKind,
    StylePatch, ValidationKind,
};

/// Formulas, their results, and what Excel 365 was measured to have in
/// the file for such a number, but for digits past those that are needed.
const NUMBERS: [(&str, f64, &str); 12] = [
    ("=1E+300*1", 1e300, "1E+300"),
    ("=1E-300*1", 1e-300, "1E-300"),
    ("=1E+15*1", 1e15, "1000000000000000"),
    ("=1E+16*1", 1e16, "1E+16"),
    (
        "=123456789012345000+688",
        123_456_789_012_345_678.,
        "1.2345678901234568E+17",
    ),
    ("=0.1+0.2", 0.1 + 0.2, "0.30000000000000004"),
    ("=(2-2^-52)*2^1023", f64::MAX, "1.7976931348623157E+308"),
    ("=(2^-52-2)*2^1023", f64::MIN, "-1.7976931348623157E+308"),
    ("=2^-1022", f64::MIN_POSITIVE, "2.2250738585072014E-308"),
    ("=-1E-300*1", -1e-300, "-1E-300"),
    ("=0.00001*1", 0.00001, "1E-5"),
    ("=3/2", 1.5, "1.5"),
];

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn range(a: &str, b: &str) -> CellRange {
    CellRange::new(at(a), at(b))
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/twins")
        .join(name)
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

/// The numbers typed in column A, which keeps fifteen digits of them, and
/// calculated in B, an array formula in C, and a number in a rule, a list
/// of what is allowed, a name, a sparkline's axis, a chart's cells and a
/// chart's axis.
fn everywhere() -> Book {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (row, (formula, n, _)) in (0..).zip(NUMBERS) {
        // Nothing larger can be typed.
        let typed = n.clamp(-9.99E307, 9.99E307);
        book.set_input(sheet, CellRef::new(row, 0), &format!("{typed:.14E}"))
            .unwrap();
        let cell = CellRef::new(row, 1);
        book.set_input(sheet, cell, formula).unwrap();
        assert_eq!(book.get(sheet, cell), Some(&CellValue::Number(n)));
    }
    book.set_input(sheet, at("C1"), "=A1:A4*1").unwrap();
    book.define_name("Big", None, "=1E+300").unwrap();
    book.add_conditional_rule(
        sheet,
        ConditionalRule::new(
            vec![range("A1", "A9")],
            Rule::CellIs {
                op: Comparison::Greater,
                value: "1E+300".into(),
                second: None,
            },
            StylePatch {
                fill: Some(Some(Color::rgb(0xFFC7CE))),
                ..StylePatch::default()
            },
        ),
    )
    .unwrap();
    book.set_validation(
        sheet,
        &[range("E1", "E9")],
        at("E1"),
        DataValidation {
            formula1: "1E-300".into(),
            formula2: "1E+300".into(),
            ..DataValidation::new(ValidationKind::Decimal)
        },
    )
    .unwrap();
    let mut group = SparklineGroup::new(SparklineKind::Column);
    group.sparklines.push(Sparkline {
        at: at("F1"),
        formula: "Sheet1!A1:A4".to_owned(),
    });
    group.min = AxisBound::Custom(-1e300);
    group.max = AxisBound::Custom(1e300);
    book.add_sparkline_group(sheet, group);
    let kind = ChartChoice::Form(ChartForm::from(ChartType::Column));
    let mut chart = book
        .chart_from_range(sheet, range("A1", "A4"), kind)
        .unwrap();
    chart.value_axis.max = Some(1e300);
    let place = Anchor::TwoCell {
        from: Marker::new(7, 0, 1, 0),
        to: Marker::new(14, 0, 16, 0),
        follows: Follows::MoveAndSize,
        size: None,
    };
    book.add_drawing(sheet, place, DrawingKind::Chart(Arc::new(chart)), None)
        .unwrap();
    book
}

/// No part has a number written out in more digits than Excel gives one.
fn assert_short(path: &Path) {
    for (name, xml) in parts(path) {
        let longest = xml
            .split(|c: char| !c.is_ascii_digit())
            .map(str::len)
            .max()
            .unwrap_or(0);
        assert!(longest < 25, "{name} has {longest} digits in a row");
    }
}

#[test]
fn numbers_of_any_size_are_written_as_excel_writes_them() {
    let dir = tempfile::tempdir().unwrap();
    let new = dir.path().join("new.xlsx");
    let again = dir.path().join("again.xlsx");
    let book = everywhere();
    let sheet = book.first_sheet();
    zcel_io::save(&book, sheet, &new).unwrap();
    // The same into the file there is, with a cell changed.
    let mut read = zcel_io::load(&new).unwrap().book;
    read.set_input(sheet, at("D1"), "-1E+300").unwrap();
    zcel_io::save_as(&read, sheet, &again, Some(&new)).unwrap();
    for path in [&new, &again] {
        assert_short(path);
        let sheet_xml = &parts(path)["xl/worksheets/sheet1.xml"];
        let read = zcel_io::load(path).unwrap().book;
        for (row, (_, n, text)) in (1..).zip(NUMBERS) {
            let cell = format!("B{row}");
            let start = sheet_xml.find(&format!(r#"<c r="{cell}""#)).unwrap();
            let xml = &sheet_xml[start..];
            let xml = &xml[..xml.find("</c>").unwrap()];
            assert!(xml.contains(&format!("<v>{text}</v>")), "{xml}");
            let value = read.get(sheet, at(&cell));
            assert_eq!(value, Some(&CellValue::Number(n)), "{cell}");
            let typed = CellRef::new(row - 1, 0);
            assert_eq!(read.get(sheet, typed), book.get(sheet, typed));
        }
        let first = &sheet_xml[..sheet_xml.find("</c>").unwrap()];
        assert!(first.ends_with("<v>1E+300</v>"), "{first}");
    }
    let all: String = parts(&new).into_values().collect();
    assert!(all.contains("<c:v>1E+300</c:v>"));
    assert!(all.contains(r#"<c:max val="1E+300"/>"#));
    assert!(all.contains(r#"manualMin="-1E+300""#));
}

#[test]
fn a_very_large_number_read_from_another_format_is_written_short() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("looks.xlsx");
    for kind in ["xls", "xlsb", "ods", "xlsx"] {
        let source = fixture(&format!("looks.{kind}"));
        let book = zcel_io::load(&source).unwrap().book;
        let sheet = book.first_sheet();
        let large = Some(&CellValue::Number(1e300));
        assert_eq!(book.get(sheet, at("D31")), large, "{kind}");
        zcel_io::save_as(&book, sheet, &path, Some(&source)).unwrap();
        assert_short(&path);
        let read = zcel_io::load(&path).unwrap().book;
        assert_eq!(read.get(sheet, at("D31")), large, "{kind}");
    }
}

/// A book with the numbers as another program spells them, all their
/// digits written out, and ones too small for Excel.
fn spelt_out(dir: &Path) -> Book {
    let path = dir.join("spelt-out.xlsx");
    let mut made = rust_xlsxwriter::Workbook::new();
    let cells = made.add_worksheet();
    for (row, (_, n, _)) in (0..).zip(NUMBERS) {
        cells.write_number(row, 0, n).unwrap();
    }
    for (row, n) in [(20, 5e-324), (21, 1e-310), (22, -0.)] {
        cells.write_number(row, 0, n).unwrap();
    }
    made.save(&path).unwrap();
    zcel_io::load(&path).unwrap().book
}

#[test]
fn numbers_spelt_out_in_a_file_are_read_and_written_short() {
    let dir = tempfile::tempdir().unwrap();
    let book = spelt_out(dir.path());
    let sheet = book.first_sheet();
    let source = dir.path().join("spelt-out.xlsx");
    let path = dir.path().join("short.xlsx");
    for kept in [None, Some(source.as_path())] {
        zcel_io::save_as(&book, sheet, &path, kept).unwrap();
        assert_short(&path);
        let read = zcel_io::load(&path).unwrap().book;
        for row in 0..23 {
            let cell = CellRef::new(row, 0);
            assert_eq!(read.get(sheet, cell), book.get(sheet, cell), "{cell}");
        }
    }
}

#[test]
#[ignore = "writes files for Excel to open"]
fn write_files_for_excel() {
    let dir = PathBuf::from(std::env::var_os("ZCEL_ORACLE_DIR").unwrap());
    let write = |book: &Book, name: &str| {
        let new = dir.join(format!("{name}-new.xlsx"));
        zcel_io::save(book, book.first_sheet(), &new).unwrap();
        let mut read = zcel_io::load(&new).unwrap().book;
        let sheet = read.first_sheet();
        read.set_input(sheet, at("Z50"), "-1E+300").unwrap();
        let again = dir.join(format!("{name}-again.xlsx"));
        zcel_io::save_as(&read, sheet, &again, Some(&new)).unwrap();
    };
    write(&everywhere(), "numbers");
    write(&spelt_out(&dir), "spelt");
    for kind in ["xls", "xlsb", "ods", "xlsx"] {
        let book = zcel_io::load(&fixture(&format!("looks.{kind}"))).unwrap();
        write(&book.book, &format!("looks-{kind}"));
    }
}
