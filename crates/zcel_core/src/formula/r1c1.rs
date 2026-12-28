//! Formula text in the R1C1 reference style, where a reference says how
//! far it is from the formula's own cell: `R[-1]C` is the cell above,
//! `RC[2]` two columns to the right, `R1C1` always A1, `C3` the whole of
//! column C and `R[1]` the whole of the next row.
//!
//! Only references change between the two styles. Names, structured
//! references, sheet prefixes, text, numbers and spacing stay as written,
//! so [`to_r1c1`] and [`from_r1c1`] rewrite the text and leave the parser
//! out of it: a formula the parser rejects converts too.

use std::fmt::Write as _;
use std::ops::Range;

use super::parse::{EndText, RangeText, rewrite_tokens};
use crate::{CellRef, MAX_COLS, MAX_ROWS, column_name};

/// How references are written in formulas: `B2`, or `R2C2`. The workbook
/// keeps which one its formulas are shown and typed in (the file's
/// `refMode`); the formulas mean the same either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RefStyle {
    #[default]
    A1,
    R1C1,
}

/// Formula text in the A1 style (with or without its `=`) rewritten in
/// R1C1 for a formula in `at`. Absolute parts (`$`) become plain numbers,
/// relative parts offsets in brackets, none for the formula's own row or
/// column. Whole columns and rows lose their repetition: `$A:$A` is `C1`.
/// Where LET or LAMBDA has a name `r` or `c`, the formula's own row or column
/// is `R[0]` or `C[0]`, so that it is not read as the name.
pub fn to_r1c1(src: &str, at: CellRef) -> String {
    let tokens = rewrite_tokens(src);
    let bound = Bound::of(src);
    let mut out = String::with_capacity(src.len() + 8);
    let mut copied = 0;
    let mut i = 0;
    while i < tokens.len() {
        let Some((reference, last)) = RangeText::at(&tokens, i) else {
            i += 1;
            continue;
        };
        let start = tokens[i].1;
        out.push_str(&src[copied..start]);
        let (first, second) = reference.ends();
        let write = |out: &mut String, end: EndText| {
            let written = out.len();
            write_end(out, end, at, false);
            if bound.has(start, &out[written..]) {
                out.truncate(written);
                write_end(out, end, at, true);
            }
        };
        write(&mut out, first);
        match second {
            // `A:A` is one column, written once.
            Some(second) if second == first && !matches!(first, EndText::Cell(_)) => {}
            Some(second) => {
                out.push(':');
                write(&mut out, second);
            }
            None => {}
        }
        copied = tokens[last].2;
        i = last + 1;
    }
    out.push_str(&src[copied..]);
    out
}

/// `zeros`: the formula's own row and column are `[0]`, not left out.
fn write_end(out: &mut String, end: EndText, at: CellRef, zeros: bool) {
    let mut part = |letter: char, v: u32, abs: bool, own: u32| {
        out.push(letter);
        if abs {
            let _ = write!(out, "{}", v + 1);
        } else if v != own || zeros {
            let _ = write!(out, "[{}]", i64::from(v) - i64::from(own));
        }
    };
    match end {
        EndText::Cell(r) => {
            part('R', r.at.row, r.row_abs, at.row);
            part('C', r.at.col, r.col_abs, at.col);
        }
        EndText::Col { col, abs } => part('C', col, abs, at.col),
        EndText::Row { row, abs } => part('R', row, abs, at.row),
    }
}

/// The row or the column of an R1C1 reference: a fixed line, counted from
/// 1, or an offset from the formula's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Fixed(u32),
    Offset(i64),
}

impl Part {
    /// The line meant, from 0, for a formula on line `own` of `max`. An
    /// offset past the edge of the sheet goes round it, as in Excel.
    fn line(self, own: u32, max: u32) -> u32 {
        match self {
            Self::Fixed(n) => n - 1,
            Self::Offset(d) => (i64::from(own) + d).rem_euclid(i64::from(max)) as u32,
        }
    }

    fn dollar(self) -> &'static str {
        match self {
            Self::Fixed(_) => "$",
            Self::Offset(_) => "",
        }
    }
}

/// One end of an R1C1 reference: a cell, or a whole row or column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct End {
    row: Option<Part>,
    col: Option<Part>,
}

/// What follows the `R` or `C` at `i`: a line number, an offset in
/// brackets, or nothing (the formula's own line). With where it ends.
fn part_at(s: &[u8], mut i: usize, max: u32) -> Option<(Part, usize)> {
    let digits = |from: usize| {
        s[from..]
            .iter()
            .take(8)
            .take_while(|b| b.is_ascii_digit())
            .count()
    };
    match s.get(i) {
        Some(b'[') => {
            i += 1;
            let negative = s.get(i) == Some(&b'-');
            if negative || s.get(i) == Some(&b'+') {
                i += 1;
            }
            let n = digits(i);
            if n == 0 || s.get(i + n) != Some(&b']') {
                return None;
            }
            let d: i64 = std::str::from_utf8(&s[i..i + n]).ok()?.parse().ok()?;
            (d < i64::from(max)).then_some((Part::Offset(if negative { -d } else { d }), i + n + 1))
        }
        Some(b) if b.is_ascii_digit() => {
            let n = digits(i);
            let v: u32 = std::str::from_utf8(&s[i..i + n]).ok()?.parse().ok()?;
            (1..=max).contains(&v).then_some((Part::Fixed(v), i + n))
        }
        _ => Some((Part::Offset(0), i)),
    }
}

/// Whether a name could go on with `b`, so that what came before it is
/// not a reference by itself.
fn continues_name(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(b, b'_' | b'.' | b'\\' | b'?' | b'(' | b'!' | b'[')
        || b >= 0x80
}

/// The R1C1 reference end starting at `i`, with where it ends.
fn end_at(s: &[u8], i: usize) -> Option<(End, usize)> {
    let (end, next) = match s.get(i)?.to_ascii_uppercase() {
        b'R' => {
            let (row, next) = part_at(s, i + 1, MAX_ROWS)?;
            if s.get(next).is_some_and(|b| b.eq_ignore_ascii_case(&b'C')) {
                let (col, next) = part_at(s, next + 1, MAX_COLS)?;
                (
                    End {
                        row: Some(row),
                        col: Some(col),
                    },
                    next,
                )
            } else {
                (
                    End {
                        row: Some(row),
                        col: None,
                    },
                    next,
                )
            }
        }
        b'C' => {
            let (col, next) = part_at(s, i + 1, MAX_COLS)?;
            (
                End {
                    row: None,
                    col: Some(col),
                },
                next,
            )
        }
        _ => return None,
    };
    if s.get(next).is_some_and(|b| continues_name(*b)) {
        return None;
    }
    Some((end, next))
}

fn write_a1(out: &mut String, end: End, at: CellRef) {
    if let Some(col) = end.col {
        out.push_str(col.dollar());
        out.push_str(&column_name(col.line(at.col, MAX_COLS)));
    }
    if let Some(row) = end.row {
        let _ = write!(out, "{}{}", row.dollar(), row.line(at.row, MAX_ROWS) + 1);
    }
}

/// The names LET and LAMBDA give in a formula, with where each is one: what
/// reads as a reference elsewhere (`r`, `c`) is the name there.
struct Bound(Vec<(Range<usize>, String)>);

impl Bound {
    fn of(src: &str) -> Self {
        /// A call or a parenthesis not closed yet.
        struct Open {
            /// Every how many arguments one is a name, for LET and LAMBDA.
            step: Option<usize>,
            start: usize,
            commas: Vec<usize>,
            semicolons: Vec<usize>,
        }
        let mut bound = Vec::new();
        let mut close = |call: Open, end: usize| {
            let Some(step) = call.step else { return };
            // Which of the two parts arguments is the formula language's.
            let ends = match call.semicolons.is_empty() {
                true => call.commas,
                false => call.semicolons,
            };
            let mut start = call.start;
            // The last argument is what is calculated.
            for (n, stop) in ends.into_iter().enumerate() {
                let written = src[start..stop].trim();
                let optional = written.strip_prefix('[').and_then(|w| w.strip_suffix(']'));
                let name = optional.unwrap_or(written);
                if n % step == 0 && end_at(name.as_bytes(), 0).is_some_and(|e| e.1 == name.len()) {
                    bound.push((start..end, name.to_ascii_lowercase()));
                }
                start = stop + 1;
            }
        };
        let s = src.as_bytes();
        let mut open: Vec<Open> = Vec::new();
        let mut i = 0;
        // Where the word before began.
        let mut word = 0;
        while i < s.len() {
            match s[i] {
                b'"' | b'\'' => i = after_quoted(s, i),
                b'[' => i = after_brackets(s, i),
                b if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.') || b >= 0x80 => {
                    i += 1;
                    continue;
                }
                b => {
                    i += 1;
                    match b {
                        b'(' | b'{' => {
                            let name = src[word..i - 1].to_ascii_uppercase();
                            let step = match name.rsplit('.').next() {
                                Some("LET") => Some(2),
                                Some("LAMBDA") => Some(1),
                                _ => None,
                            };
                            open.push(Open {
                                step,
                                start: i,
                                commas: Vec::new(),
                                semicolons: Vec::new(),
                            });
                        }
                        b')' | b'}' => {
                            if let Some(call) = open.pop() {
                                close(call, i);
                            }
                        }
                        b',' | b';' => {
                            if let Some(call) = open.last_mut() {
                                let ends = match b {
                                    b',' => &mut call.commas,
                                    _ => &mut call.semicolons,
                                };
                                ends.push(i - 1);
                            }
                        }
                        _ => {}
                    }
                }
            }
            word = i;
        }
        // Those still being typed.
        while let Some(call) = open.pop() {
            close(call, s.len() + 1);
        }
        Self(bound)
    }

    /// Whether `text` at the place `at` is a name.
    fn has(&self, at: usize, text: &str) -> bool {
        self.0
            .iter()
            .any(|(place, name)| place.contains(&at) && name.eq_ignore_ascii_case(text))
    }
}

/// Where the text or the quoted sheet name that begins at `i` ends: past
/// its closing quote, a doubled quote being one inside.
fn after_quoted(s: &[u8], mut i: usize) -> usize {
    let quote = s[i];
    i += 1;
    while i < s.len() {
        if s[i] == quote {
            if s.get(i + 1) == Some(&quote) {
                i += 1;
            } else {
                break;
            }
        }
        i += 1;
    }
    (i + 1).min(s.len())
}

/// Where the brackets that begin at `i` end: a structured reference's, or
/// a book's index.
fn after_brackets(s: &[u8], mut i: usize) -> usize {
    let mut depth = 0u32;
    while i < s.len() {
        match s[i] {
            b'\'' => i += 1,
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
    (i + 1).min(s.len())
}

/// Formula text in the R1C1 style (with or without its `=`) rewritten in
/// A1 for a formula in `at`: the opposite of [`to_r1c1`]. An offset that
/// leaves the sheet goes round its edge. `R` and `C` are read in either
/// case; everything that is not a reference is kept as written, and so is
/// an `r` or `c` that LET or LAMBDA makes a name.
pub fn from_r1c1(src: &str, at: CellRef) -> String {
    A1Text::of(src, at).text
}

/// Formula text typed in A1 with what reads as a reference in R1C1 alone
/// rewritten: Excel takes both in either style, `=R2C2` for `=$B$2` and
/// `=C` for the formula's own column, as neither can be a name. A file with
/// such a name in a formula it does not open. What A1 reads itself (`R5`,
/// `C:C`) means that.
pub fn from_either_style(src: &str, at: CellRef) -> String {
    convert(src, at, &mut Vec::new(), true)
}

/// Whether the word is letters and then digits: a cell in A1.
fn is_a1_cell(s: &[u8], i: usize, next: usize) -> bool {
    let word = &s[i..next];
    let letters = word.iter().take_while(|b| b.is_ascii_alphabetic()).count();
    letters < word.len() && word[letters..].iter().all(u8::is_ascii_digit)
}

/// Whether the word of `s` from `i` to `next`, which R1C1 reads as a
/// reference, is one in A1: a cell (`R5`, `RC10`), or a column in `C:C` or
/// `$A:R`. Before a `$` it is part of one too.
fn is_a1(s: &[u8], i: usize, next: usize) -> bool {
    let letters = s[i..next]
        .iter()
        .take_while(|b| b.is_ascii_alphabetic())
        .count();
    let digits = &s[i + letters..next];
    if !digits.is_empty() {
        return is_a1_cell(s, i, next);
    }
    let column_follows = || {
        let rest = &s[next + 1..];
        let rest = rest.strip_prefix(b"$").unwrap_or(rest);
        let word = rest.iter().take_while(|b| b.is_ascii_alphabetic()).count();
        (1..=3).contains(&word) && !rest.get(word).is_some_and(|b| continues_name(*b))
    };
    match s.get(next) {
        Some(b'$') => true,
        Some(b':') if column_follows() => true,
        _ => i > 0 && s[i - 1] == b':',
    }
}

/// Formula text typed in R1C1 as it reads in A1, with which reference
/// stands for which: what looks at an entry as it is typed reads the A1
/// text and points back into what was typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A1Text {
    pub text: String,
    /// Each reference rewritten: where it was typed, and where it is in
    /// `text`.
    references: Vec<(Range<usize>, Range<usize>)>,
}

impl A1Text {
    /// `src`, in R1C1, for a formula in `at`.
    pub fn of(src: &str, at: CellRef) -> Self {
        let mut references = Vec::new();
        let text = convert(src, at, &mut references, false);
        Self { text, references }
    }

    /// Where the place `at` of the A1 text was typed. Inside a reference
    /// that is its end.
    pub fn typed_place(&self, at: usize) -> usize {
        place(at, self.references.iter().map(|(typed, a1)| (a1, typed)))
    }

    /// Where the place `at` of what was typed is in the A1 text.
    pub fn a1_place(&self, at: usize) -> usize {
        place(at, self.references.iter().map(|(typed, a1)| (typed, a1)))
    }

    /// The reference at the place `at` of what was typed, its ends
    /// included: where it was typed, and where it is in the A1 text.
    pub fn reference_at(&self, at: usize) -> Option<(Range<usize>, Range<usize>)> {
        self.references
            .iter()
            .find(|(typed, _)| (typed.start..=typed.end).contains(&at))
            .cloned()
    }
}

/// The place `at` of one text in the other, given the pieces that differ.
fn place<'a>(
    at: usize,
    pieces: impl Iterator<Item = (&'a Range<usize>, &'a Range<usize>)>,
) -> usize {
    let mut last = (0, 0);
    for (from, to) in pieces {
        if at <= from.start {
            break;
        }
        if at < from.end {
            return to.end;
        }
        last = (from.end, to.end);
    }
    at - last.0 + last.1
}

/// `either`: what A1 reads as a reference stays one.
fn convert(
    src: &str,
    at: CellRef,
    references: &mut Vec<(Range<usize>, Range<usize>)>,
    either: bool,
) -> String {
    let s = src.as_bytes();
    let bound = Bound::of(src);
    let mut out = String::with_capacity(src.len() + 8);
    let mut copied = 0;
    let mut i = 0;
    // Whether the character before could be part of a name or number.
    let mut inside = false;
    while i < s.len() {
        let b = s[i];
        match b {
            b'"' | b'\'' => {
                i = after_quoted(s, i);
                inside = false;
            }
            b'[' => {
                i = after_brackets(s, i);
                inside = false;
            }
            _ if !inside && matches!(b.to_ascii_uppercase(), b'R' | b'C') => {
                let Some((first, mut next)) = end_at(s, i) else {
                    inside = true;
                    i += 1;
                    continue;
                };
                if bound.has(i, &src[i..next]) || either && is_a1(s, i, next) {
                    i = next;
                    inside = true;
                    continue;
                }
                out.push_str(&src[copied..i]);
                let start = out.len();
                let second = (s.get(next) == Some(&b':'))
                    .then(|| end_at(s, next + 1))
                    .flatten()
                    .filter(|(second, end)| {
                        !bound.has(next + 1, &src[next + 1..*end])
                            && !(either && is_a1_cell(s, next + 1, *end))
                            && second.row.is_some() == first.row.is_some()
                            && second.col.is_some() == first.col.is_some()
                    });
                write_a1(&mut out, first, at);
                let whole_line = first.row.is_none() || first.col.is_none();
                match second {
                    Some((second, end)) => {
                        out.push(':');
                        write_a1(&mut out, second, at);
                        next = end;
                    }
                    // A whole line is written twice in A1: `C1` is `$A:$A`.
                    None if whole_line => {
                        out.push(':');
                        write_a1(&mut out, first, at);
                    }
                    None => {}
                }
                references.push((i..next, start..out.len()));
                copied = next;
                i = next;
                inside = false;
            }
            _ => {
                inside = b.is_ascii_alphanumeric()
                    || matches!(b, b'_' | b'.' | b'\\' | b'?' | b'$')
                    || b >= 0x80;
                i += 1;
            }
        }
    }
    out.push_str(&src[copied.min(src.len())..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Excel makes of formulas typed in F20 in A1.
    #[test]
    fn r1c1_references_are_read_in_a1() {
        let read = |src: &str| from_either_style(src, at("F20"));
        for (typed, a1) in [
            ("=R2C2+1", "=$B$2+1"),
            ("=R*2", "=20:20*2"),
            ("=C", "=F:F"),
            ("=RC", "=F20"),
            ("=R1C1", "=$A$1"),
            ("=SUM(R[1]C:R[2]C)", "=SUM(F21:F22)"),
            ("=SUM(R2C2:R5)", "=SUM($B$2:R5)"),
            ("=sum(r[-1]c,c)", "=sum(F19,F:F)"),
        ] {
            assert_eq!(read(typed), a1, "{typed}");
        }
        for same in [
            "=LET(c,A1,c*2)",
            "=LAMBDA(r,r+1)(2)",
            "=LET(r1c1,5,r1c1)",
            "=R5+C5+RC5",
            "=SUM(C:C,R:T,$C:$C,A:R,RC:RC)",
            "=R$5+C$5+$R5+$C$5",
            "=R!A1+'R'!C7",
            "=Table1[C]&\"R C\"",
            "=r_1*2+C.x+R(1)",
            "=R1048577C1",
        ] {
            assert_eq!(read(same), same);
        }
    }

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    #[test]
    fn places_go_between_what_was_typed_and_its_a1_text() {
        let typed = "SUM(R[-1]C:RC[1],\"R1C1\")+R1C1*2";
        let a1 = A1Text::of(typed, at("B2"));
        assert_eq!(a1.text, "SUM(B1:C2,\"R1C1\")+$A$1*2");
        // Outside a reference, and at its ends, each place has its fellow.
        for (typed_at, a1_at) in [
            (0, 0),
            (4, 4),
            (16, 9),
            (17, 10),
            (25, 18),
            (29, 22),
            (31, 24),
        ] {
            assert_eq!(a1.a1_place(typed_at), a1_at, "{typed_at}");
            assert_eq!(a1.typed_place(a1_at), typed_at, "{a1_at}");
        }
        assert_eq!(a1.a1_place(7), 9, "inside one, its end");
        assert_eq!(a1.reference_at(4), Some((4..16, 4..9)));
        assert_eq!(a1.reference_at(16), Some((4..16, 4..9)));
        assert_eq!(a1.reference_at(18), None, "text is no reference");
    }

    #[test]
    fn references_are_written_from_the_formula_s_cell() {
        let c3 = at("C3");
        for (a1, r1c1) in [
            ("=A1", "=R[-2]C[-2]"),
            ("=$A$1+C3", "=R1C1+RC"),
            ("=SUM(C1:C2)", "=SUM(R[-2]C:R[-1]C)"),
            ("=$A1*A$1", "=R[-2]C1*R1C[-2]"),
            ("=SUM($A:$A)+SUM(B:D)", "=SUM(C1)+SUM(C[-1]:C[1])"),
            ("=SUM(3:3,$1:$2)", "=SUM(R,R1:R2)"),
            (
                "=Sheet2!B2&'R1C1'!D4&\"A1 R1C1\"",
                "=Sheet2!R[-1]C[-1]&'R1C1'!R[1]C[1]&\"A1 R1C1\"",
            ),
            (
                "=Sales[[#This Row],[Qty]]*Rate+A1#",
                "=Sales[[#This Row],[Qty]]*Rate+R[-2]C[-2]#",
            ),
            ("=COUNT(A1) + RC1", "=COUNT(R[-2]C[-2]) + R[-2]C[468]"),
        ] {
            assert_eq!(to_r1c1(a1, c3), r1c1, "{a1}");
            assert_eq!(from_r1c1(r1c1, c3), a1, "{r1c1}");
        }
    }

    #[test]
    fn offsets_go_round_the_sheet_and_names_are_not_references() {
        assert_eq!(from_r1c1("=R[-1]C", at("A1")), "=A1048576");
        assert_eq!(from_r1c1("=RC[-1]", at("A1")), "=XFD1");
        assert_eq!(from_r1c1("=rc[1]+r2c2", at("A1")), "=B1+$B$2");
        // Names and functions that begin like a reference.
        for text in [
            "=Rate*Cost",
            "=COUNT(Total)",
            "=R1C1x+C_1",
            "=C.R",
            "=#REF!+TRUE",
        ] {
            assert_eq!(from_r1c1(text, at("B2")), text);
        }
        assert_eq!(from_r1c1("=Rate*Cost", at("B2")), "=Rate*Cost");
        assert_eq!(
            from_r1c1("=Table1[C]+T[[R]:[C1]]", at("B2")),
            "=Table1[C]+T[[R]:[C1]]"
        );
        assert_eq!(from_r1c1("=R1C1:R2C2", at("B2")), "=$A$1:$B$2");
        assert_eq!(from_r1c1("=SUM(C:C[1],R2)", at("B2")), "=SUM(B:C,$2:$2)");
    }

    /// `r` and `c` are what a LAMBDA over rows and columns calls them, in
    /// Excel's own examples too.
    #[test]
    fn the_names_of_let_and_lambda_stay_names() {
        for (a1, r1c1) in [
            (
                "=MAKEARRAY(2,3,LAMBDA(r,c,r*c+A1))",
                "=MAKEARRAY(2,3,LAMBDA(r,c,r*c+R[-1]C[-1]))",
            ),
            ("=LET(r,A1,c,r*2,r+c)", "=LET(r,R[-1]C[-1],c,r*2,r+c)"),
            // The formula's own row and column beside such a name.
            (
                "=LAMBDA(r,SUM(2:2,B:B)*r)(2)+SUM(2:2)",
                "=LAMBDA(r,SUM(R[0],C)*r)(2)+SUM(R)",
            ),
            ("=LET(c,1,SUM(B:C)+c)", "=LET(c,1,SUM(C[0]:C[1])+c)"),
            ("=LAMBDA(x,[r],IF(r,x,2:2))", "=LAMBDA(x,[r],IF(r,x,R[0]))"),
            // What is calculated is no name.
            ("=LET(x,2:2,SUM(x))+SUM(2:2)", "=LET(x,R,SUM(x))+SUM(R)"),
            ("=LAMBDA(2:2)", "=LAMBDA(R)"),
            ("=LET(r,{1,2;3,4},r)", "=LET(r,{1,2;3,4},r)"),
            // The arguments of another formula language, and one half typed.
            ("=LET(r;1,5;c;2;r*c)", "=LET(r;1,5;c;2;r*c)"),
            ("=LET(r,2,r*A1", "=LET(r,2,r*R[-1]C[-1]"),
        ] {
            assert_eq!(to_r1c1(a1, at("B2")), r1c1, "{a1}");
            assert_eq!(from_r1c1(r1c1, at("B2")), a1, "{r1c1}");
        }
    }

    /// Text thrown together from pieces converts without a panic, and what
    /// the parser takes comes back from R1C1 with the same meaning.
    #[test]
    fn any_text_converts() {
        const PIECES: &[&str] = &[
            "R",
            "C",
            "r",
            "c",
            "R1",
            "C1",
            "R[1]",
            "C[-1]",
            "R[",
            "]",
            "[",
            "-1",
            "99999999999",
            "R0",
            "C16385",
            "A1",
            "$A$1",
            "B:C",
            "$2:3",
            "XFD1048576",
            "'",
            "\"",
            "''",
            "\"\"",
            "!",
            "é",
            "日本",
            "#",
            "#REF!",
            "(",
            ")",
            ",",
            ":",
            " ",
            "+",
            ".",
            "_",
            "\\",
            "T[[#This Row],[C]]",
            "Sheet2!",
            "'R1 é'!",
            "SUM(",
            "LET(",
            "LAMBDA(r,c,",
            "{1,2}",
            "=",
        ];
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut random = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let cells = [at("A1"), at("C3"), at("XFD1048576")];
        let sheets = |_: &str| Some(crate::SheetId(0));
        let mut same = 0;
        for _ in 0..200_000 {
            let text: String = (0..1 + random(8))
                .map(|_| PIECES[random(PIECES.len())])
                .collect();
            let cell = cells[random(cells.len())];
            from_r1c1(&text, cell);
            let r1c1 = to_r1c1(&text, cell);
            let back = from_r1c1(&r1c1, cell);
            // `R` and `C` alone are names in A1 and lines in R1C1.
            let lettered = text.to_ascii_uppercase().replace("XFD", "");
            // Nor can a table be called A1, as `A1[x]` would have it.
            if lettered.contains(['R', 'C', '[']) {
                continue;
            }
            if let Ok(before) = super::super::parse_with(&text, &sheets) {
                let after = super::super::parse_with(&back, &sheets);
                assert_eq!(after.as_ref().ok(), Some(&before), "{text} {r1c1} {back}");
                same += 1;
            }
        }
        assert!(same > 1000, "{same}");
    }
}
