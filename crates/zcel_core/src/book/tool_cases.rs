//! Reads the fixtures of `tools/oracle/windows/data-tools.ps1` (cases of
//! Excel's data tools, and what they left), runs them on a book and
//! compares.

use crate::{
    Axis, BatchUndo, Book, CellRange, CellRef, CellValue, NumberFormat, SheetEdit, SheetId,
};

pub(super) const S: SheetId = SheetId(0);

/// `A1:B3`, or one cell.
pub(super) fn range(text: &str) -> CellRange {
    let (a, b) = text.split_once(':').unwrap_or((text, text));
    CellRange::new(a.parse().unwrap(), b.parse().unwrap())
}

/// The sheet as the script writes what Excel left.
fn dump(book: &Book) -> Vec<String> {
    let mut out = Vec::new();
    let mut formats = Vec::new();
    for row in 0..40 {
        for col in 0..30 {
            let at = CellRef::new(row, col);
            if let Some(input) = book.input(S, at) {
                // Text kept as text has no mark in `Range.Formula`, and
                // a number typed as a date or a percentage is a number.
                let number = match book.get(S, at) {
                    Some(CellValue::Number(n)) if !book.is_formula(S, at) => {
                        // To the 15 digits Excel shows.
                        let n: f64 = format!("{n:.14e}").parse().unwrap();
                        Some(n.to_string())
                    }
                    _ => None,
                };
                let input = number
                    .as_deref()
                    .unwrap_or_else(|| input.strip_prefix('\'').unwrap_or(&input));
                // Empty text typed is an empty cell there.
                if !input.is_empty() {
                    let input = input.replace('\t', "\\t").replace('\n', "\\n");
                    out.push(format!("= {at} {input}"));
                }
            }
            if let Some(format) = book.format_at(S, at)
                && format.code() != "General"
            {
                formats.push(format!("~ {at} {}", format.code()));
            }
        }
    }
    out.extend(formats);
    for (word, axis, count) in [("rows", Axis::Rows, 40), ("cols", Axis::Cols, 30)] {
        let levels: Vec<String> = (0..count)
            .map(|line| (line, book.outline_level(S, axis, line)))
            .filter(|(_, level)| *level > 0)
            .map(|(line, level)| format!("{}:{level}", line + 1))
            .collect();
        if !levels.is_empty() {
            out.push(format!("{word} {}", levels.join(" ")));
        }
    }
    let numbers = |rows: Vec<u32>| {
        rows.iter()
            .map(|row| (row + 1).to_string())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let hidden: Vec<u32> = (0..40).filter(|row| book.is_row_hidden(S, *row)).collect();
    if !hidden.is_empty() {
        out.push(format!("hidden {}", numbers(hidden)));
    }
    let breaks: Vec<u32> = book.page_setup(S).row_breaks.iter().copied().collect();
    if !breaks.is_empty() {
        out.push(format!("breaks {}", numbers(breaks)));
    }
    let list = book
        .advanced_filter(S)
        .map(|f| f.range)
        .or_else(|| book.auto_filter(S).map(|f| f.range));
    if let Some(list) = list {
        let cell = |at: CellRef| format!("${}${}", crate::column_name(at.col), at.row + 1);
        let (a, b) = (cell(list.start), cell(list.end));
        out.push(format!("name _FilterDatabase {a}:{b}"));
    }
    for name in [crate::CRITERIA_NAME, crate::EXTRACT_NAME] {
        if let Some(formula) = book.name_formula(name, Some(S)) {
            let cells = formula.rsplit('!').next().unwrap();
            out.push(format!("name {name} {cells}"));
        }
    }
    if book.advanced_filter(S).is_some_and(|f| f.active) {
        out.push("filtered".to_owned());
    }
    if book.auto_filter(S).is_some() {
        out.push("autofilter".to_owned());
    }
    out
}

/// What sets a case up besides its cells: the commands of every tool.
fn prepare(book: &mut Book, on: &str, command: &str, with: &[&str]) -> bool {
    match command {
        "Group" => {
            let (a, b) = on.split_once(':').unwrap();
            let (axis, a, b) = match (a.parse::<u32>(), b.parse::<u32>()) {
                (Ok(a), Ok(b)) => (Axis::Rows, a - 1, b - 1),
                _ => {
                    let col = |s: &str| format!("{s}1").parse::<CellRef>().unwrap().col;
                    (Axis::Cols, col(a), col(b))
                }
            };
            book.group_lines(S, axis, a..=b).unwrap();
        }
        "ClearOutline" => {
            book.clear_outline(S, None).unwrap();
        }
        "PageBreak" => {
            let add = SheetEdit::RowBreaks {
                remove: vec![],
                add: vec![range(on).start.row],
            };
            book.apply_batch(S, vec![add]).unwrap();
        }
        "ShowAll" => {
            book.clear_advanced_filter(S).unwrap();
        }
        "AutoFilter" => {
            let list = range(on);
            book.add_auto_filter(S, list);
            let values = vec![with[1].to_owned()];
            let filter = crate::ColumnFilter::values(values, false);
            let col = list.start.col + with[0].parse::<u32>().unwrap() - 1;
            book.set_column_filter(S, col, Some(filter));
            book.filter_rows(S);
        }
        "Hide" => {
            let rows = range(on);
            let hide = SheetEdit::HideRows(rows.start.row..=rows.end.row, true);
            book.apply_batch(S, vec![hide]).unwrap();
        }
        _ => return false,
    }
    true
}

/// Runs the cases of `fixture`, each `do` line of the tool through `run`
/// (the book, the range, the command and what it was given), and returns
/// how many there are. Each command is undone and made again as well.
#[track_caller]
pub(super) fn check(
    fixture: &str,
    run: impl Fn(&mut Book, &str, &[&str]) -> Result<BatchUndo, String>,
) -> usize {
    let fixture = fixture.replace('\r', "");
    let mut wrong = Vec::new();
    let mut cases = 0;
    for case in fixture.split("\n\n").filter(|c| !c.trim().is_empty()) {
        let mut book = Book::new();
        let mut name = "";
        let mut expected = Vec::new();
        let mut got = Vec::new();
        for line in case.trim_matches('\n').split('\n') {
            let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
            let (on, with) = rest.split_once(' ').unwrap_or((rest, ""));
            match word {
                "case" => name = rest,
                "set" => {
                    let input = with.replace("\\t", "\t").replace("\\n", "\n");
                    if input.starts_with('\'') {
                        book.set_format(S, range(on), NumberFormat::new("@"));
                    }
                    book.set_input(S, on.parse().unwrap(), &input).unwrap();
                }
                "other" => {
                    let other = match book.sheet_by_name("Other") {
                        Some(other) => other,
                        None => book.add_sheet(Some("Other"), None).unwrap(),
                    };
                    book.set_input(other, on.parse().unwrap(), with).unwrap();
                }
                "quote" => {
                    let input = format!("'{with}").replace("\\t", "\t").replace("\\n", "\n");
                    book.set_input(S, on.parse().unwrap(), &input).unwrap();
                }
                "fmt" => match on.strip_prefix("Other!") {
                    Some(cells) => {
                        let other = book.sheet_by_name("Other").unwrap();
                        book.set_format(other, range(cells), NumberFormat::new(with));
                    }
                    None => book.set_format(S, range(on), NumberFormat::new(with)),
                },
                "do" => {
                    let words: Vec<&str> = with.split(' ').collect();
                    if prepare(&mut book, on, words[0], &words[1..]) {
                        continue;
                    }
                    let before = dump(&book);
                    match run(&mut book, on, &words) {
                        Err(refusal) => got.push(format!("error {refusal}")),
                        // Undone the sheet is as it was, and the command
                        // made again gives the same.
                        Ok(undo) => {
                            let after = dump(&book);
                            let redo = book.undo_batch(undo);
                            assert_eq!(dump(&book), before, "{name}, undone");
                            book.undo_batch(redo);
                            assert_eq!(dump(&book), after, "{name}, made again");
                        }
                    }
                }
                _ => expected.push(line.to_owned()),
            }
        }
        got.extend(dump(&book));
        // Refused, Excel has the names of the ranges defined already.
        if got.first().is_some_and(|l| l.starts_with("error")) {
            expected.retain(|line: &String| !line.starts_with("name "));
            // It goes on with advice about where to click.
            if expected[0].starts_with(&got[0]) {
                expected[0].truncate(got[0].len());
            }
        }
        if got != expected {
            wrong.push(format!("{name}\n  zcel  {got:?}\n  Excel {expected:?}"));
        }
        cases += 1;
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    cases
}
