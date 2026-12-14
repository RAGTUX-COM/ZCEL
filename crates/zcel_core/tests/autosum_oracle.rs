//! AutoSum against Excel: every case of `tests/oracle/autosum.txt`, which
//! `tools/oracle/windows/autosum.ps1` wrote from Excel for Windows by
//! running the ribbon's AutoSum commands on small sheets, gives the
//! formula Excel proposed or the formulas it wrote.

use zcel_core::autosum::{AutoSum, AutoSumFunction, auto_sum};
use zcel_core::{
    AutoFilter, Book, CellRange, CellRef, ColumnFilter, Condition, Criteria, FilterOp, FilterScope,
    SheetId, Table, TableColumn,
};

fn range(text: &str) -> CellRange {
    match text.split_once(':') {
        Some((a, b)) => CellRange::new(a.parse().unwrap(), b.parse().unwrap()),
        None => CellRange::single(text.parse().unwrap()),
    }
}

/// The sheet a case describes: `A1=input` cells, `table:RANGE`,
/// `hide:ROW` and `filter:RANGE:FIELD:CRITERIA`.
fn sheet_of(cells: &str) -> (Book, SheetId) {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let mut edits = Vec::new();
    let mut later = Vec::new();
    for token in cells.split_whitespace() {
        match token.split_once('=') {
            Some((at, input)) if !token.contains(':') || at.len() <= 3 => {
                edits.push((sheet, at.parse::<CellRef>().unwrap(), input.to_owned()));
            }
            _ => later.push(token),
        }
    }
    book.apply(&edits);
    for token in later {
        let mut parts = token.split(':');
        match parts.next() {
            Some("table") => {
                let range = range(&token["table:".len()..]);
                let columns = (range.start.col..=range.end.col)
                    .map(|col| {
                        let name = book
                            .display(sheet, CellRef::new(range.start.row, col))
                            .unwrap_or_default();
                        TableColumn {
                            name,
                            ..TableColumn::default()
                        }
                    })
                    .collect();
                let mut table = Table::new(sheet, "Table1", range, columns);
                table.filter = Some(AutoFilter::new(range));
                book.add_table(table).unwrap();
            }
            Some("hide") => {
                let row: u32 = parts.next().unwrap().parse().unwrap();
                book.set_row_hidden(sheet, row - 1, true);
            }
            Some("filter") => {
                let a = parts.next().unwrap();
                let b = parts.next().unwrap();
                let range = range(&format!("{a}:{b}"));
                let field: u32 = parts.next().unwrap().parse().unwrap();
                let bound = parts.next().unwrap().trim_start_matches('>');
                let mut filter = AutoFilter::new(range);
                filter.columns.insert(
                    range.start.col + field - 1,
                    ColumnFilter::by(Criteria::Custom {
                        first: Condition {
                            op: FilterOp::GreaterThan,
                            value: bound.to_owned(),
                        },
                        second: None,
                        and: true,
                    }),
                );
                book.set_filter_in(sheet, &FilterScope::Sheet, Some(filter));
                book.filter_rows(sheet);
            }
            _ => panic!("unknown token {token}"),
        }
    }
    (book, sheet)
}

/// What zcel does, written the way the oracle writes what Excel did.
fn outcome(book: &Book, sheet: SheetId, selection: CellRange, function: AutoSumFunction) -> String {
    match auto_sum(book, sheet, selection, selection.start, function) {
        AutoSum::Propose {
            formula, arguments, ..
        } => format!("edit {formula} | {}", &formula[arguments]),
        AutoSum::Write { cells, selection } => {
            let mut cells = cells;
            cells.sort_by_key(|(at, _)| *at);
            let wrote: Vec<String> = cells.iter().map(|(at, f)| format!("{at}={f}")).collect();
            format!("wrote {} | sel {selection}", wrote.join(" "))
        }
        AutoSum::Total {
            table,
            column,
            function,
        } => {
            let t = book.table_named(&table).unwrap();
            let row = t.range.end.row + u32::from(t.totals_rows == 0);
            let at = CellRef::new(row, t.range.start.col + column as u32);
            let input = function.input(&t.columns[column].name);
            // Excel's Range.Formula leaves the table's name out of a
            // reference from its own row.
            let input = input.replace(&format!("{table}["), "[");
            format!("wrote {at}={input} | sel {at}")
        }
    }
}

#[test]
fn autosum_gives_excels_formulas() {
    let cases = include_str!("oracle/autosum.txt");
    let mut failures = Vec::new();
    let mut count = 0;
    for line in cases
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let (case, expected) = line.split_once(" => ").unwrap();
        let parts: Vec<&str> = case.split('|').map(str::trim).collect();
        let [name, cells, selection, command] = parts[..] else {
            panic!("malformed case {case}");
        };
        let function = match command {
            "AutoSum" => AutoSumFunction::Sum,
            "AutoSumAverage" => AutoSumFunction::Average,
            "AutoSumCount" => AutoSumFunction::Count,
            "AutoSumMax" => AutoSumFunction::Max,
            "AutoSumMin" => AutoSumFunction::Min,
            other => panic!("unknown command {other}"),
        };
        let (book, sheet) = sheet_of(cells);
        let got = outcome(&book, sheet, range(selection), function);
        count += 1;
        if got.trim_end() != expected.trim_end() {
            failures.push(format!(
                "{name}: {cells} at {selection}\n  excel {expected}\n  zcel  {got}"
            ));
        }
    }
    assert!(count > 100, "only {count} cases");
    assert!(
        failures.is_empty(),
        "{} of {count} cases differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
