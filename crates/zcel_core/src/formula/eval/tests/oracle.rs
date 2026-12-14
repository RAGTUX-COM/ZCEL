//! Functions against the results Excel 365 for Windows gave for the same
//! formulas. `tools/oracle/windows/make-function-cases.ps1` has Excel
//! compute the cases of `tools/oracle/windows/function-cases/` and writes
//! them with its results into `oracle/`, one file for a family of
//! functions; each test here enters a file's formulas in a book and
//! compares what they give.

use crate::{Book, CellRef, CellValue, SheetId};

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
