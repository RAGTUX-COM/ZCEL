//! What zcel makes of a cell entry against what Excel 365 for Windows
//! made of the same entry. `tools/oracle/windows/make-entry-corpus.py`
//! writes the corpus, `make-entry-cases.ps1` types each entry into Excel
//! and writes what it found into `oracle/`, one file for a family of
//! entries, and `make-general-cases.ps1` does the same for numbers turned
//! into text. The system locale of that Excel was English (United
//! States).

use std::collections::BTreeMap;

use crate::format::DateSystem;
use crate::{Book, CellRef, CellValue, SheetId};

/// The families of the corpus, with the file Excel's answers are in.
const FAMILIES: [(&str, &str); 12] = [
    ("numbers", include_str!("oracle/numbers.txt")),
    ("currency", include_str!("oracle/currency.txt")),
    ("percent", include_str!("oracle/percent.txt")),
    ("scientific", include_str!("oracle/scientific.txt")),
    ("fractions", include_str!("oracle/fractions.txt")),
    ("dates-numeric", include_str!("oracle/dates-numeric.txt")),
    ("dates-named", include_str!("oracle/dates-named.txt")),
    ("times", include_str!("oracle/times.txt")),
    ("date-times", include_str!("oracle/date-times.txt")),
    ("literals", include_str!("oracle/literals.txt")),
    ("formula-entry", include_str!("oracle/formula-entry.txt")),
    ("mixed", include_str!("oracle/mixed.txt")),
];

/// What is compared for each entry, in the order of the report.
const ASPECTS: [&str; 9] = [
    "typed",
    "format",
    "bar",
    "VALUE",
    "DATEVALUE",
    "TIMEVALUE",
    "NUMBERVALUE",
    "+0",
    "csv",
];

/// The differences from Excel that are left: under a line starting with
/// `# ` that gives their reason, each entry as the oracle files write it
/// and the aspects that differ.
const KNOWN: &str = include_str!("oracle/known.txt");

/// One line of an oracle file.
struct Case<'a> {
    /// The entry as the file writes it.
    field: &'a str,
    entry: String,
    typed: &'a str,
    format: &'a str,
    bar: &'a str,
    /// VALUE, DATEVALUE, TIMEVALUE, NUMBERVALUE and `+0`.
    functions: [&'a str; 5],
    csv: &'a str,
    csv_format: &'a str,
    /// The value of the formula the entry became, when it became one.
    result: &'a str,
}

fn unescape(field: &str) -> String {
    let mut out = String::new();
    let mut chars = field.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// The year of the day Excel was asked, and its cases.
fn cases(file: &str) -> (i64, Vec<Case<'_>>) {
    let mut year = 0;
    let mut out = Vec::new();
    for line in file.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        match parts[..] {
            ["Y", day] => year = day[..4].parse().expect("a year"),
            [
                "E",
                field,
                typed,
                format,
                bar,
                v,
                d,
                t,
                n,
                plus,
                csv,
                csv_format,
                _how,
                result,
            ] => {
                out.push(Case {
                    field,
                    entry: unescape(field),
                    typed,
                    format,
                    bar,
                    functions: [v, d, t, n, plus],
                    csv,
                    csv_format,
                    result,
                });
            }
            _ => panic!("line {line:?}"),
        }
    }
    (year, out)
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

/// Whether zcel's value is the one Excel gave: the same number to the
/// last bit, however the two are written, or the same text.
fn same(got: &str, want: &str) -> bool {
    let (got, want) = match (got.strip_prefix("f:"), want.strip_prefix("f:")) {
        (Some(got), Some(want)) => (got, want),
        _ => (got, want),
    };
    match (got.strip_prefix("n:"), want.strip_prefix("n:")) {
        (Some(a), Some(b)) => match (a.parse::<f64>(), b.parse::<f64>()) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        },
        _ => got == want,
    }
}

fn at(s: &str) -> CellRef {
    s.parse().expect("a cell")
}

/// A book whose clock stands in the year Excel was asked.
fn book(year: i64) -> (Book, SheetId) {
    super::set_year(Some(year));
    let book = Book::new();
    let s = book.first_sheet();
    (book, s)
}

/// The entry as a text literal of a formula, as the oracle script wrote
/// it: in pieces no literal is too long for.
fn literal(entry: &str) -> String {
    let chars: Vec<char> = entry.chars().collect();
    chars
        .chunks(200)
        .map(|piece| {
            let piece: String = piece.iter().collect();
            format!("\"{}\"", piece.replace('"', "\"\""))
        })
        .collect::<Vec<_>>()
        .join("&")
}

/// What zcel gives for each aspect of a case, beside what Excel gave.
fn compare(case: &Case, year: i64) -> [(String, String); 9] {
    let (mut b, s) = book(year);
    let cell = at("B2");
    // Typed: a formula is compared by what it gives.
    let (typed, format, bar) = match b.set_input(s, cell, &case.entry) {
        Err(_) => ("!".to_owned(), "General".to_owned(), String::new()),
        Ok(()) => {
            let typed = if b.is_formula(s, cell) {
                format!("f:{}", encode(b.get(s, cell)))
            } else {
                encode(b.get(s, cell))
            };
            let format = b
                .format_at(s, cell)
                .map_or("General", |f| f.code())
                .to_owned();
            let bar = bar_of(&b, s, cell);
            (typed, format, bar)
        }
    };
    let want_typed = match case.typed.strip_prefix("f:") {
        Some(_) => format!("f:{}", case.result),
        None => case.typed.to_owned(),
    };
    // How a formula's own text is tidied when it is entered is not looked
    // at here.
    let want_bar = match case.typed.strip_prefix("f:") {
        Some(_) => bar.clone(),
        None => unescape(case.bar),
    };
    let lit = literal(&case.entry);
    let formulas = [
        format!("=VALUE({lit})"),
        format!("=DATEVALUE({lit})"),
        format!("=TIMEVALUE({lit})"),
        format!("=NUMBERVALUE({lit})"),
        format!("={lit}+0"),
    ];
    let mut functions = formulas.iter().map(|f| match b.set_input(s, at("D1"), f) {
        Ok(()) => encode(b.get(s, at("D1"))),
        Err(_) => "!".to_owned(),
    });
    let mut next = || functions.next().unwrap_or_default();
    let (value, date, time, number, plus) = (next(), next(), next(), next(), next());
    // A CSV field. Excel enters one that reads as a formula, and zcel
    // keeps it as the text it is.
    let (csv, csv_format) = csv_field(&case.entry);
    let as_text = encode(Some(&CellValue::Text(case.entry.clone())));
    let want_csv = match case.csv.strip_prefix("f:") {
        Some(_) => &as_text,
        None => case.csv,
    };
    [
        (typed, want_typed),
        (format, case.format.to_owned()),
        (bar, want_bar),
        (value, case.functions[0].to_owned()),
        (date, case.functions[1].to_owned()),
        (time, case.functions[2].to_owned()),
        (number, case.functions[3].to_owned()),
        (plus, case.functions[4].to_owned()),
        // Where the numbers agree, the formats are left to tell apart.
        if same(&csv, want_csv) {
            (csv_format, case.csv_format.to_owned())
        } else {
            (csv, want_csv.to_owned())
        },
    ]
}

/// What the formula bar shows for a cell.
fn bar_of(b: &Book, s: SheetId, cell: CellRef) -> String {
    b.edit_text(s, cell)
        .map(|t| t.into_owned())
        .unwrap_or_default()
}

/// What a field of a CSV file gives: its value and its format. A `'`
/// means nothing there, and zcel makes no formula of a field.
fn csv_field(field: &str) -> (String, String) {
    let text = || (CellValue::Text(field.to_owned()), None);
    let (value, format) = match field.starts_with('\'') {
        true => text(),
        false => super::read_entry(field, &super::EntryLocale::EN_US, DateSystem::From1900)
            .unwrap_or_else(text),
    };
    let code = format.map_or_else(|| "General".to_owned(), |f| f.code().to_owned());
    (encode(Some(&value)), code)
}

/// The known differences: (aspect, entry as written) to the reason.
fn known() -> BTreeMap<(&'static str, &'static str), &'static str> {
    let mut out = BTreeMap::new();
    let mut reason = "";
    for line in KNOWN.lines().filter(|line| !line.is_empty()) {
        if let Some(text) = line.strip_prefix("# ") {
            reason = text;
            continue;
        }
        let (entry, aspects) = line.split_once('\t').expect("an entry and its aspects");
        for aspect in aspects.split(' ') {
            assert!(ASPECTS.contains(&aspect), "aspect {aspect:?} of {entry:?}");
            out.insert((aspect, entry), reason);
        }
    }
    out
}

/// Runs the corpus and returns, for each family and aspect, how many
/// entries agree and how many there are, with the differences found.
#[allow(clippy::type_complexity)]
fn run() -> (
    Vec<(&'static str, [(usize, usize); 9])>,
    Vec<(&'static str, &'static str, String)>,
) {
    let mut table = Vec::new();
    let mut differing = Vec::new();
    for (family, file) in FAMILIES {
        let (year, cases) = cases(file);
        let mut counts = [(0, 0); 9];
        for case in &cases {
            let all = compare(case, year);
            for (i, (got, want)) in all.iter().enumerate() {
                counts[i].1 += 1;
                if same(got, want) {
                    counts[i].0 += 1;
                } else {
                    differing.push((
                        ASPECTS[i],
                        case.field,
                        format!("zcel {got:?}, Excel {want:?}"),
                    ));
                }
            }
        }
        table.push((family, counts));
    }
    (table, differing)
}

/// Prints how much of the corpus agrees, by family and aspect, and every
/// difference:
/// `cargo test -p zcel_core entry_corpus_report -- --ignored --nocapture`.
#[test]
#[ignore = "a report, not a check"]
fn entry_corpus_report() {
    let (table, differing) = run();
    println!("{:14} {:>6}  {}", "family", "cases", ASPECTS.join("  "));
    let mut totals = [(0, 0); 9];
    for (family, counts) in &table {
        let cells: Vec<String> = counts.iter().map(|(ok, _)| ok.to_string()).collect();
        println!("{family:14} {:>6}  {}", counts[0].1, cells.join("  "));
        for (t, c) in totals.iter_mut().zip(counts) {
            t.0 += c.0;
            t.1 += c.1;
        }
    }
    let cells: Vec<String> = totals.iter().map(|(ok, _)| ok.to_string()).collect();
    println!("{:14} {:>6}  {}", "all", totals[0].1, cells.join("  "));
    let agreed: usize = totals.iter().map(|t| t.0).sum();
    let all: usize = totals.iter().map(|t| t.1).sum();
    println!("{agreed} of {all} comparisons agree");
    for (aspect, field, what) in &differing {
        println!("DIFF\t{aspect}\t{field}\t{what}");
    }
}

/// Every entry of the corpus is read as Excel read it, in each place an
/// entry is read, but for the differences listed with their reasons;
/// one of those agreeing fails too, so the list stays true.
#[test]
fn entries_are_read_as_excel_reads_them() {
    let known = known();
    let (table, differing) = run();
    let cases: usize = table.iter().map(|(_, counts)| counts[0].1).sum();
    assert!(cases >= 10_000, "{cases} entries");
    let mut wrong = Vec::new();
    let mut found = std::collections::BTreeSet::new();
    for (aspect, field, what) in &differing {
        if known.contains_key(&(*aspect, *field)) {
            found.insert((*aspect, *field));
        } else {
            wrong.push(format!("{aspect} of {field:?}: {what}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ from Excel:\n{}",
        wrong.len(),
        wrong
            .iter()
            .take(60)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    for ((aspect, field), reason) in &known {
        assert!(
            found.contains(&(*aspect, *field)),
            "{aspect} of {field:?} is listed as differing from Excel ({reason}) and agrees, or is not in the corpus"
        );
    }
}
