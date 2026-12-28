//! The workbooks the benchmarks and the performance check measure.
//!
//! Shared by `benches/engine.rs` and `examples/perf_check.rs` (through a
//! `#[path]` module), so both time the same thing.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use zcel_core::{Book, CellRef, SheetId};

/// What cells are to hold.
pub type Edits = Vec<(SheetId, CellRef, String)>;

/// Rows of the big sheet: with [`COLS`] columns it holds a million cells.
pub const ROWS: u32 = 50_000;
/// Columns of the big sheet, the last of which holds formulas.
pub const COLS: u32 = 20;

/// The formula of the big sheet's last column on `row` (1-based), without
/// its `=`: row sums, arithmetic, a text result, a running total that
/// chains down the column, and a rounded average.
pub fn row_formula(row: u32) -> String {
    match row % 5 {
        0 => format!("SUM(C{row}:S{row})"),
        1 => format!("C{row}*D{row}-E{row}"),
        2 => format!("IF(F{row}>500,\"high\",\"low\")"),
        3 if row > 5 => format!("T{}+G{row}", row - 5),
        3 => format!("G{row}"),
        _ => format!("ROUND(AVERAGE(H{row}:K{row}),2)"),
    }
}

/// Formulas over whole columns of the big sheet, for a second sheet.
pub fn summary_formulas() -> Vec<String> {
    let mut out = Vec::new();
    for col in ["C", "D", "E", "F", "G"] {
        out.push(format!("SUM(Data!{col}1:{col}{ROWS})"));
        out.push(format!("AVERAGE(Data!{col}1:{col}{ROWS})"));
        out.push(format!("MAX(Data!{col}:{col})"));
        out.push(format!("COUNTIF(Data!{col}1:{col}{ROWS},\">500\")"));
    }
    out.push(format!("SUMIF(Data!B1:B{ROWS},\"cat7\",Data!C1:C{ROWS})"));
    out.push(format!("VLOOKUP(40000,Data!A1:C{ROWS},3,FALSE)"));
    out
}

/// A cheap deterministic number in 0..1000 for a cell.
pub fn number(row: u32, col: u32) -> f64 {
    let x = row
        .wrapping_mul(2_654_435_761)
        .wrapping_add(col.wrapping_mul(40_503))
        .rotate_left(13)
        .wrapping_mul(0x9E37_79B1);
    f64::from(x % 100_000) / 100.
}

/// Writes the million-cell workbook (50,000 of them formulas) to `path`
/// unless it is already there.
pub fn big_file(dir: &Path) -> PathBuf {
    let path = dir.join(format!("zcel-bench-{ROWS}x{COLS}-v1.xlsx"));
    if path.exists() {
        return path;
    }
    std::fs::create_dir_all(dir).expect("bench directory");
    let mut book = rust_xlsxwriter::Workbook::new();
    let data = book.add_worksheet();
    data.set_name("Data").unwrap();
    for r in 0..ROWS {
        data.write_number(r, 0, f64::from(r + 1)).unwrap();
        data.write_string(r, 1, format!("cat{}", r % 100)).unwrap();
        for c in 2..COLS - 1 {
            data.write_number(r, c as u16, number(r, c)).unwrap();
        }
        data.write_formula(r, (COLS - 1) as u16, row_formula(r + 1).as_str())
            .unwrap();
    }
    let summary = book.add_worksheet();
    summary.set_name("Summary").unwrap();
    for (i, f) in summary_formulas().iter().enumerate() {
        summary.write_formula(i as u32, 0, f.as_str()).unwrap();
    }
    // Written beside it first, so an interrupted run leaves no half file.
    let partial = path.with_extension("partial.xlsx");
    book.save(&partial).expect("write the bench workbook");
    std::fs::rename(&partial, &path).expect("move the bench workbook");
    path
}

/// The same workbook built in memory, without going through a file.
pub fn big_book() -> Book {
    let mut book = Book::new();
    let data = book.first_sheet();
    book.rename_sheet(data, "Data").unwrap();
    let mut edits: Vec<(SheetId, CellRef, String)> = Vec::with_capacity((ROWS * COLS) as usize);
    for r in 0..ROWS {
        edits.push((data, CellRef::new(r, 0), (r + 1).to_string()));
        edits.push((data, CellRef::new(r, 1), format!("cat{}", r % 100)));
        for c in 2..COLS - 1 {
            edits.push((data, CellRef::new(r, c), number(r, c).to_string()));
        }
        edits.push((
            data,
            CellRef::new(r, COLS - 1),
            format!("={}", row_formula(r + 1)),
        ));
    }
    let summary = book.add_sheet(Some("Summary"), None).unwrap();
    for (i, f) in summary_formulas().iter().enumerate() {
        edits.push((summary, CellRef::new(i as u32, 0), format!("={f}")));
    }
    book.apply(&edits);
    book
}

/// A sheet of `rows` keys and values with `lookups` exact-match lookups
/// into them, the lookups in column D.
pub fn lookup_book(rows: u32, lookups: u32, formula: &str) -> Book {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let mut edits: Vec<(SheetId, CellRef, String)> = Vec::new();
    for r in 0..rows {
        // Keys in a scrambled order, so nothing is found near the top.
        let key = (u64::from(r) * 7919) % u64::from(rows);
        edits.push((sheet, CellRef::new(r, 0), format!("k{key}")));
        edits.push((sheet, CellRef::new(r, 1), number(r, 1).to_string()));
    }
    for i in 0..lookups {
        let key = (u64::from(i) * 104_729) % u64::from(rows);
        edits.push((sheet, CellRef::new(i, 2), format!("k{key}")));
        edits.push((
            sheet,
            CellRef::new(i, 3),
            formula
                .replace("{row}", &(i + 1).to_string())
                .replace("{rows}", &rows.to_string()),
        ));
    }
    book.apply(&edits);
    book
}

/// A list of `rows` by 10 with `lookups` lookups over it beside it, which
/// is cleared and then written back the other way up, as sorting does.
/// Gives the book and the two edits.
pub fn sorted_list(rows: u32, lookups: u32) -> (Book, [Edits; 2]) {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let cell = |row: u32, col: u32| match col {
        0 => format!("k{}", (u64::from(row) * 7919) % u64::from(rows)),
        _ => number(row, col).to_string(),
    };
    let list = || (0..rows).flat_map(|row| (0..10).map(move |col| (row, col)));
    let mut edits: Edits = list()
        .map(|(row, col)| (sheet, CellRef::new(row, col), cell(row, col)))
        .collect();
    for i in 0..lookups {
        let key = (u64::from(i) * 104_729) % u64::from(rows);
        let lookup = format!("=VLOOKUP(\"k{key}\",A$1:J${rows},{},FALSE)", 2 + i % 9);
        edits.push((sheet, CellRef::new(i, 12), lookup));
    }
    book.apply(&edits);
    let cleared = list().map(|(row, col)| (sheet, CellRef::new(row, col), String::new()));
    let turned = |(row, col)| (sheet, CellRef::new(rows - 1 - row, col), cell(row, col));
    let written = list().map(turned).collect();
    (book, [cleared.collect(), written])
}

/// A table of `rows` records under the headings `key` and `value` (keys
/// and values as in [`lookup_book`]), and `count` database functions in
/// column G, each with a two-row criteria block of its own in `E:F`: a key
/// prefix, a value range, or both.
pub fn database_book(rows: u32, count: u32) -> Book {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let mut edits: Vec<(SheetId, CellRef, String)> = Vec::new();
    edits.push((sheet, CellRef::new(0, 0), "key".to_owned()));
    edits.push((sheet, CellRef::new(0, 1), "value".to_owned()));
    for r in 0..rows {
        let key = (u64::from(r) * 7919) % u64::from(rows);
        edits.push((sheet, CellRef::new(r + 1, 0), format!("k{key}")));
        edits.push((sheet, CellRef::new(r + 1, 1), number(r, 1).to_string()));
    }
    let table = format!("A$1:B${}", rows + 1);
    for i in 0..count {
        let (top, low) = (2 * i, 2 * i + 1);
        let key = (u64::from(i) * 104_729) % u64::from(rows);
        let value = f64::from(i % 1000);
        let (heading, condition, function) = match i % 3 {
            0 => ("key", format!("k{key}"), "DCOUNT"),
            1 => ("value", format!(">={value}"), "DSUM"),
            _ => ("key", format!("=k{key}"), "DGET"),
        };
        edits.push((sheet, CellRef::new(top, 4), heading.to_owned()));
        edits.push((sheet, CellRef::new(low, 4), condition));
        if i % 3 == 1 {
            edits.push((sheet, CellRef::new(top, 5), "value".to_owned()));
            edits.push((sheet, CellRef::new(low, 5), format!("<{}", value + 2.)));
        }
        edits.push((
            sheet,
            CellRef::new(i, 6),
            format!("={function}({table},\"value\",E{}:F{})", top + 1, low + 1),
        ));
    }
    book.apply(&edits);
    book
}

/// The GROUPBY and PIVOTBY formulas of [`groupby_book`], without their `=`:
/// several functions over the same groups of `rows` data rows (a header
/// row first), by one field, two, and across.
pub fn groupby_formulas(rows: u32) -> Vec<String> {
    let end = rows + 1;
    let (a, ab, b, c) = (
        format!("A2:A{end}"),
        format!("A2:B{end}"),
        format!("B2:B{end}"),
        format!("C2:C{end}"),
    );
    vec![
        format!("GROUPBY({a},{c},SUM)"),
        format!("GROUPBY({a},{c},AVERAGE)"),
        format!("GROUPBY({a},{c},MAX,,,-2)"),
        format!("GROUPBY({a},{c},COUNT)"),
        format!("GROUPBY({ab},{c},SUM,,2)"),
        format!("GROUPBY({ab},{c},AVERAGE,,2)"),
        format!("PIVOTBY({a},{b},{c},SUM)"),
        format!("PIVOTBY({a},{b},{c},MIN)"),
    ]
}

/// A sheet of `rows` data rows under a header row (a text field of 40
/// values in A, a number field of 25 in B, values in C) with the
/// [`groupby_formulas`] over them, each in a block of columns of its own
/// from G.
pub fn groupby_book(rows: u32) -> Book {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let mut edits: Vec<(SheetId, CellRef, String)> = Vec::new();
    for (c, name) in ["Region", "Product", "Amount"].iter().enumerate() {
        edits.push((sheet, CellRef::new(0, c as u32), (*name).to_owned()));
    }
    for r in 1..=rows {
        edits.push((sheet, CellRef::new(r, 0), format!("r{}", (r * 7) % 40)));
        edits.push((sheet, CellRef::new(r, 1), ((r * 13) % 25).to_string()));
        edits.push((sheet, CellRef::new(r, 2), number(r, 2).to_string()));
    }
    for (i, f) in groupby_formulas(rows).iter().enumerate() {
        edits.push((sheet, CellRef::new(0, 6 + 30 * i as u32), format!("={f}")));
    }
    book.apply(&edits);
    book
}
