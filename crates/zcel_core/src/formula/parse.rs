//! Tokenizer and recursive-descent parser for formula text (after the `=`).
//!
//! Precedence, loosest first, follows common spreadsheet rules:
//! comparison, `&`, `+ -`, `* /`, `^` (left-associative), postfix `%`,
//! prefix `- +`, then `:` ranges and primaries. Prefix minus binding tighter
//! than `^` means `-2^2` is `4`.

use std::fmt;

use super::{BinaryOp, Expr, UnaryOp, functions};
use crate::value::parse_number;
use crate::{CellError, CellRange, CellRef, LineEdit, MAX_COLS, MAX_ROWS, SheetId, column_name};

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
}

impl Token {
    fn describe(&self) -> String {
        match self {
            Self::Number(n) => format!("number {n}"),
            Self::Text(_) => "text".to_owned(),
            Self::Ident(s) => format!("\"{s}\""),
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
        }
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
                let end = src[i..]
                    .find(|ch: char| !(ch.is_alphanumeric() || matches!(ch, '_' | '$' | '.')))
                    .map_or(src.len(), |n| i + n);
                let name = src[i..end].to_owned();
                if src[end..].starts_with('!') {
                    i = end + 1;
                    tokens.push((Token::Sheet(name), start, i));
                } else {
                    tokens.push((Token::Ident(name), start, end));
                    i = end;
                }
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
    Ok(tokens)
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

fn parse_cell_ref(s: &str) -> Option<CellRef> {
    RefText::parse(s).map(|r| r.at)
}

/// Whether `s` reads as a cell reference in either notation: `B2` or
/// `$B$2` on the sheet, or an R1C1 form such as `R`, `C3` or `R2C3`.
/// Defined names cannot look like either.
pub(crate) fn looks_like_reference(s: &str) -> bool {
    if RefText::parse(s).is_some() {
        return true;
    }
    let digits = |s: &str| s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let upper = s.to_ascii_uppercase();
    let rest = match upper.strip_prefix('R') {
        Some(after_r) => {
            let rest = &after_r[after_r.len() - digits(after_r)..];
            match rest.strip_prefix('C') {
                Some(after_c) => &after_c[after_c.len() - digits(after_c)..],
                None => rest,
            }
        }
        None => match upper.strip_prefix('C') {
            Some(after_c) => &after_c[after_c.len() - digits(after_c)..],
            None => return false,
        },
    };
    rest.is_empty()
}

/// A sheet name as written in a formula: bare when it reads as a plain
/// name, otherwise quoted with `'` (doubling any quotes inside).
pub fn quote_sheet_name(name: &str) -> String {
    let plain = name.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.'))
        && RefText::parse(name).is_none()
        && !name.eq_ignore_ascii_case("TRUE")
        && !name.eq_ignore_ascii_case("FALSE");
    if plain {
        name.to_owned()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

/// Rewrites references to sheet `old` (matched case-insensitively): with
/// `Some(new)` they name the renamed sheet; with `None` the sheet was
/// deleted and each reference to it becomes `#REF!`.
pub fn rename_sheet_references(src: &str, old: &str, new: Option<&str>) -> String {
    let Ok(tokens) = tokenize(src) else {
        return src.to_owned();
    };
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    let mut i = 0;
    while i < tokens.len() {
        let (Token::Sheet(name), start, end) = &tokens[i] else {
            i += 1;
            continue;
        };
        if !name.eq_ignore_ascii_case(old) {
            i += 1;
            continue;
        }
        out.push_str(&src[copied..*start]);
        match new {
            Some(new) => {
                out.push_str(&quote_sheet_name(new));
                out.push('!');
                copied = *end;
                i += 1;
            }
            None => {
                // Swallow the reference (and range end) after the prefix.
                let mut last = i;
                if matches!(tokens.get(i + 1), Some((Token::Ident(_), _, _))) {
                    last = i + 1;
                    if matches!(tokens.get(i + 2), Some((Token::Colon, _, _)))
                        && matches!(tokens.get(i + 3), Some((Token::Ident(_), _, _)))
                    {
                        last = i + 3;
                    } else if matches!(tokens.get(i + 2), Some((Token::Hash, _, _))) {
                        last = i + 2;
                    }
                }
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
        // The reference before the `#`, with its sheet prefix if it has one.
        let first = match i.checked_sub(2).map(|j| &tokens[j]) {
            Some((Token::Sheet(_), start, _)) => *start,
            _ => tokens[i - 1].1,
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
        let reference = match tokens.get(i + 2..i + 5) {
            Some(
                [
                    (Token::Sheet(_), a, _),
                    (Token::Ident(_), _, b),
                    (Token::RParen, _, end),
                ],
            ) => Some((*a, *b, *end, i + 4)),
            _ => match tokens.get(i + 2..i + 4) {
                Some([(Token::Ident(_), a, b), (Token::RParen, _, end)]) => {
                    Some((*a, *b, *end, i + 3))
                }
                _ => None,
            },
        };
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
    for (i, (token, start, end)) in tokens.iter().enumerate() {
        let Token::Ident(name) = token else {
            continue;
        };
        let call = matches!(tokens.get(i + 1), Some((Token::LParen, _, _)));
        let keyword = name.eq_ignore_ascii_case("TRUE") || name.eq_ignore_ascii_case("FALSE");
        if call || keyword || RefText::parse(name).is_some() {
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
/// else, including spacing, is kept verbatim. Text that does not tokenize is
/// returned unchanged.
pub fn shift_references(src: &str, rows: i64, cols: i64) -> String {
    let Ok(tokens) = tokenize(src) else {
        return src.to_owned();
    };
    let reference = |i: usize| match tokens.get(i) {
        Some((Token::Ident(name), _, _))
            if tokens.get(i + 1).map(|t| &t.0) != Some(&Token::LParen) =>
        {
            RefText::parse(name)
        }
        _ => None,
    };
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    let mut i = 0;
    while i < tokens.len() {
        let Some(first) = reference(i) else {
            i += 1;
            continue;
        };
        let start = tokens[i].1;
        // A range shifts as a whole: if either end leaves the sheet, so does it.
        let (text, last) = match (tokens.get(i + 1).map(|t| &t.0), reference(i + 2)) {
            (Some(Token::Colon), Some(second)) => {
                let text = match (first.shifted(rows, cols), second.shifted(rows, cols)) {
                    (Some(a), Some(b)) => format!("{a}:{b}"),
                    _ => CellError::Ref.to_string(),
                };
                (text, i + 2)
            }
            _ => {
                let text = first
                    .shifted(rows, cols)
                    .map_or_else(|| CellError::Ref.to_string(), |r| r.to_string());
                (text, i)
            }
        };
        out.push_str(&src[copied..start]);
        out.push_str(&text);
        copied = tokens[last].2;
        i = last + 1;
    }
    out.push_str(&src[copied..]);
    out
}

/// Rewrites formula text (without its `=`) for rows or columns inserted or
/// deleted on one sheet. `on_edited_sheet` says whether references with a
/// given sheet prefix (`None`: unqualified) are on that sheet; others are
/// left alone. References move with their cells whether or not they are
/// `$`-absolute, ranges grow and shrink (see [`LineEdit::map_span`]), and
/// references to deleted cells become `#REF!`. Text that does not tokenize
/// is returned unchanged.
pub fn adjust_references(
    src: &str,
    edit: &LineEdit,
    on_edited_sheet: &dyn Fn(Option<&str>) -> bool,
) -> String {
    let Ok(tokens) = tokenize(src) else {
        return src.to_owned();
    };
    let reference = |i: usize| match tokens.get(i) {
        Some((Token::Ident(name), _, _))
            if tokens.get(i + 1).map(|t| &t.0) != Some(&Token::LParen) =>
        {
            RefText::parse(name)
        }
        _ => None,
    };
    let axis = edit.axis;
    let mut out = String::with_capacity(src.len());
    let mut copied = 0;
    let mut i = 0;
    while i < tokens.len() {
        let (sheet, first_at) = match &tokens[i].0 {
            Token::Sheet(name) => (Some(name.as_str()), i + 1),
            _ => (None, i),
        };
        let Some(first) = reference(first_at) else {
            i += 1;
            continue;
        };
        let second = match tokens.get(first_at + 1) {
            Some((Token::Colon, _, _)) => reference(first_at + 2),
            _ => None,
        };
        let last = if second.is_some() {
            first_at + 2
        } else {
            first_at
        };
        if !on_edited_sheet(sheet) {
            i = last + 1;
            continue;
        }
        let moved = |r: RefText, line: u32| RefText {
            at: axis.with(r.at, line),
            ..r
        };
        let text = match second {
            None => edit
                .map_line(axis.of(first.at))
                .map(|line| moved(first, line).to_string()),
            Some(second) => {
                let (a, b) = (axis.of(first.at), axis.of(second.at));
                edit.map_span(a.min(b), a.max(b)).map(|(lo, hi)| {
                    let (a, b) = if a <= b { (lo, hi) } else { (hi, lo) };
                    format!("{}:{}", moved(first, a), moved(second, b))
                })
            }
        };
        // A reference that is gone takes its sheet prefix with it.
        let start = match text {
            Some(_) => tokens[first_at].1,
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
/// them. A range moves only when all of it was cut. Text that does not
/// tokenize is returned unchanged.
pub fn move_references(
    src: &str,
    on_source_sheet: &dyn Fn(Option<&str>) -> bool,
    source: CellRange,
    delta: (i64, i64),
    dest_prefix: Option<&str>,
    stay_prefix: Option<&str>,
) -> String {
    let Ok(tokens) = tokenize(src) else {
        return src.to_owned();
    };
    let reference = |i: usize| match tokens.get(i) {
        Some((Token::Ident(name), _, _))
            if tokens.get(i + 1).map(|t| &t.0) != Some(&Token::LParen) =>
        {
            RefText::parse(name)
        }
        _ => None,
    };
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
        let Some(first) = reference(first_at) else {
            i += 1;
            continue;
        };
        let second = match tokens.get(first_at + 1) {
            Some((Token::Colon, _, _)) => reference(first_at + 2),
            _ => None,
        };
        let last = if second.is_some() {
            first_at + 2
        } else {
            first_at
        };
        let (start, end) = (tokens[i].1, tokens[last].2);
        let inside = |r: RefText| source.contains(r.at);
        let moved = on_source_sheet(sheet) && inside(first) && second.is_none_or(inside);
        let text = if moved {
            let shift = |r: RefText| RefText {
                at: r.at.offset(delta.0, delta.1),
                ..r
            };
            let body = match second {
                Some(second) => format!("{}:{}", shift(first), shift(second)),
                None => shift(first).to_string(),
            };
            Some(prefixed(dest_prefix, body))
        } else if sheet.is_none() && stay_prefix.is_some() {
            Some(prefixed(
                stay_prefix,
                src[tokens[first_at].1..end].to_owned(),
            ))
        } else {
            None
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

struct Parser<'a> {
    tokens: Vec<Spanned>,
    pos: usize,
    end: usize,
    sheets: SheetLookup<'a>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos).map(|(t, _, _)| t)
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
        let mut lhs = next(self)?;
        while let Some(op) = self.eat_op(ops) {
            let rhs = next(self)?;
            lhs = Expr::Binary(BinaryOp::from_symbol(op), Box::new(lhs), Box::new(rhs));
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
        match self.eat_op(&["-", "+"]) {
            Some("-") => Ok(Expr::Unary(UnaryOp::Neg, Box::new(self.unary()?))),
            Some(_) => Ok(Expr::Unary(UnaryOp::Plus, Box::new(self.unary()?))),
            None => self.postfix(),
        }
    }

    fn postfix(&mut self) -> Result<Expr, FormulaError> {
        let mut expr = self.primary()?;
        while self.eat_op(&["%"]).is_some() {
            expr = Expr::Unary(UnaryOp::Percent, Box::new(expr));
        }
        Ok(expr)
    }

    fn primary(&mut self) -> Result<Expr, FormulaError> {
        let at = self.offset();
        let Some(token) = self.peek().cloned() else {
            return self.unexpected();
        };
        self.pos += 1;
        match token {
            Token::Number(n) => Ok(Expr::Number(n)),
            Token::Text(s) => Ok(Expr::Text(s)),
            Token::Error(e) => Ok(Expr::Error(e)),
            Token::LParen => {
                let inner = self.expr()?;
                match self.next() {
                    Some(Token::RParen) => Ok(inner),
                    _ => err("Missing closing parenthesis", at),
                }
            }
            Token::Ident(name) => self.identifier(name, at),
            Token::Sheet(name) => self.sheet_reference(&name, at),
            Token::LBrace => self.array(at),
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
        Ok(Expr::Array(rows))
    }

    /// `Sheet2!A1` or `'My Sheet'!A1:B2`, after the sheet prefix.
    fn sheet_reference(&mut self, name: &str, at: usize) -> Result<Expr, FormulaError> {
        let Some(sheet) = (self.sheets)(name) else {
            return err(format!("There is no sheet named \"{name}\""), at);
        };
        let ref_at = self.offset();
        let range = match self.next() {
            Some(Token::Ident(text)) => match parse_cell_ref(&text) {
                Some(start) if self.peek() == Some(&Token::Hash) => {
                    self.pos += 1;
                    return Ok(Expr::Spill(Some(sheet), start));
                }
                Some(start) => self.range_from(start)?,
                None => return err(format!("Invalid reference \"{text}\""), ref_at),
            },
            _ => {
                return err(
                    format!("Expected a cell reference after \"{name}!\""),
                    ref_at,
                );
            }
        };
        Ok(Expr::SheetRef(sheet, range))
    }

    /// A single cell, or a range if `:` follows.
    fn range_from(&mut self, start: CellRef) -> Result<CellRange, FormulaError> {
        if self.peek() != Some(&Token::Colon) {
            return Ok(CellRange::single(start));
        }
        self.pos += 1;
        let end_at = self.offset();
        match self.next() {
            Some(Token::Ident(end)) => match parse_cell_ref(&end) {
                Some(end) => Ok(CellRange::new(start, end)),
                None => err(format!("Invalid range end \"{end}\""), end_at),
            },
            _ => err("Expected a cell reference after \":\"", end_at),
        }
    }

    fn identifier(&mut self, name: String, at: usize) -> Result<Expr, FormulaError> {
        if self.peek() == Some(&Token::LParen) {
            self.pos += 1;
            return self.call(name.to_ascii_uppercase(), at);
        }
        if let Some(start) = parse_cell_ref(&name) {
            if self.peek() == Some(&Token::Hash) {
                self.pos += 1;
                return Ok(Expr::Spill(None, start));
            }
            let single = self.peek() != Some(&Token::Colon);
            let range = self.range_from(start)?;
            return Ok(if single {
                Expr::Ref(start)
            } else {
                Expr::Range(range)
            });
        }
        match name.to_ascii_uppercase().as_str() {
            "TRUE" => Ok(Expr::Bool(true)),
            "FALSE" => Ok(Expr::Bool(false)),
            _ => Ok(Expr::Name(name)),
        }
    }

    fn call(&mut self, name: String, at: usize) -> Result<Expr, FormulaError> {
        let mut args = Vec::new();
        if self.peek() == Some(&Token::RParen) {
            self.pos += 1;
        } else {
            loop {
                // An omitted argument, as in IF(A1,,1).
                let arg = match self.peek() {
                    Some(Token::Comma | Token::RParen) => Expr::Empty,
                    _ => self.expr()?,
                };
                args.push(arg);
                match self.next() {
                    Some(Token::Comma) => {}
                    Some(Token::RParen) => break,
                    _ => return err(format!("Missing \")\" after {name} arguments"), at),
                }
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
        Ok(Expr::Call(name, args))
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
    let mut parser = Parser {
        tokens: tokenize(src)?,
        pos: 0,
        end: src.len(),
        sheets,
    };
    if parser.peek().is_none() {
        return err("Formula is empty", 0);
    }
    let expr = parser.expr()?;
    if parser.peek().is_some() {
        return parser.unexpected();
    }
    Ok(expr)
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
            )
        );
        assert_eq!(
            p("IF(A1,,1)"),
            Expr::Call(
                "IF".into(),
                vec![Expr::Ref(a("A1")), Expr::Empty, Expr::Number(1.)]
            )
        );
        assert_eq!(p("foo"), Expr::Name("foo".into()));
        assert_eq!(p("XFE1"), Expr::Name("XFE1".into()));
        assert_eq!(p("true"), Expr::Bool(true));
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
        ] {
            assert!(looks_like_reference(s), "{s}");
        }
        for s in [
            "Sales", "XFE1", "A0", "RX", "R1C1D", "CR", "Rate", "_A1", "A1.5",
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
                vec![Expr::SheetRef(SheetId(3), CellRange::new(a("A1"), a("A3")))]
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
            ("A1:B2#", "Unexpected \"#\""),
            ("1#", "Unknown error value"),
        ] {
            assert_eq!(parse(src).unwrap_err().message, message, "{src:?}");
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
            Expr::Call("SUM".into(), vec![Expr::Spill(None, a("A1"))])
        );
        // An error value after a reference is still an error value.
        assert_eq!(
            p("IFERROR(A1,#N/A)"),
            Expr::Call(
                "IFERROR".into(),
                vec![Expr::Ref(a("A1")), Expr::Error(CellError::NA)]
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
}
