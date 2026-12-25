//! Ranges between references of every kind, in cells, names and rules: the
//! file keeps them as they were read. What a file holds of each formula was
//! read from what Excel 365 saved (2026-12-25).

use std::io::Read;
use std::path::Path;

use zcel_core::{
    Book, CellRange, CellRef, ConditionalRule, DataValidation, Rule, StylePatch, ValidationKind,
};

fn part(path: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut xml = String::new();
    let mut part = zip.by_name(name).unwrap();
    part.read_to_string(&mut xml).unwrap();
    xml
}

const DYNAMIC: &str = "Data!$A$1:INDEX(Data!$A:$A,COUNTA(Data!$A:$A))";

#[test]
fn ranges_between_references_are_kept_as_they_are() {
    // As the cell shows it, and as Excel's file has it.
    let formulas = [
        (format!("SUM({DYNAMIC})"), format!("SUM({DYNAMIC})")),
        ("SUM(A1:G1#)".into(), "SUM(_xlfn.ANCHORARRAY(A1:G1))".into()),
        ("SUM(G1#:C3)".into(), "SUM(_xlfn.ANCHORARRAY(G1):C3)".into()),
        ("SUM(A1:@C3)".into(), "SUM(A1:_xlfn.SINGLE(C3))".into()),
        (
            "SUM(@A1:INDEX(A1:D6,3,3))".into(),
            "SUM(_xlfn.SINGLE(A1:INDEX(A1:D6,3,3)))".into(),
        ),
        (
            "SUM(A1:XLOOKUP(21,A1:A6,C1:C6))".into(),
            "SUM(A1:_xlfn.XLOOKUP(21,A1:A6,C1:C6))".into(),
        ),
        ("SUM(A1:B2:C3)".into(), "SUM(A1:B2:C3)".into()),
        ("SUM((A1):(C3))".into(), "SUM((A1):(C3))".into()),
        (
            "SUM(Corner:'Data'!A1)".into(),
            "SUM(Corner:'Data'!A1)".into(),
        ),
        (
            "SUM(Data!A1:'Data'!C3)".into(),
            "SUM(Data!A1:'Data'!C3)".into(),
        ),
        (
            "LET(c,A1,d,B2,SUM(c:d))".into(),
            "_xlfn.LET(_xlpm.c,A1,_xlpm.d,B2,SUM(_xlpm.c:_xlpm.d))".into(),
        ),
        (
            "LET(c,A1,SUM(A:C))".into(),
            "_xlfn.LET(_xlpm.c,A1,SUM(A:C))".into(),
        ),
    ];
    let mut book = Book::new();
    let s = book.first_sheet();
    let data = book.add_sheet(Some("Data"), None).unwrap();
    for row in 0..6 {
        for col in 0..4 {
            let value = ((row + 1) * 10 + col + 1).to_string();
            for sheet in [s, data] {
                book.set_input(sheet, CellRef::new(row, col), &value)
                    .unwrap();
            }
        }
    }
    book.set_input(s, "G1".parse().unwrap(), "=SEQUENCE(2,2)")
        .unwrap();
    book.define_name("Corner", None, "Sheet1!$B$2").unwrap();
    book.define_name("Dyn", None, DYNAMIC).unwrap();
    for (row, (shown, _)) in formulas.iter().enumerate() {
        book.set_input(s, CellRef::new(row as u32, 20), &format!("={shown}"))
            .unwrap();
    }
    // Excel takes neither rule as typed; a file may hold them.
    let area: CellRange = CellRange::single("J1".parse().unwrap());
    let list = DataValidation {
        formula1: DYNAMIC.to_owned(),
        ..DataValidation::new(ValidationKind::List)
    };
    book.set_validation(s, &[area], area.start, list).unwrap();
    let rule = format!("SUM({DYNAMIC})>200");
    let red = StylePatch {
        bold: Some(true),
        ..StylePatch::default()
    };
    book.add_conditional_rule(
        s,
        ConditionalRule::new(vec![area], Rule::Expression(rule.clone()), red),
    )
    .unwrap();

    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.xlsx");
    let second = dir.path().join("second.xlsx");
    zcel_io::save(&book, s, &first).unwrap();
    let again = zcel_io::load(&first).unwrap().book;
    zcel_io::save_as(&again, again.first_sheet(), &second, Some(&first)).unwrap();
    for path in [&first, &second] {
        let sheet = part(path, "xl/worksheets/sheet1.xml");
        for (_, file) in &formulas {
            assert!(sheet.contains(&format!(">{file}</f>")), "{file}");
        }
        assert!(sheet.contains(DYNAMIC));
        assert!(part(path, "xl/workbook.xml").contains(DYNAMIC));
        let read = zcel_io::load(path).unwrap().book;
        let s = read.first_sheet();
        for (row, (shown, _)) in formulas.iter().enumerate() {
            let at = CellRef::new(row as u32, 20);
            assert_eq!(read.input(s, at).unwrap(), format!("={shown}"));
            assert_eq!(read.get(s, at), book.get(s, at), "{shown}");
        }
        assert_eq!(read.name_formula("Dyn", None), Some(DYNAMIC));
        let rules = read.conditional_rules(s);
        assert_eq!(rules[0].rule, Rule::Expression(rule.clone()));
        assert!(read.conditional_at(s, area.start).is_some());
        let list = read.validation_at(s, area.start).unwrap();
        assert_eq!(list.validation().formula1, DYNAMIC);
    }
}

/// The other kinds of file have their own way of writing a formula.
#[test]
fn ranges_between_references_survive_the_other_kinds_of_file() {
    let formulas = [
        "SUM(A1:INDEX(A1:D6,3,3))",
        "SUM(Data!A1:INDEX(Data!A1:D6,3,3))",
        "SUM(INDEX(A1:D6,3,3):A1)",
        "SUM(Corner:A1)",
        "SUM(A1:Corner)",
        "SUM((A1):(C3))",
        "SUM(A1:B2:C3)",
    ];
    let mut book = Book::new();
    let s = book.first_sheet();
    let data = book.add_sheet(Some("Data"), None).unwrap();
    for row in 0..6 {
        for col in 0..4 {
            for sheet in [s, data] {
                let value = ((row + 1) * 10 + col + 1).to_string();
                let at = CellRef::new(row, col);
                book.set_input(sheet, at, &value).unwrap();
            }
        }
    }
    book.define_name("Corner", None, "Sheet1!$B$2").unwrap();
    for (row, formula) in (0..).zip(formulas) {
        let at = CellRef::new(row, 20);
        book.set_input(s, at, &format!("={formula}")).unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    for kind in ["xlsb", "ods"] {
        let path = dir.path().join(format!("ranges.{kind}"));
        zcel_io::save(&book, s, &path).unwrap();
        let read = zcel_io::load(&path).unwrap().book;
        let sheet = read.first_sheet();
        for (row, formula) in (0..).zip(formulas) {
            let at = CellRef::new(row, 20);
            assert_eq!(
                read.input(sheet, at).as_deref(),
                Some(format!("={formula}").as_str()),
                "{kind}"
            );
            assert_eq!(read.get(sheet, at), book.get(s, at), "{kind} {formula}");
        }
    }
}
