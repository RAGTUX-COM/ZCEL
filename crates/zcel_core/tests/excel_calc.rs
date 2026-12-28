//! Calculation features checked against what Excel 365 for Windows did.
//! The files under `tests/excel-oracle/` were written by the scripts in
//! `tools/oracle/windows/` named at the top of each; a test replays the
//! steps in zcel and compares what Excel recorded.

use std::collections::BTreeMap;
use std::path::PathBuf;

use zcel_core::{
    Axis, Book, CalcSettings, CellError, CellRange, CellRef, CellValue, LineEdit, SheetId,
};

fn oracle(file: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/excel-oracle")
        .join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// `Sheet1!A1:B2` as a sheet and a range.
fn place(book: &Book, text: &str) -> (SheetId, CellRange) {
    let (sheet, range) = text.split_once('!').expect("sheet!range");
    let sheet = book
        .sheet_by_name(sheet)
        .unwrap_or_else(|| panic!("no sheet {sheet}"));
    (sheet, range_of(range))
}

fn range_of(text: &str) -> CellRange {
    let cell = |s: &str| -> CellRef { s.parse().unwrap_or_else(|_| panic!("cell {s}")) };
    match text.split_once(':') {
        Some((a, b)) => CellRange::new(cell(a), cell(b)),
        None => CellRange::single(cell(text)),
    }
}

/// A value as the oracle files write it.
fn value_of(text: &str) -> Option<CellValue> {
    if text.is_empty() {
        return None;
    }
    if let Some(inner) = text.strip_prefix('"') {
        return Some(CellValue::Text(
            inner.strip_suffix('"').unwrap_or(inner).to_owned(),
        ));
    }
    Some(match text {
        "TRUE" => CellValue::Bool(true),
        "FALSE" => CellValue::Bool(false),
        _ if text.starts_with('#') => CellValue::Error(
            CellError::parse(text).unwrap_or_else(|| panic!("unknown error {text}")),
        ),
        _ => CellValue::Number(text.parse().unwrap_or_else(|_| panic!("number {text}"))),
    })
}

fn same(excel: &CellValue, zcel: Option<&CellValue>) -> bool {
    match (excel, zcel) {
        (CellValue::Number(a), Some(CellValue::Number(b))) => {
            a == b || (a - b).abs() <= 1e-12 * a.abs().max(b.abs())
        }
        (a, Some(b)) => a == b,
        (_, None) => false,
    }
}

/// Compares every cell Excel listed after a check, and that zcel shows
/// nothing where Excel had nothing.
fn compare(book: &Book, context: &str, expected: &BTreeMap<(SheetId, CellRef), CellValue>) {
    let mut wrong = Vec::new();
    for ((sheet, at), excel) in expected {
        let zcel = book.get(*sheet, *at);
        if !same(excel, zcel) {
            wrong.push(format!(
                "{}!{at}: Excel {excel:?}, zcel {zcel:?}",
                book.sheet_name(*sheet)
            ));
        }
    }
    for sheet in book.sheet_ids() {
        let Some(used) = book.used_range(sheet) else {
            continue;
        };
        for (at, value) in book.values_in(sheet, used) {
            if !expected.contains_key(&(sheet, at)) {
                wrong.push(format!(
                    "{}!{at}: Excel nothing, zcel {value:?}",
                    book.sheet_name(sheet)
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{context}:\n{}", wrong.join("\n"));
}

#[test]
fn data_tables_match_excel() {
    let text = oracle("data-tables.txt");
    let mut book = Book::new();
    let mut name = String::new();
    let mut expected: BTreeMap<(SheetId, CellRef), CellValue> = BTreeMap::new();
    let mut checking: Option<usize> = None;
    let (mut checks, mut refusals) = (0, 0);
    let lines: Vec<&str> = text.lines().collect();
    for (number, line) in lines.iter().enumerate() {
        let line_no = number + 1;
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let mut fields: Vec<&str> = line.split('\t').collect();
        // A check ends at the first line that is not one of its cells.
        if !matches!(fields[0], "expect" | "tableformula")
            && let Some(at) = checking.take()
        {
            compare(&book, &format!("{name}, check at line {at}"), &expected);
            expected.clear();
            checks += 1;
        }
        let refused = fields[0] == "refused";
        if refused {
            fields.remove(0);
            refusals += 1;
        }
        let context = format!("{name}, line {line_no}: {line}");
        match fields[0] {
            "book" => {
                book = Book::new();
                name = fields[1].to_owned();
            }
            "sheet" => {
                book.add_sheet(Some(fields[1]), None).unwrap();
            }
            "set" => {
                let (sheet, range) = place(&book, fields[1]);
                let part = book.changes_part_of_data_table(sheet, range);
                assert_eq!(part, refused, "{context}");
                if !refused {
                    assert!(
                        book.data_table_at(sheet, range.start).is_none(),
                        "{context}"
                    );
                    book.set_input(sheet, range.start, fields.get(2).copied().unwrap_or(""))
                        .unwrap();
                }
            }
            "table" => {
                let (sheet, selection) = place(&book, fields[1]);
                let input = |s: &str| (s != "-").then(|| s.parse::<CellRef>().unwrap());
                let made =
                    book.make_data_table(sheet, selection, input(fields[2]), input(fields[3]));
                assert_eq!(made.is_err(), refused, "{context}: {made:?}");
            }
            "mode" => {
                let (automatic, on_request) = match fields[1] {
                    "auto" => (true, false),
                    "semi" => (true, true),
                    "manual" => (false, false),
                    other => panic!("mode {other}"),
                };
                book.set_calc_settings(CalcSettings {
                    automatic,
                    tables_on_request: on_request,
                    ..book.calc_settings()
                });
            }
            "calc" => book.calculate_now(),
            "clear" => {
                let (sheet, range) = place(&book, fields[1]);
                assert_eq!(
                    book.changes_part_of_data_table(sheet, range),
                    refused,
                    "{context}"
                );
                if !refused {
                    book.clear_data_table(sheet, range).unwrap();
                    book.clear_range(sheet, range);
                }
            }
            "insert" | "delete" => {
                let sheet = book.sheet_by_name(fields[1]).unwrap();
                let axis = match fields[2] {
                    "rows" => Axis::Rows,
                    _ => Axis::Cols,
                };
                let first: u32 = fields[3].parse().unwrap();
                let count: u32 = fields[4].parse().unwrap();
                let edit = if fields[0] == "insert" {
                    LineEdit::insert(axis, first - 1, count)
                } else {
                    LineEdit::delete(axis, first - 1, count)
                };
                // Tried on a copy first, since a refusal must change nothing.
                let before = book.clone();
                let done = book.edit_lines(sheet, edit);
                assert_eq!(done.is_err(), refused, "{context}: {:?}", done.err());
                if refused {
                    for id in book.sheet_ids() {
                        assert_eq!(book.data_tables(id), before.data_tables(id), "{context}");
                    }
                }
            }
            "check" => checking = Some(line_no),
            "expect" => {
                let (sheet, range) = place(&book, fields[1]);
                let value = value_of(fields[2]).expect("a value");
                expected.insert((sheet, range.start), value);
            }
            "tableformula" => {
                let (sheet, range) = place(&book, fields[1]);
                assert_eq!(
                    book.data_table_formula(sheet, range.start).as_deref(),
                    Some(fields[2]),
                    "{context}"
                );
            }
            other => panic!("unknown step {other} at line {line_no}"),
        }
    }
    if let Some(at) = checking {
        compare(&book, &format!("{name}, check at line {at}"), &expected);
        checks += 1;
    }
    assert!(checks >= 30, "only {checks} checks");
    assert!(refusals >= 10, "only {refusals} refusals");
}

/// The searches (formula, start, target) where zcel's steps part from
/// Excel's somewhere along the way, in at least one of the twenty limits
/// tried. Both end within the maximum change of the target, on values
/// that differ from the fourth digit or later, and where there is no
/// solution both say so and leave different values behind. The last field
/// marks the one start where the formula is flat to the last digit, from
/// which Excel finds a solution that zcel can run out of tries before.
const OTHER_PATH: [(&str, &str, &str, bool); 8] = [
    ("=A1^2", "1E-10", "1000", true),
    ("=A1^3", "-2", "27", false),
    ("=A1^3", "0.001", "50", false),
    ("=A1^3", "1", "0.999", false),
    ("=A1^3", "1", "1.001", false),
    ("=EXP(A1)", "0", "-1", false),
    ("=SIN(A1)", "0", "2", false),
    ("=SQRT(A1)", "1", "-1", false),
];

#[test]
fn goal_seek_matches_excel() {
    let text = oracle("goal-seek.txt");
    let at = |s: &str| s.parse::<CellRef>().unwrap();
    let (mut cases, mut found, mut failed, mut refused, mut other_path) = (0, 0, 0, 0, 0);
    let mut other_value = 0;
    let mut wrong = Vec::new();
    for line in text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let fields: Vec<&str> = line.split('\t').collect();
        let (formula, start, target) = (fields[0], fields[1], fields[2]);
        let target: f64 = target.parse().unwrap();
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, at("A1"), start).unwrap();
        book.set_input(sheet, at("B1"), formula).unwrap();
        book.set_calc_settings(CalcSettings {
            max_iterations: fields[3].parse().unwrap(),
            max_change: fields[4].parse().unwrap(),
            ..book.calc_settings()
        });
        cases += 1;
        let sought = book.goal_seek((sheet, at("B1")), target, (sheet, at("A1")));
        if fields[5] == "refused" {
            refused += 1;
            if sought.is_ok() {
                wrong.push(format!("{line}: zcel did not refuse"));
            }
            continue;
        }
        let Ok(sought) = sought else {
            wrong.push(format!("{line}: zcel refused, {sought:?}"));
            continue;
        };
        let excel_found = fields[5] == "TRUE";
        let excel_value: f64 = fields[6].parse().unwrap();
        if excel_found {
            found += 1;
        } else {
            failed += 1;
        }
        // Excel shows fifteen digits; a search that runs away doubles its
        // steps past what a number holds exactly, so those compare looser.
        let close = |a: f64, b: f64, digits: f64| {
            a == b || (a - b).abs() <= digits * a.abs().max(b.abs()).max(1e-300)
        };
        let tolerance = if excel_found { 1e-13 } else { 1e-9 };
        if let Some(flat) = OTHER_PATH
            .iter()
            .find(|(f, s, t, _)| (*f, *s, *t) == (fields[0], fields[1], fields[2]))
            .map(|(_, _, _, flat)| *flat)
        {
            // Another path to the same end: a solution is a solution
            // within the maximum change, and none found is none found.
            other_path += 1;
            other_value += usize::from(
                sought.found != excel_found || !close(sought.value, excel_value, tolerance),
            );
            let max_change: f64 = fields[4].parse().unwrap();
            let solved = sought
                .result
                .is_some_and(|y| (y - target).abs() <= max_change);
            let same_end = if flat {
                !sought.found || solved
            } else {
                sought.found == excel_found && (!sought.found || solved)
            };
            if !same_end {
                wrong.push(format!(
                    "{line}: zcel found={} value={:?} result={:?}",
                    sought.found, sought.value, sought.result
                ));
            }
        } else if sought.found != excel_found || !close(sought.value, excel_value, tolerance) {
            wrong.push(format!(
                "{line}: zcel found={} value={:?} after {}",
                sought.found, sought.value, sought.iterations
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {cases} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(
        found >= 700 && failed >= 150 && refused >= 100 && other_path <= 160,
        "{found} {failed} {refused} {other_path}"
    );
    assert_eq!(other_value, 120, "runs that end on another value");
}

/// `Sheet1!A1:B2`, `Sheet1!E:E` or `Sheet1!20:20` as a sheet and a range.
fn area_of(book: &Book, text: &str) -> (SheetId, CellRange) {
    let (sheet, range) = text.split_once('!').expect("sheet!range");
    let sheet = book.sheet_by_name(sheet).unwrap();
    let (a, b) = range.split_once(':').unwrap_or((range, range));
    let whole_columns = a.bytes().all(|c| c.is_ascii_alphabetic());
    let whole_rows = a.bytes().all(|c| c.is_ascii_digit());
    let range = if whole_columns {
        let col = |s: &str| format!("{s}1").parse::<CellRef>().unwrap().col;
        CellRange::columns(col(a), col(b))
    } else if whole_rows {
        let row = |s: &str| s.parse::<u32>().unwrap() - 1;
        CellRange::rows_span(row(a), row(b))
    } else {
        range_of(range)
    };
    (sheet, range)
}

/// What is left of `range` outside `other`, as up to four ranges.
fn outside(range: CellRange, other: CellRange) -> Vec<CellRange> {
    let Some(shared) = range.intersection(&other) else {
        return vec![range];
    };
    let mut out = Vec::new();
    let (s, e) = (range.start, range.end);
    if shared.start.row > s.row {
        out.push(CellRange::new(s, CellRef::new(shared.start.row - 1, e.col)));
    }
    if shared.end.row < e.row {
        out.push(CellRange::new(CellRef::new(shared.end.row + 1, s.col), e));
    }
    if shared.start.col > s.col {
        out.push(CellRange::new(
            CellRef::new(shared.start.row, s.col),
            CellRef::new(shared.end.row, shared.start.col - 1),
        ));
    }
    if shared.end.col < e.col {
        out.push(CellRange::new(
            CellRef::new(shared.start.row, shared.end.col + 1),
            CellRef::new(shared.end.row, e.col),
        ));
    }
    out
}

/// Whether the areas of `a` all lie within those of `b`.
fn within(a: &[(SheetId, CellRange)], b: &[(SheetId, CellRange)]) -> bool {
    a.iter().all(|(sheet, range)| {
        let mut left = vec![*range];
        for (_, other) in b.iter().filter(|(s, _)| s == sheet) {
            left = left.into_iter().flat_map(|r| outside(r, *other)).collect();
        }
        left.is_empty()
    })
}

fn same_cells(a: &[(SheetId, CellRange)], b: &[(SheetId, CellRange)]) -> bool {
    within(a, b) && within(b, a)
}

fn show_areas(book: &Book, areas: &[(SheetId, CellRange)]) -> String {
    let words: Vec<String> = areas
        .iter()
        .map(|(s, r)| format!("{}!{r}", book.sheet_name(*s)))
        .collect();
    words.join(" ")
}

/// Every level of `levels` that lies on `sheet`, reached without leaving
/// it: what Excel's `Range.Precedents` and `Range.Dependents` list.
fn on_own_sheet(
    sheet: SheetId,
    start: CellRef,
    direct: &dyn Fn(CellRef) -> Vec<(SheetId, CellRange)>,
    cells_in: &dyn Fn(CellRange) -> Vec<CellRef>,
) -> Vec<(SheetId, CellRange)> {
    let mut all: Vec<(SheetId, CellRange)> = Vec::new();
    let mut seen = vec![start];
    let mut todo = vec![start];
    while let Some(cell) = todo.pop() {
        for (on, range) in direct(cell) {
            if on != sheet {
                continue;
            }
            if !all.contains(&(on, range)) {
                all.push((on, range));
            }
            for next in cells_in(range) {
                if !seen.contains(&next) {
                    seen.push(next);
                    todo.push(next);
                }
            }
        }
    }
    all
}

#[test]
fn precedents_and_dependents_match_excel() {
    let text = oracle("precedents.txt");
    let mut book = Book::new();
    let mut wrong = Vec::new();
    let mut compared = 0;
    for line in text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields[0] {
            "sheet" => {
                book.add_sheet(Some(fields[1]), None).unwrap();
            }
            "set" => {
                let (sheet, range) = place(&book, fields[1]);
                book.set_input(sheet, range.start, fields[2]).unwrap();
            }
            "name" => {
                book.define_name(fields[1], None, fields[2]).unwrap();
            }
            "list" => {
                let (sheet, range) = place(&book, fields[1]);
                let columns = (range.start.col..=range.end.col)
                    .map(|col| zcel_core::TableColumn {
                        name: book
                            .get(sheet, CellRef::new(range.start.row, col))
                            .map(ToString::to_string)
                            .unwrap_or_default(),
                        ..Default::default()
                    })
                    .collect();
                book.add_table(zcel_core::Table::new(sheet, fields[2], range, columns))
                    .unwrap();
            }
            kind => {
                let (sheet, range) = place(&book, fields[1]);
                let at = range.start;
                let excel: Vec<(SheetId, CellRange)> = fields
                    .get(2)
                    .copied()
                    .unwrap_or("")
                    .split(' ')
                    .filter(|w| !w.is_empty())
                    .map(|w| area_of(&book, w))
                    .collect();
                let formulas_in = |range: CellRange| -> Vec<CellRef> {
                    let Some(used) = book.used_range(sheet) else {
                        return Vec::new();
                    };
                    let Some(shared) = range.intersection(&used) else {
                        return Vec::new();
                    };
                    let mut cells = Vec::new();
                    for row in shared.start.row..=shared.end.row {
                        for col in shared.start.col..=shared.end.col {
                            cells.push(CellRef::new(row, col));
                        }
                    }
                    cells
                };
                let zcel = match kind {
                    "direct-precedents" => book.direct_precedents(sheet, at),
                    "direct-dependents" => book.direct_dependents(sheet, at),
                    "precedents" => on_own_sheet(
                        sheet,
                        at,
                        &|c| book.direct_precedents(sheet, c),
                        &formulas_in,
                    ),
                    "dependents" => on_own_sheet(
                        sheet,
                        at,
                        &|c| book.direct_dependents(sheet, c),
                        &formulas_in,
                    ),
                    other => panic!("unknown line {other}"),
                };
                compared += 1;
                if !same_cells(&excel, &zcel) {
                    wrong.push(format!(
                        "{kind} of {}: Excel [{}], zcel [{}]",
                        fields[1],
                        show_areas(&book, &excel),
                        show_areas(&book, &zcel)
                    ));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {compared} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(compared >= 400, "only {compared} compared");
}

#[test]
fn r1c1_matches_excel() {
    use zcel_core::formula::{from_r1c1, to_r1c1};
    let text = oracle("r1c1.txt");
    let mut typed = false;
    let (mut written, mut read) = (0, 0);
    let mut wrong = Vec::new();
    for line in text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        if line == "typed" {
            typed = true;
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        let (cell, a1, r1c1) = (fields[0], fields[1], fields[2]);
        let at: CellRef = cell.parse().unwrap();
        if !typed {
            written += 1;
            let ours = to_r1c1(a1, at);
            if ours != r1c1 {
                wrong.push(format!("{cell} {a1}: Excel {r1c1}, zcel {ours}"));
            }
        }
        read += 1;
        let ours = from_r1c1(r1c1, at);
        if ours != a1 {
            wrong.push(format!("{cell} {r1c1}: Excel {a1}, zcel {ours}"));
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
    assert!(written >= 300 && read >= 310, "{written} {read}");
}

#[test]
fn dates_from_1904_match_excel() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_date_system(zcel_core::DateSystem::From1904);
    for row in 0..3 {
        let day = (43_893 + row).to_string();
        book.set_input(sheet, CellRef::new(row, 0), &day).unwrap();
    }
    let at = CellRef::new(0, 2);
    let (mut read, mut wrong) = (0, Vec::new());
    for line in oracle("dates-1904.txt").lines().skip(1) {
        let (formula, excel) = line.split_once('\t').unwrap();
        book.set_input(sheet, at, formula).unwrap();
        let zcel = book.get(sheet, at);
        if !same(&value_of(excel).unwrap(), zcel) {
            wrong.push(format!("{formula}: Excel {excel}, zcel {zcel:?}"));
        }
        read += 1;
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(read >= 125, "{read}");
}

#[test]
fn precision_as_displayed_matches_excel() {
    use zcel_core::format::NumberFormat;
    let text = oracle("precision.txt");
    let number = |s: &str| -> f64 { s.parse().unwrap_or_else(|_| panic!("number {s}")) };
    let close = |a: f64, b: f64| a == b;
    let mut wrong = Vec::new();
    let mut rows = Vec::new();
    let mut chain = Vec::new();
    let mut in_chain = false;
    // Formats begin with `#` too; the one comment is the first line.
    for line in text.lines().skip(1).filter(|l| !l.is_empty()) {
        if line == "chain" {
            in_chain = true;
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        if in_chain {
            chain.push(fields);
        } else if fields[0] != "@" {
            // Under the text format Excel keeps a formula as text.
            rows.push(fields);
        }
    }

    // Numbers typed before the setting is turned on, numbers typed after
    // and formulas, in columns A, B and C.
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (row, fields) in (0u32..).zip(&rows) {
        let range = CellRange::new(CellRef::new(row, 0), CellRef::new(row, 2));
        book.set_format(sheet, range, NumberFormat::new(fields[0]));
        book.set_input(sheet, CellRef::new(row, 0), fields[1])
            .unwrap();
    }
    let rounded = book.set_precision_as_displayed(true);
    for (row, fields) in (0u32..).zip(&rows) {
        book.set_input(sheet, CellRef::new(row, 1), fields[1])
            .unwrap();
        let formula = format!("={}+0", fields[1]);
        book.set_input(sheet, CellRef::new(row, 2), &formula)
            .unwrap();
    }
    for (row, fields) in (0u32..).zip(&rows) {
        for col in 0..3u32 {
            let excel = number(fields[2 + col as usize]);
            let zcel = match book.get(sheet, CellRef::new(row, col)) {
                Some(CellValue::Number(n)) => *n,
                other => panic!("{fields:?}: {other:?}"),
            };
            if !close(excel, zcel) {
                wrong.push(format!(
                    "{} of {} in column {col}: Excel {excel:?}, zcel {zcel:?}",
                    fields[0], fields[1]
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
    assert!(rows.len() >= 800, "{}", rows.len());

    // Turning the setting off and putting back what was rounded is the undo.
    assert!(rounded.len() > 300, "{}", rounded.len());
    book.restore_precision(false, &rounded);
    let mut fresh = Book::new();
    for (row, fields) in (0u32..).zip(&rows) {
        // What typing the number gives without the setting.
        let at = CellRef::new(row, 0);
        fresh.set_input(sheet, at, fields[1]).unwrap();
        assert_eq!(book.get(sheet, at), fresh.get(sheet, at), "{fields:?}");
    }

    // Formulas reading rounded cells.
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_precision_as_displayed(true);
    for fields in &chain {
        let at: CellRef = fields[0].parse().unwrap();
        book.set_format(sheet, CellRange::single(at), NumberFormat::new(fields[1]));
    }
    for fields in chain.iter().filter(|f| !f[2].is_empty()) {
        book.set_input(sheet, fields[0].parse().unwrap(), fields[2])
            .unwrap();
    }
    for fields in &chain {
        let excel = value_of(fields[3]).unwrap();
        let zcel = book.get(sheet, fields[0].parse().unwrap());
        assert!(same(&excel, zcel), "{fields:?}: zcel {zcel:?}");
    }
    assert!(chain.len() >= 20);
}

#[test]
fn error_checks_match_excel() {
    use zcel_core::format::NumberFormat;
    use zcel_core::{ErrorCheck, ErrorCheckOptions, StylePatch};
    let text = oracle("error-checks.txt");
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let cell = |s: &str| -> CellRef { s.parse().unwrap() };
    let mut text_cells = Vec::new();
    let mut ignored = Vec::new();
    let mut wrong = Vec::new();
    let (mut compared, mut marked) = (0, 0);
    for line in text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields[0] {
            "format" => {
                let at = cell(fields[1]);
                if fields[2] == "@" {
                    text_cells.push(at);
                }
                book.set_format(sheet, CellRange::single(at), NumberFormat::new(fields[2]));
            }
            "set" => {
                let at = cell(fields[1]);
                // What is typed into a cell formatted as text is text.
                if text_cells.contains(&at) {
                    book.set_input(sheet, at, &format!("'{}", fields[2]))
                        .unwrap();
                } else {
                    book.set_input(sheet, at, fields[2]).unwrap();
                }
            }
            "unlock" => {
                let patch = StylePatch {
                    unlocked: Some(true),
                    ..Default::default()
                };
                book.set_style(sheet, CellRange::single(cell(fields[1])), patch);
            }
            "list" => {
                let range = range_of(fields[1]);
                let columns = (range.start.col..=range.end.col)
                    .map(|col| zcel_core::TableColumn {
                        name: book
                            .get(sheet, CellRef::new(range.start.row, col))
                            .map(ToString::to_string)
                            .unwrap_or_default(),
                        ..Default::default()
                    })
                    .collect();
                book.add_table(zcel_core::Table::new(sheet, fields[2], range, columns))
                    .unwrap();
            }
            "column" => {
                let range = range_of(fields[1]);
                for row in range.start.row..=range.end.row {
                    let at = CellRef::new(row, range.start.col);
                    book.set_input(sheet, at, fields[2]).unwrap();
                }
                let mut table = book.table_at(sheet, range.start).unwrap().clone();
                let index = (range.start.col - table.range.start.col) as usize;
                table.columns[index].calculated_formula =
                    Some(fields[2].trim_start_matches('=').to_owned());
                let name = table.name.clone();
                book.replace_table(&name, table).unwrap();
            }
            "ignore" => {
                let check = ErrorCheck::from_number(fields[2].parse().unwrap()).unwrap();
                let at = cell(fields[1]);
                book.ignore_error(sheet, CellRange::single(at), check);
                ignored.push((at, check));
            }
            "errors" => {
                let at = cell(fields[1]);
                // Excel answers differently from cell to cell for a rule
                // it was told to ignore there; those are held below.
                let excel: Vec<u8> = fields
                    .get(2)
                    .copied()
                    .unwrap_or("")
                    .split(' ')
                    .filter_map(|w| w.parse().ok())
                    .filter(|n| !ignored.iter().any(|(c, k)| *c == at && k.number() == *n))
                    .collect();
                let zcel: Vec<u8> = book
                    .error_checks_at(sheet, at)
                    .into_iter()
                    .filter(|k| !ignored.contains(&(at, *k)))
                    .map(ErrorCheck::number)
                    .collect();
                compared += 1;
                marked += usize::from(!excel.is_empty());
                if excel != zcel {
                    wrong.push(format!(
                        "{} {:?}: Excel {excel:?}, zcel {zcel:?}",
                        fields[1],
                        book.input(sheet, at)
                    ));
                }
            }
            other => panic!("unknown step {other}"),
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {compared}\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(compared >= 200 && marked >= 50, "{compared} {marked}");
    // What is ignored for a cell does not mark it.
    let mut options = ErrorCheckOptions::default();
    options.set(ErrorCheck::EmptyCellReference, true);
    for (at, check) in ignored {
        assert!(book.error_check_applies(sheet, at, check), "{at} {check:?}");
        assert_eq!(book.error_check(sheet, at, &options), None, "{at}");
    }
}

/// The buttons of the Evaluate Formula dialog that can be pressed, as
/// the oracle writes them.
fn buttons(book: &Book, steps: &zcel_core::FormulaSteps) -> String {
    let mut out = String::new();
    if steps.can_evaluate() {
        out.push('E');
    } else if !steps.can_step_out() {
        out.push('R');
    }
    if steps.can_step_in(book).is_some() {
        out.push('I');
    }
    if steps.can_step_out() {
        out.push('O');
    }
    out
}

#[test]
fn evaluate_formula_steps_match_excel() {
    // Formulas whose steps in between are not Excel's (see
    // docs/limitations.md): only the first and the last are compared.
    const ENDS_ONLY: &[&str] = &["=LET(x,A1,x*2)"];
    let text = oracle("evaluate.txt");
    let mut book = Book::new();
    let first = book.first_sheet();
    book.rename_sheet(first, "Sheet1").unwrap();
    book.add_sheet(Some("Sheet2"), None).unwrap();
    let mut formulas: Vec<(String, String, String, Vec<&str>)> = Vec::new();
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields[0] {
            "set" => {
                let (sheet, range) = place(&book, fields[1]);
                book.set_input(sheet, range.start, fields[2]).unwrap();
            }
            "name" => {
                book.define_name(fields[1], None, fields[2]).unwrap();
            }
            "formula" => {
                formulas.push((
                    fields[1].to_owned(),
                    fields[2].to_owned(),
                    fields[3].to_owned(),
                    Vec::new(),
                ));
            }
            _ => formulas.last_mut().expect("a formula first").3.push(line),
        }
    }
    let sheet = book.sheet_by_name("Sheet1").unwrap();
    for (cell, formula, _, _) in &formulas {
        book.set_input(sheet, cell.parse().unwrap(), formula)
            .unwrap();
    }
    // The dialog's text is read through its accessible value, which
    // drops `&` (it marks access keys).
    let plain = |s: &str| s.replace('&', "");
    let mut wrong = Vec::new();
    let mut compared = 0;
    for (cell, formula, actions, lines) in &formulas {
        let mut steps = book
            .formula_steps(sheet, cell.parse().unwrap())
            .unwrap_or_else(|| panic!("{formula} is no formula"));
        let ends_only = ENDS_ONLY.contains(&formula.as_str());
        let mut check = |steps: &zcel_core::FormulaSteps, line: &str, last: bool, what: &str| {
            let fields: Vec<&str> = line.split('\t').collect();
            if fields[0] != "state" || (ends_only && !last && what != "open") {
                return;
            }
            let reference = match steps.reference() {
                zcel_core::StepPlace::Cell(on, at) => format!(
                    "{}!${}${}",
                    book.sheet_name(on),
                    zcel_core::column_name(at.col),
                    at.row + 1
                ),
                zcel_core::StepPlace::Name(name) => name,
            };
            let ours = (reference, plain(&steps.text()), buttons(&book, steps));
            let theirs = (fields[1].to_owned(), plain(fields[2]), fields[3].to_owned());
            compared += 1;
            if ours != theirs {
                wrong.push(format!(
                    "{formula} [{actions}] after {what}: Excel {theirs:?}, zcel {ours:?}"
                ));
            }
        };
        let mut lines = lines.iter().peekable();
        check(
            &steps,
            lines.next().expect("the opening state"),
            false,
            "open",
        );
        for action in actions.chars() {
            if action == 'A' {
                while let Some(line) = lines.next() {
                    steps.evaluate(&book);
                    check(&steps, line, lines.peek().is_none(), "A");
                }
                continue;
            }
            let Some(line) = lines.next() else { break };
            match action {
                'E' => steps.evaluate(&book),
                'I' => steps.step_in(&book),
                'O' => steps.step_out(&book),
                other => panic!("action {other}"),
            };
            check(&steps, line, lines.peek().is_none(), &action.to_string());
        }
        // The underlined part is what the next step replaces: what
        // follows it stays as it was.
        let mut again = book.formula_steps(sheet, cell.parse().unwrap()).unwrap();
        loop {
            let before = again.text();
            let Some(part) = again.underlined(&book) else {
                assert!(!again.can_evaluate(), "{formula}: nothing underlined");
                break;
            };
            again.evaluate(&book);
            let after = again.text();
            if !ends_only && again.can_evaluate() {
                assert!(
                    after.ends_with(&before[part.end..]),
                    "{formula}: {before} -> {after}, underlined {part:?}"
                );
            }
        }
    }
    assert!(compared > 300, "{compared} states compared");
    assert!(
        wrong.is_empty(),
        "{} of {compared} states differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
