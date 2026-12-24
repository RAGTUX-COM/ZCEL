//! Which formulas are circular references, compared with Excel.
//!
//! `fixtures/circular.txt` is written by
//! `tools/oracle/windows/circular.ps1`, which describes it: formulas in A1
//! with their value and the circular reference Excel reports, and runs of
//! entries with what the sheet shows after each.

use zcel_core::{Book, CellRef, CellValue, SheetId};

/// Formulas zcel calls circular and Excel does not, or the other way
/// round. Excel works an array out an element at a time as they are asked
/// for, so one nobody asks for is never read, where zcel makes the whole
/// array; its HYPERLINK reads the address, and its DSUM no headings when
/// there are no records.
const DIFFERENT: [&str; 9] = [
    "=INDEX(A1:A5+0,3)",
    "=INDEX(+A1:A5,3)",
    "=ROWS(A1:A3+0)",
    "=LET(r,A1:A3+1,5)",
    "=ROWS(TRANSPOSE(A1:A3))",
    "=COLUMNS(TRANSPOSE(A1:A3))",
    "=ROWS(IFERROR(A1:A3,1))",
    "=HYPERLINK(A1,5)",
    "=DSUM(A1:B3,1,C1:C2)",
];

fn at(cell: &str) -> CellRef {
    cell.parse().unwrap()
}

fn book() -> (Book, SheetId) {
    let mut book = Book::new();
    let s = book.first_sheet();
    book.define_name("nm", None, "Sheet1!$A$1:$A$3").unwrap();
    (book, s)
}

fn enter(book: &mut Book, s: SheetId, cell: &str, input: &str) {
    book.apply(&[(s, at(cell), input.to_owned())]);
}

/// A value as the fixture has it.
fn shown(book: &Book, s: SheetId, cell: &str) -> String {
    match book.get(s, at(cell)) {
        None => String::new(),
        Some(CellValue::Text(t)) => format!("\"{t}\""),
        Some(v) => v.to_string(),
    }
}

#[test]
fn circular_references_are_the_ones_excel_reports() {
    let mut lines = include_str!("fixtures/circular.txt").lines().peekable();
    let (mut wrong, mut checked) = (Vec::new(), 0);
    while let Some(line) = lines.next() {
        let (mut book, s) = book();
        if line.starts_with('=') {
            let [formula, value, circle] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("not a case: {line}");
            };
            enter(&mut book, s, "A1", formula);
            let found = !book.circular_references().is_empty();
            let got = shown(&book, s, "A1");
            let differs = found != (circle != "-") || circle == "-" && got != value;
            if differs != DIFFERENT.contains(&formula) {
                wrong.push(format!("{line}: {got}, circular {found}"));
            }
            checked += 1;
            continue;
        }
        for entry in line.split(" ; ") {
            let (cell, input) = entry.split_once('=').unwrap();
            enter(&mut book, s, cell, input);
            let after = lines.next().unwrap();
            let [_, cells, circle] = after.split('\t').collect::<Vec<_>>()[..] else {
                panic!("not what an entry left: {after}");
            };
            let found = !book.circular_references().is_empty();
            // On a circle Excel leaves the value a cell had, where zcel
            // shows 0.
            let differs = circle == "-"
                && cells.split(' ').any(|c| {
                    let (cell, value) = c.split_once(':').unwrap();
                    shown(&book, s, cell) != value
                });
            if found != (circle != "-") || differs {
                let got: Vec<String> = cells
                    .split(' ')
                    .map(|c| shown(&book, s, c.split_once(':').unwrap().0))
                    .collect();
                wrong.push(format!(
                    "{line}\n  at {entry}, {cells} ({circle}): {got:?}, circular {found}"
                ));
            }
            checked += 1;
        }
    }
    assert!(checked > 200, "{checked} cases");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
