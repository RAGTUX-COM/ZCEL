//! Apply Names against Excel: `tests/oracle/apply-names.txt` holds what
//! `Range.ApplyNames` made of formulas, names and options of many kinds
//! (see `tools/oracle/windows/apply-names.ps1`), and zcel's formulas must
//! become the same.

use zcel_core::formula::NameChoices;
use zcel_core::{Book, CellInput, CellRange, CellRef, MAX_COLS, MAX_ROWS};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

/// Excel puts the workbook's `Loc` in where the sheet has one of its own,
/// which the formula then reads: the value changes. zcel applies the
/// sheet's, which is what the name stands for there.
const SHADOWED: &str = "Sheet1!Loc=Sheet1!$B$1; Loc=Sheet1!$C$1";

#[test]
fn formulas_take_the_names_excel_gives_them() {
    let cases = include_str!("oracle/apply-names.txt");
    let mut wrong = Vec::new();
    let mut tried = 0;
    for line in cases.lines().filter(|l| !l.starts_with('#')) {
        let (case, mut expected) = line.rsplit_once(" => ").unwrap();
        let parts: Vec<&str> = case.split(" | ").collect();
        let [names, cells, range, apply, options] = parts[..] else {
            panic!("{line}");
        };
        if names == SHADOWED {
            continue;
        }
        // With a name that stands for no cells Excel changes nothing and
        // does not say so.
        if expected == cells {
            expected = "refused";
        }
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let data = book.add_sheet(Some("Data"), None).unwrap();
        let mut defined = Vec::new();
        for pair in names.split("; ") {
            let (name, to) = pair.split_once('=').unwrap();
            let (scope, name) = match name.split_once('!') {
                Some(("Data", name)) => (Some(data), name),
                Some((_, name)) => (Some(sheet), name),
                None => (None, name),
            };
            book.define_name(name, scope, to).unwrap();
            defined.push(name.to_owned());
        }
        let cells: Vec<(CellRef, &str)> = cells
            .split("; ")
            .map(|pair| {
                let (cell, _) = pair.split_once('=').unwrap();
                (at(cell), &pair[cell.len()..])
            })
            .collect();
        for (cell, input) in &cells {
            book.set_input(sheet, *cell, input).unwrap();
        }
        // One cell stands for the sheet.
        let area = match range.split_once(':') {
            Some((a, b)) => CellRange::new(at(a), at(b)),
            None => CellRange::new(at("A1"), CellRef::new(MAX_ROWS - 1, MAX_COLS - 1)),
        };
        let mut names: Vec<String> = match apply {
            "*" => defined.clone(),
            list => list.split(' ').map(str::to_owned).collect(),
        };
        if options.contains('a') {
            names.extend(defined.last().cloned());
        }
        let choices = NameChoices {
            ignore_dollars: options.contains('i'),
            row_and_column: options.contains('u'),
            omit_column: options.contains('c'),
            omit_row: options.contains('r'),
            column_first: options.contains('k'),
        };
        let changed = book.apply_names(sheet, &[area], &names, choices);
        let result = if changed.is_empty() {
            "refused".to_owned()
        } else {
            let shown = cells.iter().map(|(cell, input)| {
                let new = changed.iter().find(|(c, _)| c == cell);
                match new {
                    Some((_, CellInput::Typed(new))) => format!("{cell}{new}"),
                    Some(other) => panic!("{other:?}"),
                    None => format!("{cell}{input}"),
                }
            });
            shown.collect::<Vec<_>>().join("; ")
        };
        tried += 1;
        if result != expected {
            wrong.push(format!("{line}\n    zcel: {result}"));
        }
    }
    assert!(tried > 500, "{tried} cases");
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// A formula entered over a block stays one, and what only looks like a
/// formula stays as it is.
#[test]
fn array_formulas_and_text_keep_their_kind() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.define_name("Rate", None, "Sheet1!$B$1").unwrap();
    book.apply_inputs(&[
        (
            sheet,
            at("D1"),
            CellInput::Array {
                formula: "=B1*{1,2}".into(),
                rows: 1,
                cols: 2,
            },
        ),
        (sheet, at("D3"), "'=B1".into()),
    ]);
    let all = CellRange::new(at("A1"), at("Z99"));
    let changed = book.apply_names(sheet, &[all, all], &["rate".into()], NameChoices::default());
    let [
        (
            cell,
            CellInput::Array {
                formula,
                rows,
                cols,
            },
        ),
    ] = &changed[..]
    else {
        panic!("{changed:?}");
    };
    assert_eq!(
        (*cell, formula.as_str(), *rows, *cols),
        (at("D1"), "=rate*{1,2}", 1, 2)
    );
}
