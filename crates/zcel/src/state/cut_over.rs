//! A cut pasted over other cells, against Excel:
//! `zcel_core/tests/oracle/cut-over.txt` holds what `Range.Cut` made of
//! the references in each case (see `tools/oracle/windows/cut-over.ps1`),
//! and the same cut and paste in zcel must leave the same references.

use zcel_core::{Book, CellRef};

use super::GridState;

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

/// A1:F12 of the current sheet holding `value`.
fn fill(s: &mut GridState, value: &str) {
    for row in 0..12 {
        for col in 0..6 {
            s.set_cell(CellRef::new(row, col), value).unwrap();
        }
    }
}

fn pick(s: &mut GridState, cells: &str) {
    let (first, last) = cells.split_once(':').unwrap_or((cells, cells));
    s.select(at(first), false);
    s.select(at(last), true);
}

/// Cuts `from` and pastes it at `to` on the sheet shown then.
fn cut(s: &mut GridState, from: &str, to: &str, there: impl FnOnce(&mut GridState)) {
    pick(s, from);
    let text = s.copy(true).unwrap();
    there(s);
    pick(s, to);
    s.try_paste(Some(&text)).unwrap();
    assert_eq!(s.take_refusal(), None, "cut {from} to {to}");
}

/// `=SUM(reference)` in column J, a row a reference.
fn write_references(s: &mut GridState, references: &[&str]) {
    for (row, reference) in references.iter().enumerate() {
        s.set_cell(CellRef::new(row as u32, 9), &format!("=SUM({reference})"))
            .unwrap();
    }
}

fn read_reference(s: &GridState, row: usize) -> String {
    let input = s.input(CellRef::new(row as u32, 9)).unwrap().into_owned();
    let inside = input
        .strip_prefix("=SUM(")
        .and_then(|f| f.strip_suffix(')'));
    inside.unwrap_or(&input).to_owned()
}

/// `A1=1 B1==A1`: cells and what they hold.
fn pairs(text: &str) -> Vec<(&str, &str)> {
    let pair = |p| str::split_once(p, '=').unwrap();
    text.split(' ').map(pair).collect()
}

#[test]
fn a_cut_pasted_over_cells_leaves_the_references_excel_leaves() {
    let text = include_str!("../../../zcel_core/tests/oracle/cut-over.txt");
    let mut wrong = Vec::new();
    let mut cases = 0;
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        cases += 1;
        let parts: Vec<&str> = line.split(" | ").collect();
        let mut s = GridState::new(Book::new());
        match parts[0] {
            "inside" => {
                let (before, after) = parts[2].split_once(" => ").unwrap();
                fill(&mut s, "1");
                for (cell, input) in pairs(before) {
                    s.set_cell(at(cell), input).unwrap();
                }
                cut(&mut s, "A1:A5", "B1", |_| {});
                for (cell, expected) in pairs(after) {
                    let got = s.input(at(cell)).unwrap_or_default().into_owned();
                    if got != expected {
                        wrong.push(format!("{line}\n   {cell}: {got} for {expected}"));
                    }
                }
            }
            "names" => {
                let (before, after) = parts[2].split_once(" => ").unwrap();
                fill(&mut s, "1");
                for (name, cells) in pairs(before) {
                    s.define_name(name, None, &format!("Sheet1!{cells}"))
                        .unwrap();
                }
                cut(&mut s, "A1:A2", "B1", |_| {});
                for (name, expected) in pairs(after) {
                    let got = s
                        .book
                        .name_formula(name, None)
                        .unwrap()
                        .replace("Sheet1!", "");
                    if got != expected {
                        wrong.push(format!("{line}\n   {name}: {got} for {expected}"));
                    }
                }
                // The names go back with the cells.
                assert_eq!(s.input(at("A1")), None);
                s.undo();
                for (name, cells) in pairs(before) {
                    let was = s.book.name_formula(name, None).unwrap();
                    assert_eq!(was, format!("Sheet1!{cells}"), "{name} after undo");
                }
                assert_eq!(s.input(at("A1")).as_deref(), Some("1"), "in the same step");
            }
            "sheets" => {
                let references: Vec<(&str, &str)> = parts[2]
                    .split("  ")
                    .map(|r| r.split_once("->").unwrap())
                    .collect();
                let written: Vec<&str> = references.iter().map(|(r, _)| *r).collect();
                s.rename_sheet("Here").unwrap();
                let here = s.sheet();
                fill(&mut s, "1");
                s.add_sheet();
                s.rename_sheet("There").unwrap();
                let there = s.sheet();
                fill(&mut s, "2");
                write_references(&mut s, &written);
                s.switch_sheet(here);
                write_references(&mut s, &written);
                cut(&mut s, "A1:A2", "B1", |s| s.switch_sheet(there));
                for (row, (reference, expected)) in references.iter().enumerate() {
                    let on_there = read_reference(&s, row);
                    s.switch_sheet(here);
                    let on_here = read_reference(&s, row);
                    s.switch_sheet(there);
                    // A formula names its own sheet's cells without the
                    // sheet in zcel; Excel's object model wrote it.
                    let bare = |got: String, sheet: &str| match got.strip_prefix(sheet) {
                        Some(rest) => rest.to_owned(),
                        None => got,
                    };
                    let (want_here, want_there) = expected.split_once(" / ").unwrap();
                    let got_here = bare(on_here, "Here!");
                    let got_there = bare(on_there, "There!");
                    let (want_here, want_there) = (
                        bare(want_here.to_owned(), "Here!"),
                        bare(want_there.to_owned(), "There!"),
                    );
                    if (got_here.as_str(), got_there.as_str()) != (&want_here, &want_there) {
                        wrong.push(format!(
                            "sheets {reference}: {got_here} / {got_there} for {want_here} / \
                             {want_there}"
                        ));
                    }
                }
            }
            case => {
                let words: Vec<&str> = case.split(' ').collect();
                let (from, to) = (words[1], words[3]);
                let references: Vec<(&str, &str)> = parts[1]
                    .split(' ')
                    .map(|r| r.split_once("->").unwrap())
                    .collect();
                let written: Vec<&str> = references.iter().map(|(r, _)| *r).collect();
                fill(&mut s, "1");
                write_references(&mut s, &written);
                cut(&mut s, from, to, |_| {});
                for (row, (reference, expected)) in references.iter().enumerate() {
                    let got = read_reference(&s, row);
                    if got != *expected {
                        wrong.push(format!("{case}: {reference} is {got} for {expected}"));
                    }
                }
                // Undo puts every formula back.
                s.undo();
                for (row, (reference, _)) in references.iter().enumerate() {
                    assert_eq!(read_reference(&s, row), *reference, "{case}, undone");
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(cases > 25, "{cases} cases");
}
