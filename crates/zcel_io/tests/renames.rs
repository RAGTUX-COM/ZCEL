//! Names renamed in zcel leave a workbook saying what Excel left the same
//! workbook saying.
//!
//! `names/before.xlsx` uses names everywhere Excel 16 (build 20625) takes
//! one: in cells, arrays, a data table and a table's column, in other
//! names, the print area, conditional formats, validation, sparklines, a
//! chart, linked shapes and form controls, and where it is no name but
//! text. `names/after.xlsx` is Excel's own save of it after `Old` was
//! called `New`, `One` `Uno`, `Head` `Kopf`, `Src` `Quelle` and `Fn` `Gn`.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;

use zcel_core::{Book, CellRef, DrawingKind};

const RENAMED: [(&str, &str); 5] = [
    ("Old", "New"),
    ("One", "Uno"),
    ("Head", "Kopf"),
    ("Src", "Quelle"),
    ("Fn", "Gn"),
];

fn load(name: &str) -> Book {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/names");
    zcel_io::load(&folder.join(name)).unwrap().book
}

/// Every text of the book a name could be in, by where it is.
fn texts(book: &Book) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for name in book.names() {
        let text = format!("{} hidden {}", name.formula(), name.hidden());
        out.insert(format!("name {}", name.name()), text);
    }
    for table in book.tables() {
        for c in &table.columns {
            let f = c.calculated_formula.clone().unwrap_or_default();
            out.insert(format!("column {}[{}]", table.name, c.name), f);
        }
    }
    for pivot in book.pivot_tables() {
        out.insert(
            format!("pivot {}", pivot.name),
            format!("{:?}", pivot.source.name),
        );
    }
    for sheet in book.sheet_ids() {
        let of = book.sheet_name(sheet).to_owned();
        for row in 0..40 {
            for col in 0..30 {
                let at = CellRef::new(row, col);
                if let Some(input) = book.input(sheet, at) {
                    let shown = book.display(sheet, at).unwrap_or_default();
                    out.insert(format!("{of}!{at}"), format!("{input} is {shown}"));
                }
            }
        }
        out.insert(
            format!("{of} print area"),
            format!("{:?}", book.print_setup(sheet).print_area),
        );
        for (i, rule) in book.conditional_rules(sheet).iter().enumerate() {
            out.insert(format!("{of} format {i}"), format!("{:?}", rule.rule));
        }
        for (i, rule) in book.validations(sheet).iter().enumerate() {
            out.insert(
                format!("{of} check {i}"),
                format!("{:?}", rule.validation()),
            );
        }
        for (i, group) in book.sparklines(sheet).unwrap().groups().iter().enumerate() {
            let reads = &group.sparklines[0].formula;
            out.insert(format!("{of} sparkline {i}"), reads.clone());
        }
        for link in book.hyperlinks(sheet) {
            out.insert(format!("{of} link {:?}", link.0), format!("{:?}", link.1));
        }
        for drawing in book.drawings(sheet) {
            let said = RefCell::new(Vec::new());
            let say = |f: &str| {
                said.borrow_mut().push(f.to_owned());
                f.to_owned()
            };
            match &drawing.kind {
                DrawingKind::Chart(chart) => drop(chart.with_formulas(&say)),
                DrawingKind::Shape(shape) => drop(shape.with_links(&say)),
                DrawingKind::Control(control) => drop(control.with_links(&say)),
                _ => {}
            }
            let said = said.into_inner();
            out.insert(format!("{of} drawing {}", drawing.name), said.join(" | "));
        }
    }
    out
}

fn assert_same(book: &Book, wanted: &Book, what: &str) {
    let (have, want) = (texts(book), texts(wanted));
    let mut wrong = Vec::new();
    for place in have.keys().chain(want.keys()) {
        if have.get(place) != want.get(place) {
            let line = format!(
                "{place}: {:?}, Excel {:?}",
                have.get(place),
                want.get(place)
            );
            if !wrong.contains(&line) {
                wrong.push(line);
            }
        }
    }
    assert!(wrong.is_empty(), "{what}:\n{}", wrong.join("\n"));
}

#[test]
fn everything_follows_as_in_excel() {
    let mut book = load("before.xlsx");
    let before = texts(&book);
    assert!(before.len() > 60, "{before:#?}");
    let print = before.get("name Print_Area").map(String::as_str);
    assert_eq!(print, Some("Old hidden false"));
    let steps = RENAMED.map(|(old, new)| book.rename_name(old, None, new, None).unwrap());
    assert_same(&book, &load("after.xlsx"), "renamed");
    for step in steps.into_iter().rev() {
        book.swap_rewritten(step);
    }
    assert_eq!(texts(&book), before, "taken back");
}

/// What was renamed is what the file says in each format.
#[test]
fn renamed_names_are_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = load("before.xlsx");
    for (old, new) in RENAMED {
        book.rename_name(old, None, new, None).unwrap();
    }
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/names/before.xlsx");
    let folder = std::env::var_os("ZCEL_SAVE_OUT").map_or(dir.path().to_owned(), PathBuf::from);
    for kind in ["xlsx", "xlsb", "xls", "ods"] {
        let path = folder.join(format!("renamed.{kind}"));
        let options = zcel_io::SaveOptions::default();
        zcel_io::save_with(&book, book.first_sheet(), &path, Some(&source), options).unwrap();
        let again = zcel_io::load(&path).unwrap().book;
        let (saved, read) = (texts(&book), texts(&again));
        for (place, text) in &saved {
            // Shapes and links are written each format's own way.
            if place.contains('!') && !text.starts_with('=') || place.contains(" link ") {
                continue;
            }
            let read = read.get(place).map_or("nothing", String::as_str);
            let old = RENAMED.iter().any(|(old, _)| {
                let mut words = read.split(|c: char| !c.is_alphanumeric() && c != '_');
                words.any(|w| w == *old) && !text.contains(old)
            });
            assert!(!old, "{kind}: {place} says {read}, not {text}");
        }
        for (_, new) in RENAMED {
            assert!(read.contains_key(&format!("name {new}")), "{kind}: {new}");
        }
        let one = book.first_sheet();
        let sum = CellRef::new(4, 1);
        assert_eq!(again.display(one, sum), book.display(one, sum), "{kind}");
    }
}

/// Excel's own files after `Old` was called `Neu`, `Fn` `Gn` and `SO` `SN`
/// where formulas have variables spelt so: `LET(Neu,5,Neu+Neu)` to look at,
/// and 12 where `Neu` is 7.
#[test]
fn a_name_and_a_variable_of_one_spelling_are_told_apart() {
    let dir = tempfile::tempdir().unwrap();
    for from in ["variables.xlsx", "variables.xlsb"] {
        let book = load(from);
        assert_variables(&book, from);
        for kind in ["xlsx", "xlsb", "ods"] {
            let path = dir.path().join(format!("again.{kind}"));
            let options = zcel_io::SaveOptions::default();
            zcel_io::save_with(&book, book.first_sheet(), &path, None, options).unwrap();
            let again = zcel_io::load(&path).unwrap().book;
            assert_variables(&again, &format!("{from} as {kind}"));
            if kind != "xlsx" {
                continue;
            }
            // Excel opens no workbook with a variable that has no prefix.
            let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
            let mut xml = String::new();
            let mut part = zip.by_name("xl/worksheets/sheet1.xml").unwrap();
            std::io::Read::read_to_string(&mut part, &mut xml).unwrap();
            let rule = "_xlfn.LET(_xlpm.Neu,5,_xlpm.Neu+Sheet1!Neu)=12</formula";
            assert_eq!(xml.matches(rule).count(), 2, "{xml}");
            assert!(
                !xml.contains("!_xlpm.") && !xml.contains("LET(Neu"),
                "{xml}"
            );
        }
    }
}

fn assert_variables(book: &Book, what: &str) {
    let mut book = book.clone();
    book.calculate_all();
    let one = book.first_sheet();
    let shown = [
        "8",
        "12",
        "14",
        "9",
        "20",
        "25",
        "12",
        "20",
        "9_xlpm.q,",
        "7",
        "6",
        "12",
    ];
    for (row, want) in shown.iter().enumerate() {
        let at = CellRef::new(row as u32, 0);
        let have = book.display(one, at).unwrap_or_default();
        assert_eq!(have, *want, "{what} {at} {:?}", book.input(one, at));
    }
    let two = book.sheet_ids()[1];
    assert_eq!(
        book.display(two, CellRef::new(0, 0)).unwrap(),
        "25",
        "{what}"
    );
    assert_eq!(
        book.display(two, CellRef::new(1, 0)).unwrap(),
        "12",
        "{what}"
    );
    let input = book.input(one, CellRef::new(1, 0)).unwrap().into_owned();
    assert_eq!(input, "=LET(Neu,5,Neu+Sheet1!Neu)", "{what}");
    // Entered again it means what it did.
    book.set_input(one, CellRef::new(1, 0), &input).unwrap();
    assert_eq!(
        book.display(one, CellRef::new(1, 0)).unwrap(),
        "12",
        "{what}"
    );
    let rule = format!("{:?}", book.conditional_rules(one)[0].rule);
    assert!(
        rule.contains("LET(Neu,5,Neu+Sheet1!Neu)=12"),
        "{what} {rule}"
    );
    let check = &book.validations(one)[0].validation().formula1;
    assert_eq!(check, "LET(Neu,5,Neu+Sheet1!Neu)=12", "{what}");
}
