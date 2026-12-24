//! Create from Selection against Excel: `tests/oracle/create-names.txt`
//! holds the names `Range.CreateNames` made of labels of many kinds and
//! on blocks of several shapes (see
//! `tools/oracle/windows/create-names.ps1`), and zcel's must be the same
//! names for the same cells.

use zcel_core::print::absolute_range;
use zcel_core::{Book, CellRange, CellRef, LabelSides, MAX_COLS, MAX_ROWS};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

/// `A1:B2`, `A1`, and the whole lines `A:A` and `1:1`.
fn range(s: &str) -> CellRange {
    match s {
        "A:A" => CellRange::new(at("A1"), CellRef::new(MAX_ROWS - 1, 0)),
        "1:1" => CellRange::new(at("A1"), CellRef::new(0, MAX_COLS - 1)),
        _ => match s.split_once(':') {
            Some((a, b)) => CellRange::new(at(a), at(b)),
            None => CellRange::single(at(s)),
        },
    }
}

/// Labels Excel's object model reads otherwise than zcel does when
/// they are typed, so that the cell is not the same to begin with:
/// `Jan-24` is the 24th of January to it and January 2024 to zcel, an
/// Arabic-Indic digit is a number to it, and `-x` is a text to it and a
/// formula to zcel (as it is when typed into Excel's window).
const TYPED_OTHERWISE: &[&str] = &["Jan-24", "٣", "-x", "--x"];

/// The names made with the labels on `sides` of every area, as
/// `Name=Sheet1!$A$1` in the order of the names, or `refused`.
fn made(book: &Book, areas: &str, sides: &str) -> String {
    let sheet = book.first_sheet();
    let mut names: Vec<(String, CellRange)> = Vec::new();
    for area in areas.split(',') {
        let area = range(area);
        let sides = if sides == "guess" {
            book.guess_label_sides(sheet, area)
        } else {
            LabelSides {
                top: sides.contains('t'),
                left: sides.contains('l'),
                bottom: sides.contains('b'),
                right: sides.contains('r'),
            }
        };
        if !sides.any() {
            continue;
        }
        let Some(of_area) = book.names_from_labels(sheet, area, sides) else {
            return "refused".to_owned();
        };
        for (name, cells) in of_area {
            names.retain(|(n, _)| n.to_lowercase() != name.to_lowercase());
            names.push((name, cells));
        }
    }
    if names.is_empty() {
        return "-".to_owned();
    }
    let mut shown: Vec<String> = names
        .iter()
        .map(|(name, cells)| format!("{name}=Sheet1!{}", absolute_range(*cells)))
        .collect();
    // PowerShell's Sort-Object: without regard to case, `_` before letters.
    shown.sort_by_key(|s| s.to_lowercase().replace('_', " "));
    shown.join(" ")
}

#[test]
fn names_from_labels_are_excels() {
    let text = include_str!("oracle/create-names.txt");
    let (mut labels, mut blocks) = (0, 0);
    let mut wrong = Vec::new();
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let (case, expected) = line.rsplit_once(" => ").unwrap();
        if let Some(label) = case.strip_prefix("label | ") {
            if TYPED_OTHERWISE.contains(&label) {
                continue;
            }
            labels += 1;
            let typed = match label.split_once(" * ") {
                Some((piece, times)) if piece.len() == 3 => piece.repeat(times.parse().unwrap()),
                _ => label.replace("\\n", "\n").replace("\\t", "\t"),
            };
            let mut book = Book::new();
            let sheet = book.first_sheet();
            book.set_input(sheet, at("A1"), &typed).unwrap();
            book.set_input(sheet, at("A2"), "1").unwrap();
            let got = made(&book, "A1:A2", "t");
            let got = got.strip_suffix("=Sheet1!$A$2").unwrap_or(&got);
            let same = match expected.split_once("... of ") {
                Some((start, length)) => {
                    got.starts_with(start)
                        && got.chars().count() == length.parse::<usize>().unwrap()
                }
                None => got == expected,
            };
            if !same {
                wrong.push(format!("{label:?}: {got} for {expected}"));
            }
        } else {
            blocks += 1;
            let parts: Vec<&str> = case.split(" | ").collect();
            let (cells, areas, sides) = (parts[1], parts[2], parts[3]);
            let mut book = Book::new();
            let sheet = book.first_sheet();
            let mut rest = cells;
            // `A1=Total Sales B1=x`: an input runs to the next `cell=`.
            while !rest.is_empty() {
                let (cell, after) = rest.split_once('=').unwrap();
                let next = after
                    .match_indices(' ')
                    .find(|(i, _)| {
                        let word = after[i + 1..].split('=').next().unwrap_or("");
                        word.parse::<CellRef>().is_ok() && after[i + 1..].contains('=')
                    })
                    .map(|(i, _)| i);
                let (input, tail) = match next {
                    Some(i) => (&after[..i], &after[i + 1..]),
                    None => (after, ""),
                };
                book.set_input(sheet, at(cell), input).unwrap();
                rest = tail;
            }
            let got = made(&book, areas, sides);
            if got != expected {
                wrong.push(format!("{case}:\n   {got}\n   {expected}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(
        labels > 150 && blocks > 60,
        "{labels} labels, {blocks} blocks"
    );
}
