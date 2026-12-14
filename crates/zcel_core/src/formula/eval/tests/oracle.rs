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
        for line in lines {
            let parts: Vec<&str> = line.split('\t').collect();
            match parts[..] {
                ["C", cell, input] => {
                    book.set_input(s, at(cell), input)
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
                    book.set_style(s, CellRange::single(at(cell)), patch);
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
    let known = [(
        "ENCODEURL(-1.5E-10)",
        "a number becomes text as a cell shows it, where Excel writes 0.00000000015",
    )];
    let n = run(include_str!("oracle/math-small.txt"), Close::USUAL, &known);
    assert!(n >= 270, "{n} cases");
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
    let reason = "Excel refuses a formula whose PHONETIC is not given a reference";
    let known = [("PHONETIC(\"abc\")", reason), ("PHONETIC(1)", reason)];
    let n = run(include_str!("oracle/double-byte.txt"), Close::USUAL, &known);
    assert!(n >= 850, "{n} cases");
}

#[test]
fn baht_text_and_us_dollar_agree_with_excel() {
    let n = run(include_str!("oracle/thai.txt"), Close::USUAL, &[]);
    assert!(n >= 760, "{n} cases");
}

/// Text Excel reads as a number, a date or a time when it is typed into
/// a cell, and so in a node FILTERXML returns, that zcel's reading of
/// typed text (`CellValue::parse_input_in`) leaves as text.
const NOT_READ_AS_TYPED: [&str; 28] = [
    "3 1/2",
    "1 1/2",
    "0 1/2",
    "1:2:3",
    "12 PM",
    "24:00",
    "25:00:00",
    "1:30:15.5",
    "0:0",
    "3:",
    "€5",
    "1,0000",
    "- 5",
    "%5",
    "(5%)",
    "($5)",
    "(1,234.56)",
    "2024/01/15",
    "15-Jan-2024",
    "January 15, 2024",
    "15 Jan 2024",
    "2/29/1900",
    "2024-01-15T10:30:00",
    "1/2/2024 3 PM",
    "Mar 2024",
    "3/2024",
    "٣",
    // Excel leaves a number below the smallest it stores as text.
    "1E-320",
];

#[test]
fn filterxml_agrees_with_excel() {
    let entry = "read as a cell reads typed text, which does not take this form yet";
    let known = [
        ("FILTERXML(\"<a>Jan 2024</a>\",\"/a\")", entry),
        ("FILTERXML(\"<a>(5)</a>\",\"/a\")", entry),
    ];
    let n = run(include_str!("oracle/filterxml.txt"), Close::USUAL, &known);
    assert!(n >= 320, "{n} cases");
    let formulas: Vec<String> = NOT_READ_AS_TYPED
        .iter()
        .map(|text| format!("FILTERXML(\"<a>{text}</a>\",\"/a\")"))
        .collect();
    let known: Vec<(&str, &str)> = formulas.iter().map(|f| (f.as_str(), entry)).collect();
    let n = run(
        include_str!("oracle/filterxml-more.txt"),
        Close::USUAL,
        &known,
    );
    assert!(n >= 920, "{n} cases");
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
                let formula = pivot_data_formula(&table, &body, line, column, None)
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
        .filter_map(|c| pivot_data_formula(&table, &body, 0, c, Some("'My Sheet'")))
        .collect();
    assert_eq!(
        all,
        [
            r#"GETPIVOTDATA("Amount",'My Sheet'!$H$3,"Region","East","Product","Apple")"#,
            r#"GETPIVOTDATA("Amount",'My Sheet'!$H$3,"Region","East","Product",7)"#,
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
