//! Formulas in Excel's form (`SUM(A1:B2,Sheet2!C3)`) as OpenDocument
//! writes them (`of:=SUM([.A1:.B2];[Sheet2.C3])`): the other way round
//! from `ods/formula.rs`, and in the words Excel itself writes.

use std::collections::HashSet;

use zcel_core::{MAX_COLS, MAX_ROWS};

use super::super::formula::{Foreign, arguments, quoted};

/// Functions OpenFormula has under another name, by the one Excel has now.
/// An older name with the same meaning goes the same way, and comes back
/// as the newer one, as it does through Excel.
const NAMES: &[(&str, &str)] = &[
    ("BETA.DIST", "BETADIST"),
    ("BETA.INV", "BETAINV"),
    ("BETADIST", "COM.MICROSOFT.BETADIST"),
    ("BINOM.DIST", "BINOMDIST"),
    ("BINOM.INV", "CRITBINOM"),
    ("CEILING", "COM.MICROSOFT.CEILING"),
    ("CEILING.MATH", "CEILING"),
    ("CHIDIST", "LEGACY.CHIDIST"),
    ("CHIINV", "LEGACY.CHIINV"),
    ("CHISQ.DIST", "CHISQDIST"),
    ("CHISQ.DIST.RT", "LEGACY.CHIDIST"),
    ("CHISQ.INV", "CHISQINV"),
    ("CHISQ.INV.RT", "LEGACY.CHIINV"),
    ("CHISQ.TEST", "LEGACY.CHITEST"),
    ("CHITEST", "LEGACY.CHITEST"),
    ("CONFIDENCE.NORM", "CONFIDENCE"),
    ("COVARIANCE.P", "COVAR"),
    ("DBCS", "JIS"),
    ("ERFC.PRECISE", "ERFC"),
    ("EXPON.DIST", "EXPONDIST"),
    ("F.DIST", "FDIST"),
    ("F.DIST.RT", "LEGACY.FDIST"),
    ("F.INV", "FINV"),
    ("F.INV.RT", "LEGACY.FINV"),
    ("FDIST", "LEGACY.FDIST"),
    ("FINV", "LEGACY.FINV"),
    ("FLOOR", "COM.MICROSOFT.FLOOR"),
    ("FLOOR.MATH", "FLOOR"),
    ("FORMULATEXT", "FORMULA"),
    ("GAMMA.DIST", "GAMMADIST"),
    ("GAMMA.INV", "GAMMAINV"),
    ("GAMMALN.PRECISE", "GAMMALN"),
    ("HYPGEOM.DIST", "HYPGEOMDIST"),
    ("HYPGEOMDIST", "COM.MICROSOFT.HYPGEOMDIST"),
    ("ISO.CEILING", "COM.MICROSOFT.ISO.CEILING"),
    ("LOGNORM.DIST", "LOGNORMDIST"),
    ("LOGNORM.INV", "LOGINV"),
    ("LOGNORMDIST", "COM.MICROSOFT.LOGNORMDIST"),
    ("MODE.SNGL", "MODE"),
    ("NETWORKDAYS.INTL", "COM.MICROSOFT.NETWORKDAYS.INTL"),
    ("NORM.DIST", "NORMDIST"),
    ("NORM.INV", "NORMINV"),
    ("NORM.S.INV", "LEGACY.NORMSINV"),
    ("NORMSDIST", "LEGACY.NORMSDIST"),
    ("NORMSINV", "LEGACY.NORMSINV"),
    ("PERCENTILE.INC", "PERCENTILE"),
    ("PERCENTRANK.INC", "PERCENTRANK"),
    ("POISSON.DIST", "POISSON"),
    ("QUARTILE.INC", "QUARTILE"),
    ("RANK.EQ", "RANK"),
    ("SKEW.P", "SKEWP"),
    ("STDEV.P", "STDEVP"),
    ("STDEV.S", "STDEV"),
    ("T.INV.2T", "TINV"),
    ("TDIST", "LEGACY.TDIST"),
    ("USDOLLAR", "COM.MICROSOFT.USDOLLAR"),
    ("VAR.P", "VARP"),
    ("VAR.S", "VAR"),
    ("WEIBULL.DIST", "WEIBULL"),
    ("WORKDAY.INTL", "COM.MICROSOFT.WORKDAY.INTL"),
    ("Z.TEST", "ZTEST"),
];

/// Functions since Excel 2007, which a file marks as new, that Excel writes
/// by the same name; it knows none of them with its own prefix.
const SHARED: &[&str] = &[
    "ACOT",
    "ACOTH",
    "ARABIC",
    "BASE",
    "BINOM.DIST.RANGE",
    "BITAND",
    "BITLSHIFT",
    "BITOR",
    "BITRSHIFT",
    "BITXOR",
    "COMBINA",
    "COT",
    "COTH",
    "CSC",
    "CSCH",
    "DAYS",
    "DECIMAL",
    "FORECAST.ETS",
    "FORECAST.ETS.CONFINT",
    "FORECAST.ETS.SEASONALITY",
    "FORECAST.ETS.STAT",
    "FORECAST.LINEAR",
    "GAMMA",
    "GAUSS",
    "IFNA",
    "IMCOSH",
    "IMCOT",
    "IMCSC",
    "IMCSCH",
    "IMSEC",
    "IMSECH",
    "IMSINH",
    "IMTAN",
    "ISFORMULA",
    "ISOWEEKNUM",
    "MUNIT",
    "NUMBERVALUE",
    "PDURATION",
    "PERMUTATIONA",
    "PHI",
    "RRI",
    "SEC",
    "SECH",
    "SHEET",
    "SHEETS",
    "TRIMRANGE",
    "UNICHAR",
    "UNICODE",
    "XOR",
];

/// What a comma stands between here.
#[derive(Clone, Copy, PartialEq)]
enum Inside {
    /// The arguments of a function.
    Call,
    /// Parentheses that only group, where it joins references.
    Group,
    /// An array constant.
    Array,
}

/// The formula `text`, as a file has it without `=`, as an attribute
/// `table:formula` says it.
#[cfg(test)]
fn formula(text: &str) -> Result<String, Foreign> {
    Ok(format!("of:={}", expression(text)?))
}

/// The same without the name of the language, as conditions have theirs.
pub(super) fn expression(text: &str) -> Result<String, Foreign> {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    let mut inside = Vec::new();
    // Where the arguments start of functions that have them in another
    // order, by how deep they stand.
    let mut turned: Vec<(usize, usize)> = Vec::new();
    // Whether what came last is something an operator would follow.
    let mut operand = false;
    while let Some(c) = rest.chars().next() {
        let mut taken = c.len_utf8();
        if let Some((size, reference)) = reference_at(rest)? {
            out.push_str(&reference);
            rest = &rest[size..];
            operand = true;
            continue;
        }
        match c {
            '"' => {
                taken = quoted(rest, '"');
                out.push_str(&rest[..taken]);
                operand = true;
            }
            c if c.is_whitespace() => {
                let after = rest.trim_start();
                taken = rest.len() - after.len();
                let next = after.chars().next();
                // Between two references it is an operator: what they share.
                let joins = operand
                    && inside.last() != Some(&Inside::Array)
                    && next.is_some_and(|n| {
                        n.is_alphabetic() || matches!(n, '$' | '\'' | '(' | '_' | '\\')
                    });
                out.push_str(if joins { "!" } else { &rest[..taken] });
                operand &= !joins;
            }
            '{' => {
                inside.push(Inside::Array);
                out.push(c);
                operand = false;
            }
            '(' => {
                inside.push(Inside::Group);
                out.push(c);
                operand = false;
            }
            '}' | ')' => {
                inside.pop();
                if turned
                    .last()
                    .is_some_and(|(depth, _)| *depth == inside.len())
                    && let Some((_, start)) = turned.pop()
                {
                    let all = out.split_off(start);
                    out.push_str(&bounds_first(&arguments(&all)));
                }
                out.push(c);
                operand = true;
                // The result of a call called again: Excel has no form for
                // it either and writes the value.
                if c == ')' && rest[1..].starts_with('(') {
                    return Err(Foreign::Broken);
                }
            }
            ',' => {
                out.push(match inside.last() {
                    Some(Inside::Call | Inside::Array) => ';',
                    _ => '~',
                });
                operand = false;
            }
            ';' => {
                out.push('|');
                operand = false;
            }
            '#' => {
                taken = 1 + rest[1..]
                    .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '/' | '_')))
                    .unwrap_or(rest.len() - 1);
                // The sign at its end is part of the error.
                if rest[taken..].starts_with(['!', '?']) {
                    taken += 1;
                }
                if rest[..taken].eq_ignore_ascii_case("#REF!") {
                    out.push_str("[.#REF!]");
                } else {
                    out.push_str(&rest[..taken]);
                }
                operand = true;
            }
            // A table's columns, which the caller has put cells for, or
            // another file.
            '[' => return Err(Foreign::OtherFile),
            '%' => {
                out.push(c);
                operand = true;
            }
            c if c.is_alphabetic() || matches!(c, '_' | '\\') => {
                taken = word(rest);
                let name = &rest[..taken];
                if rest[taken..].starts_with('(') {
                    taken += 1;
                    out.push_str(&function(name));
                    out.push('(');
                    if name.ends_with("BETA.DIST") {
                        turned.push((inside.len(), out.len()));
                    }
                    inside.push(Inside::Call);
                    operand = false;
                } else if rest[taken..].starts_with('[') {
                    return Err(Foreign::OtherFile);
                } else {
                    // Without the signs Excel takes a name for one of many
                    // values. A function given by its name is none.
                    let own = name.starts_with("_xlpm.")
                        || name.starts_with("_xleta.")
                        || name.eq_ignore_ascii_case("TRUE")
                        || name.eq_ignore_ascii_case("FALSE");
                    if !own {
                        out.push_str("$$");
                    }
                    out.push_str(name);
                    operand = true;
                }
            }
            c if c.is_ascii_digit() || c == '.' => {
                taken = number(rest);
                out.push_str(&rest[..taken]);
                operand = true;
            }
            c => {
                out.push(c);
                operand = false;
            }
        }
        rest = &rest[taken..];
    }
    Ok(out)
}

/// Whether the formula `text`, in OpenFormula, uses one of `names`, which
/// are in lower case.
pub(super) fn uses(text: &str, names: &HashSet<String>) -> bool {
    text.split('"').step_by(2).any(|part| {
        part.split("$$")
            .skip(1)
            .any(|rest| names.contains(&rest[..word(rest)].to_lowercase()))
    })
}

/// The arguments of `BETA.DIST` as `BETADIST` has them: the bounds, which
/// it always names, before whether it sums up.
fn bounds_first(all: &[&str]) -> String {
    let at = |i: usize, usual| all.get(i).copied().unwrap_or(usual);
    [
        at(0, ""),
        at(1, ""),
        at(2, ""),
        at(4, "0"),
        at(5, "1"),
        at(3, ""),
    ]
    .join(";")
}

fn function(name: &str) -> String {
    let own = name.strip_prefix("_xlfn.").unwrap_or(name);
    let own = own.strip_prefix("_xlws.").unwrap_or(own);
    if let Ok(i) = NAMES.binary_search_by(|(excel, _)| (*excel).cmp(own)) {
        return NAMES[i].1.to_owned();
    }
    if own.len() < name.len() && SHARED.binary_search(&own).is_err() {
        return format!("COM.MICROSOFT.{own}");
    }
    own.to_owned()
}

/// How long the name at the start of `text` is.
fn word(text: &str) -> usize {
    text.find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.' | '\\' | '?')))
        .unwrap_or(text.len())
}

/// How long the number at the start of `text` is, its power with it.
fn number(text: &str) -> usize {
    let digits = |from: usize| {
        text[from..]
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .map_or(text.len(), |n| from + n)
    };
    let end = digits(0);
    let Some(power) = text[end..].strip_prefix(['E', 'e']) else {
        return end;
    };
    let sign = usize::from(power.starts_with(['+', '-']));
    if power[sign..].starts_with(|c: char| c.is_ascii_digit()) {
        digits(end + 1 + sign)
    } else {
        end
    }
}

/// The reference `text` starts with, if it does: how long it is, and how
/// it stands in brackets.
fn reference_at(text: &str) -> Result<Option<(usize, String)>, Foreign> {
    let (first, last, start) = sheets(text)?.unwrap_or_default();
    let cells = &text[start..];
    if start > 0
        && cells
            .get(..5)
            .is_some_and(|e| e.eq_ignore_ascii_case("#REF!"))
    {
        return Ok(Some((start + 5, format!("[{first}.#REF!]"))));
    }
    let Some((mut size, from, mut to)) = area(cells) else {
        // A name of one sheet, as Excel writes it.
        let name = word(cells);
        if start == 0 {
            return Ok(None);
        }
        if last.is_some() || name == 0 || cells[name..].starts_with(['(', '[']) {
            return Err(Foreign::Broken);
        }
        let sheet = if first.starts_with('\'') {
            first
        } else {
            format!("'{first}'")
        };
        return Ok(Some((
            start + name,
            format!("{sheet}.$${}", &cells[..name]),
        )));
    };
    // A longer word that only starts like a cell is a name or a function.
    if cells[size..].starts_with(|c: char| {
        c.is_alphanumeric() || matches!(c, '_' | '.' | '\\' | '?' | '(' | '!' | '[')
    }) {
        return if start > 0 {
            Err(Foreign::Broken)
        } else {
            Ok(None)
        };
    }
    size += start;
    let end = match last {
        // One cell of several sheets is a range from sheet to sheet.
        Some(last) => format!(":{last}.{}", to.take().unwrap_or(from)),
        None => to.map(|to| format!(":.{to}")).unwrap_or_default(),
    };
    Ok(Some((size, format!("[{first}.{from}{end}]"))))
}

/// The sheet or sheets before a reference, as brackets have them, and
/// where the cells start.
type Sheets = (String, Option<String>, usize);

fn sheets(text: &str) -> Result<Option<Sheets>, Foreign> {
    let (names, end) = if text.starts_with('\'') {
        let end = quoted(text, '\'');
        let inner = text[1..end].strip_suffix('\'').ok_or(Foreign::Broken)?;
        (inner.replace("''", "'"), end)
    } else {
        let mut end = word(text);
        if end > 0 && text[end..].starts_with(':') {
            let second = word(&text[end + 1..]);
            if text[end + 1 + second..].starts_with('!') {
                end += 1 + second;
            }
        }
        (text[..end].to_owned(), end)
    };
    if end == 0 || !text[end..].starts_with('!') {
        return Ok(None);
    }
    if names.contains(['[', ']']) {
        return Err(Foreign::OtherFile);
    }
    Ok(Some(match names.split_once(':') {
        Some((first, last)) => (sheet(first), Some(sheet(last)), end + 1),
        None => (sheet(&names), None, end + 1),
    }))
}

/// A sheet's name as an address has it.
pub(super) fn sheet(name: &str) -> String {
    let plain = name.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    if plain {
        name.to_owned()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

/// Cells, whole columns or whole rows at the start of `text`: how long
/// they are and their ends.
fn area(text: &str) -> Option<(usize, &str, Option<&str>)> {
    let (first, kind) = end(text)?;
    let second = text[first..]
        .strip_prefix(':')
        .and_then(end)
        .filter(|(_, other)| *other == kind);
    match second {
        Some((second, _)) => {
            let size = first + 1 + second;
            Some((size, &text[..first], Some(&text[first + 1..size])))
        }
        None if kind == (true, true) => Some((first, &text[..first], None)),
        None => None,
    }
}

/// One end of a reference: how long it is, and whether it says a column
/// and a row.
fn end(text: &str) -> Option<(usize, (bool, bool))> {
    let bytes = text.as_bytes();
    let mut i = usize::from(bytes.first() == Some(&b'$'));
    let letters = i;
    let mut col = 0_u32;
    while let Some(c) = bytes.get(i).filter(|c| c.is_ascii_alphabetic()) {
        col = col * 26 + u32::from(c.to_ascii_uppercase() - b'A') + 1;
        i += 1;
        if i - letters > 3 {
            return None;
        }
    }
    let has_column = i > letters;
    if col > MAX_COLS {
        return None;
    }
    let mut digits = i;
    if has_column && bytes.get(i) == Some(&b'$') {
        digits += 1;
    }
    let count = bytes[digits..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if count == 0 {
        return has_column.then_some((i, (true, false)));
    }
    let row: u32 = text[digits..digits + count].parse().ok()?;
    (1..=MAX_ROWS)
        .contains(&row)
        .then_some((digits + count, (has_column, true)))
}

#[cfg(test)]
mod tests {
    use super::super::super::formula::translate;
    use super::*;

    #[test]
    fn the_names_are_in_order() {
        assert!(NAMES.is_sorted_by(|a, b| a.0 < b.0));
        assert!(SHARED.is_sorted());
    }

    /// Each in the words Excel wrote for it.
    #[test]
    fn formulas_are_what_excel_writes() {
        for (excel, odf) in [
            ("A1+$A2*2-A$3/4", "[.A1]+[.$A2]*2-[.A$3]/4"),
            ("SUM(Sheet2!A1:B2,A7)", "SUM([Sheet2.A1:.B2];[.A7])"),
            ("SUM('It''s 2'!A1:B2)", "SUM(['It''s 2'.A1:.B2])"),
            ("SUM(Sums:Data_2!A1)", "SUM([Sums.A1:Data_2.A1])"),
            ("SUM(A:A)+SUM(1:$1)", "SUM([.A:.A])+SUM([.1:.$1])"),
            ("SUM((A1:A3,A5:A6))", "SUM(([.A1:.A3]~[.A5:.A6]))"),
            ("SUM(A1:A5 A3:A9)", "SUM([.A1:.A5]![.A3:.A9])"),
            ("SUM( A1, A2 )", "SUM( [.A1]; [.A2] )"),
            ("IF(A1,,1)", "IF([.A1];;1)"),
            ("SUM({1,2;3,4})", "SUM({1;2|3;4})"),
            ("A1&\" x \"\"y,\"\" \"", "[.A1]&\" x \"\"y,\"\" \""),
            ("ISERROR(#REF!)", "ISERROR([.#REF!])"),
            ("#N/A", "#N/A"),
            ("SUM(OFFSET(A1,0,0):A5)", "SUM(OFFSET([.A1];0;0):[.A5])"),
            ("LOG10(1E+20)*1.5E-3", "LOG10(1E+20)*1.5E-3"),
            ("Codes!Own+'a b'!Own", "'Codes'.$$Own+'a b'.$$Own"),
            ("Rate*ABC1234567", "$$Rate*$$ABC1234567"),
            ("IF(TRUE,Rate)", "IF(TRUE;$$Rate)"),
            ("_xlfn.BITAND(1,3)", "BITAND(1;3)"),
            (
                "1+_xlfn.BETA.DIST(A1,MAX(1,8),10,TRUE,1,3)*2",
                "1+BETADIST([.A1];MAX(1;8);10;1;3;TRUE)*2",
            ),
            (
                "_xlfn.GROUPBY(A1:A3,B1:B3,_xleta.SUM)",
                "COM.MICROSOFT.GROUPBY([.A1:.A3];[.B1:.B3];_xleta.SUM)",
            ),
            ("CEILING(A1,2)", "COM.MICROSOFT.CEILING([.A1];2)"),
            ("_xlfn.CEILING.MATH(4.3)", "CEILING(4.3)"),
            ("_xlfn.STDEV.S(A1:A3)", "STDEV([.A1:.A3])"),
            ("_xlfn.SEQUENCE(3)", "COM.MICROSOFT.SEQUENCE(3)"),
            (
                "_xlfn._xlws.FILTER(A1:A3,B1:B3)",
                "COM.MICROSOFT.FILTER([.A1:.A3];[.B1:.B3])",
            ),
            ("_xlfn.IFNA(A1,1)", "IFNA([.A1];1)"),
            (
                "_xlfn.LET(_xlpm.x,1,_xlpm.x+1)",
                "COM.MICROSOFT.LET(_xlpm.x;1;_xlpm.x+1)",
            ),
        ] {
            assert_eq!(expression(excel).as_deref(), Ok(odf), "{excel}");
            // And read again it is what it was, but for the prefixes.
            let back = translate(&formula(excel).unwrap()).unwrap();
            assert_eq!(crate::arrays::future_prefixes(&back), excel, "{odf}");
        }
    }

    #[test]
    fn what_has_no_form_is_said() {
        for (excel, why) in [
            ("[1]Sheet1!A1", Foreign::OtherFile),
            ("'[1]My sheet'!A1*2", Foreign::OtherFile),
            ("SUM(Items[Total])", Foreign::OtherFile),
            ("_xlfn.LAMBDA(_xlpm.x,_xlpm.x+1)(2)", Foreign::Broken),
        ] {
            assert_eq!(expression(excel), Err(why), "{excel}");
        }
    }
}
