//! Formulas as OpenDocument writes them (OpenFormula: `of:=SUM([.A1:.B2];
//! [$Sheet2.C3])`) in Excel's form (`SUM(A1:B2,Sheet2!C3)`).

use zcel_core::formula::quote_sheet_name;
use zcel_core::{MAX_COLS, MAX_ROWS};

/// What keeps a formula from having a form in Excel. The cell keeps the
/// value the file has for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Foreign {
    /// It reads another file.
    OtherFile,
    /// It is a what-if table's (`MULTIPLE.OPERATIONS`).
    WhatIf,
    /// It is not a formula at all.
    Broken,
}

/// The most bytes of a formula that is read: Excel's 8192 characters, each
/// of which may take four, and as much again for what OpenFormula writes
/// longer.
const MOST_FORMULA: usize = 8192 * 8;

/// The formula `text` in Excel's form, without `=`.
pub(super) fn translate(text: &str) -> Result<String, Foreign> {
    let text = text.trim();
    let text = match text.split_once(":=") {
        // Excel's own syntax, as some programs write it.
        Some(("msoxl", rest)) => return Ok(rest.to_owned()),
        Some((space, rest)) if space.bytes().all(|b| b.is_ascii_alphanumeric()) => rest,
        _ => text.strip_prefix('=').unwrap_or(text),
    };
    expression(text)
}

/// An expression, which conditions and names have without `=`.
pub(super) fn expression(text: &str) -> Result<String, Foreign> {
    // Excel's longest formula is 8192 characters. One many times as long
    // is none, and is not gone through: some of what is done here takes
    // longer the deeper functions stand in one another.
    if text.len() > MOST_FORMULA {
        return Err(Foreign::Broken);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    // Inside `{}`, where the two separators are others.
    let mut array = false;
    // How deep it stands in parentheses, and where the arguments start of
    // functions that have them in another order in Excel.
    let mut depth = 0_usize;
    let mut turned: Vec<(usize, usize)> = Vec::new();
    while let Some(c) = rest.chars().next() {
        let mut taken = c.len_utf8();
        match c {
            '"' => {
                taken = quoted(rest, '"');
                out.push_str(&rest[..taken]);
            }
            '\'' => {
                taken = quoted(rest, '\'');
                // Excel's form for a name of one sheet: `'Sheet'.$$Name`.
                if rest[taken..].starts_with(".$$") {
                    let inner = rest[1..taken - 1].replace("''", "'");
                    out.push_str(&quote_sheet_name(&sheet_name(&inner)));
                    out.push('!');
                    rest = &rest[taken + 3..];
                    continue;
                }
                // A name in quotes, which it has none of in Excel.
                let inner = rest[1..taken].strip_suffix('\'').unwrap_or(&rest[1..taken]);
                out.push_str(&inner.replace("''", "'"));
            }
            '[' => {
                let end = closing_bracket(rest).ok_or(Foreign::Broken)?;
                taken = end + 1;
                out.push_str(&reference(&rest[1..end])?);
            }
            '(' => {
                depth += 1;
                out.push(c);
                if out.ends_with("BETA.DIST(") {
                    turned.push((depth, out.len()));
                }
            }
            ')' => {
                if turned.last().is_some_and(|(at, _)| *at == depth)
                    && let Some((_, start)) = turned.pop()
                {
                    let all = out.split_off(start);
                    out.push_str(&bounds_last(&arguments(&all)));
                }
                depth = depth.saturating_sub(1);
                out.push(c);
            }
            '{' | '}' => {
                array = c == '{';
                out.push(c);
            }
            ';' => out.push(','),
            '|' if array => out.push(';'),
            '~' => out.push(','),
            '!' => out.push(' '),
            '#' => match error_at(rest) {
                Some(error) => {
                    taken = error.len();
                    out.push_str(error);
                }
                None => out.push(c),
            },
            '$' if rest.starts_with("$$") => taken = 2,
            c if c.is_alphabetic() || c == '_' => {
                taken = rest
                    .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.' | '\\' | '?')))
                    .unwrap_or(rest.len());
                let word = &rest[..taken];
                let after = rest[taken..].trim_start();
                if after.starts_with('(') {
                    out.push_str(&function(word)?);
                } else {
                    out.push_str(word);
                }
            }
            c if c.is_ascii_digit() => {
                taken = rest
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '.'))
                    .unwrap_or(rest.len());
                out.push_str(&rest[..taken]);
            }
            _ => out.push(c),
        }
        rest = &rest[taken..];
    }
    Ok(out)
}

/// The arguments of `BETADIST` as `BETA.DIST` has them: whether it sums up
/// before the bounds. Without it the function does.
fn bounds_last(all: &[&str]) -> String {
    let mut all = all.to_vec();
    let sums = if all.len() > 5 { all.remove(5) } else { "TRUE" };
    all.insert(all.len().min(3), sums);
    all.join(",")
}

/// How long the text in quotes at the start of `text` is, with them. A
/// quote in it is written twice.
pub(super) fn quoted(text: &str, quote: char) -> usize {
    let bytes = text.as_bytes();
    let mut i = 1;
    while i < bytes.len() {
        if bytes[i] == quote as u8 {
            if bytes.get(i + 1) == Some(&(quote as u8)) {
                i += 1;
            } else {
                return i + 1;
            }
        }
        i += 1;
    }
    bytes.len()
}

/// Where the bracket that `text` starts with ends, outside sheet names in
/// quotes.
fn closing_bracket(text: &str) -> Option<usize> {
    let mut i = 1;
    while i < text.len() {
        match text.as_bytes()[i] {
            b'\'' => i += quoted(&text[i..], '\''),
            b']' => return Some(i),
            _ => i += 1,
        }
    }
    None
}

fn error_at(text: &str) -> Option<&'static str> {
    [
        "#REF!", "#N/A", "#VALUE!", "#DIV/0!", "#NUM!", "#NAME?", "#NULL!",
    ]
    .into_iter()
    .find(|e| {
        text.get(..e.len())
            .is_some_and(|t| t.eq_ignore_ascii_case(e))
    })
}

/// One end of a reference: its sheet, if it names one, and its cell.
struct End {
    sheet: Option<String>,
    cell: String,
}

/// A reference as it stands in brackets, or as an attribute has it.
pub(super) fn reference(text: &str) -> Result<String, Foreign> {
    let mut ends = Vec::new();
    let mut rest = text;
    loop {
        // The next colon outside quotes.
        let mut at = 0;
        while at < rest.len() {
            match rest.as_bytes()[at] {
                b'\'' => at += quoted(&rest[at..], '\''),
                b':' => break,
                _ => at += 1,
            }
        }
        ends.push(end(&rest[..at])?);
        match rest.get(at + 1..) {
            Some(more) => rest = more,
            None => break,
        }
    }
    let gone = || Ok("#REF!".to_owned());
    let mut ends = ends.into_iter();
    let (Some(first), second, None) = (ends.next(), ends.next(), ends.next()) else {
        return Err(Foreign::Broken);
    };
    let (Some(from), true) = (
        address(&first.cell),
        first.sheet.as_deref() != Some("#REF!"),
    ) else {
        return gone();
    };
    let mut cells = from.clone();
    let mut last = None;
    if let Some(second) = second {
        let Some(to) = address(&second.cell) else {
            return gone();
        };
        last = second.sheet.filter(|s| Some(s) != first.sheet.as_ref());
        // The same cell of several sheets is written once.
        if last.is_none() || to != from {
            cells = format!("{from}:{to}");
        }
    }
    if !cells.contains(|c: char| c.is_ascii_digit()) || !cells.contains(|c: char| c.is_alphabetic())
    {
        // Whole rows and columns are always two in Excel.
        if !cells.contains(':') {
            cells = format!("{cells}:{cells}");
        }
    }
    Ok(match (first.sheet, last) {
        (Some(sheet), None) => format!("{}!{cells}", quote_sheet_name(&sheet_name(&sheet))),
        (Some(first), Some(last)) => {
            let (first, last) = (sheet_name(&first), sheet_name(&last));
            let plain = |name: &str| quote_sheet_name(name) == name;
            if plain(&first) && plain(&last) {
                format!("{first}:{last}!{cells}")
            } else {
                let both = format!("{first}:{last}").replace('\'', "''");
                format!("'{both}'!{cells}")
            }
        }
        (None, _) => cells,
    })
}

fn end(text: &str) -> Result<End, Foreign> {
    let text = text.trim();
    let name = text.strip_prefix('$').unwrap_or(text);
    if name.starts_with('\'') {
        let size = quoted(name, '\'');
        let inner = name[1..size].strip_suffix('\'').unwrap_or(&name[1..size]);
        let rest = &name[size..];
        // `'file:///...'#$Sheet1.A1` is in another file.
        if rest.starts_with('#') {
            return Err(Foreign::OtherFile);
        }
        return Ok(End {
            sheet: Some(inner.replace("''", "'")),
            cell: rest.strip_prefix('.').ok_or(Foreign::Broken)?.to_owned(),
        });
    }
    // A name without quotes may hold a dot; a cell does not.
    let Some((sheet, cell)) = text.rsplit_once('.') else {
        return Ok(End {
            sheet: None,
            cell: text.to_owned(),
        });
    };
    let sheet = sheet.strip_prefix('$').unwrap_or(sheet);
    if sheet.contains("#$") {
        return Err(Foreign::OtherFile);
    }
    Ok(End {
        sheet: (!sheet.is_empty()).then(|| sheet.to_owned()),
        cell: cell.to_owned(),
    })
}

/// A cell, row or column as Excel has it; `None` for one that is gone or
/// that no sheet has.
fn address(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut i = usize::from(bytes.first() == Some(&b'$'));
    let start = i;
    let mut col = 0_u32;
    while let Some(c) = bytes.get(i).filter(|c| c.is_ascii_alphabetic()) {
        col = col
            .checked_mul(26)?
            .checked_add(u32::from(c.to_ascii_uppercase() - b'A') + 1)?;
        i += 1;
    }
    let letters = i - start;
    if letters > 0 && col > MAX_COLS {
        return None;
    }
    if letters > 0 && bytes.get(i) == Some(&b'$') {
        i += 1;
    }
    let digits = &text[i..];
    if digits.is_empty() {
        return (letters > 0 && bytes.last() != Some(&b'$')).then(|| text.to_ascii_uppercase());
    }
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let row: u32 = digits.parse().ok()?;
    (1..=MAX_ROWS)
        .contains(&row)
        .then(|| text.to_ascii_uppercase())
}

/// A sheet's name as Excel allows it: without some signs, and no longer
/// than 31 characters.
pub(super) fn sheet_name(name: &str) -> String {
    // Only as much of it as there is room for is looked at: a file may
    // give a sheet a name of a million characters.
    let mut units = 0;
    let mut out: String = name
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= 31
        })
        .map(|c| match c {
            '[' | ']' | '*' | '?' | ':' | '/' | '\\' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    if out.starts_with('\'') {
        out.replace_range(..1, "_");
    }
    if out.ends_with('\'') {
        out.pop();
        out.push('_');
    }
    out
}

/// Functions Excel has under another name, as Excel takes them from an
/// .ods file. Those before 2010 come back as the newer ones that do the
/// same.
const NAMES: &[(&str, &str)] = &[
    ("B", "BINOM.DIST.RANGE"),
    ("BETADIST", "BETA.DIST"),
    ("BETAINV", "BETA.INV"),
    ("BINOMDIST", "BINOM.DIST"),
    ("CEILING", "CEILING.MATH"),
    ("CHISQDIST", "CHISQ.DIST"),
    ("CHISQINV", "CHISQ.INV"),
    ("CHISQTEST", "CHISQ.TEST"),
    ("CONFIDENCE", "CONFIDENCE.NORM"),
    ("COVAR", "COVARIANCE.P"),
    ("CRITBINOM", "BINOM.INV"),
    ("ERFC", "ERFC.PRECISE"),
    ("EXPONDIST", "EXPON.DIST"),
    ("FDIST", "F.DIST"),
    ("FINV", "F.INV"),
    ("FLOOR", "FLOOR.MATH"),
    ("FORMULA", "FORMULATEXT"),
    ("GAMMADIST", "GAMMA.DIST"),
    ("GAMMAINV", "GAMMA.INV"),
    ("GAMMALN", "GAMMALN.PRECISE"),
    ("HYPGEOMDIST", "HYPGEOM.DIST"),
    ("JIS", "DBCS"),
    ("LEGACY.CHIDIST", "CHISQ.DIST.RT"),
    ("LEGACY.CHIINV", "CHISQ.INV.RT"),
    ("LEGACY.CHITEST", "CHISQ.TEST"),
    ("LEGACY.FDIST", "F.DIST.RT"),
    ("LEGACY.FINV", "F.INV.RT"),
    ("LEGACY.FTEST", "FTEST"),
    ("LEGACY.NORMSDIST", "NORMSDIST"),
    ("LEGACY.NORMSINV", "NORM.S.INV"),
    ("LEGACY.TDIST", "TDIST"),
    ("LOGINV", "LOGNORM.INV"),
    ("LOGNORMDIST", "LOGNORM.DIST"),
    ("MODE", "MODE.SNGL"),
    ("NORMDIST", "NORM.DIST"),
    ("NORMINV", "NORM.INV"),
    ("ORG.LIBREOFFICE.CONVERT", "CONVERT"),
    ("ORG.LIBREOFFICE.ERROR.TYPE", "ERROR.TYPE"),
    ("ORG.OPENOFFICE.CONVERT", "CONVERT"),
    ("PERCENTILE", "PERCENTILE.INC"),
    ("PERCENTRANK", "PERCENTRANK.INC"),
    ("POISSON", "POISSON.DIST"),
    ("QUARTILE", "QUARTILE.INC"),
    ("RANK", "RANK.EQ"),
    ("SKEWP", "SKEW.P"),
    ("STDEV", "STDEV.S"),
    ("STDEVP", "STDEV.P"),
    ("TINV", "T.INV.2T"),
    ("VAR", "VAR.S"),
    ("VARP", "VAR.P"),
    ("WEIBULL", "WEIBULL.DIST"),
    ("ZTEST", "Z.TEST"),
];

fn function(name: &str) -> Result<String, Foreign> {
    let upper = name.to_ascii_uppercase();
    if upper == "MULTIPLE.OPERATIONS" {
        return Err(Foreign::WhatIf);
    }
    // Excel's own functions that OpenFormula has not, or has otherwise.
    if let Some(own) = upper.strip_prefix("COM.MICROSOFT.") {
        return Ok(own.to_owned());
    }
    Ok(
        match NAMES.binary_search_by(|(odf, _)| (*odf).cmp(upper.as_str())) {
            Ok(i) => NAMES[i].1.to_owned(),
            // The name of one the workbook has itself keeps its letters.
            Err(_) => name.to_owned(),
        },
    )
}

/// The arguments of `text`, what stands between a function's parentheses,
/// split at each `;` or `,` outside quotes, brackets and parentheses.
pub(super) fn arguments(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut i, mut depth) = (0, 0, 0_i32);
    while i < text.len() {
        match text.as_bytes()[i] {
            b'"' => {
                i += quoted(&text[i..], '"');
                continue;
            }
            b'[' => {
                i += closing_bracket(&text[i..]).map_or(1, |end| end + 1);
                continue;
            }
            b'\'' => {
                i += quoted(&text[i..], '\'');
                continue;
            }
            b'(' | b'{' => depth += 1,
            b')' | b'}' => depth -= 1,
            b';' | b',' if depth == 0 => {
                out.push(text[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    out.push(text[start..].trim());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_are_excels() {
        assert!(NAMES.is_sorted());
        for (odf, excel) in [
            ("of:=[.A1]+[.A2]*2", "A1+A2*2"),
            ("of:=SUM([.A1:.B2];[$Sheet2.C3])", "SUM(A1:B2,Sheet2!C3)"),
            ("of:=SUM( [.A1] ; [.$B$2] )", "SUM( A1 , $B$2 )"),
            ("of:=SUM([.A:.A])+SUM([.1:.2])", "SUM(A:A)+SUM(1:2)"),
            ("of:=[$'It''s two'.$B$3]", "'It''s two'!$B$3"),
            ("of:=[$'a.b]c'.A1]", "a.b_c!A1"),
            ("of:=[My.sheet.A1]", "My.sheet!A1"),
            ("of:=SUM([Sums.A1:Data_2.A1])", "SUM(Sums:Data_2!A1)"),
            (
                "of:=SUM([$Sums.A1:$'Data 2'.B2])",
                "SUM('Sums:Data 2'!A1:B2)",
            ),
            ("of:=SUM([$My.A1:$My.B2])", "SUM('My'!A1:B2)"),
            ("of:=SUM([.A1:.A5]![.A3:.A9])", "SUM(A1:A5 A3:A9)"),
            ("of:=SUM(([.A1]~[.A3]))", "SUM((A1,A3))"),
            ("of:=SUM({1;2|3;4})", "SUM({1,2;3,4})"),
            (
                "of:=MATCH(\"a;|~!b\"\"[\";{\"a|\";\"b\"};0)",
                "MATCH(\"a;|~!b\"\"[\",{\"a|\",\"b\"},0)",
            ),
            (
                "of:=ISERROR(#ref!)&#N/A&[.#REF!]",
                "ISERROR(#REF!)&#N/A&#REF!",
            ),
            ("of:=[$#REF!.A1]", "#REF!"),
            (
                "of:=[.ZZZ1]+[.A1048577]+[.A1048576]",
                "#REF!+#REF!+A1048576",
            ),
            (
                "of:=COM.MICROSOFT.XLOOKUP(1;[.A:.A];[.B:.B])",
                "XLOOKUP(1,A:A,B:B)",
            ),
            ("of:=stdev([.A1:.A3])", "STDEV.S(A1:A3)"),
            ("of:=LEGACY.TDIST(1;2;1)", "TDIST(1,2,1)"),
            ("of:=$$Rate*Rate_2*'Rate'", "Rate*Rate_2*Rate"),
            ("of:=1.5E+3+2%", "1.5E+3+2%"),
            ("oooc:=SUM([.A1:.B2];3)", "SUM(A1:B2,3)"),
            ("msoxl:=SUM(A1:B2,3)", "SUM(A1:B2,3)"),
            ("=[.A1]", "A1"),
        ] {
            assert_eq!(translate(odf).as_deref(), Ok(excel), "{odf}");
        }
        for (odf, why) in [
            ("of:=['file:///C:/a.ods'#$Sheet1.A1]", Foreign::OtherFile),
            (
                "of:=MULTIPLE.OPERATIONS([.A1];[.B1];[.C1])",
                Foreign::WhatIf,
            ),
            ("of:=[.A1", Foreign::Broken),
            ("of:=[.A1:.B2:.C3]", Foreign::Broken),
        ] {
            assert_eq!(translate(odf), Err(why), "{odf}");
        }
    }

    #[test]
    fn any_text_at_all_is_translated_or_refused() {
        let text = "of:=SUM(['é'.A1:$'b''.B2];{1|\"ü\"};#REF!;$$Nämé~[.1:.2]!'x";
        for from in 0..text.len() {
            for to in from..=text.len() {
                if let Some(piece) = text.get(from..to) {
                    let _ = translate(piece);
                    let _ = reference(piece);
                    arguments(piece);
                }
            }
        }
    }

    #[test]
    fn arguments_are_split_outside_quotes_and_brackets() {
        assert_eq!(
            arguments("1;[.A1:'a;b'.B2];\"x;y\";F(1;2)"),
            ["1", "[.A1:'a;b'.B2]", "\"x;y\"", "F(1;2)"]
        );
    }

    #[test]
    fn sheets_have_names_excel_takes() {
        assert_eq!(sheet_name("a/b:c"), "a_b_c");
        assert_eq!(sheet_name("'x'"), "_x_");
        assert_eq!(sheet_name(&"n".repeat(40)).len(), 31);
    }
}
