//! Help while a formula is being typed: where its references are (to
//! colour them), cycling `$` with F4, the function call the caret is in
//! (for an argument hint), the function name being typed (to complete
//! it), and the signatures those hints show.

use std::ops::Range;

use super::functions::arity;
use super::parse::{RangeText, RefText, Spanned, Token, tokenize};
use crate::CellRange;

/// A reference in formula text (without its `=`): where it sits, the
/// sheet it names (as written) and the cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefSpan {
    pub span: Range<usize>,
    pub sheet: Option<String>,
    pub range: CellRange,
}

/// The function call the caret is inside: its name and which argument
/// (from 0) the caret is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallContext {
    pub name: String,
    pub arg: usize,
}

/// Tokens of `src` as far as it tokenizes: an unfinished formula is cut
/// at its first fault.
fn tokens_lenient(src: &str) -> Vec<Spanned> {
    match tokenize(src) {
        Ok(tokens) => tokens,
        Err(e) => tokenize(&src[..e.at]).unwrap_or_default(),
    }
}

/// The references in `src`, in order, with their sheet prefixes.
pub fn reference_spans(src: &str) -> Vec<RefSpan> {
    let tokens = tokens_lenient(src);
    let mut out = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let (sheet, first_at) = match &tokens[i].0 {
            Token::Sheet(name) => (Some(name.clone()), i + 1),
            _ => (None, i),
        };
        let Some((reference, last)) = RangeText::at(&tokens, first_at) else {
            i += 1;
            continue;
        };
        out.push(RefSpan {
            span: tokens[i].1..tokens[last].2,
            sheet,
            range: reference.range(),
        });
        i = last + 1;
    }
    out
}

/// F4: cycles the `$` markers of the reference at the caret (the one the
/// caret is in or just after) through `A1`, `$A$1`, `A$1`, `$A1`. Both
/// ends of a range cycle together, from the first end's state. Returns
/// the new text and where the caret goes (after the reference), or
/// `None` when the caret is not at a reference.
pub fn toggle_absolute(src: &str, cursor: usize) -> Option<(String, usize)> {
    let tokens = tokens_lenient(src);
    let mut i = 0;
    while i < tokens.len() {
        let first_at = match &tokens[i].0 {
            Token::Sheet(_) => i + 1,
            _ => i,
        };
        let Some((reference, last)) = RangeText::at(&tokens, first_at) else {
            i += 1;
            continue;
        };
        let (start, end) = (tokens[first_at].1, tokens[last].2);
        if (start..=end).contains(&cursor) {
            let text = reference.cycled().to_string();
            let mut out = String::with_capacity(src.len() + 4);
            out.push_str(&src[..start]);
            out.push_str(&text);
            out.push_str(&src[end..]);
            return Some((out, start + text.len()));
        }
        i = last + 1;
    }
    None
}

/// The innermost function call that is still open at `cursor`, and the
/// argument the caret is in. Commas inside array constants and nested
/// calls do not count.
pub fn call_context(src: &str, cursor: usize) -> Option<CallContext> {
    let tokens = tokens_lenient(src);
    // Open calls (name, argument index); `None` names are array braces
    // and bare parentheses, whose commas belong to nobody.
    let mut stack: Vec<(Option<String>, usize)> = Vec::new();
    for (i, (token, start, _)) in tokens.iter().enumerate() {
        if *start >= cursor {
            break;
        }
        match token {
            Token::LParen => {
                let name = match i.checked_sub(1).map(|j| &tokens[j].0) {
                    Some(Token::Ident(name)) => Some(name.to_ascii_uppercase()),
                    _ => None,
                };
                stack.push((name, 0));
            }
            Token::LBrace => stack.push((None, 0)),
            Token::RParen | Token::RBrace => {
                stack.pop();
            }
            Token::Comma => {
                if let Some((Some(_), arg)) = stack.last_mut() {
                    *arg += 1;
                }
            }
            _ => {}
        }
    }
    stack
        .into_iter()
        .rev()
        .find_map(|(name, arg)| name.map(|name| CallContext { name, arg }))
}

/// The start of the function name being typed up to `cursor`, if the
/// text there is a name (not a reference) where a function may go: at
/// the start of the formula or after an operator, `(` or `,`.
pub fn name_prefix_at(src: &str, cursor: usize) -> Option<Range<usize>> {
    let before = &src[..cursor];
    let start = before
        .rfind(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.')))
        .map_or(0, |i| {
            i + before[i..].chars().next().map_or(1, char::len_utf8)
        });
    let name = &before[start..];
    if name.is_empty()
        || !name.starts_with(|c: char| c.is_alphabetic())
        || RefText::parse(name).is_some()
    {
        return None;
    }
    let preceding = before[..start].trim_end();
    let ok = preceding.is_empty()
        || preceding.ends_with([
            '(', ',', '+', '-', '*', '/', '^', '&', '=', '<', '>', '{', ';',
        ]);
    ok.then_some(start..cursor)
}

/// Every worksheet function zcel knows, in alphabetical order.
pub fn function_names() -> &'static [&'static str] {
    FUNCTION_NAMES
}

const FUNCTION_NAMES: &[&str] = &[
    "ABS",
    "ACOS",
    "ACOSH",
    "ACOT",
    "ACOTH",
    "ADDRESS",
    "AGGREGATE",
    "ANCHORARRAY",
    "AND",
    "ARABIC",
    "AREAS",
    "ARRAYTOTEXT",
    "ASIN",
    "ASINH",
    "ATAN",
    "ATAN2",
    "ATANH",
    "AVEDEV",
    "AVERAGE",
    "AVERAGEA",
    "AVERAGEIF",
    "AVERAGEIFS",
    "BASE",
    "CEILING",
    "CEILING.MATH",
    "CEILING.PRECISE",
    "CHAR",
    "CHOOSE",
    "CHOOSECOLS",
    "CHOOSEROWS",
    "CLEAN",
    "CODE",
    "COLUMN",
    "COLUMNS",
    "COMBIN",
    "COMBINA",
    "CONCAT",
    "CONCATENATE",
    "CORREL",
    "COS",
    "COSH",
    "COT",
    "COTH",
    "COUNT",
    "COUNTA",
    "COUNTBLANK",
    "COUNTIF",
    "COUNTIFS",
    "COVAR",
    "COVARIANCE.P",
    "COVARIANCE.S",
    "CSC",
    "CSCH",
    "DATE",
    "DATEDIF",
    "DATEVALUE",
    "DAY",
    "DAYS",
    "DAYS360",
    "DB",
    "DDB",
    "DECIMAL",
    "DEGREES",
    "DEVSQ",
    "DOLLAR",
    "DROP",
    "EDATE",
    "EOMONTH",
    "ERROR.TYPE",
    "EVEN",
    "EXACT",
    "EXP",
    "EXPAND",
    "FACT",
    "FALSE",
    "FILTER",
    "FIND",
    "FIXED",
    "FLOOR",
    "FLOOR.MATH",
    "FLOOR.PRECISE",
    "FORECAST",
    "FORECAST.LINEAR",
    "FORMULATEXT",
    "FREQUENCY",
    "FV",
    "GCD",
    "GEOMEAN",
    "GROWTH",
    "HARMEAN",
    "HLOOKUP",
    "HOUR",
    "HSTACK",
    "HYPERLINK",
    "IF",
    "IFERROR",
    "IFNA",
    "IFS",
    "INDEX",
    "INDIRECT",
    "INT",
    "INTERCEPT",
    "IPMT",
    "IRR",
    "ISBLANK",
    "ISERR",
    "ISERROR",
    "ISEVEN",
    "ISFORMULA",
    "ISLOGICAL",
    "ISNA",
    "ISNONTEXT",
    "ISNUMBER",
    "ISODD",
    "ISOWEEKNUM",
    "ISREF",
    "ISTEXT",
    "KURT",
    "LARGE",
    "LCM",
    "LEFT",
    "LEN",
    "LET",
    "LINEST",
    "LN",
    "LOG",
    "LOG10",
    "LOGEST",
    "LOOKUP",
    "LOWER",
    "MATCH",
    "MAX",
    "MAXA",
    "MAXIFS",
    "MDETERM",
    "MEDIAN",
    "MID",
    "MIN",
    "MINA",
    "MINIFS",
    "MINUTE",
    "MINVERSE",
    "MMULT",
    "MOD",
    "MODE",
    "MODE.MULT",
    "MODE.SNGL",
    "MONTH",
    "MROUND",
    "MUNIT",
    "N",
    "NA",
    "NETWORKDAYS",
    "NETWORKDAYS.INTL",
    "NOT",
    "NOW",
    "NPER",
    "NPV",
    "NUMBERVALUE",
    "ODD",
    "OFFSET",
    "OR",
    "PEARSON",
    "PERCENTILE",
    "PERCENTILE.EXC",
    "PERCENTILE.INC",
    "PERCENTRANK",
    "PERCENTRANK.EXC",
    "PERCENTRANK.INC",
    "PERMUT",
    "PERMUTATIONA",
    "PI",
    "PMT",
    "POWER",
    "PPMT",
    "PRODUCT",
    "PROPER",
    "PV",
    "QUARTILE",
    "QUARTILE.EXC",
    "QUARTILE.INC",
    "QUOTIENT",
    "RADIANS",
    "RAND",
    "RANDARRAY",
    "RANDBETWEEN",
    "RANK",
    "RANK.AVG",
    "RANK.EQ",
    "RATE",
    "REPLACE",
    "REPT",
    "RIGHT",
    "ROMAN",
    "ROUND",
    "ROUNDDOWN",
    "ROUNDUP",
    "ROW",
    "ROWS",
    "RSQ",
    "SEARCH",
    "SEC",
    "SECH",
    "SECOND",
    "SEQUENCE",
    "SERIESSUM",
    "SHEET",
    "SHEETS",
    "SIGN",
    "SIN",
    "SINGLE",
    "SINH",
    "SKEW",
    "SKEW.P",
    "SLN",
    "SLOPE",
    "SMALL",
    "SORT",
    "SORTBY",
    "SQRT",
    "SQRTPI",
    "STDEV",
    "STDEV.P",
    "STDEV.S",
    "STDEVA",
    "STDEVP",
    "STDEVPA",
    "STEYX",
    "SUBSTITUTE",
    "SUBTOTAL",
    "SUM",
    "SUMIF",
    "SUMIFS",
    "SUMPRODUCT",
    "SUMSQ",
    "SUMX2MY2",
    "SUMX2PY2",
    "SUMXMY2",
    "SWITCH",
    "T",
    "TAKE",
    "TAN",
    "TANH",
    "TEXT",
    "TEXTAFTER",
    "TEXTBEFORE",
    "TEXTJOIN",
    "TEXTSPLIT",
    "TIME",
    "TIMEVALUE",
    "TOCOL",
    "TODAY",
    "TOROW",
    "TRANSPOSE",
    "TREND",
    "TRIM",
    "TRIMMEAN",
    "TRIMRANGE",
    "TRUE",
    "TRUNC",
    "TYPE",
    "UNICHAR",
    "UNICODE",
    "UNIQUE",
    "UPPER",
    "VALUE",
    "VALUETOTEXT",
    "VAR",
    "VAR.P",
    "VAR.S",
    "VARA",
    "VARP",
    "VARPA",
    "VLOOKUP",
    "VSTACK",
    "WEEKDAY",
    "WEEKNUM",
    "WORKDAY",
    "WORKDAY.INTL",
    "WRAPCOLS",
    "WRAPROWS",
    "XIRR",
    "XLOOKUP",
    "XMATCH",
    "XNPV",
    "XOR",
    "YEAR",
    "YEARFRAC",
];

/// The arguments of a known function as a hint shows them, optional ones
/// in brackets: `number1, [number2], …`. Functions without a hand-written
/// signature get one from their argument count.
pub fn signature(name: &str) -> Option<Vec<String>> {
    let upper = name.to_ascii_uppercase();
    let written = match upper.as_str() {
        "SUM" | "AVERAGE" | "MIN" | "MAX" | "PRODUCT" | "COUNT" | "COUNTA" | "MEDIAN" | "STDEV"
        | "STDEV.S" | "STDEV.P" | "STDEVP" | "VAR" | "VAR.S" | "VAR.P" | "VARP" | "SUMSQ"
        | "AVERAGEA" | "MAXA" | "MINA" | "GCD" | "LCM" | "MODE" | "MODE.SNGL" => {
            "number1, [number2], …"
        }
        "AND" | "OR" | "XOR" => "logical1, [logical2], …",
        "CONCAT" | "CONCATENATE" => "text1, [text2], …",
        "SUMPRODUCT" => "array1, [array2], …",
        "IF" => "logical_test, [value_if_true], [value_if_false]",
        "IFS" => "logical_test1, value_if_true1, …",
        "IFERROR" => "value, value_if_error",
        "IFNA" => "value, value_if_na",
        "SWITCH" => "expression, value1, result1, [default_or_value2], …",
        "CHOOSE" => "index_num, value1, [value2], …",
        "VLOOKUP" => "lookup_value, table_array, col_index_num, [range_lookup]",
        "HLOOKUP" => "lookup_value, table_array, row_index_num, [range_lookup]",
        "XLOOKUP" => {
            "lookup_value, lookup_array, return_array, [if_not_found], [match_mode], [search_mode]"
        }
        "LOOKUP" => "lookup_value, lookup_vector, [result_vector]",
        "INDEX" => "array, row_num, [column_num], [area_num]",
        "AREAS" => "reference",
        "MATCH" => "lookup_value, lookup_array, [match_type]",
        "OFFSET" => "reference, rows, cols, [height], [width]",
        "INDIRECT" => "ref_text, [a1]",
        "ADDRESS" => "row_num, column_num, [abs_num], [a1], [sheet_text]",
        "ROW" | "COLUMN" => "[reference]",
        "ROWS" | "COLUMNS" => "array",
        "SUMIF" => "range, criteria, [sum_range]",
        "AVERAGEIF" => "range, criteria, [average_range]",
        "COUNTIF" => "range, criteria",
        "SUMIFS" => "sum_range, criteria_range1, criteria1, …",
        "AVERAGEIFS" => "average_range, criteria_range1, criteria1, …",
        "MAXIFS" => "max_range, criteria_range1, criteria1, …",
        "MINIFS" => "min_range, criteria_range1, criteria1, …",
        "COUNTIFS" => "criteria_range1, criteria1, …",
        "COUNTBLANK" => "range",
        "ROUND" | "ROUNDUP" | "ROUNDDOWN" => "number, num_digits",
        "TRUNC" => "number, [num_digits]",
        "INT" | "ABS" | "SQRT" | "SIGN" | "EVEN" | "ODD" | "EXP" | "LN" | "LOG10" | "FACT"
        | "SIN" | "COS" | "TAN" | "ASIN" | "ACOS" | "ATAN" | "SINH" | "COSH" | "TANH" | "ASINH"
        | "ACOSH" | "ATANH" | "ACOT" | "COT" | "CSC" | "SEC" | "ACOTH" | "COTH" | "CSCH"
        | "SECH" | "SQRTPI" => "number",
        "DEGREES" => "angle",
        "RADIANS" => "angle",
        "ATAN2" => "x_num, y_num",
        "TEXTBEFORE" | "TEXTAFTER" => {
            "text, delimiter, [instance_num], [match_mode], [match_end], [if_not_found]"
        }
        "XMATCH" => "lookup_value, lookup_array, [match_mode], [search_mode]",
        "VALUETOTEXT" => "value, [format]",
        "ARRAYTOTEXT" => "array, [format]",
        "FORMULATEXT" => "reference",
        "SHEET" => "[value]",
        "SHEETS" => "[reference]",
        "ISNONTEXT" => "value",
        "DAYS360" => "start_date, end_date, [method]",
        "NETWORKDAYS.INTL" => "start_date, end_date, [weekend], [holidays]",
        "WORKDAY.INTL" => "start_date, days, [weekend], [holidays]",
        "GEOMEAN" | "HARMEAN" | "AVEDEV" | "DEVSQ" | "KURT" | "SKEW" | "SKEW.P" | "STDEVA"
        | "STDEVPA" | "VARA" | "VARPA" | "MODE.MULT" => "number1, [number2], …",
        "TRIMMEAN" => "array, percent",
        "PERCENTRANK" | "PERCENTRANK.INC" | "PERCENTRANK.EXC" => "array, x, [significance]",
        "FREQUENCY" => "data_array, bins_array",
        "TEXTSPLIT" => {
            "text, col_delimiter, [row_delimiter], [ignore_empty], [match_mode], [pad_with]"
        }
        "VSTACK" | "HSTACK" => "array1, [array2], …",
        "TAKE" | "DROP" => "array, rows, [columns]",
        "CHOOSEROWS" => "array, row_num1, [row_num2], …",
        "CHOOSECOLS" => "array, col_num1, [col_num2], …",
        "EXPAND" => "array, rows, [columns], [pad_with]",
        "TOCOL" | "TOROW" => "array, [ignore], [scan_by_column]",
        "WRAPROWS" | "WRAPCOLS" => "vector, wrap_count, [pad_with]",
        "TRIMRANGE" => "range, [row_trim_mode], [col_trim_mode]",
        "LET" => "name1, name_value1, [name2, name_value2], …, calculation",
        "SUBTOTAL" => "function_num, ref1, [ref2], …",
        "AGGREGATE" => "function_num, options, ref1, [ref2], …",
        "MMULT" => "array1, array2",
        "MDETERM" | "MINVERSE" => "array",
        "MUNIT" => "dimension",
        "COMBIN" | "COMBINA" | "PERMUT" | "PERMUTATIONA" => "number, number_chosen",
        "ROMAN" => "number, [form]",
        "ARABIC" => "text",
        "BASE" => "number, radix, [min_length]",
        "DECIMAL" => "text, radix",
        "SUMX2MY2" | "SUMX2PY2" | "SUMXMY2" => "array_x, array_y",
        "SERIESSUM" => "x, n, m, coefficients",
        "CORREL" | "PEARSON" | "COVARIANCE.S" | "COVARIANCE.P" | "COVAR" => "array1, array2",
        "RSQ" | "SLOPE" | "INTERCEPT" | "STEYX" => "known_ys, known_xs",
        "FORECAST" | "FORECAST.LINEAR" => "x, known_ys, known_xs",
        "TREND" | "GROWTH" => "known_ys, [known_xs], [new_xs], [const]",
        "LINEST" | "LOGEST" => "known_ys, [known_xs], [const], [stats]",
        "LOG" => "number, [base]",
        "MOD" => "number, divisor",
        "POWER" => "number, power",
        "QUOTIENT" => "numerator, denominator",
        "MROUND" => "number, multiple",
        "CEILING" | "FLOOR" => "number, significance",
        "CEILING.MATH" | "FLOOR.MATH" => "number, [significance], [mode]",
        "CEILING.PRECISE" | "FLOOR.PRECISE" => "number, [significance]",
        "RANDBETWEEN" => "bottom, top",
        "RANDARRAY" => "[rows], [columns], [min], [max], [whole_number]",
        "LARGE" | "SMALL" => "array, k",
        "RANK" | "RANK.EQ" | "RANK.AVG" => "number, ref, [order]",
        "PERCENTILE" | "PERCENTILE.INC" | "PERCENTILE.EXC" => "array, k",
        "QUARTILE" | "QUARTILE.INC" | "QUARTILE.EXC" => "array, quart",
        "LEFT" | "RIGHT" => "text, [num_chars]",
        "MID" => "text, start_num, num_chars",
        "LEN" | "UPPER" | "LOWER" | "TRIM" | "PROPER" | "CLEAN" | "VALUE" | "CODE" | "UNICODE"
        | "T" | "DATEVALUE" | "TIMEVALUE" => "text",
        "TEXT" => "value, format_text",
        "TEXTJOIN" => "delimiter, ignore_empty, text1, [text2], …",
        "FIND" | "SEARCH" => "find_text, within_text, [start_num]",
        "SUBSTITUTE" => "text, old_text, new_text, [instance_num]",
        "REPLACE" => "old_text, start_num, num_chars, new_text",
        "REPT" => "text, number_times",
        "EXACT" => "text1, text2",
        "CHAR" | "UNICHAR" => "number",
        "DOLLAR" => "number, [decimals]",
        "FIXED" => "number, [decimals], [no_commas]",
        "NUMBERVALUE" => "text, [decimal_separator], [group_separator]",
        "DATE" => "year, month, day",
        "TIME" => "hour, minute, second",
        "DATEDIF" => "start_date, end_date, unit",
        "DAYS" => "end_date, start_date",
        "EDATE" | "EOMONTH" => "start_date, months",
        "NETWORKDAYS" => "start_date, end_date, [holidays]",
        "WORKDAY" => "start_date, days, [holidays]",
        "YEARFRAC" => "start_date, end_date, [basis]",
        "WEEKDAY" | "WEEKNUM" => "serial_number, [return_type]",
        "YEAR" | "MONTH" | "DAY" | "HOUR" | "MINUTE" | "SECOND" | "ISOWEEKNUM" => "serial_number",
        "PMT" => "rate, nper, pv, [fv], [type]",
        "PV" => "rate, nper, pmt, [fv], [type]",
        "FV" => "rate, nper, pmt, [pv], [type]",
        "NPER" => "rate, pmt, pv, [fv], [type]",
        "RATE" => "nper, pmt, pv, [fv], [type], [guess]",
        "IPMT" | "PPMT" => "rate, per, nper, pv, [fv], [type]",
        "NPV" => "rate, value1, [value2], …",
        "XNPV" => "rate, values, dates",
        "IRR" => "values, [guess]",
        "XIRR" => "values, dates, [guess]",
        "SLN" => "cost, salvage, life",
        "DB" => "cost, salvage, life, period, [month]",
        "DDB" => "cost, salvage, life, period, [factor]",
        "FILTER" => "array, include, [if_empty]",
        "SORT" => "array, [sort_index], [sort_order], [by_col]",
        "SORTBY" => "array, by_array1, [sort_order1], …",
        "UNIQUE" => "array, [by_col], [exactly_once]",
        "SEQUENCE" => "rows, [columns], [start], [step]",
        "TRANSPOSE" => "array",
        "HYPERLINK" => "link_location, [friendly_name]",
        "NOT" => "logical",
        "N" | "TYPE" | "ISBLANK" | "ISNUMBER" | "ISTEXT" | "ISERROR" | "ISNA" | "ISERR"
        | "ISLOGICAL" | "ISREF" | "ISFORMULA" | "ISEVEN" | "ISODD" | "ERROR.TYPE" => "value",
        _ => "",
    };
    if !written.is_empty() {
        return Some(written.split(", ").map(str::to_owned).collect());
    }
    let (min, max) = arity(&upper)?;
    let mut args: Vec<String> = (1..=min).map(|i| format!("value{i}")).collect();
    match max {
        Some(max) => args.extend((min + 1..=max).map(|i| format!("[value{i}]"))),
        None => args.push("…".to_owned()),
    }
    Some(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(a.parse().unwrap(), b.parse().unwrap())
    }

    #[test]
    fn references_are_found_with_sheets_and_ranges() {
        let spans = reference_spans("SUM(A1:B2, Sheet2!C3)+'My Sheet'!$D$4*E5");
        assert_eq!(spans.len(), 4);
        assert_eq!((spans[0].span.clone(), spans[0].range), (4..9, r("A1:B2")));
        assert_eq!(spans[0].sheet, None);
        assert_eq!(spans[1].sheet.as_deref(), Some("Sheet2"));
        assert_eq!(spans[1].span, 11..20);
        assert_eq!(spans[2].sheet.as_deref(), Some("My Sheet"));
        assert_eq!(spans[2].range, r("D4"));
        assert_eq!(spans[3].range, r("E5"));
        // Unfinished text is read as far as it goes.
        let spans = reference_spans("A1+\"oops");
        assert_eq!(spans.len(), 1);
        assert!(reference_spans("SUM(1,2)").is_empty());
    }

    #[test]
    fn f4_cycles_dollars_on_the_reference_at_the_caret() {
        let (t, c) = toggle_absolute("A1+B2", 5).unwrap();
        assert_eq!((t.as_str(), c), ("A1+$B$2", 7));
        let (t, c) = toggle_absolute(&t, c).unwrap();
        assert_eq!(t, "A1+B$2");
        let (t, c) = toggle_absolute(&t, c).unwrap();
        assert_eq!(t, "A1+$B2");
        let (t, _) = toggle_absolute(&t, c).unwrap();
        assert_eq!(t, "A1+B2");
        let (t, c) = toggle_absolute("SUM(A1:B2)", 6).unwrap();
        assert_eq!((t.as_str(), c), ("SUM($A$1:$B$2)", 13));
        assert_eq!(toggle_absolute("SUM(1)", 5), None);
        assert_eq!(toggle_absolute("Sheet2!A1", 9).unwrap().0, "Sheet2!$A$1");
        let (t, c) = toggle_absolute("SUM(A:A)", 6).unwrap();
        assert_eq!((t.as_str(), c), ("SUM($A:$A)", 9));
        assert_eq!(toggle_absolute(&t, c).unwrap().0, "SUM(A:A)");
        assert_eq!(toggle_absolute("SUM(2:2)", 6).unwrap().0, "SUM($2:$2)");
        let spans = reference_spans("SUM(A:B)+SUM(Data!3:3)");
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].range, CellRange::columns(0, 1));
        assert_eq!(spans[1].range, CellRange::rows_span(2, 2));
        assert_eq!(spans[1].sheet.as_deref(), Some("Data"));
    }

    #[test]
    fn the_call_at_the_caret_and_its_argument() {
        let src = "IF(SUM(A1,{1,2}),ROUND(2.5,0),3)";
        let at = |needle: &str| src.find(needle).unwrap() + needle.len();
        assert_eq!(
            call_context(src, at("SUM(A1,{1,")),
            Some(CallContext {
                name: "SUM".into(),
                arg: 1
            })
        );
        assert_eq!(
            call_context(src, at("ROUND(2.5,")),
            Some(CallContext {
                name: "ROUND".into(),
                arg: 1
            })
        );
        assert_eq!(call_context(src, at("ROUND(2.5,0),")).unwrap().arg, 2);
        assert_eq!(call_context("(1+2)*3", 3), None);
        assert_eq!(call_context("SUM(1)+2", 8), None);
        assert_eq!(call_context("su", 2), None);
    }

    #[test]
    fn the_name_being_typed() {
        assert_eq!(name_prefix_at("su", 2), Some(0..2));
        assert_eq!(name_prefix_at("1+Ro", 4), Some(2..4));
        assert_eq!(name_prefix_at("SUM(co", 6), Some(4..6));
        assert_eq!(name_prefix_at("A1", 2), None);
        assert_eq!(name_prefix_at("SUM(A1)", 7), None);
        assert_eq!(name_prefix_at("SUM(A1) x", 9), None);
        assert_eq!(name_prefix_at("", 0), None);
    }

    #[test]
    fn every_listed_function_has_an_arity_and_a_signature() {
        let names = function_names();
        assert!(names.windows(2).all(|w| w[0] < w[1]), "sorted and unique");
        for name in names {
            assert!(arity(name).is_some(), "{name}");
            assert!(signature(name).is_some(), "{name}");
        }
        assert_eq!(signature("vlookup").unwrap().len(), 4);
        assert_eq!(
            signature("DATEDIF").unwrap(),
            ["start_date", "end_date", "unit"]
        );
        assert_eq!(signature("nothing"), None);
    }
}
