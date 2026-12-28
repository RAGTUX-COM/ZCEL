//! Functions against the results Excel 365 for Windows gave for the same
//! formulas. `tools/oracle/windows/make-function-cases.ps1` has Excel
//! compute the cases of `tools/oracle/windows/function-cases/` and writes
//! them with its results into `oracle/`, one file for a family of
//! functions; each test here enters a file's formulas in a book and
//! compares what they give.

use crate::formula::CellSource;
use crate::style::{HAlign, StylePatch};
use crate::{
    Aggregate, Book, CellRange, CellRef, CellValue, DataField, PivotField, PivotLayout,
    PivotSource, PivotSubtotals, PivotTable, SheetId,
};

/// How far a number may be from Excel's, relative to the larger of the
/// two: the tolerance `zcel_io`'s comparison with Excel's saved values
/// uses.
const TOLERANCE: f64 = 1e-9;

/// What decides whether two numbers agree.
#[derive(Clone, Copy)]
pub(super) struct Close {
    /// The difference allowed, relative to the larger magnitude.
    pub relative: f64,
    /// The magnitude below which the difference allowed stops shrinking.
    pub floor: f64,
}

impl Close {
    /// The comparison the other oracle tests make: nine digits, and never
    /// tighter than that in absolute terms.
    pub(super) const USUAL: Close = Close {
        relative: TOLERANCE,
        floor: 1.,
    };

    /// Nine digits of the number itself, however small it is: for results
    /// whose size ranges over hundreds of orders of magnitude.
    pub(super) const DIGITS: Close = Close {
        relative: TOLERANCE,
        floor: 0.,
    };

    fn same(self, a: f64, b: f64) -> bool {
        let scale = a.abs().max(b.abs()).max(self.floor);
        (a - b).abs() <= self.relative * scale
    }
}

fn at(s: &str) -> CellRef {
    s.parse().unwrap_or_else(|_| panic!("cell {s:?}"))
}

/// A value as the oracle files write one.
fn encode(v: Option<&CellValue>) -> String {
    match v {
        None => "blank".to_owned(),
        Some(CellValue::Number(n)) => format!("n:{n:?}"),
        Some(CellValue::Text(s)) => format!(
            "s:{}",
            s.replace('\\', "\\\\")
                .replace('\t', "\\t")
                .replace('\r', "\\r")
                .replace('\n', "\\n")
        ),
        Some(CellValue::Bool(b)) => format!("b:{}", if *b { "TRUE" } else { "FALSE" }),
        Some(CellValue::Error(e)) => format!("e:{e}"),
        Some(CellValue::Picture(p)) => format!("p:{}", p.label()),
    }
}

/// Whether zcel's value is the one Excel gave.
fn agree(close: Close, got: &str, want: &str) -> bool {
    match (got.strip_prefix("n:"), want.strip_prefix("n:")) {
        (Some(a), Some(b)) => match (a.parse::<f64>(), b.parse::<f64>()) {
            (Ok(a), Ok(b)) => close.same(a, b),
            _ => false,
        },
        _ => got == want,
    }
}

/// What the formula in Z1 gives, as the oracle files write a result.
fn shown(book: &Book, s: SheetId) -> Vec<String> {
    let cell = at("Z1");
    match book.spill_range(s, cell) {
        Some(area) if !area.is_single() => {
            let mut out = vec![format!("a:{}x{}", area.rows(), area.cols())];
            for row in area.start.row..=area.end.row {
                for col in area.start.col..=area.end.col {
                    out.push(encode(book.get(s, CellRef::new(row, col))));
                }
            }
            out
        }
        _ => vec![encode(book.get(s, cell))],
    }
}

/// Makes the PivotTable a `P` line describes: its top-left cell, source,
/// row fields, column fields, value fields and options.
fn pivot(book: &mut Book, s: SheetId, parts: [&str; 6]) {
    let [cell, source, rows, cols, data, options] = parts;
    let (first, last) = source.split_once(':').expect("a range");
    let source = CellRange::new(at(first), at(last));
    let names: Vec<String> = (source.start.col..=source.end.col)
        .map(|c| {
            book.display(s, CellRef::new(source.start.row, c))
                .unwrap_or_default()
        })
        .collect();
    let index = |name: &str| {
        names
            .iter()
            .position(|n| n == name)
            .unwrap_or_else(|| panic!("field {name:?}"))
    };
    let list =
        |text: &str| -> Vec<usize> { text.split(',').filter(|f| *f != "-").map(index).collect() };
    let options: Vec<&str> = options.split(',').collect();
    let mut table = PivotTable {
        source: PivotSource {
            book: None,
            sheet: None,
            range: Some(source),
            name: None,
        },
        fields: names
            .iter()
            .map(|name| PivotField {
                name: name.clone(),
                ..PivotField::default()
            })
            .collect(),
        rows: list(rows),
        cols: list(cols),
        data: data
            .split(',')
            .map(|d| {
                let (function, field) = d.split_once(':').expect("function:field");
                DataField {
                    field: index(field),
                    name: format!("{function} of {field}"),
                    function: Aggregate::from_file(&function.to_lowercase()).expect("a function"),
                    ..DataField::default()
                }
            })
            .collect(),
        ..PivotTable::new("PivotTable1", s, at(cell))
    };
    if options.contains(&"tabular") {
        table.set_layout(PivotLayout::Tabular);
    }
    if options.contains(&"outline") {
        table.set_layout(PivotLayout::Outline);
    }
    if options.contains(&"nosub") {
        table.set_subtotals(PivotSubtotals::Hidden);
    }
    if options.contains(&"nogrand") {
        table.row_grand_totals = false;
        table.col_grand_totals = false;
    }
    if options.contains(&"datarows") {
        table.data_on_rows = true;
    }
    for o in &options {
        if let Some(page) = o.strip_prefix("page:") {
            let (field, item) = match page.split_once('=') {
                Some((field, item)) => (field, Some(item.to_owned())),
                None => (page, None),
            };
            table.filters.push((index(field), item));
        }
    }
    let made = book.add_pivot_table(table);
    book.refresh_pivot(made)
        .unwrap_or_else(|e| panic!("pivot at {cell}: {e}"));
}

/// Enters every formula of an oracle file and compares its result with
/// Excel's. `known` lists the formulas zcel still answers differently,
/// each with the reason; one of them agreeing fails the test too, so the
/// list stays true. Returns how many formulas were compared.
pub(super) fn run(file: &str, close: Close, known: &[(&str, &str)]) -> usize {
    let (mut wrong, mut count) = (Vec::new(), 0);
    let mut differing = Vec::new();
    for block in file.split("=== ").skip(1) {
        let mut lines = block.lines();
        let name = lines.next().unwrap_or_default();
        let mut book = Book::new();
        let s = book.first_sheet();
        let mut cells = s;
        for line in lines {
            let parts: Vec<&str> = line.split('\t').collect();
            match parts[..] {
                ["S", other] => {
                    cells = book.add_sheet(Some(other), None).expect("another sheet");
                }
                ["N", defined, refers_to] => {
                    if let Err(e) = book.define_name(defined, Some(s), refers_to) {
                        panic!("{name}: {defined} {refers_to:?}: {e}");
                    }
                }
                ["C", cell, input] => {
                    book.set_input(cells, at(cell), input)
                        .unwrap_or_else(|e| panic!("{name}: {cell} {input:?}: {e}"));
                }
                ["H", cell, alignment] => {
                    let h_align = match alignment {
                        "general" => HAlign::General,
                        "left" => HAlign::Left,
                        "center" => HAlign::Center,
                        "right" => HAlign::Right,
                        "fill" => HAlign::Fill,
                        "justify" => HAlign::Justify,
                        "centerContinuous" => HAlign::CenterAcross,
                        "distributed" => HAlign::Distributed,
                        other => panic!("{name}: alignment {other:?}"),
                    };
                    let patch = StylePatch {
                        h_align: Some(h_align),
                        ..StylePatch::default()
                    };
                    book.set_style(cells, CellRange::single(at(cell)), patch);
                }
                ["P", cell, source, rows, cols, data, options] => {
                    pivot(&mut book, s, [cell, source, rows, cols, data, options]);
                }
                ["F", formula, ref want @ ..] => {
                    count += 1;
                    let got = match book.set_input(s, at("Z1"), &format!("={formula}")) {
                        Ok(()) => shown(&book, s),
                        Err(_) => vec!["!".to_owned()],
                    };
                    let same = got.len() == want.len()
                        && got.iter().zip(want).all(|(g, w)| agree(close, g, w));
                    let _ = book.set_input(s, at("Z1"), "");
                    if known.iter().any(|(f, _)| *f == formula) {
                        if !same {
                            differing.push(formula);
                        }
                    } else if !same {
                        wrong.push(format!(
                            "{name}: {formula}\n    zcel  {}\n    Excel {}",
                            got.join(" "),
                            want.join(" ")
                        ));
                    }
                }
                _ => {}
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {count} differ from Excel:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    for (formula, reason) in known {
        assert!(
            differing.contains(formula),
            "{formula} is listed as differing from Excel ({reason}) and agrees, or is not in the file"
        );
    }
    count
}

#[test]
fn small_math_and_text_agree_with_excel() {
    let n = run(include_str!("oracle/math-small.txt"), Close::USUAL, &[]);
    assert!(n >= 270, "{n} cases");
}

#[test]
fn the_range_operator_agrees_with_excel() {
    let n = run(include_str!("oracle/range-operator.txt"), Close::USUAL, &[]);
    assert!(n >= 165, "{n} cases");
}

#[test]
fn amordegrc_and_amorlinc_agree_with_excel() {
    let n = run(include_str!("oracle/amor.txt"), Close::USUAL, &[]);
    assert!(n >= 1370, "{n} cases");
}

#[test]
fn year_fractions_agree_with_excel() {
    let n = run(include_str!("oracle/yearfrac.txt"), Close::USUAL, &[]);
    assert!(n >= 1100, "{n} cases");
}

#[test]
fn bessel_functions_agree_with_excel() {
    let n = run(include_str!("oracle/bessel.txt"), Close::DIGITS, &[]);
    assert!(n >= 7700, "{n} cases");
    let n = run(include_str!("oracle/bessel-zeros.txt"), Close::USUAL, &[]);
    assert!(n >= 500, "{n} cases");
}

#[test]
fn double_byte_text_functions_agree_with_excel() {
    let n = run(include_str!("oracle/double-byte.txt"), Close::USUAL, &[]);
    assert!(n >= 850, "{n} cases");
}

#[test]
fn baht_text_and_us_dollar_agree_with_excel() {
    let n = run(include_str!("oracle/thai.txt"), Close::USUAL, &[]);
    assert!(n >= 760, "{n} cases");
}

#[test]
fn filterxml_agrees_with_excel() {
    let n = run(include_str!("oracle/filterxml.txt"), Close::USUAL, &[]);
    assert!(n >= 320, "{n} cases");
    let digits = "digits of another script, which only a locale other than zcel's one describes";
    let known = [("FILTERXML(\"<a>٣</a>\",\"/a\")", digits)];
    let n = run(
        include_str!("oracle/filterxml-more.txt"),
        Close::USUAL,
        &known,
    );
    assert!(n >= 920, "{n} cases");
}

#[test]
fn exponential_smoothing_agrees_with_excel() {
    let known = [(
        "FORECAST.ETS.STAT(B1:B2,A1:A2,{1,2,3,4,5,6,7,8},0)",
        "every fit of two points is exact, and rounding picks the alpha",
    )];
    let n = run(
        include_str!("oracle/forecast-ets.txt"),
        Close::USUAL,
        &known,
    );
    assert!(n >= 1200, "{n} cases");
}

/// A target a hair off a point of the timeline is that point, before the
/// last one and after it; from a thousandth of a step on it is between
/// two.
#[test]
fn exponential_smoothing_takes_a_target_beside_a_point_for_it() {
    let n = run(
        include_str!("oracle/forecast-ets-snap.txt"),
        Close::USUAL,
        &[],
    );
    assert!(n >= 1000, "{n} cases");
}

/// The step of a long timeline is looked for in time that grows with its
/// length, not the square of it: this took a minute when it did.
#[test]
fn exponential_smoothing_is_done_soon_with_a_long_uneven_timeline() {
    let mut book = Book::new();
    let s = book.first_sheet();
    let mut date = 0.;
    let cells = (0..60_000).flat_map(|row| {
        date += 1. + f64::from(row % 97) / 100.;
        let point = [date.to_string(), (row % 7).to_string()];
        (0..)
            .zip(point)
            .map(move |(col, v)| (s, CellRef::new(row, col), v))
    });
    book.apply(&cells.collect::<Vec<_>>());
    let formula = "=FORECAST.ETS(100000,B1:B60000,A1:A60000,7)";
    book.set_input(s, at("Z1"), formula).unwrap();
    assert_eq!(shown(&book, s), ["e:#N/A"]);
}

/// A column of forecasts of one series, as Forecast Sheet writes it, fits
/// the series once: each cell did, and a long series held the window for
/// minutes.
#[test]
fn a_column_of_forecasts_fits_its_series_once() {
    let mut book = Book::new();
    let s = book.first_sheet();
    let rows = 6_000;
    let cells = (0..rows).flat_map(|row| {
        let value = f64::from(row % 12) * 3. + f64::from(row) / 50. + f64::from(row % 5);
        let point = [(row + 1).to_string(), value.to_string()];
        (0..)
            .zip(point)
            .map(move |(col, v)| (s, CellRef::new(row, col), v))
    });
    book.apply(&cells.collect::<Vec<_>>());
    let forecast = |book: &mut Book, row: u32| {
        let formula = format!("=FORECAST.ETS({},B1:B{rows},A1:A{rows},12)", rows + 1 + row);
        book.set_input(s, CellRef::new(row, 25), &formula).unwrap();
        assert!(matches!(
            book.get(s, CellRef::new(row, 25)),
            Some(CellValue::Number(_))
        ));
    };
    let started = std::time::Instant::now();
    forecast(&mut book, 0);
    let one = started.elapsed();
    let started = std::time::Instant::now();
    for row in 1..=40 {
        forecast(&mut book, row);
    }
    let forty = started.elapsed();
    assert!(
        forty < 8 * one + std::time::Duration::from_secs(1),
        "one {one:?}, forty more {forty:?}"
    );
    // Another value is another series.
    let before = book.get(s, CellRef::new(0, 25)).cloned();
    book.set_input(s, at("B6000"), "500").unwrap();
    assert_ne!(book.get(s, CellRef::new(0, 25)).cloned(), before);
}

/// A series is known by where it is, until a cell of it changes or it is
/// somewhere else.
#[test]
fn a_changed_or_moved_series_is_fitted_again() {
    let mut book = Book::new();
    let s = book.first_sheet();
    for row in 1..=24 {
        let value = f64::from(row % 4) * 3. + f64::from(row);
        book.set_input(s, at(&format!("A{row}")), &row.to_string())
            .unwrap();
        book.set_input(s, at(&format!("B{row}")), &value.to_string())
            .unwrap();
    }
    let forecast = "=FORECAST.ETS(30,B1:B24,A1:A24,4)";
    let alone = |book: &Book| {
        let mut other = Book::new();
        let t = other.first_sheet();
        for row in 0..30 {
            for col in 0..2 {
                if let Some(CellValue::Number(n)) = book.get(s, CellRef::new(row, col)) {
                    other
                        .set_input(t, CellRef::new(row, col), &n.to_string())
                        .unwrap();
                }
            }
        }
        other.set_input(t, at("Z1"), forecast).unwrap();
        shown(&other, t)
    };
    book.set_input(s, at("Z1"), forecast).unwrap();
    let mut seen = vec![shown(&book, s)];
    assert_eq!(seen[0], alone(&book));
    for (cell, input) in [("B24", "99"), ("A24", "25"), ("B3", "")] {
        book.set_input(s, at(cell), input).unwrap();
        let now = shown(&book, s);
        assert_eq!(now, alone(&book), "{cell}");
        assert!(!seen.contains(&now), "{cell}");
        seen.push(now);
    }
}

/// Where zcel does not know what Excel does, a season to be found or a
/// timeline without a constant step, it gives `#N/A`: never a number
/// other than Excel's.
#[test]
fn exponential_smoothing_never_differs_where_it_answers() {
    let (mut book, mut s) = (Book::new(), None);
    let (mut answered, mut open, mut wrong) = (0, 0, Vec::new());
    for line in include_str!("oracle/forecast-ets-open.txt").lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        match parts[..] {
            [name] if name.starts_with("=== ") => {
                book = Book::new();
                s = Some(book.first_sheet());
            }
            ["C", cell, input] => {
                book.set_input(s.unwrap(), at(cell), input).unwrap();
            }
            ["F", formula, ref want @ ..] => {
                let sheet = s.unwrap();
                book.set_input(sheet, at("Z1"), &format!("={formula}"))
                    .unwrap();
                let got = shown(&book, sheet);
                book.set_input(sheet, at("Z1"), "").unwrap();
                for (g, w) in got.iter().zip(want) {
                    if agree(Close::USUAL, g, w) {
                        answered += 1;
                    } else if g == "e:#N/A" {
                        open += 1;
                    } else {
                        wrong.push(format!("{formula}: zcel {g}, Excel {w}"));
                    }
                }
            }
            _ => {}
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(answered >= 1600, "{answered} answered, {open} not");
    println!("{answered} answered, {open} not");
}

/// The season Excel finds in series shaped like sales and counts, where
/// zcel answers.
#[test]
fn seasons_are_excels_where_it_answers() {
    let (mut answered, mut open, mut wrong) = (0, 0, Vec::new());
    let cases = include_str!("oracle/ets-seasons.txt").lines();
    for (line, case) in cases.enumerate().filter(|(_, l)| !l.starts_with('#')) {
        let (season, values) = case.split_once('\t').unwrap();
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let mut count = 0;
        for (row, value) in values.split(' ').enumerate() {
            book.set_input(sheet, at(&format!("A{}", row + 1)), value)
                .unwrap();
            count = row + 1;
        }
        let formula = format!("=FORECAST.ETS.SEASONALITY(A1:A{count},SEQUENCE({count}))");
        book.set_input(sheet, at("Z1"), &formula).unwrap();
        match shown(&book, sheet)[0].as_str() {
            "e:#N/A" => open += 1,
            got if agree(Close::USUAL, got, &format!("n:{season}")) => answered += 1,
            got => wrong.push(format!("{}: zcel {got}, Excel {season}", line + 1)),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(answered >= 95, "{answered} answered, {open} not");
}

#[test]
fn squares_out_of_reach_agree_with_excel() {
    let n = run(include_str!("oracle/squares-reach.txt"), Close::DIGITS, &[]);
    assert!(n >= 900, "{n} cases");
}

#[test]
fn database_functions_agree_with_excel() {
    let n = run(include_str!("oracle/database.txt"), Close::USUAL, &[]);
    assert!(n >= 670, "{n} cases");
}

/// A computed criterion reads cells the function is not given: they are
/// followed even when the criterion itself still says the same.
#[test]
fn a_database_function_follows_what_its_computed_criteria_read() {
    let mut book = Book::new();
    let s = book.first_sheet();
    for (cell, input) in [
        ("A1", "Qty"),
        ("A2", "10"),
        ("A3", "20"),
        ("A4", "30"),
        ("C1", "15"),
        ("E2", "=A2>$C$1"),
        ("G1", "=DSUM(A1:A4,1,E1:E2)"),
    ] {
        book.set_input(s, at(cell), input).unwrap();
    }
    let sum = |book: &Book| book.value(s, at("G1")).cloned();
    assert_eq!(sum(&book), Some(CellValue::Number(50.)));
    book.set_input(s, at("C1"), "25").unwrap();
    assert_eq!(sum(&book), Some(CellValue::Number(30.)));
}

#[test]
fn cell_prefix_agrees_with_excel() {
    let n = run(include_str!("oracle/cell-prefix.txt"), Close::USUAL, &[]);
    assert!(n >= 64, "{n} cases");
}

#[test]
fn getpivotdata_agrees_with_excel() {
    let n = run(include_str!("oracle/getpivotdata.txt"), Close::USUAL, &[]);
    assert!(n >= 600, "{n} cases");
    let n = run(
        include_str!("oracle/getpivotdata-more.txt"),
        Close::USUAL,
        &[],
    );
    assert!(n >= 420, "{n} cases");
}

/// The formula written for each value of a table finds that value again,
/// and follows a refresh.
#[test]
fn a_pivot_cell_picked_writes_a_formula_that_finds_it() {
    use crate::formula::{PivotBody, pivot_data_formula};
    let layouts = [
        ["H3", "A1:C7", "Region,Product", "-", "Sum:Amount", "-"],
        ["H3", "A1:C7", "Region", "Product", "Sum:Amount", "tabular"],
        [
            "H3",
            "A1:C7",
            "Region",
            "Product",
            "Sum:Amount,Count:Amount",
            "-",
        ],
        [
            "H3",
            "A1:C7",
            "Region,Product",
            "-",
            "Sum:Amount,Max:Amount",
            "datarows",
        ],
    ];
    let records = [
        ["Region", "Product", "Amount"],
        ["East", "Apple", "10"],
        ["East", "7", "20"],
        ["West", "Apple", "30"],
        ["West", "Say \"hi\"", "40"],
        ["East", "Apple", "50"],
        ["West", "7", "60"],
    ];
    for layout in layouts {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (r, record) in records.iter().enumerate() {
            for (c, text) in record.iter().enumerate() {
                book.set_input(s, CellRef::new(r as u32, c as u32), text)
                    .unwrap();
            }
        }
        pivot(&mut book, s, layout);
        let table = book.pivot_tables()[0].clone();
        let body = PivotBody {
            lines: &table.lines,
            columns: &table.columns,
            line_keys: &table.line_keys,
            column_keys: &table.column_keys,
        };
        let mut written = 0;
        for line in 0..table.lines.len() {
            for column in 0..table.columns.len() {
                let cell = CellRef::new(
                    table.range.start.row + table.header_rows + line as u32,
                    table.range.start.col + table.label_cols + column as u32,
                );
                let Some(shown) = book.value(s, cell).cloned() else {
                    continue;
                };
                let formula = pivot_data_formula(&table, &body, line, column, None, &|_| false)
                    .unwrap_or_else(|| panic!("no formula for {cell}"));
                assert!(formula.starts_with("GETPIVOTDATA(\""), "{formula}");
                assert!(formula.contains(",$H$3"), "{formula}");
                book.set_input(s, at("W1"), &format!("={formula}")).unwrap();
                assert_eq!(
                    book.value(s, at("W1")),
                    Some(&shown),
                    "{layout:?} {cell} {formula}"
                );
                written += 1;
            }
        }
        assert!(written >= 6, "{layout:?}: {written}");
    }
    // One written out in full, a number bare and a quote doubled.
    let mut book = Book::new();
    let s = book.first_sheet();
    for (r, record) in records.iter().enumerate() {
        for (c, text) in record.iter().enumerate() {
            book.set_input(s, CellRef::new(r as u32, c as u32), text)
                .unwrap();
        }
    }
    pivot(&mut book, s, layouts[1]);
    let table = book.pivot_tables()[0].clone();
    let body = PivotBody {
        lines: &table.lines,
        columns: &table.columns,
        line_keys: &table.line_keys,
        column_keys: &table.column_keys,
    };
    let all: Vec<String> = (0..table.columns.len())
        .filter_map(|c| pivot_data_formula(&table, &body, 0, c, Some("'My Sheet'"), &|_| false))
        .collect();
    assert_eq!(
        all,
        [
            r#"GETPIVOTDATA("Amount",'My Sheet'!$H$3,"Region","East","Product",7)"#,
            r#"GETPIVOTDATA("Amount",'My Sheet'!$H$3,"Region","East","Product","Apple")"#,
            r#"GETPIVOTDATA("Amount",'My Sheet'!$H$3,"Region","East","Product","Say ""hi""")"#,
            r#"GETPIVOTDATA("Amount",'My Sheet'!$H$3,"Region","East")"#,
        ]
    );
    // A change to the source reaches the formula with the refresh.
    book.set_input(
        s,
        at("W1"),
        "=GETPIVOTDATA(\"Amount\",H3,\"Region\",\"East\")",
    )
    .unwrap();
    assert_eq!(book.value(s, at("W1")), Some(&CellValue::Number(80.)));
    book.set_input(s, at("C2"), "15").unwrap();
    book.refresh_pivot(0).unwrap();
    assert_eq!(book.value(s, at("W1")), Some(&CellValue::Number(85.)));
}
