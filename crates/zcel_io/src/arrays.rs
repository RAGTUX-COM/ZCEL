//! Formula text and dynamic arrays in xlsx.
//!
//! Files store newer functions with prefixes (`_xlfn.XLOOKUP`,
//! `_xlfn._xlws.SORT`) and spill references as `_xlfn.ANCHORARRAY(A1)`. A
//! formula whose array spills is an array formula (`<f t="array"
//! ref="A1:A3">`) marked as dynamic through the cell metadata (`cm`), and
//! the cells it spills into hold only cached values, which loading skips
//! so the formula can spill there again.

use rust_xlsxwriter::{Format as XlsxFormat, Formula, Worksheet};
use zcel_core::{Book, CellRange, CellRef, CellValue, KeptFormula, SheetId, formula};

use crate::Error;

/// Formula text without the `_xlfn.` and `_xlfn._xlws.` prefixes files put
/// before functions newer than Excel 2007.
pub(crate) fn strip_prefixes(text: &str) -> String {
    let text = text
        .replace("_xlfn._xlws.", "")
        .replace("_xlfn.", "")
        .replace("_xlpm.", "")
        .replace("_xleta.", "");
    formula::optional_params_from_file(&text)
}

/// Functions newer than the writer's own list of ones to prefix, which
/// Excel does not recognise without `_xlfn.` in the file.
const WRITER_LACKS: &[&str] = &["REGEXTEST", "REGEXEXTRACT", "REGEXREPLACE"];

/// Formula text with `_xlfn.` before the calls of the functions in
/// [`WRITER_LACKS`].
fn future_prefixes(src: &str) -> String {
    let mut out = src.to_owned();
    for name in WRITER_LACKS {
        let call = format!("{name}(");
        let mut from = 0;
        while let Some(i) = out[from..].find(&call) {
            let at = from + i;
            let starts_word = at == 0
                || !out[..at]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.');
            if starts_word {
                out.insert_str(at, "_xlfn.");
                from = at + "_xlfn.".len() + call.len();
            } else {
                from = at + call.len();
            }
        }
    }
    out
}

/// Formula text as zcel writes it, from the text in a file.
pub(crate) fn from_file(text: &str) -> String {
    // Most formulas have none of what is translated, and each translation
    // tokenizes the whole text, so they are only made where the text
    // holds what they look for.
    let mut src = if text.contains("_xl") {
        strip_prefixes(text)
    } else {
        text.to_owned()
    };
    if contains_word(&src, "ANCHORARRAY") {
        src = formula::spill_refs_from_file(&src);
    }
    if contains_word(&src, "SINGLE") {
        src = formula::implicit_from_file(&src);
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
pub(crate) fn write_formula(
    book: &Book,
    sheet: SheetId,
    at: CellRef,
    src: &str,
    worksheet: &mut Worksheet,
    format_of: &mut dyn FnMut(CellRef) -> XlsxFormat,
) -> Result<(), Error> {
    // Files number the other workbooks a formula reads.
    let books = book.external_books();
    let src = formula::map_external_books(src, &|name| {
        books
            .iter()
            .position(|b| b.name.eq_ignore_ascii_case(name))
            .map(|i| (i + 1).to_string())
    });
    // Files spell out `[@Q1]` and name the table of `[Q1]`.
    let table = book.table_at(sheet, at).map(|t| t.name.as_str());
    let src = formula::structured_to_file(&src, table);
    let mut f = Formula::new(format!("={}", to_file(&src)));
    if let Some(v) = book.get(sheet, at) {
        f = f.set_result(v.to_string());
    }
    // MAX_COLS is 16 384, so every column fits in a u16.
    let (row, col) = (at.row, at.col as u16);
    let format = format_of(at);
    // A formula entered with Ctrl+Shift+Enter is written over its block,
    // without the dynamic marker, and the block's values with it.
    if let Some(area) = book.fixed_array(sheet, at).filter(|r| r.start == at) {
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
        return Ok(());
    }
    match book.spill_range(sheet, at).filter(|r| r.start == at) {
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
        // Marked dynamic when it computed arrays, and when read as a legacy
        // formula it would mean something else (as Excel marks them), so
        // it reads back as written.
        None if book.is_array_formula(sheet, at) || book.legacy_formula(sheet, &src).is_some() => {
            worksheet.write_dynamic_formula_with_format(row, col, f, &format)?;
        }
        None => {
            worksheet.write_formula_with_format(row, col, f, &format)?;
        }
    }
    Ok(())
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
    let f = Formula::new(format!("={text}")).set_result(kept.value.to_string());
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
        // Error constants are rare; keep them readable as text.
        Some(CellValue::Error(e)) => {
            worksheet.write_string_with_format(row, col, e.to_string(), format)?;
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
        assert_eq!(strip_prefixes("_xlfn.CONCAT(A1,B1)"), "CONCAT(A1,B1)");
        assert_eq!(strip_prefixes("_xlfn._xlws.SORT(A1:A3)"), "SORT(A1:A3)");
        assert_eq!(
            strip_prefixes("SUM(_xlfn._xlws.FILTER(A:A,B:B>1))"),
            "SUM(FILTER(A:A,B:B>1))"
        );
    }

    #[test]
    fn formula_text_to_and_from_files() {
        for (ours, file) in [
            ("SUM(A1#)", "SUM(ANCHORARRAY(A1))"),
            ("Data!B2#*2", "ANCHORARRAY(Data!B2)*2"),
            ("{1,2;3,4}", "({1,2;3,4})"),
            ("SUM({1,2})", "SUM({1,2})"),
            ("sort(a1:a3)", "SORT(A1:A3)"),
            // LAMBDA parameters, optional ones, and a function passed by
            // name, with the prefixes Excel stores them with.
            (
                "LAMBDA(x,[y],IF(ISOMITTED(y),x,x+y))(5)",
                "LAMBDA(_xlpm.x,_xlop.y,IF(ISOMITTED(_xlpm.y),_xlpm.x,_xlpm.x+_xlpm.y))(5)",
            ),
            ("MAP(A1:A3,SQRT)", "MAP(A1:A3,_xleta.SQRT)"),
            ("REGEXTEST(A1,\"x\")", "_xlfn.REGEXTEST(A1,\"x\")"),
            ("Apply(SQRT,16)", "Apply(_xleta.SQRT,16)"),
            ("SUM(MAP(A1:A3,AddOne))", "SUM(MAP(A1:A3,AddOne))"),
            (
                "LET(f,LAMBDA(x,x*2),f(4))",
                "LET(_xlpm.f,LAMBDA(_xlpm.x,_xlpm.x*2),_xlpm.f(4))",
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
        ] {
            assert_eq!(from_file(file), ours);
        }
    }
}
