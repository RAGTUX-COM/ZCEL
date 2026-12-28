//! Tokenizer and recursive-descent parser for formula text (after the `=`).
//!
//! Precedence, loosest first, follows common spreadsheet rules:
//! comparison, `&`, `+ -`, `* /`, `^` (left-associative), postfix `%`,
//! prefix `- +`, then `:` ranges and primaries. Prefix minus binding tighter
//! than `^` means `-2^2` is `4`.

use std::fmt;
use std::ops::Range;

use super::external::split_prefix;
use super::{BinaryOp, Expr, StructuredRef, UnaryOp, functions};
use crate::address::parse_column_name;
use crate::value::parse_number;
use crate::{
    CellError, CellRange, CellRef, LineEdit, LinesMap, MAX_COLS, MAX_ROWS, SheetId, column_name,
};

/// Why a formula could not be parsed. `at` is a byte offset into the formula
/// text after the leading `=`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormulaError {
    pub message: String,
    pub at: usize,
}

impl fmt::Display for FormulaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for FormulaError {}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Token {
    Number(f64),
    Text(String),
    Ident(String),
    /// A parameter of LET or LAMBDA at an end of a range, where its letters
    /// would read as a column's: `x` and `y` of `LET(x,A1,y,B9,SUM(x:y))`.
    Param(String),
    /// A sheet prefix, `Sheet2!` or `'My Sheet'!`, without the `!`.
    Sheet(String),
    Error(CellError),
    Op(&'static str),
    LParen,
    RParen,
    Comma,
    Colon,
    /// `{` and `}` around an array constant, and `;` between its rows.
    LBrace,
    RBrace,
    Semicolon,
    /// The spill operator, `#` straight after a cell reference as in `A1#`.
    Hash,
    /// The implicit intersection operator, `@` before a reference.
    At,
    /// Text in brackets: a structured reference's part (`Q1`, `@Q1`,
    /// `[#Totals],[Q1]`) after a table name, or an optional LAMBDA
    /// parameter `[y]`. Nested brackets are kept inside.
    Bracket(String),
}

impl Token {
    fn describe(&self) -> String {
        match self {
            Self::Number(n) => format!("number {n}"),
            Self::Text(_) => "text".to_owned(),
            Self::Ident(s) | Self::Param(s) => format!("\"{s}\""),
            Self::Sheet(s) => format!("sheet \"{s}\""),
            Self::Error(e) => e.to_string(),
            Self::Op(op) => format!("\"{op}\""),
            Self::LParen => "\"(\"".to_owned(),
            Self::RParen => "\")\"".to_owned(),
            Self::Comma => "\",\"".to_owned(),
            Self::Colon => "\":\"".to_owned(),
            Self::LBrace => "\"{\"".to_owned(),
            Self::RBrace => "\"}\"".to_owned(),
            Self::Semicolon => "\";\"".to_owned(),
            Self::Hash => "\"#\"".to_owned(),
            Self::At => "\"@\"".to_owned(),
            Self::Bracket(_) => "\"[\"".to_owned(),
        }
    }
}

/// An error at `at` with `message`, for checks made after parsing.
pub fn formula_error(message: impl Into<String>, at: usize) -> FormulaError {
    FormulaError {
        message: message.into(),
        at,
    }
}

fn err<T>(message: impl Into<String>, at: usize) -> Result<T, FormulaError> {
    Err(FormulaError {
        message: message.into(),
        at,
    })
}

/// A token with its byte span in the source.
pub(super) type Spanned = (Token, usize, usize);

pub(super) fn tokenize(src: &str) -> Result<Vec<Spanned>, FormulaError> {
    const OPS: [&str; 13] = [
        "<=", ">=", "<>", "+", "-", "*", "/", "^", "&", "=", "<", ">", "%",
    ];
    let bytes = src.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = src[i..].chars().next().expect("in bounds");
        let start = i;
        if c.is_whitespace() {
            i += c.len_utf8();
            continue;
        }
        let token = match c {
            '(' => Token::LParen,
            ')' => Token::RParen,
            ',' => Token::Comma,
            ':' => Token::Colon,
            '{' => Token::LBrace,
            '}' => Token::RBrace,
            ';' => Token::Semicolon,
            '@' => Token::At,
            '[' => {
                // The bracket group, nested brackets and `'` escapes included.
                let mut depth = 0i32;
                let mut end = None;
                let mut escaped = false;
                for (k, ch) in src[i..].char_indices() {
                    let j = i + k + ch.len_utf8();
                    if escaped {
                        escaped = false;
                        continue;
                    }
                    match ch {
                        '\'' => escaped = true,
                        '[' => depth += 1,
                        ']' => {
                            depth -= 1;
                            if depth == 0 {
                                end = Some(j);
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                let Some(end) = end else {
                    return err("Missing closing bracket", start);
                };
                // `[1]Sheet1!A1`: another workbook's sheet.
                let after = &src[end..];
                let ident_len = after
                    .find(|ch: char| !(ch.is_alphanumeric() || matches!(ch, '_' | '.')))
                    .unwrap_or(after.len());
                // Files write a name of that workbook `[1]!Rate`.
                if after[ident_len..].starts_with('!') {
                    i = end + ident_len + 1;
                    tokens.push((
                        Token::Sheet(src[start..end + ident_len].to_owned()),
                        start,
                        i,
                    ));
                    continue;
                }
                i = end;
                tokens.push((Token::Bracket(src[start + 1..end - 1].to_owned()), start, i));
                continue;
            }
            // `#` right after a reference, and not starting an error value.
            '#' if matches!(tokens.last(), Some((Token::Ident(_), _, end)) if *end == i)
                && !CellError::ALL
                    .into_iter()
                    .any(|e| src[i..].to_ascii_uppercase().starts_with(e.as_str())) =>
            {
                Token::Hash
            }
            '"' => {
                let mut text = String::new();
                i += 1;
                loop {
                    let Some(ch) = src[i..].chars().next() else {
                        return err("Missing closing quote", start);
                    };
                    i += ch.len_utf8();
                    if ch == '"' {
                        // A doubled quote is an escaped quote.
                        if src[i..].starts_with('"') {
                            i += 1;
                        } else {
                            break;
                        }
                    }
                    text.push(ch);
                }
                tokens.push((Token::Text(text), start, i));
                continue;
            }
            '#' => {
                let rest = &src[i..];
                let Some(e) = CellError::ALL
                    .into_iter()
                    .find(|e| rest.to_ascii_uppercase().starts_with(e.as_str()))
                else {
                    return err("Unknown error value", start);
                };
                i += e.as_str().len();
                tokens.push((Token::Error(e), start, i));
                continue;
            }
            c if c.is_ascii_digit() || c == '.' => {
                let mut end = i;
                let mut seen_exp = false;
                while end < bytes.len() {
                    let b = bytes[end];
                    let sign_after_exp = matches!(b, b'+' | b'-')
                        && seen_exp
                        && matches!(bytes[end - 1], b'e' | b'E');
                    if b.is_ascii_digit() || b == b'.' || sign_after_exp {
                        end += 1;
                    } else if matches!(b, b'e' | b'E') && !seen_exp {
                        seen_exp = true;
                        end += 1;
                    } else {
                        break;
                    }
                }
                let Some(n) = parse_number(&src[i..end]) else {
                    return err(format!("Invalid number \"{}\"", &src[i..end]), start);
                };
                i = end;
                tokens.push((Token::Number(n), start, i));
                continue;
            }
            '\'' => {
                // A quoted sheet name; a doubled quote is an escaped quote.
                let mut name = String::new();
                i += 1;
                loop {
                    let Some(ch) = src[i..].chars().next() else {
                        return err("Missing closing quote in sheet name", start);
                    };
                    i += ch.len_utf8();
                    if ch == '\'' {
                        if src[i..].starts_with('\'') {
                            i += 1;
                        } else {
                            break;
                        }
                    }
                    name.push(ch);
                }
                if !src[i..].starts_with('!') {
                    return err("Expected \"!\" after a quoted sheet name", i);
                }
                i += 1;
                tokens.push((Token::Sheet(name), start, i));
                continue;
            }
            c if c.is_alphanumeric() || c == '_' || c == '$' => {
                let ident_end = |from: usize| {
                    src[from..]
                        .find(|ch: char| !(ch.is_alphanumeric() || matches!(ch, '_' | '$' | '.')))
                        .map_or(src.len(), |n| from + n)
                };
                let end = ident_end(i);
                let name = src[i..end].to_owned();
                if src[end..].starts_with('!') {
                    i = end + 1;
                    tokens.push((Token::Sheet(name), start, i));
                    continue;
                }
                // `Sheet1:Sheet3!A1`: a run of sheets, kept as one prefix.
                if src[end..].starts_with(':') {
                    let second = ident_end(end + 1);
                    if second > end + 1 && src[second..].starts_with('!') {
                        i = second + 1;
                        let span = format!("{name}:{}", &src[end + 1..second]);
                        tokens.push((Token::Sheet(span), start, i));
                        continue;
                    }
                }
                tokens.push((Token::Ident(name), start, end));
                i = end;
                continue;
            }
            _ => match OPS.iter().find(|op| src[i..].starts_with(**op)) {
                Some(op) => {
                    i += op.len();
                    tokens.push((Token::Op(op), start, i));
                    continue;
                }
                None => return err(format!("Unexpected character \"{c}\""), start),
            },
        };
        i += c.len_utf8();
        tokens.push((token, start, i));
    }
    mark_params(&mut tokens);
    Ok(tokens)
}

/// Tells the parameters of LET and LAMBDA in ranges from columns. As in
/// Excel, a range that starts with a parameter is not one of columns, and
/// one that starts with a column is: `A:x` is columns A to X.
fn mark_params(tokens: &mut [Spanned]) {
    let binds = |t: &Spanned| matches!(&t.0, Token::Ident(n) if binds_names(n));
    if !tokens.iter().any(binds) {
        return;
    }
    let params = bound_params(tokens);
    for i in 0..tokens.len() {
        let Token::Ident(name) = &tokens[i].0 else {
            continue;
        };
        let column = |t: &Token| matches!(t, Token::Ident(n) if EndText::parse_line(n).is_some());
        let token = |i: Option<usize>| i.and_then(|i| tokens.get(i)).map(|t| &t.0);
        let before = token(i.checked_sub(1));
        let starts = token(Some(i + 1)) == Some(&Token::Colon)
            && !matches!(before, Some(Token::Colon | Token::Sheet(_)));
        let ends = before == Some(&Token::Colon)
            && token(Some(i + 1)) != Some(&Token::LParen)
            && !token(i.checked_sub(2)).is_some_and(column);
        if (starts || ends) && column(&tokens[i].0) && params.binds(i, name) {
            tokens[i].0 = Token::Param(name.clone());
        }
    }
}

/// Whether a function gives names to its arguments: LET and LAMBDA.
fn binds_names(name: &str) -> bool {
    name.eq_ignore_ascii_case("LET") || name.eq_ignore_ascii_case("LAMBDA")
}

/// The tokens of formula text for rewriting its references, read as far as
/// they can be: a character, number or error value that does not tokenize
/// is stepped over, and an unclosed string, bracket or quoted sheet name
/// ends the tokens, the rest standing as it is. Formulas the parser
/// rejects (kept from a file, see `KeptFormula`) still have their
/// references rewritten this way, everything else in them left as written.
pub(super) fn rewrite_tokens(src: &str) -> Vec<Spanned> {
    let mut tokens = Vec::new();
    let mut from = 0;
    while from < src.len() {
        let rest = &src[from..];
        let shift = |t: Vec<Spanned>| t.into_iter().map(|(t, a, b)| (t, a + from, b + from));
        match tokenize(rest) {
            Ok(t) => {
                tokens.extend(shift(t));
                break;
            }
            Err(e) => {
                // What comes before the fault reads as it did.
                let Ok(head) = tokenize(&rest[..e.at]) else {
                    break;
                };
                tokens.extend(shift(head));
                let Some(c) = rest[e.at..].chars().next() else {
                    break;
                };
                if matches!(c, '"' | '\'' | '[') {
                    break;
                }
                from += e.at + c.len_utf8();
            }
        }
    }
    split_qualified_ends(tokens, &|_| None)
}

/// `Sheet1!A2:Sheet1!B3` and `A2:Sheet1!B3`, ranges whose end has a sheet
/// prefix, read to the tokenizer as holding a run of sheets `A2:Sheet1`.
/// Such a run is the cell, the `:` and the prefix of the end: a sheet
/// called `A2` is written in quotes. So is one that starts with what is no
/// sheet of the book (`Total:Sheet1!B3`), where `sheets` knows them.
pub(super) fn split_qualified_ends(tokens: Vec<Spanned>, sheets: SheetLookup) -> Vec<Spanned> {
    let mut out: Vec<Spanned> = Vec::with_capacity(tokens.len());
    for (token, start, end) in tokens {
        let after_prefix = matches!(out.last(), Some((Token::Sheet(_), _, e)) if *e == start);
        if let Token::Sheet(name) = &token
            && let Some((first, sheet)) = name.split_once(':')
            // Without quotes round it.
            && end - start == name.len() + 1
            && (after_prefix
                || RefText::parse(first).is_some()
                || (sheets(first).is_none() && sheets(sheet).is_some()))
        {
            let colon = start + first.len();
            out.push((Token::Ident(first.to_owned()), start, colon));
            out.push((Token::Colon, colon, colon + 1));
            out.push((Token::Sheet(sheet.to_owned()), colon + 1, end));
            continue;
        }
        out.push((token, start, end));
    }
    out
}

/// A cell reference as written, with its `$` absolute markers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RefText {
    pub(super) at: CellRef,
    pub(super) col_abs: bool,
    pub(super) row_abs: bool,
}

impl RefText {
    /// Parses `A1`, `$A1`, `A$1` or `$A$1`.
    pub(super) fn parse(s: &str) -> Option<Self> {
        let (col_abs, s) = s.strip_prefix('$').map_or((false, s), |s| (true, s));
        let letters = s.find(|c: char| !c.is_ascii_alphabetic())?;
        let (col, rest) = s.split_at(letters);
        let (row_abs, row) = rest.strip_prefix('$').map_or((false, rest), |r| (true, r));
        if col.is_empty() || row.is_empty() || !row.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let at = format!("{col}{row}").parse().ok()?;
        Some(Self {
            at,
            col_abs,
            row_abs,
        })
    }

    /// Moves the relative parts by `(rows, cols)`; `None` if that leaves the sheet.
    fn shifted(self, rows: i64, cols: i64) -> Option<Self> {
        let shift = |v: u32, d: i64, abs: bool, max: u32| {
            let v = i64::from(v) + if abs { 0 } else { d };
            u32::try_from(v).ok().filter(|v| *v < max)
        };
        let row = shift(self.at.row, rows, self.row_abs, MAX_ROWS)?;
        let col = shift(self.at.col, cols, self.col_abs, MAX_COLS)?;
        Some(Self {
            at: CellRef::new(row, col),
            ..self
        })
    }
}

impl fmt::Display for RefText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let dollar = |abs: bool| if abs { "$" } else { "" };
        write!(
            f,
            "{}{}{}{}",
            dollar(self.col_abs),
            column_name(self.at.col),
            dollar(self.row_abs),
            self.at.row + 1
        )
    }
}

/// Moves a row or column index by `d` unless it is absolute; `None` if
/// that leaves the sheet.
fn shift_line(v: u32, d: i64, abs: bool, max: u32) -> Option<u32> {
    let v = i64::from(v) + if abs { 0 } else { d };
    u32::try_from(v).ok().filter(|v| *v < max)
}

/// Like [`shift_line`], going round the sheet's edges: the row above A1
/// is the last row, which is how relative parts of defined names work.
fn shift_line_wrapping(v: u32, d: i64, abs: bool, max: u32) -> u32 {
    let v = i64::from(v) + if abs { 0 } else { d };
    v.rem_euclid(i64::from(max)) as u32
}

/// One end of a reference as written: a cell, a whole column (`B`, `$B`)
/// or a whole row (`3`, `$3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EndText {
    Cell(RefText),
    Col { col: u32, abs: bool },
    Row { row: u32, abs: bool },
}

impl EndText {
    /// A column `B`/`$B` or a row `3`/`$3`. Cells parse through
    /// [`RefText`].
    fn parse_line(s: &str) -> Option<Self> {
        let (abs, body) = s.strip_prefix('$').map_or((false, s), |b| (true, b));
        if body.is_empty() {
            return None;
        }
        if let Some(col) = parse_column_name(body) {
            return Some(Self::Col { col, abs });
        }
        if body.bytes().all(|b| b.is_ascii_digit()) {
            let row: u32 = body.parse().ok()?;
            if (1..=MAX_ROWS).contains(&row) {
                return Some(Self::Row { row: row - 1, abs });
            }
        }
        None
    }

    /// A row from a number token, `2` in `2:5`.
    fn row_number(n: f64) -> Option<Self> {
        (n.fract() == 0. && (1. ..=f64::from(MAX_ROWS)).contains(&n)).then(|| Self::Row {
            row: n as u32 - 1,
            abs: false,
        })
    }

    fn same_kind(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::Cell(_), Self::Cell(_))
                | (Self::Col { .. }, Self::Col { .. })
                | (Self::Row { .. }, Self::Row { .. })
        )
    }

    fn shifted(self, rows: i64, cols: i64) -> Option<Self> {
        Some(match self {
            Self::Cell(r) => Self::Cell(r.shifted(rows, cols)?),
            Self::Col { col, abs } => Self::Col {
                col: shift_line(col, cols, abs, MAX_COLS)?,
                abs,
            },
            Self::Row { row, abs } => Self::Row {
                row: shift_line(row, rows, abs, MAX_ROWS)?,
                abs,
            },
        })
    }

    /// Moves the relative parts by `(rows, cols)`, round the sheet's edges.
    fn shifted_wrapping(self, rows: i64, cols: i64) -> Self {
        match self {
            Self::Cell(r) => Self::Cell(RefText {
                at: CellRef::new(
                    shift_line_wrapping(r.at.row, rows, r.row_abs, MAX_ROWS),
                    shift_line_wrapping(r.at.col, cols, r.col_abs, MAX_COLS),
                ),
                ..r
            }),
            Self::Col { col, abs } => Self::Col {
                col: shift_line_wrapping(col, cols, abs, MAX_COLS),
                abs,
            },
            Self::Row { row, abs } => Self::Row {
                row: shift_line_wrapping(row, rows, abs, MAX_ROWS),
                abs,
            },
        }
    }

    /// Whether any part of the reference moves with the formula.
    fn is_relative(self) -> bool {
        match self {
            Self::Cell(r) => !(r.col_abs && r.row_abs),
            Self::Col { abs, .. } | Self::Row { abs, .. } => !abs,
        }
    }

    /// Moved by `(rows, cols)` whether absolute or not, clamped to the sheet.
    fn translated(self, rows: i64, cols: i64) -> Self {
        let clamp =
            |v: u32, d: i64, max: u32| (i64::from(v) + d).clamp(0, i64::from(max) - 1) as u32;
        match self {
            Self::Cell(r) => Self::Cell(RefText {
                at: r.at.offset(rows, cols),
                ..r
            }),
            Self::Col { col, abs } => Self::Col {
                col: clamp(col, cols, MAX_COLS),
                abs,
            },
            Self::Row { row, abs } => Self::Row {
                row: clamp(row, rows, MAX_ROWS),
                abs,
            },
        }
    }

    /// The `$` markers as `(column, row)`; a whole line has one marker.
    pub(super) fn markers(self) -> (bool, bool) {
        match self {
            Self::Cell(r) => (r.col_abs, r.row_abs),
            Self::Col { abs, .. } | Self::Row { abs, .. } => (abs, abs),
        }
    }

    fn with_markers(self, col_abs: bool, row_abs: bool) -> Self {
        match self {
            Self::Cell(r) => Self::Cell(RefText {
                col_abs,
                row_abs,
                ..r
            }),
            Self::Col { col, .. } => Self::Col { col, abs: col_abs },
            Self::Row { row, .. } => Self::Row { row, abs: row_abs },
        }
    }
}

impl fmt::Display for EndText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let dollar = |abs: bool| if abs { "$" } else { "" };
        match self {
            Self::Cell(r) => r.fmt(f),
            Self::Col { col, abs } => write!(f, "{}{}", dollar(*abs), column_name(*col)),
            Self::Row { row, abs } => write!(f, "{}{}", dollar(*abs), row + 1),
        }
    }
}

/// A reference in formula text: a cell, two cells around a `:`, whole
/// columns `A:C` or whole rows `2:5`, with their `$` markers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RangeText {
    first: EndText,
    second: Option<EndText>,
}

impl RangeText {
    /// The reference starting at `tokens[i]`, with the index of its last
    /// token. A function name is not a reference, and a lone column or
    /// row (`A`, `3`) is a name or a number: whole lines come in pairs.
    pub(super) fn at(tokens: &[Spanned], i: usize) -> Option<(Self, usize)> {
        let cell = |i: usize| match tokens.get(i) {
            Some((Token::Ident(name), _, _))
                if tokens.get(i + 1).map(|t| &t.0) != Some(&Token::LParen) =>
            {
                RefText::parse(name)
            }
            _ => None,
        };
        let line = |i: usize| match tokens.get(i) {
            Some((Token::Ident(name), _, _)) => EndText::parse_line(name),
            Some((Token::Number(n), _, _)) => EndText::row_number(*n),
            _ => None,
        };
        let colon = |i: usize| matches!(tokens.get(i), Some((Token::Colon, _, _)));
        if let Some(first) = cell(i) {
            let first = EndText::Cell(first);
            if colon(i + 1)
                && let Some(second) = cell(i + 2)
            {
                let second = Some(EndText::Cell(second));
                return Some((Self { first, second }, i + 2));
            }
            return Some((
                Self {
                    first,
                    second: None,
                },
                i,
            ));
        }
        let first = line(i)?;
        if !colon(i + 1) {
            return None;
        }
        let second = line(i + 2)?;
        first.same_kind(second).then_some((
            Self {
                first,
                second: Some(second),
            },
            i + 2,
        ))
    }

    /// The cells at its ends, each as a reference by itself; whole lines
    /// have none, and `B1:B1` has the one.
    pub(super) fn cells(&self) -> Vec<Self> {
        let second = self
            .second
            .filter(|_| self.range().start != self.range().end);
        [Some(self.first), second]
            .into_iter()
            .flatten()
            .filter(|end| matches!(end, EndText::Cell(_)))
            .map(|first| Self {
                first,
                second: None,
            })
            .collect()
    }

    /// The two ends as written; the second is absent for a single cell.
    pub(super) fn ends(&self) -> (EndText, Option<EndText>) {
        (self.first, self.second)
    }

    pub(super) fn range(&self) -> CellRange {
        match (self.first, self.second) {
            (EndText::Cell(a), None) => CellRange::single(a.at),
            (EndText::Cell(a), Some(EndText::Cell(b))) => CellRange::new(a.at, b.at),
            (EndText::Col { col: a, .. }, Some(EndText::Col { col: b, .. })) => {
                CellRange::columns(a, b)
            }
            (EndText::Row { row: a, .. }, Some(EndText::Row { row: b, .. })) => {
                CellRange::rows_span(a, b)
            }
            _ => unreachable!("both ends of a range are the same kind"),
        }
    }

    fn map(self, f: impl Fn(EndText) -> Option<EndText>) -> Option<Self> {
        let second = match self.second {
            Some(end) => Some(f(end)?),
            None => None,
        };
        Some(Self {
            first: f(self.first)?,
            second,
        })
    }

    /// Moves the relative parts by `(rows, cols)`; `None` if any end
    /// leaves the sheet.
    fn shifted(self, rows: i64, cols: i64) -> Option<Self> {
        self.map(|e| e.shifted(rows, cols))
    }

    /// See [`transpose_references`].
    fn transposed(self, from: CellRef, to: CellRef) -> Option<Self> {
        // Whole lines are the cells at their ends.
        let cell = |e: EndText, last: bool| match e {
            EndText::Cell(r) => r,
            EndText::Col { col, abs } => RefText {
                at: CellRef::new(if last { MAX_ROWS - 1 } else { 0 }, col),
                col_abs: abs,
                row_abs: true,
            },
            EndText::Row { row, abs } => RefText {
                at: CellRef::new(row, if last { MAX_COLS - 1 } else { 0 }),
                col_abs: true,
                row_abs: abs,
            },
        };
        let first = cell(self.first, false);
        let second = self.second.map(|e| cell(e, true));
        let lines = !matches!(self.first, EndText::Cell(_));
        let stays = match second {
            None => first.col_abs || first.row_abs,
            Some(_) if lines => !self.is_relative(),
            Some(second) => first.row_abs && second.row_abs,
        };
        if stays {
            return Some(self);
        }
        let turn = |r: RefText| {
            let row = i64::from(to.row) + i64::from(r.at.col) - i64::from(from.col);
            let col = i64::from(to.col) + i64::from(r.at.row) - i64::from(from.row);
            // The sheet's far edge stays its far edge.
            let row = match lines && r.at.col == MAX_COLS - 1 {
                true => MAX_ROWS - 1,
                false => u32::try_from(row).ok().filter(|v| *v < MAX_ROWS)?,
            };
            let col = match lines && r.at.row == MAX_ROWS - 1 {
                true => MAX_COLS - 1,
                false => u32::try_from(col).ok().filter(|v| *v < MAX_COLS)?,
            };
            Some(EndText::Cell(RefText {
                at: CellRef::new(row, col),
                col_abs: r.row_abs,
                row_abs: r.col_abs,
            }))
        };
        Some(Self {
            first: turn(first)?,
            second: match second {
                Some(second) => Some(turn(second)?),
                None => None,
            },
        })
    }

    /// Moves the relative parts by `(rows, cols)` round the sheet's edges.
    pub(super) fn shifted_wrapping(self, rows: i64, cols: i64) -> Self {
        self.map(|e| Some(e.shifted_wrapping(rows, cols)))
            .expect("wrapping never fails")
    }

    /// Whether any part of the reference moves with the formula.
    pub(super) fn is_relative(&self) -> bool {
        self.first.is_relative() || self.second.is_some_and(EndText::is_relative)
    }

    /// Moves every part by `(rows, cols)`, as a cut and paste does.
    fn translated(self, rows: i64, cols: i64) -> Self {
        self.map(|e| Some(e.translated(rows, cols)))
            .expect("translation never fails")
    }

    /// F4: the next state of the `$` markers, from the first end's:
    /// `A1`, `$A$1`, `A$1`, `$A1`; whole lines alternate between the two
    /// states they have.
    pub(super) fn cycled(self) -> Self {
        let (col_abs, row_abs) = match self.first.markers() {
            (false, false) => (true, true),
            // Whole lines have one sign each, there or not.
            (true, true) if !matches!(self.first, EndText::Cell(_)) => (false, false),
            (true, true) => (false, true),
            (false, true) => (true, false),
            (true, false) => (false, false),
        };
        self.map(|e| Some(e.with_markers(col_abs, row_abs)))
            .expect("marking never fails")
    }

    /// The reference after rows or columns were inserted or deleted;
    /// `None` when its cells are gone. Whole lines across the edited axis
    /// are untouched.
    fn adjusted(self, edit: &impl LinesMap) -> Option<Self> {
        let axis = edit.axis();
        let coord = |e: EndText| match (e, axis) {
            (EndText::Cell(r), _) => Some(axis.of(r.at)),
            (EndText::Col { col, .. }, crate::Axis::Cols) => Some(col),
            (EndText::Row { row, .. }, crate::Axis::Rows) => Some(row),
            _ => None,
        };
        let with = |e: EndText, line: u32| match e {
            EndText::Cell(r) => EndText::Cell(RefText {
                at: axis.with(r.at, line),
                ..r
            }),
            EndText::Col { abs, .. } => EndText::Col { col: line, abs },
            EndText::Row { abs, .. } => EndText::Row { row: line, abs },
        };
        let Some(second) = self.second else {
            let line = edit.line(coord(self.first)?)?;
            return Some(Self {
                first: with(self.first, line),
                second: None,
            });
        };
        let (Some(a), Some(b)) = (coord(self.first), coord(second)) else {
            return Some(self);
        };
        let (lo, hi) = edit.span(a.min(b), a.max(b))?;
        let (a, b) = if a <= b { (lo, hi) } else { (hi, lo) };
        Some(Self {
            first: with(self.first, a),
            second: Some(with(second, b)),
        })
    }
}

impl RangeText {
    /// The range written over the cells of `to`, each end keeping its
    /// `$` markers. A single cell and whole lines stay as they are.
    fn onto(self, to: CellRange) -> Self {
        match (self.first, self.second) {
            (EndText::Cell(a), Some(EndText::Cell(b))) => Self {
                first: EndText::Cell(RefText { at: to.start, ..a }),
                second: Some(EndText::Cell(RefText { at: to.end, ..b })),
            },
            _ => self,
        }
    }

    /// The reference with the end whose `axis` line is `from` moved to
    /// line `to` along that axis.
    fn with_across(self, axis: crate::Axis, from: u32, to: u32) -> Self {
        self.map(|e| {
            Some(match e {
                EndText::Cell(r) if axis.of(r.at) == from => EndText::Cell(RefText {
                    at: axis.with(r.at, to),
                    ..r
                }),
                e => e,
            })
        })
        .expect("moving an end never fails")
    }
}

impl fmt::Display for RangeText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.first)?;
        if let Some(second) = &self.second {
            write!(f, ":{second}")?;
        }
        Ok(())
    }
}

pub(super) fn parse_cell_ref(s: &str) -> Option<CellRef> {
    RefText::parse(s).map(|r| r.at)
}

/// Whole columns `A:C` or rows `2:5` starting at token `i`.
pub(super) fn whole_lines_at(tokens: &[Spanned], i: usize) -> Option<CellRange> {
    let end = |i: usize| match tokens.get(i) {
        Some((Token::Ident(name), _, _)) => EndText::parse_line(name),
        Some((Token::Number(n), _, _)) => EndText::row_number(*n),
        _ => None,
    };
    let first = end(i)?;
    if !matches!(tokens.get(i + 1), Some((Token::Colon, _, _))) {
        return None;
    }
    match (first, end(i + 2)?) {
        (EndText::Col { col: a, .. }, EndText::Col { col: b, .. }) => {
            Some(CellRange::columns(a, b))
        }
        (EndText::Row { row: a, .. }, EndText::Row { row: b, .. }) => {
            Some(CellRange::rows_span(a, b))
        }
        _ => None,
    }
}

/// Whether `s` reads as a cell reference in either notation, as Excel
/// has it when it refuses a defined name: `B2` or `$B$2` on the sheet;
/// `R`, `C` or `RC` alone; or anything that starts with a row or a
/// column the sheet has counted in R1C1's way (`R2`, `C3`, `R2C3`, and
/// `R2X` or `C3PO` too). A row or column past the sheet's last is none,
/// so `R1048577` and `C0` are names.
pub(crate) fn looks_like_reference(s: &str) -> bool {
    if RefText::parse(s).is_some() {
        return true;
    }
    let upper = s.to_ascii_uppercase();
    if matches!(upper.as_str(), "R" | "C" | "RC") {
        return true;
    }
    let line = |letter: char, most: u32| {
        upper.strip_prefix(letter).is_some_and(|rest| {
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let number = rest[..digits].trim_start_matches('0');
            number.len() <= 7 && number.parse().is_ok_and(|n: u32| (1..=most).contains(&n))
        })
    };
    line('R', crate::MAX_ROWS) || line('C', crate::MAX_COLS)
}

/// A sheet name as written in a formula: bare when it reads as a plain
/// name, otherwise quoted with `'` (doubling any quotes inside).
pub fn quote_sheet_name(name: &str) -> String {
    if sheet_name_is_plain(name) {
        name.to_owned()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

/// Whether a sheet name can be written in a formula without quotes.
fn sheet_name_is_plain(name: &str) -> bool {
    name.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.'))
        && RefText::parse(name).is_none()
        && EndText::parse_line(name).is_none()
        && !name.eq_ignore_ascii_case("TRUE")
        && !name.eq_ignore_ascii_case("FALSE")
}

/// A sheet prefix as written in a formula (without the `!`): one sheet,
/// or a run `first:last`, quoted as a whole when either needs it.
pub(crate) fn sheet_prefix(parts: &[&str]) -> String {
    if parts.iter().all(|p| sheet_name_is_plain(p)) {
        parts.join(":")
    } else {
        format!("'{}'", parts.join(":").replace('\'', "''"))
    }
}

/// Formula text with the names `f` answers for written as it says. A
/// function's name, and a name after a sheet's, are not asked about.
pub(crate) fn replace_names(src: &str, f: impl Fn(&str) -> Option<String>) -> String {
    let tokens = rewrite_tokens(src);
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    for (i, (token, start, end)) in tokens.iter().enumerate() {
        let Token::Ident(name) = token else {
            continue;
        };
        let called = matches!(tokens.get(i + 1), Some((Token::LParen, _, _)));
        let sheets = i > 0 && matches!(tokens[i - 1].0, Token::Sheet(_));
        if called || sheets {
            continue;
        }
        if let Some(new) = f(name) {
            out.push_str(&src[copied..*start]);
            out.push_str(&new);
            copied = *end;
        }
    }
    out.push_str(&src[copied..]);
    out
}

/// Formula text with the sheets its references name written as `f` says: it
/// is given what stands before the `!` without quotes (a sheet, a run of
/// sheets `first:last`, or a place in another workbook) and gives what is to
/// stand there, quotes and all, or `None` to leave it. With an empty answer
/// the `!` goes too.
pub(crate) fn map_prefixes(src: &str, f: &dyn Fn(&str) -> Option<String>) -> String {
    if !src.contains('!') {
        return src.to_owned();
    }
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    for (token, start, end) in &rewrite_tokens(src) {
        let Token::Sheet(text) = token else {
            continue;
        };
        let Some(new) = f(text) else {
            continue;
        };
        out.push_str(&src[copied..*start]);
        out.push_str(&new);
        if !new.is_empty() {
            out.push('!');
        }
        copied = *end;
    }
    out.push_str(&src[copied..]);
    out
}

/// Formula text with the names it uses called as `f` says, which is given
/// the sheet written before a name, if any, and the name. Functions defined
/// as names, which are called, are among them.
pub(crate) fn map_names(src: &str, f: &dyn Fn(Option<&str>, &str) -> Option<String>) -> String {
    let tokens = rewrite_tokens(src);
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    for (i, (token, start, end)) in tokens.iter().enumerate() {
        let Token::Ident(name) = token else {
            continue;
        };
        let called = matches!(tokens.get(i + 1), Some((Token::LParen, _, _)));
        if called && super::functions::is_function(&name.to_ascii_uppercase()) {
            continue;
        }
        let prefix = match i.checked_sub(1).map(|before| &tokens[before].0) {
            Some(Token::Sheet(sheet)) => Some(sheet.as_str()),
            _ => None,
        };
        if let Some(new) = f(prefix, name) {
            out.push_str(&src[copied..*start]);
            out.push_str(&new);
            copied = *end;
        }
    }
    out.push_str(&src[copied..]);
    out
}

/// Rewrites references to sheet `old` (matched case-insensitively): with
/// `Some(new)` they name the renamed sheet; with `None` the sheet was
/// deleted and each reference to it becomes `#REF!`. Text the parser
/// rejects is rewritten as far as it reads (see `rewrite_tokens`).
pub fn rename_sheet_references(src: &str, old: &str, new: Option<&str>) -> String {
    let tokens = rewrite_tokens(src);
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    let mut i = 0;
    while i < tokens.len() {
        let (Token::Sheet(name), start, end) = &tokens[i] else {
            i += 1;
            continue;
        };
        // A prefix names one sheet or a run of them, `Sheet1:Sheet3`.
        let parts: Vec<&str> = name.split(':').collect();
        if !parts.iter().any(|p| p.eq_ignore_ascii_case(old)) {
            i += 1;
            continue;
        }
        out.push_str(&src[copied..*start]);
        match new {
            Some(new) => {
                let renamed: Vec<&str> = parts
                    .iter()
                    .map(|p| if p.eq_ignore_ascii_case(old) { new } else { p })
                    .collect();
                out.push_str(&sheet_prefix(&renamed));
                out.push('!');
                copied = *end;
                i += 1;
            }
            None => {
                // Swallow the reference (or name) after the prefix.
                let last = match RangeText::at(&tokens, i + 1) {
                    Some((_, last)) => match tokens.get(last + 1) {
                        Some((Token::Hash, _, _)) => last + 1,
                        _ => last,
                    },
                    None => match tokens.get(i + 1) {
                        Some((Token::Ident(_), _, _)) => i + 1,
                        _ => i,
                    },
                };
                out.push_str(CellError::Ref.as_str());
                copied = tokens[last].2;
                i = last + 1;
            }
        }
    }
    out.push_str(&src[copied..]);
    out
}

/// Formula text with spill references written as files store them: `A1#`
/// as `ANCHORARRAY(A1)`. Text that does not tokenize is returned unchanged.
pub fn spill_refs_to_file(src: &str) -> String {
    let Ok(tokens) = tokenize(src) else {
        return src.to_owned();
    };
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    for (i, (token, _, end)) in tokens.iter().enumerate() {
        if *token != Token::Hash {
            continue;
        }
        // The reference before the `#`: a cell, or the whole of a range
        // between two, with its sheet prefix if it has one.
        let Some(last) = i.checked_sub(1) else {
            continue;
        };
        let area = last
            .checked_sub(2)
            .filter(|&first| RangeText::at(&tokens, first).is_some_and(|(_, end)| end == last));
        let first = area.unwrap_or(last);
        let first = match first.checked_sub(1).map(|j| &tokens[j]) {
            Some((Token::Sheet(_), start, _)) => *start,
            _ => tokens[first].1,
        };
        out.push_str(&src[copied..first]);
        out.push_str("ANCHORARRAY(");
        out.push_str(&src[first..tokens[i - 1].2]);
        out.push(')');
        copied = *end;
    }
    out.push_str(&src[copied..]);
    out
}

/// Formula text with `ANCHORARRAY(A1)`, as files store spill references,
/// written as `A1#`. Text that does not tokenize is returned unchanged.
pub fn spill_refs_from_file(src: &str) -> String {
    let Ok(tokens) = tokenize(src) else {
        return src.to_owned();
    };
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    let mut i = 0;
    while i < tokens.len() {
        let anchor = matches!(&tokens[i].0, Token::Ident(n) if n.eq_ignore_ascii_case("ANCHORARRAY"))
            && tokens.get(i + 1).map(|t| &t.0) == Some(&Token::LParen);
        // A cell, a range or a name, with a sheet prefix or without.
        let first = match tokens.get(i + 2) {
            Some((Token::Sheet(_), _, _)) => i + 3,
            _ => i + 2,
        };
        let last = match tokens.get(first) {
            Some((Token::Ident(_), _, _)) => {
                Some(RangeText::at(&tokens, first).map_or(first, |(_, last)| last))
            }
            _ => None,
        };
        let reference = last.and_then(|last| match tokens.get(last + 1) {
            Some((Token::RParen, _, end)) => {
                Some((tokens[i + 2].1, tokens[last].2, *end, last + 1))
            }
            _ => None,
        });
        match reference {
            Some((from, to, end, last)) if anchor => {
                out.push_str(&src[copied..tokens[i].1]);
                out.push_str(&src[from..to]);
                out.push('#');
                copied = end;
                i = last + 1;
            }
            _ => i += 1,
        }
    }
    out.push_str(&src[copied..]);
    out
}

/// The index of the last token of the operand `@` applies to, starting at
/// token `i`: a reference (with a sheet prefix, range end or `#`), a name
/// or a function call with its arguments, or several of them joined by `:`.
fn operand_end(tokens: &[Spanned], i: usize) -> Option<usize> {
    let mut last = range_part_end(tokens, i)?;
    while matches!(tokens.get(last + 1), Some((Token::Colon, _, _)))
        && let Some(end) = range_part_end(tokens, last + 2)
    {
        last = end;
    }
    Some(last)
}

/// [`operand_end`] for one reference, name or call.
fn range_part_end(tokens: &[Spanned], i: usize) -> Option<usize> {
    let i = match tokens.get(i)? {
        (Token::Sheet(_), _, _) => i + 1,
        _ => i,
    };
    // The index of the token closing the bracket opened at `from`.
    let closing = |from: usize, open: Token, close: Token| {
        let mut depth = 0usize;
        for (j, (token, _, _)) in tokens.iter().enumerate().skip(from) {
            if *token == open {
                depth += 1;
            } else if *token == close {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
        }
        None
    };
    match tokens.get(i)? {
        (Token::Ident(_), _, _) if tokens.get(i + 1).map(|t| &t.0) == Some(&Token::LParen) => {
            closing(i + 1, Token::LParen, Token::RParen)
        }
        (Token::LParen, _, _) => closing(i, Token::LParen, Token::RParen),
        (Token::LBrace, _, _) => closing(i, Token::LBrace, Token::RBrace),
        (Token::Ident(_), _, _) => {
            let last = RangeText::at(tokens, i).map_or(i, |(_, last)| last);
            Some(match tokens.get(last + 1) {
                Some((Token::Hash, _, _)) => last + 1,
                // A table's name with what it brackets, `Sales[Q1]`.
                Some((Token::Bracket(_), _, _)) => last + 1,
                _ => last,
            })
        }
        // A structured reference without its table's name, `[Q1]`.
        (Token::Bracket(_), _, _) => Some(i),
        (Token::Number(_), _, _) => RangeText::at(tokens, i).map(|(_, last)| last),
        _ => None,
    }
}

/// Formula text with the implicit intersection operator written as files
/// store it: `@A1:A3` as `SINGLE(A1:A3)`. Text that does not tokenize is
/// returned unchanged.
pub fn implicit_to_file(src: &str) -> String {
    let Ok(tokens) = tokenize(src) else {
        return src.to_owned();
    };
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    // The last tokens of the operands `i` is in, the innermost's last.
    let mut ends: Vec<usize> = Vec::new();
    for (i, (token, start, end)) in tokens.iter().enumerate() {
        if *token == Token::At
            && let Some(last) = operand_end(&tokens, i + 1)
        {
            out.push_str(&src[copied..*start]);
            out.push_str("SINGLE(");
            copied = *end;
            ends.push(last);
        }
        while ends.pop_if(|last| *last == i).is_some() {
            out.push_str(&src[copied..*end]);
            out.push(')');
            copied = *end;
        }
    }
    out.push_str(&src[copied..]);
    out
}

/// Formula text with `SINGLE(A1:A3)`, as files store the implicit
/// intersection operator, written as `@A1:A3`. Calls on anything but a
/// reference, name or call stay as they are. Text that does not tokenize
/// is returned unchanged.
pub fn implicit_from_file(src: &str) -> String {
    let Ok(tokens) = tokenize(src) else {
        return src.to_owned();
    };
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    // The brackets that close the calls `i` is in.
    let mut closing: Vec<usize> = Vec::new();
    for (i, (token, start, end)) in tokens.iter().enumerate() {
        if closing.pop_if(|at| *at == i).is_some() {
            out.push_str(&src[copied..*start]);
            copied = *end;
            continue;
        }
        let single = matches!(token, Token::Ident(n) if n.eq_ignore_ascii_case("SINGLE"))
            && tokens.get(i + 1).map(|t| &t.0) == Some(&Token::LParen);
        if single
            && let Some(last) = operand_end(&tokens, i + 2)
            && tokens.get(last + 1).map(|t| &t.0) == Some(&Token::RParen)
        {
            out.push_str(&src[copied..*start]);
            out.push('@');
            copied = tokens[i + 2].1;
            closing.push(last + 1);
        }
    }
    out.push_str(&src[copied..]);
    out
}

/// What a formula with `@` may have been before dynamic arrays, when none
/// was written: its text without them, and without the brackets some of
/// them stand before.
pub fn without_implicit(src: &str) -> Vec<String> {
    let Ok(tokens) = tokenize(src) else {
        return Vec::new();
    };
    if !tokens.iter().any(|t| t.0 == Token::At) {
        return Vec::new();
    }
    let without = |brackets: bool| {
        let mut out = String::with_capacity(src.len());
        let mut copied = 0;
        let mut closing: Vec<usize> = Vec::new();
        for (i, (token, start, end)) in tokens.iter().enumerate() {
            let opens = brackets && i > 0 && tokens[i - 1].0 == Token::At;
            let drop = if opens
                && *token == Token::LParen
                && let Some(last) = operand_end(&tokens, i)
            {
                closing.push(last);
                true
            } else {
                *token == Token::At || closing.pop_if(|at| *at == i).is_some()
            };
            if drop {
                out.push_str(&src[copied..*start]);
                copied = *end;
            }
        }
        out.push_str(&src[copied..]);
        out
    };
    vec![without(false), without(true)]
}

/// The names LET and LAMBDA give in a formula (see [`bound_params`]).
#[derive(Default)]
pub(super) struct BoundParams {
    /// Each, lower-cased, with the tokens in which it is meant.
    names: Vec<(String, Range<usize>)>,
    /// The tokens that are the `[y]` of optional parameters.
    optional: Vec<usize>,
}

impl BoundParams {
    /// Whether `name` as the token `i` is a variable or a parameter.
    pub(super) fn binds(&self, i: usize, name: &str) -> bool {
        !self.names.is_empty() && {
            let name = name.to_lowercase();
            self.names
                .iter()
                .any(|(n, at)| at.contains(&i) && *n == name)
        }
    }
}

/// The names LET and LAMBDA give, each with the tokens in which it is
/// meant: where it is given, and from after its value on. The value of a
/// LET variable is worked out before there is one, so in
/// `LET(Rate,Rate+1,Rate)` the second is the name outside. Text as a file
/// has it, with `_xlfn.LET` and `_xlpm.Rate`, is read alike.
pub(super) fn bound_params(tokens: &[Spanned]) -> BoundParams {
    let mut out = BoundParams::default();
    for (i, (token, _, _)) in tokens.iter().enumerate() {
        let Token::Ident(function) = token else {
            continue;
        };
        let function = function.strip_prefix("_xlfn.").unwrap_or(function);
        if !binds_names(function) || tokens.get(i + 1).map(|t| &t.0) != Some(&Token::LParen) {
            continue;
        }
        let lambda = function.eq_ignore_ascii_case("LAMBDA");
        // The arguments start where the call's own commas end, not those
        // of a call or an array constant within it.
        let mut starts = vec![i + 2];
        let mut depth = 0usize;
        let mut end = tokens.len();
        for (j, (token, _, _)) in tokens.iter().enumerate().skip(i + 1) {
            match token {
                Token::LParen | Token::LBrace => depth += 1,
                Token::RParen | Token::RBrace => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        end = j;
                        break;
                    }
                }
                Token::Comma if depth == 1 => starts.push(j + 1),
                _ => {}
            }
        }
        // Every one but the last is a name in LAMBDA, every other in LET.
        let named = starts.len() - 1;
        for (k, &at) in starts[..named].iter().enumerate() {
            if !lambda && k % 2 == 1 {
                continue;
            }
            let name = match tokens.get(at) {
                Some((Token::Ident(name), _, _)) => {
                    let own = name.strip_prefix(PARAM).or(name.strip_prefix(OPTIONAL));
                    own.unwrap_or(name)
                }
                // `[y]`: an optional parameter, stored as `_xlop.y`.
                Some((Token::Bracket(name), _, _)) => {
                    out.optional.push(at);
                    name.trim()
                }
                _ => continue,
            };
            let name = name.to_lowercase();
            let from = match lambda {
                true => at,
                false => starts.get(k + 2).copied().unwrap_or(end),
            };
            out.names.push((name.clone(), at..at + 1));
            out.names.push((name, from..end));
        }
    }
    out
}

/// What files put before a variable of LET or a parameter of LAMBDA, and
/// before an optional one where it is given.
const PARAM: &str = "_xlpm.";
const OPTIONAL: &str = "_xlop.";

/// Formula text without the `_xlpm.` files put before the names LET and
/// LAMBDA give. In a file `LET(_xlpm.Tax,5,_xlpm.Tax+Tax)` the last is the
/// defined name `Tax`; without the prefix it would be the variable, so it
/// is written with a sheet before it: the one `seen_from` says the name is
/// to be looked up from.
pub fn params_from_file(src: &str, seen_from: &dyn Fn(&str) -> String) -> String {
    let tokens = rewrite_tokens(src);
    let params = bound_params(&tokens);
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    let mut columns_to = 0;
    for (i, (token, start, end)) in tokens.iter().enumerate() {
        let (Token::Ident(name) | Token::Param(name)) = token else {
            continue;
        };
        if let Some(own) = name.strip_prefix(PARAM) {
            out.push_str(&src[copied..*start]);
            out.push_str(own);
            copied = *end;
            continue;
        }
        if i < columns_to {
            continue;
        }
        if let Some((_, last)) = RangeText::at(&tokens, i)
            && last > i
        {
            columns_to = last + 1;
            continue;
        }
        let next = tokens.get(i + 1).map(|t| &t.0);
        let called = next == Some(&Token::LParen);
        let prefixed = i > 0 && matches!(tokens[i - 1].0, Token::Sheet(_));
        if params.binds(i, name)
            && !prefixed
            && !matches!(next, Some(Token::Bracket(_)))
            && !(called && functions::is_function(&name.to_ascii_uppercase()))
        {
            out.push_str(&src[copied..*start]);
            out.push_str(&quote_sheet_name(&seen_from(name)));
            out.push('!');
            copied = *start;
        }
    }
    // What does not read, the end of an open string say, has them too.
    let read = tokens.last().map_or(0, |t| t.2).max(copied);
    out.push_str(&src[copied..read]);
    out.push_str(&src[read..].replace(PARAM, ""));
    out
}

/// Formula text with the parameter names of LET and LAMBDA calls written
/// as files store them, with an `_xlpm.` prefix: `LET(x,1,x*2)` becomes
/// `LET(_xlpm.x,1,_xlpm.x*2)`. Text that does not tokenize is returned
/// unchanged.
pub fn params_to_file(src: &str) -> String {
    let Ok(tokens) = tokenize(src) else {
        return src.to_owned();
    };
    let params = bound_params(&tokens);
    if params.names.is_empty() {
        return src.to_owned();
    }
    let mut out = String::with_capacity(src.len() + 8 * params.names.len());
    let mut copied = 0;
    let mut columns_to = 0;
    for (i, (token, start, _)) in tokens.iter().enumerate() {
        if params.optional.contains(&i) {
            let (Token::Bracket(p), _, end) = &tokens[i] else {
                unreachable!("optional parameters were checked");
            };
            out.push_str(&src[copied..*start]);
            out.push_str("_xlop.");
            out.push_str(p);
            copied = *end;
            continue;
        }
        // The columns of `A:x`, though `x` is a parameter elsewhere.
        if i < columns_to {
            continue;
        }
        if let Some((_, last)) = RangeText::at(&tokens, i)
            && last > i
        {
            columns_to = last + 1;
            continue;
        }
        let (Token::Ident(name) | Token::Param(name)) = token else {
            continue;
        };
        // A parameter called as a function, `f(4)`, is a parameter still.
        // After a sheet it is the defined name.
        let prefixed = i > 0 && matches!(tokens[i - 1].0, Token::Sheet(_));
        if params.binds(i, name) && !prefixed && RefText::parse(name).is_none() && copied <= *start
        {
            out.push_str(&src[copied..*start]);
            out.push_str("_xlpm.");
            copied = *start;
        }
    }
    out.push_str(&src[copied..]);
    out
}

/// Formula text with a built-in function passed as a value, `MAP(A1:A3,
/// SQRT)`, written as files store it: `_xleta.SQRT`. A function name
/// counts when it stands alone as an argument, not called and not part of
/// a reference. Text that does not tokenize is returned unchanged.
pub fn eta_to_file(src: &str) -> String {
    let Ok(tokens) = tokenize(src) else {
        return src.to_owned();
    };
    let params = bound_params(&tokens);
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    for (i, (token, start, _)) in tokens.iter().enumerate() {
        let Token::Ident(name) = token else {
            continue;
        };
        // A parameter may be named as a function is, `n` or `t`.
        let bound = params.binds(i, name);
        let upper = name.to_ascii_uppercase();
        let function =
            !bound && functions::is_function(&upper) && !matches!(upper.as_str(), "TRUE" | "FALSE");
        let argument = i > 0 && matches!(tokens[i - 1].0, Token::LParen | Token::Comma);
        let alone = matches!(
            tokens.get(i + 1).map(|t| &t.0),
            Some(Token::RParen | Token::Comma)
        );
        if function && argument && alone && RangeText::at(&tokens, i).is_none() {
            out.push_str(&src[copied..*start]);
            out.push_str("_xleta.");
            copied = *start;
        }
    }
    out.push_str(&src[copied..]);
    out
}

/// Formula text with `_xlop.y`, as files store an optional LAMBDA
/// parameter, written as `[y]`.
pub fn optional_params_from_file(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    while let Some(at) = rest.find("_xlop.") {
        out.push_str(&rest[..at]);
        let after = &rest[at + "_xlop.".len()..];
        let end = after
            .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.')))
            .unwrap_or(after.len());
        out.push('[');
        out.push_str(&after[..end]);
        out.push(']');
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// Formula text with function names, references and booleans upper-cased,
/// as file formats store them. Defined names keep the case they were typed
/// in, and string literals and spacing are untouched; text that does not
/// tokenize is returned unchanged.
pub fn canonical(src: &str) -> String {
    let Ok(tokens) = tokenize(src) else {
        return src.to_owned();
    };
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    let mut i = 0;
    while i < tokens.len() {
        // Every identifier of a reference, both ends of `a:a` included.
        if let Some((_, last)) = RangeText::at(&tokens, i) {
            for (token, start, end) in &tokens[i..=last] {
                if let Token::Ident(name) = token {
                    out.push_str(&src[copied..*start]);
                    out.push_str(&name.to_ascii_uppercase());
                    copied = *end;
                }
            }
            i = last + 1;
            continue;
        }
        let (token, start, end) = &tokens[i];
        i += 1;
        let Token::Ident(name) = token else {
            continue;
        };
        // A call of a name that is not a function keeps its case, as Excel
        // keeps `AddOne(41)`.
        let call = matches!(tokens.get(i), Some((Token::LParen, _, _)))
            && functions::is_function(&name.to_ascii_uppercase());
        let keyword = name.eq_ignore_ascii_case("TRUE") || name.eq_ignore_ascii_case("FALSE");
        if call || keyword {
            out.push_str(&src[copied..*start]);
            out.push_str(&name.to_ascii_uppercase());
            copied = *end;
        }
    }
    out.push_str(&src[copied..]);
    out
}

/// Rewrites formula text (without its `=`) for a copy moved by
/// `(rows, cols)`: relative parts of references shift, `$`-absolute parts
/// stay, and references pushed off the sheet become `#REF!`. Everything
/// else, including spacing, is kept verbatim, in text the parser rejects
/// too (see `rewrite_tokens`).
pub fn shift_references(src: &str, rows: i64, cols: i64) -> String {
    let tokens = rewrite_tokens(src);
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    let mut i = 0;
    while i < tokens.len() {
        let Some((reference, last)) = RangeText::at(&tokens, i) else {
            i += 1;
            continue;
        };
        // A range shifts as a whole: if either end leaves the sheet, so does it.
        let text = reference
            .shifted(rows, cols)
            .map_or_else(|| CellError::Ref.to_string(), |r| r.to_string());
        out.push_str(&src[copied..tokens[i].1]);
        out.push_str(&text);
        copied = tokens[last].2;
        i = last + 1;
    }
    out.push_str(&src[copied..]);
    out
}

/// Rewrites formula text (without its `=`) for a copy from `from` to `to`
/// with rows and columns changed over, as Excel's Paste Special >
/// Transpose does: a reference so many rows down is that many columns
/// across, and the other way round. In a range the `$` markers turn too.
/// A single cell with a `$`, and a range whose rows are both `$`, stay as
/// they are, as in Excel.
pub fn transpose_references(src: &str, from: CellRef, to: CellRef) -> String {
    let tokens = rewrite_tokens(src);
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    let mut i = 0;
    while i < tokens.len() {
        let Some((reference, last)) = RangeText::at(&tokens, i) else {
            i += 1;
            continue;
        };
        let text = reference
            .transposed(from, to)
            .map_or_else(|| CellError::Ref.to_string(), |r| r.to_string());
        out.push_str(&src[copied..tokens[i].1]);
        out.push_str(&text);
        copied = tokens[last].2;
        i = last + 1;
    }
    out.push_str(&src[copied..]);
    out
}

/// Rewrites formula text (without its `=`) with `prefix`, a sheet's name
/// quoted where it needs to be, before every reference that names no
/// sheet: `C3+1` is `Sheet1!C3+1`.
pub fn qualify_references(src: &str, prefix: &str) -> String {
    let tokens = rewrite_tokens(src);
    let mut out = String::with_capacity(src.len() + prefix.len() + 1);
    let mut copied = 0;
    let mut i = 0;
    while i < tokens.len() {
        let Some((_, last)) = RangeText::at(&tokens, i) else {
            i += 1;
            continue;
        };
        if i == 0 || !matches!(tokens[i - 1].0, Token::Sheet(_) | Token::Colon) {
            out.push_str(&src[copied..tokens[i].1]);
            out.push_str(prefix);
            out.push('!');
            copied = tokens[i].1;
        }
        i = last + 1;
    }
    out.push_str(&src[copied..]);
    out
}

/// Like [`shift_references`], but `None` when a reference would leave the
/// sheet or the text does not tokenize, so the copy is a true copy.
pub fn shift_references_checked(src: &str, rows: i64, cols: i64) -> Option<String> {
    let tokens = tokenize(src).ok()?;
    let mut out = String::with_capacity(src.len() + 4);
    let mut copied = 0;
    let mut i = 0;
    while i < tokens.len() {
        let Some((reference, last)) = RangeText::at(&tokens, i) else {
            i += 1;
            continue;
        };
        let shifted = reference.shifted(rows, cols)?;
        out.push_str(&src[copied..tokens[i].1]);
        let _ = fmt::Write::write_fmt(&mut out, format_args!("{shifted}"));
        copied = tokens[last].2;
        i = last + 1;
    }
    out.push_str(&src[copied..]);
    Some(out)
}

/// Formula text with its references picked out, so the text of a copy
/// elsewhere is written without reading the text again: what
/// [`shift_references_checked`] writes, from the same pieces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TextTemplate {
    /// Each reference, with where its text starts and ends in the source.
    refs: Box<[(u32, u32, RangeText)]>,
}

impl TextTemplate {
    /// The template of formula text (without its `=`), or `None` when it
    /// does not tokenize.
    pub(super) fn new(src: &str) -> Option<Self> {
        let tokens = tokenize(src).ok()?;
        let mut refs = Vec::new();
        let mut i = 0;
        while i < tokens.len() {
            let Some((reference, last)) = RangeText::at(&tokens, i) else {
                i += 1;
                continue;
            };
            refs.push((tokens[i].1 as u32, tokens[last].2 as u32, reference));
            i = last + 1;
        }
        Some(Self { refs: refs.into() })
    }

    /// The text of `src`, the text the template was made from, copied
    /// `(rows, cols)` away; `None` when a reference would leave the sheet.
    pub(super) fn shifted(&self, src: &str, rows: i64, cols: i64) -> Option<String> {
        let mut out = String::with_capacity(src.len() + 4);
        let mut copied = 0;
        for &(start, end, reference) in &self.refs {
            let shifted = reference.shifted(rows, cols)?;
            out.push_str(&src[copied..start as usize]);
            let _ = fmt::Write::write_fmt(&mut out, format_args!("{shifted}"));
            copied = end as usize;
        }
        out.push_str(&src[copied..]);
        Some(out)
    }
}

/// Rewrites formula text (without its `=`) as a defined name's definition
/// reads from a formula in a cell `(rows, cols)` away from A1: relative
/// parts of references move by that much, going round the sheet's edges
/// (`A1048576` relative is the row above), while `$`-absolute parts stay.
/// Text that does not tokenize is returned unchanged.
pub fn shift_references_wrapping(src: &str, rows: i64, cols: i64) -> String {
    let Ok(tokens) = tokenize(src) else {
        return src.to_owned();
    };
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    let mut i = 0;
    while i < tokens.len() {
        let Some((reference, last)) = RangeText::at(&tokens, i) else {
            i += 1;
            continue;
        };
        if reference.is_relative() {
            out.push_str(&src[copied..tokens[i].1]);
            out.push_str(&reference.shifted_wrapping(rows, cols).to_string());
            copied = tokens[last].2;
        }
        i = last + 1;
    }
    out.push_str(&src[copied..]);
    out
}

/// Whether any reference in formula text has a part without `$`, which
/// in a defined name moves with the formula using the name.
pub fn has_relative_references(src: &str) -> bool {
    let Ok(tokens) = tokenize(src) else {
        return false;
    };
    let mut i = 0;
    while i < tokens.len() {
        match RangeText::at(&tokens, i) {
            Some((reference, last)) => {
                if reference.is_relative() {
                    return true;
                }
                i = last + 1;
            }
            None => i += 1,
        }
    }
    false
}

/// Rewrites formula text (without its `=`) for rows or columns inserted or
/// deleted on one sheet. `on_edited_sheet` says whether references with a
/// given sheet prefix (`None`: unqualified) are on that sheet; others are
/// left alone. References move with their cells whether or not they are
/// `$`-absolute, ranges grow and shrink (see [`LineEdit::map_span`]), and
/// references to deleted cells become `#REF!`, in text the parser rejects
/// too (see `rewrite_tokens`).
pub fn adjust_references(
    src: &str,
    edit: &LineEdit,
    on_edited_sheet: &dyn Fn(Option<&str>) -> bool,
) -> String {
    follow_lines(src, edit, on_edited_sheet)
}

/// [`adjust_references`] for any movement of lines.
pub(crate) fn follow_lines(
    src: &str,
    moves: &impl LinesMap,
    on_edited_sheet: &dyn Fn(Option<&str>) -> bool,
) -> String {
    adjust_references_where(src, moves, on_edited_sheet, &|_| true, false)
}

/// Rewrites formula text (without its `=`) for cells inserted or deleted
/// in some lanes only, as Excel's Insert Cells and Delete Cells do: `edit`
/// inserts or deletes along its axis, and only references whose cells lie
/// within `lanes` (columns, for rows edited) move, grow or shrink; one to
/// cells all deleted becomes `#REF!`, keeping its sheet's name as Excel
/// writes it (`Data!#REF!`). A reference across the lanes' edge reads what
/// it read, except that deleting all of its cells in the lanes on one side
/// of it trims it to the rest (`B6:D6` less `B6:C7` is `D6:D6`). Whole rows
/// and columns are left alone. Text the parser rejects is rewritten as far
/// as it reads (see `rewrite_tokens`).
pub fn shift_cells_references(
    src: &str,
    edit: &LineEdit,
    on_edited_sheet: &dyn Fn(Option<&str>) -> bool,
    lanes: (u32, u32),
) -> String {
    let tokens = rewrite_tokens(src);
    let across_axis = edit.axis.other();
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    let mut i = 0;
    while i < tokens.len() {
        let (sheet, first_at) = match &tokens[i].0 {
            Token::Sheet(name) => (Some(name.as_str()), i + 1),
            _ => (None, i),
        };
        let Some((reference, last)) = RangeText::at(&tokens, first_at) else {
            i += 1;
            continue;
        };
        let range = reference.range();
        let (lo, hi) = (across_axis.of(range.start), across_axis.of(range.end));
        let skip = !on_edited_sheet(sheet)
            || range.is_whole_columns()
            || range.is_whole_rows()
            || hi < lanes.0
            || lo > lanes.1;
        let text = if skip {
            None
        } else if lanes.0 <= lo && hi <= lanes.1 {
            Some(
                reference
                    .adjusted(edit)
                    .map_or_else(|| CellError::Ref.to_string(), |r| r.to_string()),
            )
        } else {
            let (a, b) = (edit.axis.of(range.start), edit.axis.of(range.end));
            let gone = !edit.insert && edit.start <= a && b < edit.start + edit.count;
            let trim = if !gone {
                None
            } else if lanes.0 <= lo {
                Some((lo, lanes.1 + 1))
            } else if hi <= lanes.1 {
                Some((hi, lanes.0 - 1))
            } else {
                None
            };
            trim.map(|(from, to)| reference.with_across(across_axis, from, to).to_string())
        };
        if let Some(text) = text {
            out.push_str(&src[copied..tokens[first_at].1]);
            out.push_str(&text);
            copied = tokens[last].2;
        }
        i = last + 1;
    }
    out.push_str(&src[copied..]);
    out
}

/// How far the relative parts of each end of each reference in formula
/// text written for `at` lie from it, as `(rows, cols)`: `None` for a part
/// that is `$`-absolute or that a whole line does not have. Text that does
/// not tokenize has none.
pub fn relative_offsets(src: &str, at: CellRef) -> Vec<(Option<i64>, Option<i64>)> {
    let Ok(tokens) = tokenize(src) else {
        return Vec::new();
    };
    let off = |line: u32, from: u32| i64::from(line) - i64::from(from);
    let end = |e: EndText| match e {
        EndText::Cell(r) => (
            (!r.row_abs).then(|| off(r.at.row, at.row)),
            (!r.col_abs).then(|| off(r.at.col, at.col)),
        ),
        EndText::Col { col, abs } => (None, (!abs).then(|| off(col, at.col))),
        EndText::Row { row, abs } => ((!abs).then(|| off(row, at.row)), None),
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        match RangeText::at(&tokens, i) {
            Some((reference, last)) => {
                out.push(end(reference.first));
                out.extend(reference.second.map(end));
                i = last + 1;
            }
            None => i += 1,
        }
    }
    out
}

/// Rewrites a chart's formula for rows or columns inserted or deleted
/// (`lanes`: `None`), or for cells inserted or deleted in `lanes` only
/// (see [`shift_cells_references`]), as Excel rewrites a chart's ranges:
/// as [`adjust_references`] and [`shift_cells_references`] do, but a
/// reference whose cells are gone keeps its sheet prefix (`Data!#REF!`).
pub fn adjust_series_references(
    src: &str,
    edit: &LineEdit,
    on_edited_sheet: &dyn Fn(Option<&str>) -> bool,
    lanes: Option<(u32, u32)>,
) -> String {
    match lanes {
        None => adjust_references_where(src, edit, on_edited_sheet, &|_| true, true),
        Some(lanes) => shift_cells_references(src, edit, on_edited_sheet, lanes),
    }
}

/// [`adjust_references`] for the references `keep` accepts; with
/// `keep_prefix`, a reference that is gone keeps its sheet prefix.
fn adjust_references_where(
    src: &str,
    edit: &impl LinesMap,
    on_edited_sheet: &dyn Fn(Option<&str>) -> bool,
    keep: &dyn Fn(CellRange) -> bool,
    keep_prefix: bool,
) -> String {
    let tokens = rewrite_tokens(src);
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    let mut i = 0;
    while i < tokens.len() {
        let (sheet, first_at) = match &tokens[i].0 {
            Token::Sheet(name) => (Some(name.as_str()), i + 1),
            _ => (None, i),
        };
        let Some((reference, last)) = RangeText::at(&tokens, first_at) else {
            i += 1;
            continue;
        };
        if !on_edited_sheet(sheet) || !keep(reference.range()) {
            i = last + 1;
            continue;
        }
        let text = reference.adjusted(edit).map(|r| r.to_string());
        // A reference that is gone takes its sheet prefix with it, unless
        // the prefix is kept.
        let start = match text {
            Some(_) => tokens[first_at].1,
            None if keep_prefix => tokens[first_at].1,
            None => tokens[i].1,
        };
        out.push_str(&src[copied..start]);
        out.push_str(&text.unwrap_or_else(|| CellError::Ref.to_string()));
        copied = tokens[last].2;
        i = last + 1;
    }
    out.push_str(&src[copied..]);
    out
}

/// Rewrites formula text (without its `=`) after cells were cut from
/// `source` and pasted `delta` rows and columns away, as Excel does:
/// references to the moved cells follow them. `on_source_sheet` says
/// whether a sheet prefix (`None`: unqualified) names the cut's source
/// sheet from this formula's point of view. A reference that moves is
/// written with `dest_prefix` (`None`: unqualified, the destination being
/// this formula's own sheet). When the formula itself is one of the moved
/// cells landing on another sheet, `stay_prefix` names its old sheet, so
/// unqualified references to cells that did not move keep pointing at
/// them. A range moves only when all of it was cut. Text the parser
/// rejects is rewritten as far as it reads (see `rewrite_tokens`).
pub fn move_references(
    src: &str,
    on_source_sheet: &dyn Fn(Option<&str>) -> bool,
    source: CellRange,
    delta: (i64, i64),
    dest_prefix: Option<&str>,
    stay_prefix: Option<&str>,
) -> String {
    move_references_over(
        src,
        on_source_sheet,
        source,
        delta,
        dest_prefix,
        stay_prefix,
        None,
        false,
    )
}

/// Rewrites a chart's formula after cells were cut from `source` and
/// pasted `delta` rows and columns away, as Excel rewrites a chart's
/// ranges: as [`move_references`] does, each moved reference written with
/// `dest_prefix`, and a reference that does not move but lies wholly in
/// the cells pasted over (`dest`, on the sheet `on_dest_sheet` says)
/// becomes `#REF!`, keeping its sheet prefix (`Data!#REF!`).
pub fn move_series_references(
    src: &str,
    on_source_sheet: &dyn Fn(Option<&str>) -> bool,
    source: CellRange,
    delta: (i64, i64),
    dest_prefix: &str,
    on_dest_sheet: &dyn Fn(Option<&str>) -> bool,
    dest: CellRange,
) -> String {
    move_references_over(
        src,
        on_source_sheet,
        source,
        delta,
        Some(dest_prefix),
        None,
        Some((on_dest_sheet, dest)),
        false,
    )
}

/// Rewrites formula text (without its `=`) after cells were cut from
/// `source` and pasted over `dest`, as Excel rewrites a formula: as
/// [`move_references`] does, and besides
///
/// - a reference that does not move and lies wholly in the cells pasted
///   over becomes `#REF!`, keeping its sheet prefix;
/// - a range the pasted cells cut into from outside, across its whole
///   width, ends where they begin (`B1:B5` with cells pasted over
///   `B5:B6` is `B1:B4`);
/// - a range whose first or last rows (or columns) were cut, across its
///   whole width, follows them along that line: it grows when they move
///   away from it (`B1:B5` with `B5` moved to `B8` is `B1:B8`), keeps
///   the rest when they move into it (`B5:B10` is `B6:B10`), and stays
///   as it is when they go past its other end; cut to another sheet, it
///   keeps the rest.
///
/// `on_dest_sheet` says whether a sheet prefix names the sheet pasted
/// to. Read from Excel case by case (`tests/oracle/cut-over.txt`).
#[allow(clippy::too_many_arguments)]
pub fn move_references_onto(
    src: &str,
    on_source_sheet: &dyn Fn(Option<&str>) -> bool,
    source: CellRange,
    delta: (i64, i64),
    dest_prefix: Option<&str>,
    stay_prefix: Option<&str>,
    on_dest_sheet: &dyn Fn(Option<&str>) -> bool,
    dest: CellRange,
) -> String {
    move_references_over(
        src,
        on_source_sheet,
        source,
        delta,
        dest_prefix,
        stay_prefix,
        Some((on_dest_sheet, dest)),
        true,
    )
}

/// The cells a paste lands on, and whether a sheet prefix names their
/// sheet (see [`move_series_references`]).
type PastedOver<'a> = (&'a dyn Fn(Option<&str>) -> bool, CellRange);

/// What a cut and paste makes of a reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Landing {
    Same,
    /// All of it was cut: it follows the cells.
    Moved,
    /// All of it was pasted over.
    Lost,
    /// A range that now covers these cells.
    Now(CellRange),
}

/// What becomes of the lines `range` spans (`(first, last)`) when the
/// lines `cut` of it move by `by` along their axis, the cut being as
/// wide as the range: `None` when the range keeps its lines. The rules
/// are fitted to what Excel did in the cases of
/// `tests/oracle/cut-over.txt`; it documents none.
fn edge_moved(range: (u32, u32), cut: (u32, u32), by: i64) -> Option<(u32, u32)> {
    let (first, last) = (range.0.max(cut.0), range.1.min(cut.1));
    if first > last || by == 0 {
        return None;
    }
    let (top, bottom) = (first == range.0, last == range.1);
    // All of it moves with the cells; a cut out of its middle is nothing
    // to it.
    if top == bottom {
        return None;
    }
    let to = |line: u32| u32::try_from(i64::from(line) + by).ok();
    let moved = (to(first)?, to(last)?);
    let rest = if top {
        (last + 1, range.1)
    } else {
        (range.0, first - 1)
    };
    // Cut along with lines beyond the range, its end goes where they go.
    let beyond = if top {
        cut.0 < range.0
    } else {
        cut.1 > range.1
    };
    let followed = if top {
        (moved.0, range.1)
    } else {
        (range.0, moved.1)
    };
    if beyond && followed.0 <= followed.1 {
        return Some(followed);
    }
    // Past the other end, and landing clear of what stays: Excel leaves
    // the range as it was.
    let landing = (to(cut.0)?, to(cut.1)?);
    let clear = landing.1 < rest.0 || rest.1 < landing.0;
    let past = if top {
        moved.0 > range.1
    } else {
        moved.1 < range.0
    };
    if past && clear {
        return None;
    }
    Some((rest.0.min(moved.0), rest.1.max(moved.1)))
}

/// The lines of `range` left when the lines `cut` go to another sheet,
/// the cut being as wide as the range: `None` unless they are its first
/// or its last.
fn edge_left(range: (u32, u32), cut: (u32, u32)) -> Option<(u32, u32)> {
    let (first, last) = (range.0.max(cut.0), range.1.min(cut.1));
    if first > last {
        return None;
    }
    match (first == range.0, last == range.1) {
        (true, false) => Some((last + 1, range.1)),
        (false, true) => Some((range.0, first - 1)),
        _ => None,
    }
}

/// The lines of `range` left when cells are pasted over the lines
/// `over`, as wide as the range: those the paste reaches from outside
/// are lost to it. `None` when the range keeps its lines.
fn edge_cut(range: (u32, u32), over: (u32, u32)) -> Option<(u32, u32)> {
    if over.0 < range.0 && range.0 <= over.1 && over.1 < range.1 {
        Some((over.1 + 1, range.1))
    } else if range.0 < over.0 && over.0 <= range.1 && range.1 < over.1 {
        Some((range.0, over.0 - 1))
    } else {
        None
    }
}

/// What becomes of a reference to `range` when cells are cut from
/// `source` (given when the reference is to the sheet cut from) and
/// pasted `delta` away over `dest` (given when it is to the sheet pasted
/// to). See [`move_references_onto`].
fn landing(
    range: CellRange,
    source: Option<CellRange>,
    delta: (i64, i64),
    dest: Option<CellRange>,
) -> Landing {
    let within = |outer: CellRange| outer.contains(range.start) && outer.contains(range.end);
    if source.is_some_and(within) {
        return Landing::Moved;
    }
    let rows = |r: CellRange| (r.start.row, r.end.row);
    let cols = |r: CellRange| (r.start.col, r.end.col);
    let spans = |outer: (u32, u32), inner: (u32, u32)| outer.0 <= inner.0 && inner.1 <= outer.1;
    let with_rows = |(first, last): (u32, u32)| {
        CellRange::new(
            CellRef::new(first, range.start.col),
            CellRef::new(last, range.end.col),
        )
    };
    let with_cols = |(first, last): (u32, u32)| {
        CellRange::new(
            CellRef::new(range.start.row, first),
            CellRef::new(range.end.row, last),
        )
    };
    // One cell moves or is lost whole, and whole lines are not cut into.
    let edged = range.start != range.end && !range.is_whole_rows() && !range.is_whole_columns();
    if let (true, Some(source)) = (edged, source) {
        let down = spans(cols(source), cols(range));
        let across = spans(rows(source), rows(range));
        let now = match dest {
            Some(_) if down && delta.1 == 0 => {
                edge_moved(rows(range), rows(source), delta.0).map(with_rows)
            }
            Some(_) if across && delta.0 == 0 => {
                edge_moved(cols(range), cols(source), delta.1).map(with_cols)
            }
            Some(_) => None,
            None if down => edge_left(rows(range), rows(source)).map(with_rows),
            None if across => edge_left(cols(range), cols(source)).map(with_cols),
            None => None,
        };
        if let Some(now) = now {
            return Landing::Now(now);
        }
    }
    let Some(dest) = dest else {
        return Landing::Same;
    };
    if within(dest) {
        return Landing::Lost;
    }
    // A range some of whose cells were cut is not cut into as well.
    let cut = source.is_some_and(|s| s.intersection(&range).is_some());
    if edged && !cut {
        let now = if spans(cols(dest), cols(range)) {
            edge_cut(rows(range), rows(dest)).map(with_rows)
        } else if spans(rows(dest), rows(range)) {
            edge_cut(cols(range), cols(dest)).map(with_cols)
        } else {
            None
        };
        if let Some(now) = now {
            return Landing::Now(now);
        }
    }
    Landing::Same
}

/// [`move_references`], and with `over`, references wholly in the cells
/// pasted over become `#REF!` (see [`move_series_references`]); with
/// `edges`, ranges cut into are rewritten as [`move_references_onto`]
/// says.
#[allow(clippy::too_many_arguments)]
fn move_references_over(
    src: &str,
    on_source_sheet: &dyn Fn(Option<&str>) -> bool,
    source: CellRange,
    delta: (i64, i64),
    dest_prefix: Option<&str>,
    stay_prefix: Option<&str>,
    over: Option<PastedOver<'_>>,
    edges: bool,
) -> String {
    let tokens = rewrite_tokens(src);
    let prefixed = |prefix: Option<&str>, text: String| match prefix {
        Some(name) => format!("{}!{text}", quote_sheet_name(name)),
        None => text,
    };
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    let mut i = 0;
    while i < tokens.len() {
        let (sheet, first_at) = match &tokens[i].0 {
            Token::Sheet(name) => (Some(name.as_str()), i + 1),
            _ => (None, i),
        };
        let Some((reference, last)) = RangeText::at(&tokens, first_at) else {
            i += 1;
            continue;
        };
        let (start, end) = (tokens[i].1, tokens[last].2);
        let range = reference.range();
        let inside = source.contains(range.start) && source.contains(range.end);
        let moved = on_source_sheet(sheet) && inside;
        let lost = over.is_some_and(|(on_dest, dest)| {
            on_dest(sheet) && dest.contains(range.start) && dest.contains(range.end)
        });
        // As Excel rewrites a formula: ranges cut into at an edge too.
        let landed = if edges {
            let source = on_source_sheet(sheet).then_some(source);
            let dest = over.and_then(|(on_dest, dest)| on_dest(sheet).then_some(dest));
            landing(range, source, delta, dest)
        } else if moved {
            Landing::Moved
        } else if lost {
            Landing::Lost
        } else {
            Landing::Same
        };
        let (start, text) = if landed == Landing::Moved {
            let body = reference.translated(delta.0, delta.1).to_string();
            (start, Some(prefixed(dest_prefix, body)))
        } else if landed == Landing::Lost {
            (tokens[first_at].1, Some(CellError::Ref.to_string()))
        } else if let Landing::Now(now) = landed {
            let body = reference.onto(now).to_string();
            match (sheet, stay_prefix) {
                (None, Some(_)) => (start, Some(prefixed(stay_prefix, body))),
                _ => (tokens[first_at].1, Some(body)),
            }
        } else if sheet.is_none() && stay_prefix.is_some() {
            let body = src[tokens[first_at].1..end].to_owned();
            (start, Some(prefixed(stay_prefix, body)))
        } else {
            (start, None)
        };
        if let Some(text) = text {
            out.push_str(&src[copied..start]);
            out.push_str(&text);
            copied = end;
        }
        i = last + 1;
    }
    out.push_str(&src[copied..]);
    out
}

/// Looks up a sheet by name (case-insensitively) while parsing.
pub type SheetLookup<'a> = &'a dyn Fn(&str) -> Option<SheetId>;

/// Longest formula text Excel accepts, in characters.
pub(crate) const MAX_FORMULA_CHARS: usize = 8192;
/// How deep function calls may nest.
const MAX_NESTING: usize = 64;
/// How deep brackets may be inside one another: Excel's own limit.
const MAX_BRACKETS: usize = 256;
/// How many signs of a formula may have another right after them. Excel
/// takes thousands in a row, but each is a level of a tree that is walked
/// on the stack. As many references may have only a space between them:
/// Excel takes 1,024 of those and refuses 2,000.
const MAX_SIGNS: usize = 1024;
/// Most arguments one call may take.
const MAX_ARGS: usize = 255;

/// Whether an expression can stand on a side of `:`. A sign gives a
/// value, though Excel takes `+A1` for a reference elsewhere.
fn may_be_range_end(expr: &Expr) -> bool {
    !matches!(expr, Expr::Unary(..)) && super::reference_arguments::may_be_reference(expr)
}

struct Parser<'a> {
    tokens: Vec<Spanned>,
    pos: usize,
    end: usize,
    sheets: SheetLookup<'a>,
    /// How many function calls the parser is inside.
    depth: usize,
    /// How many brackets it is inside.
    brackets: usize,
    /// How many signs were read that have another right after them.
    signs: usize,
    /// The byte span of every node built, in the order they were built:
    /// children before parents, so a post-order walk of the result lines
    /// up with it.
    spans: Vec<Range<usize>>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos).map(|(t, _, _)| t)
    }

    /// Records the span of a node just built, from `start` to the end of
    /// the last token consumed.
    fn node(&mut self, expr: Expr, start: usize) -> Expr {
        let end = match self.pos.checked_sub(1).and_then(|i| self.tokens.get(i)) {
            Some((_, _, end)) => (*end).max(start),
            None => start,
        };
        self.spans.push(start..end);
        expr
    }

    /// Whether whitespace separates the next token from the one before.
    fn gap_before(&self) -> bool {
        self.pos > 0
            && self
                .tokens
                .get(self.pos)
                .is_some_and(|t| t.1 > self.tokens[self.pos - 1].2)
    }

    /// Whole columns `A:C` or rows `2:5` starting at token `i`, consuming
    /// them when they are there.
    fn whole_lines(&mut self, i: usize) -> Option<CellRange> {
        let range = whole_lines_at(&self.tokens, i)?;
        self.pos = i + 3;
        Some(range)
    }

    fn offset(&self) -> usize {
        self.tokens.get(self.pos).map_or(self.end, |(_, at, _)| *at)
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.pos).map(|(t, _, _)| t.clone());
        self.pos += 1;
        token
    }

    fn eat_op(&mut self, ops: &[&'static str]) -> Option<&'static str> {
        match self.peek() {
            Some(Token::Op(op)) if ops.contains(op) => {
                let op = *op;
                self.pos += 1;
                Some(op)
            }
            _ => None,
        }
    }

    fn unexpected<T>(&self) -> Result<T, FormulaError> {
        match self.peek() {
            Some(t) => err(format!("Unexpected {}", t.describe()), self.offset()),
            None => err("Formula is incomplete", self.end),
        }
    }

    fn binary_level(
        &mut self,
        ops: &[&'static str],
        next: fn(&mut Self) -> Result<Expr, FormulaError>,
    ) -> Result<Expr, FormulaError> {
        let start = self.offset();
        let mut lhs = next(self)?;
        while let Some(op) = self.eat_op(ops) {
            let rhs = next(self)?;
            let expr = Expr::Binary(BinaryOp::from_symbol(op), Box::new(lhs), Box::new(rhs));
            lhs = self.node(expr, start);
        }
        Ok(lhs)
    }

    fn expr(&mut self) -> Result<Expr, FormulaError> {
        self.binary_level(&["=", "<>", "<", ">", "<=", ">="], Self::concat)
    }

    fn concat(&mut self) -> Result<Expr, FormulaError> {
        self.binary_level(&["&"], Self::additive)
    }

    fn additive(&mut self) -> Result<Expr, FormulaError> {
        self.binary_level(&["+", "-"], Self::term)
    }

    fn term(&mut self) -> Result<Expr, FormulaError> {
        self.binary_level(&["*", "/"], Self::power)
    }

    fn power(&mut self) -> Result<Expr, FormulaError> {
        self.binary_level(&["^"], Self::unary)
    }

    fn unary(&mut self) -> Result<Expr, FormulaError> {
        let start = self.offset();
        match self.eat_op(&["-", "+"]) {
            Some("-") => {
                self.another_sign(&[Token::Op("-"), Token::Op("+")])?;
                let inner = self.unary()?;
                Ok(self.node(Expr::Unary(UnaryOp::Neg, Box::new(inner)), start))
            }
            Some(_) => {
                self.another_sign(&[Token::Op("-"), Token::Op("+")])?;
                let inner = self.unary()?;
                Ok(self.node(Expr::Unary(UnaryOp::Plus, Box::new(inner)), start))
            }
            None => self.postfix(),
        }
    }

    /// Counts the sign just read if one of `more` comes right after it.
    fn another_sign(&mut self, more: &[Token]) -> Result<(), FormulaError> {
        if self.peek().is_some_and(|next| more.contains(next)) {
            self.signs += 1;
        }
        if self.signs > MAX_SIGNS {
            return err("The formula has too many signs in a row", self.offset());
        }
        Ok(())
    }

    fn postfix(&mut self) -> Result<Expr, FormulaError> {
        let start = self.offset();
        let mut expr = self.intersection()?;
        while self.eat_op(&["%"]).is_some() {
            self.another_sign(&[Token::Op("%")])?;
            expr = self.node(Expr::Unary(UnaryOp::Percent, Box::new(expr)), start);
        }
        Ok(expr)
    }

    /// References with only a space between them intersect: `A1:B5 B3:C9`.
    fn intersection(&mut self) -> Result<Expr, FormulaError> {
        let start = self.offset();
        let mut expr = self.implicit()?;
        let starts_reference = |this: &Self| match this.peek() {
            Some(Token::Ident(_) | Token::Param(_) | Token::Sheet(_) | Token::LParen) => true,
            // Whole rows, `2:5`.
            Some(Token::Number(_)) => {
                matches!(this.tokens.get(this.pos + 1), Some((Token::Colon, _, _)))
            }
            _ => false,
        };
        let mut joined = 0;
        while self.gap_before() && starts_reference(self) {
            joined += 1;
            if joined > MAX_SIGNS {
                return err(
                    "The formula has too many references in a row",
                    self.offset(),
                );
            }
            let rhs = self.implicit()?;
            expr = self.node(Expr::Intersect(Box::new(expr), Box::new(rhs)), start);
        }
        Ok(expr)
    }

    /// `@` before a reference, name or call: the one value of it in the
    /// formula's own row or column, which files store as `SINGLE(...)`.
    fn implicit(&mut self) -> Result<Expr, FormulaError> {
        let start = self.offset();
        if self.peek() == Some(&Token::At) {
            self.pos += 1;
            self.another_sign(&[Token::At])?;
            let inner = self.implicit()?;
            return Ok(self.node(Expr::Call("SINGLE".into(), [inner].into()), start));
        }
        self.ranges()
    }

    /// References joined by `:`, which binds tighter than any other
    /// operator: `Sheet1!A1:INDEX(Sheet1!A:A, 9)`, `(A1):Total`,
    /// `A1:B2:C3`. A range between two cells, `A1:B2`, is one reference
    /// and is read whole by [`Self::primary`]. Excel refuses a formula
    /// where either side cannot be a reference.
    fn ranges(&mut self) -> Result<Expr, FormulaError> {
        const AFTER_COLON: &str = "Expected a cell reference after \":\"";
        let start = self.offset();
        let mut expr = self.primary()?;
        if self.peek() == Some(&Token::Colon) && !may_be_range_end(&expr) {
            return err("Expected a cell reference before \":\"", start);
        }
        while self.peek() == Some(&Token::Colon) {
            self.pos += 1;
            let end_at = self.offset();
            let end = match self.peek() {
                // `A1:@B5`: the `@` takes the ranges after it.
                Some(Token::At) => self.implicit()?,
                Some(Token::RParen | Token::Comma | Token::Colon | Token::Op(_)) | None => {
                    return err(AFTER_COLON, end_at);
                }
                Some(_) => self.primary()?,
            };
            if !may_be_range_end(&end) {
                return err(AFTER_COLON, end_at);
            }
            expr = self.node(Expr::RangeOf(Box::new(expr), Box::new(end)), start);
        }
        Ok(expr)
    }

    /// The cell a `:` here leads to, consumed with it; `None` when what
    /// follows is no `:`, or a reference still to be worked out.
    fn plain_end(&mut self) -> Option<CellRef> {
        if self.peek() != Some(&Token::Colon) {
            return None;
        }
        let Some((Token::Ident(end), _, _)) = self.tokens.get(self.pos + 1) else {
            return None;
        };
        if matches!(self.tokens.get(self.pos + 2), Some((Token::LParen, _, _))) {
            return None;
        }
        let end = parse_cell_ref(end)?;
        self.pos += 2;
        Some(end)
    }

    /// `area` (built from `at`), or with a `#` after it the array spilled
    /// from it, as in `A1:B2#`: no cell anchors one, which is `#REF!`.
    fn area_spill(&mut self, area: Expr, at: usize) -> Expr {
        if self.peek() != Some(&Token::Hash) {
            return area;
        }
        self.pos += 1;
        self.node(Expr::Call("ANCHORARRAY".into(), [area].into()), at)
    }

    fn primary(&mut self) -> Result<Expr, FormulaError> {
        let at = self.offset();
        let Some(token) = self.peek().cloned() else {
            return self.unexpected();
        };
        self.pos += 1;
        match token {
            Token::Number(n) => {
                let expr = match self.whole_lines(self.pos - 1) {
                    Some(rows) => Expr::Range(rows),
                    None => Expr::Number(n),
                };
                Ok(self.node(expr, at))
            }
            Token::Text(s) => Ok(self.node(Expr::Text(s), at)),
            Token::Error(e) => Ok(self.node(Expr::Error(e), at)),
            Token::LParen => {
                if self.brackets >= MAX_BRACKETS {
                    return err(
                        format!("Brackets can nest at most {MAX_BRACKETS} levels deep"),
                        at,
                    );
                }
                self.brackets += 1;
                // `(A1:B2, D4)`: references joined into one.
                let mut parts = vec![self.expr()?];
                while self.peek() == Some(&Token::Comma) {
                    self.pos += 1;
                    parts.push(self.expr()?);
                }
                self.brackets -= 1;
                match self.next() {
                    Some(Token::RParen) if parts.len() == 1 => Ok(parts.pop().expect("one part")),
                    Some(Token::RParen) => Ok(self.node(Expr::Union(parts.into()), at)),
                    _ => err("Missing closing parenthesis", at),
                }
            }
            Token::Ident(name) => self.identifier(name, at),
            Token::Param(name) => Ok(self.node(Expr::Name(name), at)),
            Token::Sheet(name) => self.sheet_reference(&name, at),
            Token::LBrace => self.array(at),
            // `[@Q1]`: a structured reference into the table around the cell.
            Token::Bracket(inner) => {
                let Some(sref) = StructuredRef::parse(None, &inner) else {
                    return err("Invalid structured reference", at);
                };
                Ok(self.node(Expr::Structured(Box::new(sref)), at))
            }
            _ => {
                self.pos -= 1;
                self.unexpected()
            }
        }
    }

    /// An array constant after its `{`: values separated by `,` within a
    /// row and `;` between rows, every row as long as the first.
    fn array(&mut self, at: usize) -> Result<Expr, FormulaError> {
        let mut rows = vec![Vec::new()];
        loop {
            let item_at = self.offset();
            let negative = match self.eat_op(&["-", "+"]) {
                Some(op) => op == "-",
                None => false,
            };
            let item = match (self.next(), negative) {
                (Some(Token::Number(n)), _) => Expr::Number(if negative { -n } else { n }),
                (Some(Token::Text(s)), false) => Expr::Text(s),
                (Some(Token::Error(e)), false) => Expr::Error(e),
                (Some(Token::Ident(s)), false) if s.eq_ignore_ascii_case("TRUE") => {
                    Expr::Bool(true)
                }
                (Some(Token::Ident(s)), false) if s.eq_ignore_ascii_case("FALSE") => {
                    Expr::Bool(false)
                }
                _ => {
                    return err(
                        "Arrays can only hold numbers, text, TRUE, FALSE and errors",
                        item_at,
                    );
                }
            };
            let item = self.node(item, item_at);
            rows.last_mut().expect("never empty").push(item);
            match self.next() {
                Some(Token::Comma) => {}
                Some(Token::Semicolon) => rows.push(Vec::new()),
                Some(Token::RBrace) => break,
                _ => return err("Missing \"}\" at the end of the array", at),
            }
        }
        if rows.iter().any(|r| r.len() != rows[0].len()) {
            return err("Every row of an array needs as many values", at);
        }
        Ok(self.node(Expr::Array(rows), at))
    }

    /// `Sheet2!A1`, `'My Sheet'!A1:B2`, `Sheet1:Sheet3!A1` or `Sheet2!Name`,
    /// after the sheet prefix.
    fn sheet_reference(&mut self, name: &str, at: usize) -> Result<Expr, FormulaError> {
        // `[1]Sheet1` or `[Budget.xlsx]Sheet1`: another workbook. A name
        // without brackets is one only if no sheet here has it.
        if (name.contains('[') || (self.sheets)(name).is_none())
            && let Some((book, sheet)) = split_prefix(name)
        {
            return self.external_reference(name, book, sheet, at);
        }
        // `Data!#REF!`: cells deleted by Delete Cells, as Excel writes it.
        if let Some(Token::Error(e)) = self.peek().cloned() {
            self.pos += 1;
            return Ok(self.node(Expr::Error(e), at));
        }
        let (first, last) = match (self.sheets)(name) {
            Some(sheet) => (sheet, sheet),
            None => {
                // A run of sheets, `Sheet1:Sheet3`.
                let span = name
                    .split_once(':')
                    .and_then(|(a, b)| Some(((self.sheets)(a)?, (self.sheets)(b)?)));
                match span {
                    Some(span) => span,
                    None => return err(format!("There is no sheet named \"{name}\""), at),
                }
            }
        };
        let ref_at = self.offset();
        let sheet_ref = |range: CellRange| {
            if first == last {
                Expr::SheetRef(first, range)
            } else {
                Expr::SheetSpan(first, last, range)
            }
        };
        if let Some(range) = self.whole_lines(self.pos) {
            return Ok(self.node(sheet_ref(range), at));
        }
        let Some(Token::Ident(text)) = self.peek().cloned() else {
            return err(
                format!("Expected a cell reference after \"{name}!\""),
                ref_at,
            );
        };
        self.pos += 1;
        let Some(start) = parse_cell_ref(&text) else {
            // A defined name on that sheet.
            if first != last {
                return err(format!("Invalid reference \"{text}\""), ref_at);
            }
            // `Sheet2!AddOne(3)`: the LAMBDA it holds, called. A function of
            // Excel's own takes no sheet.
            let callable = !functions::is_function(&text.to_ascii_uppercase());
            let mut expr = self.node(Expr::SheetName(first, text.into()), at);
            while callable && self.peek() == Some(&Token::LParen) {
                self.pos += 1;
                let args = self.nested(|this| this.arg_list("the call", at, false))?;
                expr = self.node(Expr::Apply(Box::new(expr), args), at);
            }
            return Ok(expr);
        };
        if self.peek() == Some(&Token::Hash) {
            self.pos += 1;
            if first != last {
                return err("A spill reference cannot span sheets", ref_at);
            }
            return Ok(self.node(Expr::Spill(Some(first), start), at));
        }
        let range = self.range_from(start);
        let area = self.node(sheet_ref(range), at);
        Ok(self.area_spill(area, at))
    }

    /// Cells of `sheet` of another workbook, or one of its names, after
    /// the prefix `name`.
    fn external_reference(
        &mut self,
        name: &str,
        book: String,
        sheet: Option<&str>,
        at: usize,
    ) -> Result<Expr, FormulaError> {
        if let Some(Token::Error(e)) = self.peek().cloned() {
            self.pos += 1;
            return Ok(self.node(Expr::Error(e), at));
        }
        let ref_at = self.offset();
        let lines = sheet.and_then(|_| self.whole_lines(self.pos));
        let range = match (lines, sheet) {
            (Some(range), _) => range,
            (None, _) => {
                let Some(Token::Ident(text)) = self.peek().cloned() else {
                    return err(
                        format!("Expected a cell reference after \"{name}!\""),
                        ref_at,
                    );
                };
                self.pos += 1;
                if sheet.is_none() {
                    let name = super::ExternalName { book, name: text };
                    return Ok(self.node(Expr::ExternalName(Box::new(name)), at));
                }
                let Some(start) = parse_cell_ref(&text) else {
                    return err(format!("Invalid reference \"{text}\""), ref_at);
                };
                self.range_from(start)
            }
        };
        let external = super::ExternalRef {
            book,
            sheet: sheet.unwrap_or_default().to_owned(),
            range,
        };
        Ok(self.node(Expr::External(Box::new(external)), at))
    }

    /// A single cell, or a range if `:` and another cell follow.
    fn range_from(&mut self, start: CellRef) -> CellRange {
        match self.plain_end() {
            Some(end) => CellRange::new(start, end),
            None => CellRange::single(start),
        }
    }

    fn identifier(&mut self, name: String, at: usize) -> Result<Expr, FormulaError> {
        if self.peek() == Some(&Token::LParen) {
            self.pos += 1;
            let call = self.call(name.to_ascii_uppercase(), at)?;
            let mut expr = self.node(call, at);
            // `LAMBDA(x, x+1)(2)` or `f(1)(2)`: the result called in turn.
            while self.peek() == Some(&Token::LParen) {
                let callable = match &expr {
                    Expr::Call(n, _) => n == "LAMBDA" || !functions::is_function(n),
                    Expr::Apply(..) => true,
                    _ => false,
                };
                if !callable {
                    return err(
                        "Only a LAMBDA, or a name or parameter holding one, can be called",
                        self.offset(),
                    );
                }
                self.pos += 1;
                let args = self.nested(|this| this.arg_list("the call", at, false))?;
                expr = self.node(Expr::Apply(Box::new(expr), args), at);
            }
            return Ok(expr);
        }
        if let Some(Token::Bracket(inner)) = self.peek().cloned() {
            // `Sales[Q1]`: a structured reference into a table.
            let bracket_at = self.offset();
            self.pos += 1;
            let Some(sref) = StructuredRef::parse(Some(name), &inner) else {
                return err("Invalid structured reference", bracket_at);
            };
            return Ok(self.node(Expr::Structured(Box::new(sref)), at));
        }
        if let Some(start) = parse_cell_ref(&name) {
            if self.peek() == Some(&Token::Hash) {
                self.pos += 1;
                return Ok(self.node(Expr::Spill(None, start), at));
            }
            return Ok(match self.plain_end() {
                Some(end) => {
                    let area = self.node(Expr::Range(CellRange::new(start, end)), at);
                    self.area_spill(area, at)
                }
                None => self.node(Expr::Ref(start), at),
            });
        }
        // Whole columns `A:C` and rows `$2:$5`; `A` alone is a name.
        if let Some(range) = self.whole_lines(self.pos - 1) {
            return Ok(self.node(Expr::Range(range), at));
        }
        match name.to_ascii_uppercase().as_str() {
            "TRUE" => Ok(self.node(Expr::Bool(true), at)),
            "FALSE" => Ok(self.node(Expr::Bool(false), at)),
            _ => Ok(self.node(Expr::Name(name), at)),
        }
    }

    fn call(&mut self, name: String, at: usize) -> Result<Expr, FormulaError> {
        self.nested(|this| this.call_args(name, at))
    }

    /// Runs `f` one function-call level deeper, within the nesting limit.
    fn nested<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T, FormulaError>,
    ) -> Result<T, FormulaError> {
        if self.depth >= MAX_NESTING {
            return err(
                format!("Functions can nest at most {MAX_NESTING} levels deep"),
                self.offset(),
            );
        }
        self.depth += 1;
        let result = f(self);
        self.depth -= 1;
        result
    }

    /// The arguments after an opening parenthesis, through the closing one.
    /// In a LAMBDA's list, `[y]` is an optional parameter.
    fn arg_list(&mut self, name: &str, at: usize, lambda: bool) -> Result<Vec<Expr>, FormulaError> {
        let mut args = Vec::new();
        if self.peek() == Some(&Token::RParen) {
            self.pos += 1;
            return Ok(args);
        }
        loop {
            // An omitted argument, as in IF(A1,,1).
            let arg = match self.peek() {
                Some(Token::Comma | Token::RParen) => {
                    let here = self.offset();
                    self.node(Expr::Empty, here)
                }
                Some(Token::Bracket(param)) if lambda => {
                    let here = self.offset();
                    let param = param.clone();
                    self.pos += 1;
                    let is_name = !param.is_empty()
                        && param
                            .chars()
                            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.'))
                        && parse_cell_ref(&param).is_none();
                    if !is_name {
                        return err("Expected a parameter name in brackets", here);
                    }
                    self.node(Expr::Optional(param), here)
                }
                _ => self.expr()?,
            };
            args.push(arg);
            if args.len() > MAX_ARGS {
                return err(
                    format!("A function can take at most {MAX_ARGS} arguments"),
                    at,
                );
            }
            match self.next() {
                Some(Token::Comma) => {}
                Some(Token::RParen) => return Ok(args),
                _ => return err(format!("Missing \")\" after {name} arguments"), at),
            }
        }
    }

    fn call_args(&mut self, name: String, at: usize) -> Result<Expr, FormulaError> {
        let args = self.arg_list(&name, at, name == "LAMBDA")?;
        if name == "LAMBDA" {
            // Every argument but the last names a parameter, once.
            let mut seen: Vec<String> = Vec::new();
            for p in &args[..args.len().saturating_sub(1)] {
                let param = match p {
                    Expr::Name(n) | Expr::Optional(n) => n.to_ascii_uppercase(),
                    _ => return err("LAMBDA parameters must be names", at),
                };
                if seen.contains(&param) {
                    return err(format!("LAMBDA parameter {param} is repeated"), at);
                }
                seen.push(param);
            }
        }
        if let Some((min, max)) = functions::arity(&name) {
            let n = args.len();
            if n < min || max.is_some_and(|max| n > max) {
                let expected = match max {
                    Some(max) if max == min => format!("{min}"),
                    Some(max) => format!("{min} to {max}"),
                    None => format!("at least {min}"),
                };
                let plural = if expected == "1" { "" } else { "s" };
                return err(
                    format!("{name} takes {expected} argument{plural}, got {n}"),
                    at,
                );
            }
        }
        Ok(Expr::Call(name.into(), args.into()))
    }
}

/// Parses formula text, without its leading `=`, for a book with no sheets
/// to refer to: sheet-qualified references are errors.
pub fn parse(src: &str) -> Result<Expr, FormulaError> {
    parse_with(src, &|_| None)
}

/// Parses formula text, without its leading `=`, resolving sheet names in
/// references such as `Sheet2!A1` with `sheets`.
pub fn parse_with(src: &str, sheets: SheetLookup<'_>) -> Result<Expr, FormulaError> {
    parse_spanned(src, sheets).map(|(expr, _)| expr)
}

/// Like [`parse_with`], also returning the byte span of every node of the
/// formula in post-order (children before their parent, left to right),
/// the order a post-order walk of the expression visits them.
pub fn parse_spanned(
    src: &str,
    sheets: SheetLookup<'_>,
) -> Result<(Expr, Vec<Range<usize>>), FormulaError> {
    if src.chars().count() > MAX_FORMULA_CHARS {
        return err(
            format!("A formula can have at most {MAX_FORMULA_CHARS} characters"),
            0,
        );
    }
    let mut parser = Parser {
        tokens: split_qualified_ends(tokenize(src)?, sheets),
        pos: 0,
        end: src.len(),
        sheets,
        depth: 0,
        brackets: 0,
        signs: 0,
        spans: Vec::new(),
    };
    if parser.peek().is_none() {
        return err("Formula is empty", 0);
    }
    let expr = parser.expr()?;
    if parser.peek().is_some() {
        return parser.unexpected();
    }
    Ok((expr, parser.spans))
}

#[cfg(test)]
mod move_tests {
    use super::*;

    fn range(a: &str, b: &str) -> CellRange {
        CellRange::new(a.parse().unwrap(), b.parse().unwrap())
    }

    #[test]
    fn references_to_cut_cells_follow_them() {
        let same_sheet = |p: Option<&str>| p.is_none();
        let src = range("A1", "A2");
        let moved = |text: &str| move_references(text, &same_sheet, src, (0, 2), None, None);
        assert_eq!(moved("A1+A2*B1"), "C1+C2*B1");
        assert_eq!(moved("SUM(A1:A2)+SUM(A1:A3)"), "SUM(C1:C2)+SUM(A1:A3)");
        assert_eq!(moved("$A$1"), "$C$1", "absolute references move too");
        assert_eq!(
            moved("Sheet2!A1"),
            "Sheet2!A1",
            "other sheets are left alone"
        );
        // Moved across sheets, the reference takes the new sheet's name.
        let text = move_references("A1", &same_sheet, src, (0, 0), Some("Data 2"), None);
        assert_eq!(text, "'Data 2'!A1");
        // From the other sheet's point of view, only prefixed refs move,
        // and they lose the prefix when they land on this sheet.
        let from_other = |p: Option<&str>| p == Some("Sheet1");
        let text = move_references("Sheet1!A1+A1", &from_other, src, (1, 0), None, None);
        assert_eq!(text, "A2+A1");
    }

    #[test]
    fn a_moved_formula_keeps_pointing_at_cells_that_stayed() {
        let same_sheet = |p: Option<&str>| p.is_none();
        let src = range("A1", "A1");
        let text = move_references(
            "A1+B1+Other!C1",
            &same_sheet,
            src,
            (0, 0),
            None,
            Some("Sheet1"),
        );
        assert_eq!(text, "A1+Sheet1!B1+Other!C1");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(src: &str) -> Expr {
        parse(src).unwrap_or_else(|e| panic!("{src:?}: {e}"))
    }

    fn a(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn bin(op: BinaryOp, l: Expr, r: Expr) -> Expr {
        Expr::Binary(op, Box::new(l), Box::new(r))
    }

    #[test]
    fn precedence() {
        use BinaryOp::*;
        assert_eq!(
            p("1+2*3"),
            bin(
                Add,
                Expr::Number(1.),
                bin(Mul, Expr::Number(2.), Expr::Number(3.))
            )
        );
        // Prefix minus binds tighter than ^, and ^ is left-associative.
        assert_eq!(
            p("-2^2"),
            bin(
                Pow,
                Expr::Unary(UnaryOp::Neg, Box::new(Expr::Number(2.))),
                Expr::Number(2.)
            )
        );
        assert_eq!(
            p("2^3^2"),
            bin(
                Pow,
                bin(Pow, Expr::Number(2.), Expr::Number(3.)),
                Expr::Number(2.)
            )
        );
        assert_eq!(
            p("1&2=\"12\""),
            bin(
                Eq,
                bin(Concat, Expr::Number(1.), Expr::Number(2.)),
                Expr::Text("12".into())
            )
        );
    }

    #[test]
    fn references_and_calls() {
        assert_eq!(p("$B$2"), Expr::Ref(a("B2")));
        assert_eq!(p("b2:A1"), Expr::Range(CellRange::new(a("A1"), a("B2"))));
        assert_eq!(
            p("sum(A1:A3, 4)"),
            Expr::Call(
                "SUM".into(),
                vec![
                    Expr::Range(CellRange::new(a("A1"), a("A3"))),
                    Expr::Number(4.)
                ]
                .into()
            )
        );
        assert_eq!(
            p("IF(A1,,1)"),
            Expr::Call(
                "IF".into(),
                vec![Expr::Ref(a("A1")), Expr::Empty, Expr::Number(1.)].into()
            )
        );
        assert_eq!(p("foo"), Expr::Name("foo".into()));
        assert_eq!(p("XFE1"), Expr::Name("XFE1".into()));
        assert_eq!(p("true"), Expr::Bool(true));
    }

    #[test]
    fn whole_columns_rows_union_intersection_and_computed_ranges() {
        let cols = |a: u32, b: u32| Expr::Range(CellRange::columns(a, b));
        let rows = |a: u32, b: u32| Expr::Range(CellRange::rows_span(a, b));
        assert_eq!(p("A:A"), cols(0, 0));
        assert_eq!(p("$C:A"), cols(0, 2));
        assert_eq!(p("1:1"), rows(0, 0));
        assert_eq!(p("$2:5"), rows(1, 4));
        assert_eq!(
            p("SUM(B:B)"),
            Expr::Call("SUM".into(), vec![cols(1, 1)].into())
        );
        assert_eq!(p("A"), Expr::Name("A".into()), "a lone column is a name");
        assert_eq!(
            p("(A1:B2,D4)"),
            Expr::Union(
                vec![
                    Expr::Range(CellRange::new(a("A1"), a("B2"))),
                    Expr::Ref(a("D4"))
                ]
                .into()
            )
        );
        assert_eq!(
            p("A1:B5 B3:C9"),
            Expr::Intersect(
                Box::new(Expr::Range(CellRange::new(a("A1"), a("B5")))),
                Box::new(Expr::Range(CellRange::new(a("B3"), a("C9"))))
            )
        );
        assert_eq!(
            p("SUM(A:A 2:2)"),
            Expr::Call(
                "SUM".into(),
                vec![Expr::Intersect(Box::new(cols(0, 0)), Box::new(rows(1, 1)))].into()
            )
        );
        assert_eq!(
            p("A1:INDEX(B1:B9,3)"),
            Expr::RangeOf(
                Box::new(Expr::Ref(a("A1"))),
                Box::new(Expr::Call(
                    "INDEX".into(),
                    vec![
                        Expr::Range(CellRange::new(a("B1"), a("B9"))),
                        Expr::Number(3.)
                    ]
                    .into()
                ))
            )
        );
        assert_eq!(
            p("OFFSET(A1,1,0):C5"),
            Expr::RangeOf(
                Box::new(Expr::Call(
                    "OFFSET".into(),
                    vec![Expr::Ref(a("A1")), Expr::Number(1.), Expr::Number(0.)].into()
                )),
                Box::new(Expr::Ref(a("C5")))
            )
        );
        assert_eq!(
            p("@A1:A3*2"),
            bin(
                BinaryOp::Mul,
                Expr::Call(
                    "SINGLE".into(),
                    vec![Expr::Range(CellRange::new(a("A1"), a("A3")))].into()
                ),
                Expr::Number(2.)
            )
        );
        assert_eq!(
            p("@Total"),
            Expr::Call("SINGLE".into(), vec![Expr::Name("Total".into())].into())
        );
        // Spaces that do not sit between two references are just spaces.
        assert_eq!(
            p("A1 + 1"),
            bin(BinaryOp::Add, Expr::Ref(a("A1")), Expr::Number(1.))
        );
        assert_eq!(p(" A1 "), Expr::Ref(a("A1")));
        assert_eq!(parse("1 2").unwrap_err().message, "Unexpected number 2");
    }

    #[test]
    fn sheet_spans_and_sheet_qualified_names() {
        let lookup = |name: &str| match name.to_ascii_lowercase().as_str() {
            "sheet1" => Some(SheetId(1)),
            "sheet3" => Some(SheetId(3)),
            "my sheet" => Some(SheetId(4)),
            _ => None,
        };
        let p = |src: &str| parse_with(src, &lookup);
        assert_eq!(
            p("SUM(Sheet1:Sheet3!A1)").unwrap(),
            Expr::Call(
                "SUM".into(),
                vec![Expr::SheetSpan(
                    SheetId(1),
                    SheetId(3),
                    CellRange::single(a("A1"))
                )]
                .into()
            )
        );
        assert_eq!(
            p("'Sheet1:My Sheet'!B2:C3").unwrap(),
            Expr::SheetSpan(SheetId(1), SheetId(4), CellRange::new(a("B2"), a("C3")))
        );
        assert_eq!(
            p("Sheet1:Sheet3!A:A").unwrap(),
            Expr::SheetSpan(SheetId(1), SheetId(3), CellRange::columns(0, 0))
        );
        assert_eq!(
            p("Sheet3!2:2").unwrap(),
            Expr::SheetRef(SheetId(3), CellRange::rows_span(1, 1))
        );
        assert_eq!(
            p("Sheet1!Total*2").unwrap(),
            bin(
                BinaryOp::Mul,
                Expr::SheetName(SheetId(1), "Total".into()),
                Expr::Number(2.)
            )
        );
        assert_eq!(
            p("Sheet1:Nope!A1").unwrap_err().message,
            "There is no sheet named \"Sheet1:Nope\""
        );
        assert_eq!(
            p("Sheet1:Sheet3!A1#").unwrap_err().message,
            "A spill reference cannot span sheets"
        );
        assert_eq!(
            rename_sheet_references("SUM(Sheet1:Sheet3!A1)", "sheet3", Some("Q 3")),
            "SUM('Sheet1:Q 3'!A1)"
        );
        assert_eq!(
            rename_sheet_references("SUM(Sheet1:Sheet3!A1)+Sheet1!Total", "Sheet1", None),
            "SUM(#REF!)+#REF!"
        );
    }

    #[test]
    fn whole_lines_in_rewritten_text() {
        use crate::Axis;
        assert_eq!(
            shift_references("SUM(A:A)+SUM($1:$1)", 2, 3),
            "SUM(D:D)+SUM($1:$1)"
        );
        assert_eq!(shift_references("SUM(A:B 3:3)", 1, -1), "SUM(#REF! 4:4)");
        assert_eq!(canonical("sum(a:a, b2:c3)"), "SUM(A:A, B2:C3)");
        let here = |_: Option<&str>| true;
        let ins_cols = LineEdit::insert(Axis::Cols, 1, 2); // two before column B
        let del_rows = LineEdit::delete(Axis::Rows, 0, 1); // row 1
        assert_eq!(
            adjust_references("SUM(A:C)+SUM(B:B)+SUM(2:2)", &ins_cols, &here),
            "SUM(A:E)+SUM(D:D)+SUM(2:2)"
        );
        assert_eq!(
            adjust_references("SUM(1:1)+SUM(2:3)+SUM(A:A)", &del_rows, &here),
            "SUM(#REF!)+SUM(1:2)+SUM(A:A)"
        );
        let on_sheet = |p: Option<&str>| p.is_none();
        let whole = CellRange::columns(0, 0);
        assert_eq!(
            move_references("SUM(A:A)+A1", &on_sheet, whole, (0, 2), None, None),
            "SUM(C:C)+C1"
        );
        assert_eq!(
            implicit_to_file("@A1:A3+@Sheet2!B1#*@INDEX(A1:A3,2)+@Total"),
            "SINGLE(A1:A3)+SINGLE(Sheet2!B1#)*SINGLE(INDEX(A1:A3,2))+SINGLE(Total)"
        );
        // The whole of a structured reference, not only its table's name.
        assert_eq!(
            implicit_to_file("@Sales[Q1]+@[Q2]"),
            "SINGLE(Sales[Q1])+SINGLE([Q2])"
        );
        assert_eq!(
            implicit_from_file("SINGLE(Sales[Q1])+SINGLE([Q2])"),
            "@Sales[Q1]+@[Q2]"
        );
        assert_eq!(
            implicit_from_file("SINGLE(A1:A3)+SINGLE(INDEX(A1:A3,2))+SINGLE(1+2)"),
            "@A1:A3+@INDEX(A1:A3,2)+SINGLE(1+2)"
        );
        assert_eq!(
            implicit_from_file("SINGLE({1,2,3})*SINGLE((A1:B5 B3:C9))"),
            "@{1,2,3}*@(A1:B5 B3:C9)"
        );
        assert_eq!(
            implicit_to_file("@{1,2;3,4}+@(A1:B5 B3:C9)"),
            "SINGLE({1,2;3,4})+SINGLE((A1:B5 B3:C9))"
        );
        // One in the operand of another.
        for (shown, filed) in [
            ("@TRANSPOSE(@A1:A3)+1", "SINGLE(TRANSPOSE(SINGLE(A1:A3)))+1"),
            (
                "@IF(@A1:A3>1,@B1:B3,@(A:A 2:2))",
                "SINGLE(IF(SINGLE(A1:A3)>1,SINGLE(B1:B3),SINGLE((A:A 2:2))))",
            ),
        ] {
            assert_eq!(implicit_to_file(shown), filed);
            assert_eq!(implicit_from_file(filed), shown);
        }
        // A parameter named as a function is no function.
        assert_eq!(
            params_to_file(&eta_to_file("MAP(A1:A3,LAMBDA(n,SUM(n,1)))+MAP(A1:A3,N)")),
            "MAP(A1:A3,LAMBDA(_xlpm.n,SUM(_xlpm.n,1)))+MAP(A1:A3,_xleta.N)"
        );
        assert_eq!(
            params_to_file("LET(x,2,y,x+1,x*y)+x"),
            "LET(_xlpm.x,2,_xlpm.y,_xlpm.x+1,_xlpm.x*_xlpm.y)+x"
        );
        assert_eq!(
            params_to_file("SUM(LET(a,A1:A3,SUM(a)))*LET(b,1,b)"),
            "SUM(LET(_xlpm.a,A1:A3,SUM(_xlpm.a)))*LET(_xlpm.b,1,_xlpm.b)"
        );
        assert_eq!(params_to_file("SUM(A1:A3)"), "SUM(A1:A3)");
        for (ours, file) in [
            // The commas of array constants, calls, text and brackets are
            // not LET's own.
            (
                "LET(x,{1,2},y,3,SUM(x)+y)",
                "LET(_xlpm.x,{1,2},_xlpm.y,3,SUM(_xlpm.x)+_xlpm.y)",
            ),
            (
                "LET(x,{1,2;3,4},y,3,SUM(x)+y)",
                "LET(_xlpm.x,{1,2;3,4},_xlpm.y,3,SUM(_xlpm.x)+_xlpm.y)",
            ),
            (
                "LET(x,SUM({1,2},3),y,\"{,\",z,'a,{b'!A1,w,T[[a],[b]],y&z&w)",
                "LET(_xlpm.x,SUM({1,2},3),_xlpm.y,\"{,\",_xlpm.z,'a,{b'!A1,_xlpm.w,T[[a],[b]],\
                 _xlpm.y&_xlpm.z&_xlpm.w)",
            ),
            // The names outside, as Excel writes them.
            (
                "LET(Tax,Tax+1,Tax+Data!Tax)",
                "LET(_xlpm.Tax,Tax+1,_xlpm.Tax+Data!Tax)",
            ),
        ] {
            assert_eq!(params_to_file(ours), file);
            assert_eq!(params_from_file(file, &|_| "S".into()), ours);
        }
    }

    /// Excel 16 (build 20625) shows two alike, and gives 12 for the first
    /// where `Tax` is 7.
    #[test]
    fn a_name_beside_a_variable_spelt_alike_is_told_apart() {
        for (file, ours) in [
            (
                "_xlfn.LET(_xlpm.Tax,5,_xlpm.Tax+Tax)",
                "_xlfn.LET(Tax,5,Tax+'S 1'!Tax)",
            ),
            (
                "_xlfn.LAMBDA(_xlpm.Tax,_xlop.b,_xlpm.tax*TAX+b)",
                "_xlfn.LAMBDA(Tax,_xlop.b,tax*'S 1'!TAX+'S 1'!b)",
            ),
            ("LET(_xlpm.f,5,_xlpm.f+f(3))+f", "LET(f,5,f+'S 1'!f(3))+f"),
            (
                "LET(_xlpm.sum,5,SUM(_xlpm.sum,A1))",
                "LET(sum,5,SUM(sum,A1))",
            ),
            (
                "LET(_xlpm.x,\"_xlpm.x\",_xlpm.x&Data!x)",
                "LET(x,\"_xlpm.x\",x&Data!x)",
            ),
        ] {
            assert_eq!(params_from_file(file, &|_| "S 1".into()), ours);
        }
    }

    #[test]
    fn spans_follow_a_post_order_walk() {
        let src = "SUM( A1:B2 , -C3 )*2";
        let (expr, spans) = parse_spanned(src, &|_| None).unwrap();
        let mut nodes = Vec::new();
        fn walk<'e>(e: &'e Expr, out: &mut Vec<&'e Expr>) {
            match e {
                Expr::Unary(_, inner) => walk(inner, out),
                Expr::Binary(_, l, r) => {
                    walk(l, out);
                    walk(r, out);
                }
                Expr::Call(_, args) => args.iter().for_each(|a| walk(a, out)),
                Expr::Apply(callee, args) => {
                    walk(callee, out);
                    args.iter().for_each(|a| walk(a, out));
                }
                _ => {}
            }
            out.push(e);
        }
        walk(&expr, &mut nodes);
        let texts: Vec<&str> = spans.iter().map(|s| &src[s.clone()]).collect();
        assert_eq!(
            texts,
            ["A1:B2", "C3", "-C3", "SUM( A1:B2 , -C3 )", "2", src]
        );
        assert_eq!(nodes.len(), spans.len());
        assert!(matches!(nodes[3], Expr::Call(..)));
    }

    #[test]
    fn relative_parts_of_names_move_round_the_sheet() {
        assert_eq!(
            shift_references_wrapping("Sheet1!A2*$B$1", 4, 1),
            "Sheet1!B6*$B$1"
        );
        assert_eq!(shift_references_wrapping("A1048576+XFD1", 4, 1), "B4+A5");
        assert_eq!(
            shift_references_wrapping("SUM($A2:$A3)", 4, 7),
            "SUM($A6:$A7)"
        );
        assert_eq!(
            shift_references_wrapping("SUM(A:A 2:2)", 4, 7),
            "SUM(H:H 6:6)"
        );
        assert!(has_relative_references("Sheet1!A2"));
        assert!(has_relative_references("$A2"));
        assert!(!has_relative_references("$A$2:$B$3+SUM($C:$C)"));
        assert!(!has_relative_references("3.14"));
    }

    #[test]
    fn limits() {
        let long = format!("\"{}\"", "x".repeat(8200));
        assert_eq!(
            parse(&long).unwrap_err().message,
            "A formula can have at most 8192 characters"
        );
        let deep = format!("{}1{}", "ABS(".repeat(65), ")".repeat(65));
        assert_eq!(
            parse(&deep).unwrap_err().message,
            "Functions can nest at most 64 levels deep"
        );
        let ok = format!("{}1{}", "ABS(".repeat(64), ")".repeat(64));
        assert!(parse(&ok).is_ok());
        let many = format!("SUM({})", vec!["1"; 256].join(","));
        assert_eq!(
            parse(&many).unwrap_err().message,
            "A function can take at most 255 arguments"
        );
    }

    #[test]
    fn literals() {
        assert_eq!(p("\"say \"\"hi\"\"\""), Expr::Text("say \"hi\"".into()));
        assert_eq!(p("1.5e3"), Expr::Number(1500.));
        assert_eq!(p("#div/0!"), Expr::Error(CellError::Div0));
        assert_eq!(
            p("50%"),
            Expr::Unary(UnaryOp::Percent, Box::new(Expr::Number(50.)))
        );
    }

    #[test]
    fn shifting_references() {
        for (src, rows, cols, want) in [
            ("A1+B2", 1, 2, "C2+D3"),
            ("$A1+A$1+$A$1", 2, 2, "$A3+C$1+$A$1"),
            ("SUM(A1:B2) * 2", 3, 0, "SUM(A4:B5) * 2"),
            ("sum( a1 , \"A1\" )", 1, 0, "sum( A2 , \"A1\" )"),
            ("A2-1", -1, 0, "A1-1"),
            ("A1+1", -1, 0, "#REF!+1"),
            ("SUM(A1:B2)", 0, -1, "SUM(#REF!)"),
            ("LOG10(A1)", 0, 1, "LOG10(B1)"),
            ("XFD1", 0, 1, "#REF!"),
            ("\"unterminated", 1, 1, "\"unterminated"),
        ] {
            assert_eq!(shift_references(src, rows, cols), want, "{src:?}");
        }
    }

    #[test]
    fn adjusting_references_for_inserted_and_deleted_lines() {
        use crate::Axis;
        let here = |sheet: Option<&str>| sheet.is_none_or(|s| s.eq_ignore_ascii_case("data"));
        let ins_rows = LineEdit::insert(Axis::Rows, 2, 2); // before row 3
        let del_rows = LineEdit::delete(Axis::Rows, 2, 2); // rows 3 and 4
        let ins_cols = LineEdit::insert(Axis::Cols, 1, 1); // before column B
        for (src, edit, want) in [
            ("A2+A3+$A$3", ins_rows, "A2+A5+$A$5"),
            ("SUM(A1:A10)", ins_rows, "SUM(A1:A12)"),
            ("SUM(A3:B10)", ins_rows, "SUM(A5:B12)"),
            ("SUM(A1:A2)", ins_rows, "SUM(A1:A2)"),
            ("SUM(A1:A1048576)", ins_rows, "SUM(A1:A1048576)"),
            ("A1048575", ins_rows, "#REF!"),
            ("A3*2+A5", del_rows, "#REF!*2+A3"),
            ("SUM(A1:A10)", del_rows, "SUM(A1:A8)"),
            ("SUM(A3:A4)", del_rows, "SUM(#REF!)"),
            ("SUM(A4:A9)", del_rows, "SUM(A3:A7)"),
            ("SUM(A10:A1)", del_rows, "SUM(A8:A1)"),
            ("A1+B1+$C$1", ins_cols, "A1+C1+$D$1"),
            ("SUM(A1:C1)", ins_cols, "SUM(A1:D1)"),
            // Only references to the edited sheet change.
            (
                "Data!A5+Other!A5+'data'!A5:A9",
                del_rows,
                "Data!A3+Other!A5+'data'!A3:A7",
            ),
            ("Other!A3:A9+A3", del_rows, "Other!A3:A9+#REF!"),
            ("Data!A3+1", del_rows, "#REF!+1"),
            // Function names that look like references are not references.
            ("LOG10(A5)", del_rows, "LOG10(A3)"),
        ] {
            assert_eq!(adjust_references(src, &edit, &here), want, "{src:?}");
        }
        let elsewhere = |sheet: Option<&str>| sheet == Some("Data");
        assert_eq!(
            adjust_references("A5+Data!A5", &del_rows, &elsewhere),
            "A5+Data!A3"
        );
    }

    #[test]
    fn references_joined_into_ranges_are_rewritten_as_excel_rewrites_them() {
        use crate::Axis;
        // What Excel for Windows made of range chains and of ranges with a
        // sheet prefix on both ends (COM, 2026-11-15).
        let chain = "SUM(A2:B3:C4)";
        let unquoted = "SUM(Other!A2:Other!B3)";
        let both = "SUM(Other!A2:'Other'!B3)";
        let external = "VLOOKUP(A2,[1]Sheet1!$A:$C,2,0)";
        for src in [chain, both, unquoted] {
            assert!(parse_with(src, &|n| (n == "Other").then_some(SheetId(1))).is_ok());
        }
        assert!(parse_with(external, &|_| None).is_ok());
        let data = |sheet: Option<&str>| sheet.is_none_or(|s| s == "Data");
        let rows = LineEdit::insert(Axis::Rows, 1, 1);
        assert_eq!(adjust_references(chain, &rows, &data), "SUM(A3:B4:C5)");
        assert_eq!(adjust_references(both, &rows, &data), both);
        assert_eq!(
            adjust_references("SUM(Data!A2:Data!B3)", &rows, &data),
            "SUM(Data!A3:Data!B4)"
        );
        assert_eq!(
            adjust_references(external, &rows, &data),
            "VLOOKUP(A3,[1]Sheet1!$A:$C,2,0)"
        );
        let cols = LineEdit::insert(Axis::Cols, 1, 1);
        assert_eq!(adjust_references(chain, &cols, &data), "SUM(A2:C3:D4)");
        let deleted = LineEdit::delete(Axis::Rows, 10, 1);
        assert_eq!(
            adjust_references("J10:K11:L12 B3:D3", &deleted, &data),
            "J10:K10:L11 B3:D3"
        );
        assert_eq!(
            rename_sheet_references(both, "Other", Some("New Name")),
            "SUM('New Name'!A2:'New Name'!B3)"
        );
        assert_eq!(
            rename_sheet_references(unquoted, "Other", Some("New Name")),
            "SUM('New Name'!A2:'New Name'!B3)"
        );
        assert_eq!(
            rename_sheet_references(both, "Other", None),
            "SUM(#REF!:#REF!)"
        );
        assert_eq!(shift_references(chain, 7, 0), "SUM(A9:B10:C11)");
        assert_eq!(
            shift_references(external, 1, 0),
            "VLOOKUP(A3,[1]Sheet1!$A:$C,2,0)"
        );
        let cut = CellRange::new(a("A3"), a("C5"));
        let on_data = |sheet: Option<&str>| sheet.is_none();
        assert_eq!(
            move_references("SUM(A3:B4:C5)", &on_data, cut, (7, 9), None, None),
            "SUM(J10:K11:L12)"
        );
        // Part of a chain cut moves the operands wholly in the cut, and the
        // ends of a doubly-prefixed range move on their own (Excel keeps
        // the moved end's own prefix, `Data!G30:Data!F11`).
        let part = CellRange::new(a("A2"), a("B3"));
        assert_eq!(
            move_references(chain, &on_data, part, (8, 4), None, None),
            "SUM(E10:F11:C4)"
        );
        let here = |sheet: Option<&str>| sheet.is_none_or(|s| s == "Data");
        assert_eq!(
            move_references(
                "SUM(Data!E10:Data!F11)",
                &here,
                CellRange::single(a("E10")),
                (20, 2),
                None,
                None
            ),
            "SUM(G30:Data!F11)"
        );
        assert_eq!(
            move_references("FOO(J10)+K11", &|_| false, cut, (0, 0), None, Some("Data")),
            "FOO(Data!J10)+Data!K11"
        );
    }

    #[test]
    fn rewriting_reads_past_what_does_not_tokenize_and_stops_at_an_open_string() {
        // A stray character is stepped over; the references after it
        // still move.
        assert_eq!(shift_references("A1 \u{20ac} B2", 1, 0), "A2 \u{20ac} B3");
        assert_eq!(shift_references("#BAD! + A1", 1, 0), "#BAD! + A2");
        // An unclosed string or bracket runs to the end, as text.
        assert_eq!(shift_references("A1&\"B2", 1, 0), "A2&\"B2");
        assert_eq!(shift_references("A1+T[B2", 1, 0), "A2+T[B2");
        assert_eq!(
            rename_sheet_references("A1+'Old'!B2&\"Old!C3", "Old", Some("Plan")),
            "A1+Plan!B2&\"Old!C3"
        );
    }

    #[test]
    fn canonical_upper_cases_names_but_not_strings() {
        assert_eq!(
            canonical("concat(a1, \"a1\", true) + $b$2"),
            "CONCAT(A1, \"a1\", TRUE) + $B$2"
        );
        // Defined names are not function names or references.
        assert_eq!(canonical("sum(Sales) * taxRate"), "SUM(Sales) * taxRate");
    }

    #[test]
    fn references_in_either_notation() {
        for s in [
            "A1",
            "$b$2",
            "XFD1048576",
            "R",
            "c",
            "R1",
            "C22",
            "RC",
            "r1c1",
            "R2C",
            // Excel's `Names.Add` refuses these too.
            "R1048576",
            "R01",
            "R001048576",
            "R1C16385",
            "R1C0",
            "R2C3X",
            "R2X",
            "C2X",
            "R1_",
            "C1R1",
            "RC16385",
            "C1048576",
        ] {
            assert!(looks_like_reference(s), "{s}");
        }
        for s in [
            "Sales",
            "XFE1",
            "A0",
            "RX",
            "CR",
            "Rate",
            "_A1",
            "A1.5",
            // And takes these.
            "R1048577",
            "R1048577C1",
            "R01048577",
            "R1048576000",
            "R0",
            "C0",
            "R00",
            "RC0",
            "R0C1",
            "C0R0",
            "C16385X",
            "C1048577",
            "C99999999",
            "R1048577R",
            "R_1",
            "XFD1048577",
            "A1048577",
        ] {
            assert!(!looks_like_reference(s), "{s}");
        }
    }

    #[test]
    fn sheet_references() {
        let lookup = |name: &str| match name.to_ascii_lowercase().as_str() {
            "sheet2" => Some(SheetId(2)),
            "my sheet" => Some(SheetId(3)),
            "it's" => Some(SheetId(4)),
            _ => None,
        };
        let p = |src: &str| parse_with(src, &lookup);
        assert_eq!(
            p("Sheet2!B2").unwrap(),
            Expr::SheetRef(SheetId(2), CellRange::single(a("B2")))
        );
        assert_eq!(
            p("SUM('My Sheet'!A1:A3)").unwrap(),
            Expr::Call(
                "SUM".into(),
                vec![Expr::SheetRef(SheetId(3), CellRange::new(a("A1"), a("A3")))].into()
            )
        );
        assert_eq!(
            p("'it''s'!A1").unwrap(),
            Expr::SheetRef(SheetId(4), CellRange::single(a("A1")))
        );
        assert_eq!(
            p("Nope!A1").unwrap_err().message,
            "There is no sheet named \"Nope\""
        );
        assert_eq!(
            p("Sheet2!").unwrap_err().message,
            "Expected a cell reference after \"Sheet2!\""
        );
        assert!(parse("Sheet2!A1").is_err(), "plain parse knows no sheets");
        // Shifting and canonical forms leave sheet names alone.
        assert_eq!(
            shift_references("'My Sheet'!A1+a1", 1, 0),
            "'My Sheet'!A2+A2"
        );
        assert_eq!(canonical("sheet2!b2"), "sheet2!B2");
    }

    #[test]
    fn renaming_and_deleting_sheets_in_formulas() {
        assert_eq!(
            rename_sheet_references("Sheet2!A1+sheet2!B1:B2+A1", "Sheet2", Some("Q1 Sales")),
            "'Q1 Sales'!A1+'Q1 Sales'!B1:B2+A1"
        );
        assert_eq!(
            rename_sheet_references("SUM('Old'!A1:B2)*Other!A1", "old", None),
            "SUM(#REF!)*Other!A1"
        );
        assert_eq!(quote_sheet_name("Sheet1"), "Sheet1");
        assert_eq!(quote_sheet_name("A1"), "'A1'");
        assert_eq!(quote_sheet_name("2024"), "'2024'");
        assert_eq!(quote_sheet_name("it's"), "'it''s'");
    }

    #[test]
    fn syntax_errors() {
        for (src, message) in [
            ("", "Formula is empty"),
            ("1+", "Formula is incomplete"),
            ("(1", "Missing closing parenthesis"),
            ("\"abc", "Missing closing quote"),
            ("1 2", "Unexpected number 2"),
            ("A1:", "Expected a cell reference after \":\""),
            ("SUM(1", "Missing \")\" after SUM arguments"),
            ("IF(1)", "IF takes 2 to 3 arguments, got 1"),
            ("1 ? 2", "Unexpected character \"?\""),
            ("{1,2;3}", "Every row of an array needs as many values"),
            (
                "{A1}",
                "Arrays can only hold numbers, text, TRUE, FALSE and errors",
            ),
            ("{1,2", "Missing \"}\" at the end of the array"),
            ("A1:5", "Expected a cell reference after \":\""),
            ("5:A1", "Expected a cell reference before \":\""),
            ("A1:SUM(B2)", "Expected a cell reference after \":\""),
            ("1#", "Unknown error value"),
        ] {
            assert_eq!(parse(src).unwrap_err().message, message, "{src:?}");
        }
    }

    #[test]
    fn a_range_joins_any_two_references() {
        let data = |n: &str| (n == "Data").then_some(SheetId(1));
        let sheet = |r: &str| Expr::SheetRef(SheetId(1), CellRange::single(a(r)));
        let range = |l: Expr, r: Expr| Expr::RangeOf(Box::new(l), Box::new(r));
        for (src, l, r) in [
            ("Data!A1:Data!B2", sheet("A1"), sheet("B2")),
            ("A1:Data!B2", Expr::Ref(a("A1")), sheet("B2")),
            ("Data!A1:Total", sheet("A1"), Expr::Name("Total".into())),
            ("Total:Data!A1", Expr::Name("Total".into()), sheet("A1")),
            ("(A1):(B2)", Expr::Ref(a("A1")), Expr::Ref(a("B2"))),
        ] {
            assert_eq!(parse_with(src, &data).unwrap(), range(l, r), "{src}");
        }
        // Sheets, where both are; quotes keep a name in one piece.
        let both = |n: &str| ["Data", "A1"].iter().position(|s| *s == n);
        let both = |n: &str| both(n).map(|i| SheetId(i as u32));
        assert!(matches!(
            parse_with("'A1:Data'!B2", &both).unwrap(),
            Expr::SheetSpan(..)
        ));
        // It binds tighter than a space, a comma and `@`.
        let index = |r: &str| Expr::Call("INDIRECT".into(), [Expr::Ref(a(r))].into());
        assert_eq!(
            p("@A1:INDIRECT(B2) C3"),
            Expr::Intersect(
                Box::new(Expr::Call(
                    "SINGLE".into(),
                    [range(Expr::Ref(a("A1")), index("B2"))].into()
                )),
                Box::new(Expr::Ref(a("C3")))
            )
        );
        for src in ["@A1:INDIRECT(B2)", "SUM(A1:@C3:D4)", "@INDIRECT(B2):Total"] {
            let file = implicit_to_file(src);
            assert!(!file.contains('@'), "{file}");
            assert_eq!(implicit_from_file(&file), src);
        }
        assert_eq!(
            implicit_to_file("@A1:INDIRECT(B2)"),
            "SINGLE(A1:INDIRECT(B2))"
        );
        for (src, file) in [
            ("SUM(A1:G1#)", "SUM(ANCHORARRAY(A1:G1))"),
            ("G1#:C3", "ANCHORARRAY(G1):C3"),
            ("Data!A1:G1#", "ANCHORARRAY(Data!A1:G1)"),
        ] {
            assert_eq!(spill_refs_to_file(src), file);
            assert_eq!(spill_refs_from_file(file), src);
        }
    }

    /// The letters of a parameter of LET or LAMBDA are no column's, where
    /// the parameter starts the range.
    #[test]
    fn parameters_in_a_range_are_not_columns() {
        for (src, right, file) in [
            (
                "LET(x,A1,y,B2,x:y)",
                "LET(x,B1,y,C2,x:y)",
                "_xlpm.x:_xlpm.y",
            ),
            ("LET(x,A1,x:C3)", "LET(x,B1,x:D3)", "_xlpm.x:C3"),
            ("LET(x,A1,A:X)", "LET(x,B1,B:Y)", "A:X"),
            ("LET(x,A1,$X:$X)", "LET(x,B1,$X:$X)", "$X:$X"),
            ("LET(x,A1,1)+SUM(X:Y)", "LET(x,B1,1)+SUM(Y:Z)", "SUM(X:Y)"),
            (
                "LAMBDA(a,b,a:b)(A1,B2)",
                "LAMBDA(a,b,a:b)(B1,C2)",
                "_xlpm.a:_xlpm.b",
            ),
        ] {
            assert_eq!(parse(src).err(), None, "{src}");
            assert_eq!(shift_references(src, 0, 1), right);
            assert!(params_to_file(src).contains(file), "{src}");
        }
    }

    #[test]
    fn array_constants_and_spill_references() {
        let n = Expr::Number;
        assert_eq!(
            p("{1,-2;\"a\",TRUE}"),
            Expr::Array(vec![
                vec![n(1.), n(-2.)],
                vec![Expr::Text("a".into()), Expr::Bool(true)]
            ])
        );
        assert_eq!(
            p("{#N/A}"),
            Expr::Array(vec![vec![Expr::Error(CellError::NA)]])
        );
        assert_eq!(p("b2#"), Expr::Spill(None, a("B2")));
        assert_eq!(
            p("SUM(A1#)"),
            Expr::Call("SUM".into(), vec![Expr::Spill(None, a("A1"))].into())
        );
        // An error value after a reference is still an error value.
        assert_eq!(
            p("IFERROR(A1,#N/A)"),
            Expr::Call(
                "IFERROR".into(),
                vec![Expr::Ref(a("A1")), Expr::Error(CellError::NA)].into()
            )
        );
        let lookup = |name: &str| (name == "Data").then_some(SheetId(2));
        assert_eq!(
            parse_with("Data!C3#", &lookup).unwrap(),
            Expr::Spill(Some(SheetId(2)), a("C3"))
        );
        assert_eq!(shift_references("A1#*2", 1, 1), "B2#*2");
        assert_eq!(canonical("sum(a1#)"), "SUM(A1#)");
        assert_eq!(
            rename_sheet_references("SUM(Data!A1#)", "Data", None),
            "SUM(#REF!)"
        );
        assert_eq!(
            spill_refs_to_file("A1#+Data!B2#"),
            "ANCHORARRAY(A1)+ANCHORARRAY(Data!B2)"
        );
        assert_eq!(
            spill_refs_from_file("ANCHORARRAY(A1)+anchorarray(Data!B2)"),
            "A1#+Data!B2#"
        );
    }

    /// What Excel's Paste Special > Transpose gave for a formula in C4 of
    /// B2:D4 pasted at H12, where it lands in J13.
    #[test]
    fn transposed_references_turn_as_excels_do() {
        let at = |s: &str| s.parse::<CellRef>().unwrap();
        for (src, expected) in [
            ("$A3", "$A3"),
            ("C$1", "C$1"),
            ("$A$1", "$A$1"),
            ("D1:F2", "G14:H16"),
            ("SUM($A1:$B2)", "SUM(G$11:H$12)"),
            ("SUM(D$1:E$2)", "SUM(D$1:E$2)"),
            ("SUM($D$1:$E$2)", "SUM($D$1:$E$2)"),
            ("SUM($A2:C2)", "SUM(H$11:H13)"),
            ("SUM(A1:$C$3)", "SUM(G11:$I$13)"),
            ("SUM(A:A)", "SUM($G11:$XFD11)"),
            ("SUM(5:6)", "SUM(K$11:L$1048576)"),
            ("SUM($A:$A)", "SUM($A:$A)"),
            ("Sheet1!E2", "Sheet1!H15"),
            ("SUM(A1,E5)", "SUM(G11,K15)"),
            ("B9+C2048", "O12+BZZ13"),
        ] {
            assert_eq!(transpose_references(src, at("C4"), at("J13")), expected);
        }
    }
}
