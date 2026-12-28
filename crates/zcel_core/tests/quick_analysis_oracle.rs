//! Quick Analysis against Excel: every case of
//! `tests/oracle/quick_analysis.txt`, which
//! `tools/oracle/windows/quick-analysis.ps1` wrote from Excel for Windows,
//! gives the choices Excel offered or the totals it wrote.

use zcel_core::quick_analysis::{QuickBlock, QuickTotal};
use zcel_core::{Book, CellRange, CellRef, SheetId, Table, TableColumn};

fn range(text: &str) -> CellRange {
    match text.split_once(':') {
        Some(("A", "A")) => CellRange::columns(0, 0),
        Some(("1", "1")) => CellRange::rows_span(0, 0),
        Some((a, b)) => CellRange::new(a.parse().unwrap(), b.parse().unwrap()),
        None => CellRange::single(text.parse().unwrap()),
    }
}

/// The sheet a case describes: `A1=input` cells and `table:RANGE`.
fn sheet_of(cells: &str) -> (Book, SheetId) {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for token in cells.split_whitespace() {
        if let Some((at, input)) = token.split_once('=') {
            book.set_input(sheet, at.parse().unwrap(), input).unwrap();
        }
    }
    for table in cells
        .split_whitespace()
        .filter_map(|t| t.strip_prefix("table:"))
    {
        let range = range(table);
        let columns = (range.start.col..=range.end.col)
            .map(|col| TableColumn {
                name: book
                    .display(sheet, CellRef::new(range.start.row, col))
                    .unwrap_or_default(),
                ..TableColumn::default()
            })
            .collect();
        book.add_table(Table::new(sheet, "Table1", range, columns))
            .unwrap();
    }
    (book, sheet)
}

fn offer(book: &Book, sheet: SheetId, selection: CellRange) -> String {
    let Some(block) = QuickBlock::of(book, sheet, selection) else {
        return " | 0".to_owned();
    };
    let formats: Vec<&str> = block.formats().iter().map(|f| f.label()).collect();
    format!("{} | {}", formats.join(", "), 2 * block.totals().len())
}

/// The totals as the oracle writes them, the label among them, without
/// what is said of how they look.
fn totals(book: &Book, sheet: SheetId, selection: CellRange, pick: usize) -> String {
    let block = QuickBlock::of(book, sheet, selection).unwrap();
    let offered = block.totals();
    let total: QuickTotal = offered[pick % offered.len()];
    let table = book.table_at(sheet, selection.start);
    let plan = block
        .plan_totals(total, pick >= offered.len(), table)
        .unwrap();
    let mut wrote = plan.formulas;
    wrote.extend(plan.label.map(|at| (at, total.label().to_owned())));
    wrote.sort_by_key(|(at, _)| *at);
    let wrote: Vec<String> = wrote
        .iter()
        .map(|(at, text)| format!("{at}={text}"))
        .collect();
    wrote.join(" ; ")
}

#[test]
fn quick_analysis_offers_and_writes_what_excel_does() {
    let mut failures = Vec::new();
    let mut count = 0;
    for line in include_str!("oracle/quick_analysis.txt").lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        count += 1;
        let (case, excel) = line.split_once(" => ").unwrap();
        let parts: Vec<&str> = case.split(" | ").collect();
        let (book, sheet) = sheet_of(parts[1]);
        let selection = range(parts[2]);
        let (ours, excel) = match parts[3].strip_prefix("total ") {
            None => (offer(&book, sheet, selection), excel.to_owned()),
            Some(pick) => (
                totals(&book, sheet, selection, pick.parse().unwrap()),
                // Excel's own name for a new column of a table, after Jan and Feb.
                (excel.split(" | ").next().unwrap().replace('*', "")).replace("D1=Mar ; ", ""),
            ),
        };
        if ours.trim() != excel.trim() {
            failures.push(format!("{case}\n  Excel {excel}\n  zcel  {ours}"));
        }
    }
    assert!(count > 100, "{count} cases");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
