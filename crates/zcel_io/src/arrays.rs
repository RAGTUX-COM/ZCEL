//! Formula text and dynamic arrays in xlsx.
//!
//! Files store newer functions with prefixes (`_xlfn.XLOOKUP`,
//! `_xlfn._xlws.SORT`) and spill references as `_xlfn.ANCHORARRAY(A1)`. A
//! formula whose array spills is an array formula (`<f t="array"
//! ref="A1:A3">`) marked as dynamic through the cell metadata (`cm`), and
//! the cells it spills into hold only cached values, which loading skips
//! so the formula can spill there again.

use std::borrow::Cow;

use rust_xlsxwriter::{Format as XlsxFormat, Formula, Worksheet};
use zcel_core::{Book, CellError, CellRange, CellRef, CellValue, KeptFormula, SheetId, formula};

use crate::{Error, package};

/// Formula text without the `_xlfn.` and `_xlfn._xlws.` prefixes files put
/// before functions newer than Excel 2007, and the ranges of an advanced
/// filter, a print area and print titles by the names they have in the
/// book. `seen_from` gives a sheet from which formulas here see a name,
/// to write before one a variable of LET or LAMBDA hides
/// ([`formula::params_from_file`]).
pub(crate) fn strip_prefixes(text: &str, seen_from: &dyn Fn(&str) -> String) -> String {
    let named = match text.contains("_xlpm.") {
        true => Cow::Owned(formula::params_from_file(text, seen_from)),
        false => Cow::Borrowed(text),
    };
    let text = named
        .replace("_xlfn._xlws.", "")
        .replace("_xlfn.", "")
        .replace("_xleta.", "")
        .replace("_xlnm.Criteria", zcel_core::CRITERIA_NAME)
        .replace("_xlnm.Extract", zcel_core::EXTRACT_NAME)
        .replace("_xlnm.Print_Area", zcel_core::PRINT_AREA_NAME)
        .replace("_xlnm.Print_Titles", zcel_core::PRINT_TITLES_NAME);
    formula::optional_params_from_file(&text)
}

/// Functions newer than Excel 2007, which Excel does not recognise
/// without `_xlfn.` before them in a file, sorted. The writer prefixes
/// most of these itself, but copies a formula that already holds a prefix
/// untouched, so all of them are prefixed here: the writer's own list and
/// the newer functions it lacks.
const FUTURE: &[&str] = &[
    "ACOT",
    "ACOTH",
    "AGGREGATE",
    "ANCHORARRAY",
    "ARABIC",
    "ARRAYTOTEXT",
    "BASE",
    "BETA.DIST",
    "BETA.INV",
    "BINOM.DIST",
    "BINOM.DIST.RANGE",
    "BINOM.INV",
    "BITAND",
    "BITLSHIFT",
    "BITOR",
    "BITRSHIFT",
    "BITXOR",
    "BYCOL",
    "BYROW",
    "CEILING.MATH",
    "CEILING.PRECISE",
    "CHISQ.DIST",
    "CHISQ.DIST.RT",
    "CHISQ.INV",
    "CHISQ.INV.RT",
    "CHISQ.TEST",
    "CHOOSECOLS",
    "CHOOSEROWS",
    "COMBINA",
    "CONCAT",
    "CONFIDENCE.NORM",
    "CONFIDENCE.T",
    "COT",
    "COTH",
    "COVARIANCE.P",
    "COVARIANCE.S",
    "CSC",
    "CSCH",
    "DAYS",
    "DECIMAL",
    "DROP",
    "ERF.PRECISE",
    "ERFC.PRECISE",
    "EXPAND",
    "EXPON.DIST",
    "F.DIST",
    "F.DIST.RT",
    "F.INV",
    "F.INV.RT",
    "F.TEST",
    "FIELDVALUE",
    "FILTERXML",
    "FLOOR.MATH",
    "FLOOR.PRECISE",
    "FORECAST.ETS",
    "FORECAST.ETS.CONFINT",
    "FORECAST.ETS.SEASONALITY",
    "FORECAST.ETS.STAT",
    "FORECAST.LINEAR",
    "FORMULATEXT",
    "GAMMA",
    "GAMMA.DIST",
    "GAMMA.INV",
    "GAMMALN.PRECISE",
    "GAUSS",
    "GROUPBY",
    "HSTACK",
    "HYPGEOM.DIST",
    "IFNA",
    "IFS",
    "IMAGE",
    "IMCOSH",
    "IMCOT",
    "IMCSC",
    "IMCSCH",
    "IMSEC",
    "IMSECH",
    "IMSINH",
    "IMTAN",
    "ISFORMULA",
    "ISOMITTED",
    "ISOWEEKNUM",
    "LAMBDA",
    "LET",
    "LOGNORM.DIST",
    "LOGNORM.INV",
    "MAKEARRAY",
    "MAP",
    "MAXIFS",
    "MINIFS",
    "MODE.MULT",
    "MODE.SNGL",
    "MUNIT",
    "NEGBINOM.DIST",
    "NORM.DIST",
    "NORM.INV",
    "NORM.S.DIST",
    "NORM.S.INV",
    "NUMBERVALUE",
    "PDURATION",
    "PERCENTILE.EXC",
    "PERCENTILE.INC",
    "PERCENTOF",
    "PERCENTRANK.EXC",
    "PERCENTRANK.INC",
    "PERMUTATIONA",
    "PHI",
    "PIVOTBY",
    "POISSON.DIST",
    "PQSOURCE",
    "QUARTILE.EXC",
    "QUARTILE.INC",
    "QUERYSTRING",
    "RANDARRAY",
    "RANK.AVG",
    "RANK.EQ",
    "REDUCE",
    "REGEXEXTRACT",
    "REGEXREPLACE",
    "REGEXTEST",
    "RRI",
    "SCAN",
    "SEC",
    "SECH",
    "SEQUENCE",
    "SHEET",
    "SHEETS",
    "SINGLE",
    "SKEW.P",
    "SORTBY",
    "STDEV.P",
    "STDEV.S",
    "SWITCH",
    "T.DIST",
    "T.DIST.2T",
    "T.DIST.RT",
    "T.INV",
    "T.INV.2T",
    "T.TEST",
    "TAKE",
    "TEXTAFTER",
    "TEXTBEFORE",
    "TEXTJOIN",
    "TEXTSPLIT",
    "TOCOL",
    "TOROW",
    "TRIMRANGE",
    "UNICHAR",
    "UNICODE",
    "UNIQUE",
    "VALUETOTEXT",
    "VAR.P",
    "VAR.S",
    "VSTACK",
    "WEBSERVICE",
    "WEIBULL.DIST",
    "WRAPCOLS",
    "WRAPROWS",
    "XLOOKUP",
    "XMATCH",
    "XOR",
    "Z.TEST",
];

/// Functions that also take `_xlws.` after `_xlfn.`.
const WORKSHEET: &[&str] = &["FILTER", "SORT"];

/// Formula text with `_xlfn.` (and `_xlws.`) before the calls of newer
/// functions. Names are matched as the writer matches them: upper-case
/// runs of letters, digits and dots followed by `(`, outside text, sheet
/// names in quotes and brackets.
pub(crate) fn future_prefixes(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len() + 16);
    let mut copied = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            quote @ (b'"' | b'\'') => {
                // Skip to the closing quote; doubled quotes stay inside.
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == quote {
                        if bytes.get(i + 1) == Some(&quote) {
                            i += 2;
                            continue;
                        }
                        break;
                    }
                    i += 1;
                }
                i += 1;
            }
            b'[' => {
                let mut depth = 0;
                while i < bytes.len() {
                    match bytes[i] {
                        b'[' => depth += 1,
                        b']' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
                i += 1;
            }
            c if c.is_ascii_uppercase() => {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_uppercase()
                        || bytes[i].is_ascii_digit()
                        || bytes[i] == b'.')
                {
                    i += 1;
                }
                let name = &src[start..i];
                let starts_word = start == 0
                    || !matches!(bytes[start - 1], b'_' | b'.')
                        && !bytes[start - 1].is_ascii_alphanumeric();
                if starts_word
                    && bytes.get(i) == Some(&b'(')
                    && (FUTURE.binary_search(&name).is_ok() || WORKSHEET.contains(&name))
                {
                    out.push_str(&src[copied..start]);
                    out.push_str("_xlfn.");
                    if WORKSHEET.contains(&name) {
                        out.push_str("_xlws.");
                    }
                    copied = start;
                }
            }
            c if c.is_ascii_alphanumeric() || c == b'_' || c == b'.' => {
                // The rest of a word that does not start a name: a lower-case
                // parameter, a prefix, a reference.
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'.'))
                {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    out.push_str(&src[copied..]);
    out
}

/// Formula text as zcel writes it, from the text in a file.
/// `seen_from`: see [`strip_prefixes`].
pub(crate) fn from_file(text: &str, seen_from: &dyn Fn(&str) -> String) -> String {
    // Most formulas have none of what is translated, and each translation
    // tokenizes the whole text, so they are only made where the text
    // holds what they look for.
    let mut src = if text.contains("_xl") {
        strip_prefixes(text, seen_from)
    } else {
        text.to_owned()
    };
    if contains_word(&src, "ANCHORARRAY") {
        src = formula::spill_refs_from_file(&src);
    }
    if contains_word(&src, "SINGLE") {
        src = formula::implicit_from_file(&src);
    }
    if src.contains("[]") {
        src = formula::tables_from_file(&src);
    }
    // A formula that is just an array constant is written in brackets.
    match src.strip_prefix("({").and_then(|s| s.strip_suffix("})")) {
        Some(inner) if !inner.contains(['(', ')', '{', '}']) => format!("{{{inner}}}"),
        _ => src,
    }
}

/// Whether `text` holds `word` (in upper case) in any ASCII case.
fn contains_word(text: &str, word: &str) -> bool {
    text.as_bytes()
        .windows(word.len())
        .any(|w| w.eq_ignore_ascii_case(word.as_bytes()))
}

/// Formula text (without `=`) as files store it; the writer adds the
/// function prefixes.
pub(crate) fn to_file(src: &str) -> String {
    let src = formula::implicit_to_file(&formula::spill_refs_to_file(&formula::canonical(src)));
    let src = formula::params_to_file(&formula::eta_to_file(&src));
    let src = future_prefixes(&src);
    // The writer takes a formula ending in `}` for an old-style array
    // formula and drops its braces.
    if src.trim_end().ends_with('}') {
        format!("({src})")
    } else {
        src
    }
}

/// The formula of a conditional format or a validation rule as files store
/// it. Excel refuses a whole workbook over a LET or LAMBDA whose names
/// have no prefix.
pub(crate) fn rule_to_file(src: &str) -> String {
    let src = formula::eta_to_file(&formula::canonical(src));
    future_prefixes(&formula::params_to_file(&src))
}

/// What stands between a function's name and its bracket while the writer
/// has a formula that is no dynamic array: it marks each formula that calls
/// SEQUENCE and the like as one, whatever it is told.
const NOT_DYNAMIC: &str = "\u{F8FF}\u{F8FF}(";

/// Formula text the writer does not take for a dynamic array.
fn not_dynamic(text: &str) -> String {
    if !text.contains("_xlfn.") {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + 8);
    let (mut quoted, mut word) = (false, false);
    for c in text.chars() {
        quoted ^= c == '"';
        if c == '(' && word && !quoted {
            out.push_str(NOT_DYNAMIC);
        } else {
            out.push(c);
        }
        word = c.is_ascii_uppercase() || c.is_ascii_digit();
    }
    out
}

/// A worksheet part without what [`not_dynamic`] put in; `None` where it
/// put nothing.
pub(crate) fn settled(xml: &str) -> Option<String> {
    xml.contains(NOT_DYNAMIC)
        .then(|| xml.replace(NOT_DYNAMIC, "("))
}

/// An array formula in a file: the range its results take, starting at
/// the formula's cell, and whether it is a dynamic array (a cell with
/// `cm` metadata) rather than one entered over a fixed range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ArrayFormula {
    pub range: CellRange,
    pub dynamic: bool,
}

/// Writes a formula cell: a formula whose array spills as a dynamic array
/// formula over the cells it takes, with their values, and one that
/// computes arrays without spilling as a one-cell dynamic array formula.
/// Returns the text of a formula written plainly, as the file has it
/// without `=` (before the writer's function prefixes), which can be part
/// of a shared formula.
pub(crate) fn write_formula(
    book: &Book,
    sheet: SheetId,
    at: CellRef,
    src: &str,
    worksheet: &mut Worksheet,
    format_of: &mut dyn FnMut(CellRef) -> XlsxFormat,
) -> Result<Option<String>, Error> {
    let fixed = book.fixed_array(sheet, at).filter(|r| r.start == at);
    let spilled = book.spill_range(sheet, at).filter(|r| r.start == at);
    // A formula with `@` only where one from before dynamic arrays has it
    // is written as it was then.
    let legacy = match fixed.or(spilled) {
        None => book.as_legacy(sheet, src),
        Some(_) => None,
    };
    // Files number the other workbooks a formula reads.
    let src = package::links::numbered(book, legacy.as_deref().unwrap_or(src));
    // Files spell out `[@Q1]` and name the table of `[Q1]`.
    let table = book.table_at(sheet, at).map(|t| t.name.as_str());
    let src = book.tables_to_file(&formula::structured_to_file(&src, table));
    let text = to_file(&src);
    // Marked dynamic when read as a legacy formula it would mean something
    // else (as Excel marks them), so it reads back as written.
    let dynamic = fixed.is_none()
        && (spilled.is_some() || legacy.is_none() && book.legacy_formula(sheet, &src).is_some());
    let mut f = if dynamic {
        Formula::new(format!("={text}"))
    } else {
        Formula::new(format!("={}", not_dynamic(&text)))
    };
    if let Some(v) = book.get(sheet, at) {
        f = f.set_result(result_text(v));
    }
    // MAX_COLS is 16 384, so every column fits in a u16.
    let (row, col) = (at.row, at.col as u16);
    let format = format_of(at);
    // A formula entered with Ctrl+Shift+Enter is written over its block,
    // without the dynamic marker, and the block's values with it.
    if let Some(area) = fixed {
        let (end_row, end_col) = (area.end.row, area.end.col as u16);
        worksheet.write_array_formula_with_format(row, col, end_row, end_col, f, &format)?;
        for r in area.start.row..=area.end.row {
            for c in area.start.col..=area.end.col {
                let cell = CellRef::new(r, c);
                if cell != at {
                    write_value(worksheet, cell, book.get(sheet, cell), &format_of(cell))?;
                }
            }
        }
        return Ok(None);
    }
    match spilled {
        Some(area) => {
            let (end_row, end_col) = (area.end.row, area.end.col as u16);
            worksheet
                .write_dynamic_array_formula_with_format(row, col, end_row, end_col, f, &format)?;
            // The writer fills the rest with zeros; the spilled values go there.
            for r in area.start.row..=area.end.row {
                for c in area.start.col..=area.end.col {
                    let cell = CellRef::new(r, c);
                    if cell != at {
                        write_value(worksheet, cell, book.get(sheet, cell), &format_of(cell))?;
                    }
                }
            }
        }
        None if dynamic => {
            worksheet.write_dynamic_formula_with_format(row, col, f, &format)?;
        }
        None => {
            worksheet.write_formula_with_format(row, col, f, &format)?;
            return Ok(Some(text));
        }
    }
    Ok(None)
}

/// Writes a formula kept from a file as it was, with the value the file
/// stored, over the range it covered when it was an array formula, dynamic
/// or fixed as it was. The cells it covered are written as the values they
/// held.
pub(crate) fn write_kept(
    kept: &KeptFormula,
    at: CellRef,
    worksheet: &mut Worksheet,
    format: &XlsxFormat,
) -> Result<(), Error> {
    // Not canonicalised: the text goes back as it came, apart from the
    // function prefixes the writer adds.
    let text = formula::spill_refs_to_file(&kept.formula);
    let text = if kept.dynamic {
        text
    } else {
        not_dynamic(&text)
    };
    let f = Formula::new(format!("={text}")).set_result(result_text(&kept.value));
    // MAX_COLS is 16 384, so every column fits in a u16.
    let (row, col) = (at.row, at.col as u16);
    match kept.array {
        Some(area) if area.start == at && kept.dynamic => {
            let (end_row, end_col) = (area.end.row, area.end.col as u16);
            worksheet
                .write_dynamic_array_formula_with_format(row, col, end_row, end_col, f, format)?;
        }
        Some(area) if area.start == at => {
            let (end_row, end_col) = (area.end.row, area.end.col as u16);
            worksheet.write_array_formula_with_format(row, col, end_row, end_col, f, format)?;
        }
        _ => {
            worksheet.write_formula_with_format(row, col, f, format)?;
        }
    }
    Ok(())
}

/// A formula's result as a file keeps it: a number with all its digits.
fn result_text(value: &CellValue) -> String {
    match value {
        CellValue::Number(n) => crate::numbers::text(*n),
        value => value.to_string(),
    }
}

/// Writes a constant value.
pub(crate) fn write_value(
    worksheet: &mut Worksheet,
    at: CellRef,
    value: Option<&CellValue>,
    format: &XlsxFormat,
) -> Result<(), Error> {
    let (row, col) = (at.row, at.col as u16);
    match value {
        Some(CellValue::Number(n)) => {
            worksheet.write_number_with_format(row, col, *n, format)?;
        }
        Some(CellValue::Bool(b)) => {
            worksheet.write_boolean_with_format(row, col, *b, format)?;
        }
        Some(CellValue::Text(s)) => {
            worksheet.write_string_with_format(row, col, s, format)?;
        }
        // Excel has no such error.
        Some(CellValue::Error(e @ CellError::Circular)) => {
            worksheet.write_string_with_format(row, col, e.as_str(), format)?;
        }
        // A cell for `package::cell_pictures` to put the value in.
        Some(CellValue::Picture(_) | CellValue::Error(_)) => {
            worksheet.write_boolean_with_format(row, col, false, format)?;
        }
        None => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_of_newer_functions_are_stripped() {
        assert_eq!(
            strip_prefixes("_xlfn.CONCAT(A1,B1)", &|_| String::new()),
            "CONCAT(A1,B1)"
        );
        assert_eq!(
            strip_prefixes("_xlfn._xlws.SORT(A1:A3)", &|_| String::new()),
            "SORT(A1:A3)"
        );
        assert_eq!(
            strip_prefixes("SUM(_xlfn._xlws.FILTER(A:A,B:B>1))", &|_| String::new()),
            "SUM(FILTER(A:A,B:B>1))"
        );
    }

    #[test]
    fn formula_text_to_and_from_files() {
        for (ours, file) in [
            ("SUM(A1#)", "SUM(_xlfn.ANCHORARRAY(A1))"),
            ("Data!B2#*2", "_xlfn.ANCHORARRAY(Data!B2)*2"),
            ("{1,2;3,4}", "({1,2;3,4})"),
            ("SUM({1,2})", "SUM({1,2})"),
            ("sort(a1:a3)", "_xlfn._xlws.SORT(A1:A3)"),
            // LAMBDA parameters, optional ones, and a function passed by
            // name, with the prefixes Excel stores them with.
            (
                "LAMBDA(x,[y],IF(ISOMITTED(y),x,x+y))(5)",
                "_xlfn.LAMBDA(_xlpm.x,_xlop.y,IF(_xlfn.ISOMITTED(_xlpm.y),_xlpm.x,_xlpm.x+_xlpm.y))(5)",
            ),
            ("MAP(A1:A3,SQRT)", "_xlfn.MAP(A1:A3,_xleta.SQRT)"),
            ("REGEXTEST(A1,\"x\")", "_xlfn.REGEXTEST(A1,\"x\")"),
            ("Apply(SQRT,16)", "Apply(_xleta.SQRT,16)"),
            ("SUM(MAP(A1:A3,AddOne))", "SUM(_xlfn.MAP(A1:A3,AddOne))"),
            (
                "LET(f,LAMBDA(x,x*2),f(4))",
                "_xlfn.LET(_xlpm.f,_xlfn.LAMBDA(_xlpm.x,_xlpm.x*2),_xlpm.f(4))",
            ),
            // Every newer function in a formula gets its prefix, not only
            // the ones the writer lacks: it leaves a prefixed formula alone.
            (
                "GROUPBY(A1:A9,B1:B9,LAMBDA(x,XLOOKUP(1,x,x)))",
                "_xlfn.GROUPBY(A1:A9,B1:B9,_xlfn.LAMBDA(_xlpm.x,_xlfn.XLOOKUP(1,_xlpm.x,_xlpm.x)))",
            ),
            (
                "PIVOTBY(A1:A9,B1:B9,C1:C9,HSTACK(SUM,PERCENTOF),,,,,,FILTER(D1:D9,D1:D9))",
                "_xlfn.PIVOTBY(A1:A9,B1:B9,C1:C9,_xlfn.HSTACK(_xleta.SUM,_xleta.PERCENTOF),,,,,,_xlfn._xlws.FILTER(D1:D9,D1:D9))",
            ),
            (
                "IF(A1=\"SORT(x)\",'XLOOKUP(1)'!A1+VAR.S(B1:B2))",
                "IF(A1=\"SORT(x)\",'XLOOKUP(1)'!A1+_xlfn.VAR.S(B1:B2))",
            ),
        ] {
            assert_eq!(to_file(ours), file);
        }
        for (file, ours) in [
            ("_xlfn._xlws.SORT(A1:A3)", "SORT(A1:A3)"),
            ("_xlfn.UNIQUE(_xlfn.ANCHORARRAY(B2))", "UNIQUE(B2#)"),
            ("SUM(_xlfn.ANCHORARRAY('My data'!B2))", "SUM('My data'!B2#)"),
            ("({1,2;3,4})", "{1,2;3,4}"),
            ("(A1)+(B1)", "(A1)+(B1)"),
            (
                "_xlfn.LAMBDA(_xlpm.x,_xlop.y,_xlpm.x+_xlpm.y)(1)",
                "LAMBDA(x,[y],x+y)(1)",
            ),
            ("SUM(_xlfn.MAP(A1:A2,_xleta.SUM))", "SUM(MAP(A1:A2,SUM))"),
            (
                "DSUM(A1:B4,\"V\",_xlnm.Criteria)+ROWS(_xlnm.Extract)",
                "DSUM(A1:B4,\"V\",Criteria)+ROWS(Extract)",
            ),
        ] {
            assert_eq!(from_file(file, &|_| "My Data".to_owned()), ours);
        }
    }
}
