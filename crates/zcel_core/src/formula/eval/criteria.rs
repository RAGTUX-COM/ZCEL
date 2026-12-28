//! Criteria as SUMIF, COUNTIF and friends take them (`5`, `">=10"`,
//! `"app*"`, `"<>"`), and wildcard text matching.

use std::cmp::Ordering;
use std::sync::Arc;

use super::fold::FoldedText;
use super::{compare_numbers, spend};
use crate::entry::{Place, number_from_text};
use crate::format::DateSystem;
use crate::{CellError, CellPicture, CellValue};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Op {
    fn holds(self, ord: Ordering) -> bool {
        match self {
            Self::Eq => ord.is_eq(),
            Self::Ne => ord.is_ne(),
            Self::Lt => ord.is_lt(),
            Self::Le => ord.is_le(),
            Self::Gt => ord.is_gt(),
            Self::Ge => ord.is_ge(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Target {
    Number(f64),
    /// Lower-cased; `=` and `<>` treat it as a wildcard pattern, compiled
    /// once when it has wildcards in it.
    Text(FoldedText, Option<Box<[Glob]>>),
    Bool(bool),
    Error(CellError),
    Picture(Arc<CellPicture>),
    /// An empty criterion: `""` matches blank cells and empty text, while
    /// `"="` (strict) matches only blank cells.
    Empty {
        strict: bool,
    },
}

/// A test applied to each cell of a criteria range.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Criterion {
    op: Op,
    target: Target,
    /// What a date in the text of a cell counts from.
    dates: DateSystem,
}

/// The value an equality criterion picks out, for finding the cells it
/// matches in a lookup index rather than testing every cell.
#[derive(Debug, Clone, Copy)]
pub(super) enum Wanted<'a> {
    /// A number; cells holding text that reads as it match too.
    Number(f64),
    /// Text equal to this, ignoring case.
    Text(&'a FoldedText),
    Bool(bool),
}

/// How a comparison orders the cells it passes against its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Order {
    Lt,
    Le,
    Gt,
    Ge,
}

impl Order {
    /// Whether a cell ordering as `ord` against the value passes.
    pub fn holds(self, ord: Ordering) -> bool {
        match self {
            Self::Lt => ord.is_lt(),
            Self::Le => ord.is_le(),
            Self::Gt => ord.is_gt(),
            Self::Ge => ord.is_ge(),
        }
    }
}

/// The cells a comparison or a wildcard pattern passes, for finding them
/// in a lookup index: always cells of one kind, never blanks.
#[derive(Debug, Clone, Copy)]
pub(super) enum Span<'a> {
    /// Numbers ordering against this one as wanted, to 15 digits.
    Numbers(Order, f64),
    /// Text ordering against this ignoring case as wanted.
    Texts(Order, &'a FoldedText),
    Bools(Order, bool),
    /// Text matching a lower-cased wildcard pattern.
    Pattern(&'a [Glob]),
}

/// What a `<>` criterion fails, every other cell (blanks too) passing.
#[derive(Debug, Clone, Copy)]
pub(super) enum Unequal<'a> {
    /// Numbers equal to this to 15 digits; text that reads as it passes.
    Number(f64),
    /// Text equal to this, ignoring case.
    Text(&'a FoldedText),
    Bool(bool),
    /// Text matching a lower-cased wildcard pattern.
    Pattern(&'a [Glob]),
}

impl Criterion {
    /// Cells holding this picture.
    pub fn equal_picture(picture: Arc<CellPicture>) -> Self {
        Self {
            op: Op::Eq,
            target: Target::Picture(picture),
            dates: DateSystem::default(),
        }
    }

    /// The test a cell of a list's criteria puts on the column its heading
    /// names. Bare text passes text that begins with it, unless it reads as
    /// a number, a truth value or an error.
    pub fn of_cell(cell: &CellValue, dates: DateSystem) -> Self {
        let test = match cell {
            CellValue::Number(n) => Self::equal_number(*n),
            CellValue::Bool(b) => Self::equal_bool(*b),
            CellValue::Error(e) => Self {
                op: Op::Eq,
                target: Target::Error(*e),
                dates,
            },
            CellValue::Picture(p) => Self::equal_picture(p.clone()),
            CellValue::Text(t) => {
                let test = Self::parse(t, dates);
                match test.target {
                    Target::Text(..) | Target::Empty { strict: false }
                        if !t.starts_with(['<', '>', '=']) =>
                    {
                        Self::beginning(t)
                    }
                    _ => test,
                }
            }
        };
        test.counting(dates)
    }

    /// The same, for a book that counts its dates from another day.
    pub fn counting(self, dates: DateSystem) -> Self {
        Self { dates, ..self }
    }

    /// Text that begins with `text`, which is a pattern if it has a `*` or
    /// a `?`.
    fn beginning(text: &str) -> Self {
        let pattern = format!("{text}*");
        if text.contains(['*', '?']) {
            return Self::parse(&pattern, DateSystem::default());
        }
        let folded = FoldedText::new(text);
        let literal = folded.as_str().chars().map(Glob::Char);
        let glob = literal.chain([Glob::Any]).collect();
        Self {
            op: Op::Eq,
            target: Target::Text(FoldedText::new(&pattern), Some(glob)),
            dates: DateSystem::default(),
        }
    }

    pub fn equal_number(n: f64) -> Self {
        Self {
            op: Op::Eq,
            target: Target::Number(n),
            dates: DateSystem::default(),
        }
    }

    pub fn equal_bool(b: bool) -> Self {
        Self {
            op: Op::Eq,
            target: Target::Bool(b),
            dates: DateSystem::default(),
        }
    }

    /// A text criterion: an optional comparison (`<`, `<=`, `>`, `>=`, `=`,
    /// `<>`) and a value, read the way typed input is, so `">=50%"` and
    /// `"<2026-01-01"` compare numbers. A date is a serial in `dates`.
    pub fn parse(text: &str, dates: DateSystem) -> Self {
        let (op, rest) = [
            ("<=", Op::Le),
            (">=", Op::Ge),
            ("<>", Op::Ne),
            ("<", Op::Lt),
            (">", Op::Gt),
            ("=", Op::Eq),
        ]
        .into_iter()
        .find_map(|(prefix, op)| Some((Some(op), text.strip_prefix(prefix)?)))
        .unwrap_or((None, text));
        let target = if rest.is_empty() {
            Target::Empty {
                strict: op.is_some(),
            }
        } else {
            let number = text_as_number(rest, dates);
            match number.map_or_else(|| CellValue::parse_input(rest), |n| Some(n.into())) {
                Some(CellValue::Number(n)) => Target::Number(n),
                Some(CellValue::Bool(b)) => Target::Bool(b),
                Some(CellValue::Error(e)) => Target::Error(e),
                _ => {
                    let pattern = FoldedText::new(rest);
                    // Without wildcards a pattern matches just the text
                    // equal to it, and a `~` in it is one.
                    let glob = pattern
                        .as_str()
                        .contains(['*', '?'])
                        .then(|| glob(pattern.as_str()).into_boxed_slice());
                    Target::Text(pattern, glob)
                }
            }
        };
        Self {
            op: op.unwrap_or(Op::Eq),
            target,
            dates,
        }
    }

    /// What an equality criterion matches, when its cells can be looked
    /// up rather than tested one by one: never blanks, errors, or text by
    /// a wildcard pattern.
    pub(super) fn wanted(&self) -> Option<Wanted<'_>> {
        if self.op != Op::Eq {
            return None;
        }
        match &self.target {
            Target::Number(n) => Some(Wanted::Number(*n)),
            Target::Text(pattern, None) => Some(Wanted::Text(pattern)),
            Target::Bool(b) => Some(Wanted::Bool(*b)),
            Target::Text(_, Some(_))
            | Target::Error(_)
            | Target::Picture(_)
            | Target::Empty { .. } => None,
        }
    }

    /// Whether a lookup index can find the cells this passes, or with
    /// `counting` how many cells it fails, so an index is worth making.
    pub fn indexable(&self, counting: bool) -> bool {
        let prefixed = |glob: &[Glob]| !glob_prefix(glob).is_empty();
        self.wanted().is_some()
            || match self.span() {
                Some(Span::Pattern(glob)) => prefixed(glob),
                Some(_) => true,
                None => match self.unequal() {
                    Some(Unequal::Pattern(glob)) => counting && prefixed(glob),
                    Some(_) => counting,
                    None => false,
                },
            }
    }

    /// What a comparison (`<`, `<=`, `>`, `>=`) or an equality with a
    /// wildcard pattern passes, when an index can find those cells.
    pub(super) fn span(&self) -> Option<Span<'_>> {
        let order = match self.op {
            Op::Lt => Order::Lt,
            Op::Le => Order::Le,
            Op::Gt => Order::Gt,
            Op::Ge => Order::Ge,
            Op::Eq => {
                return match &self.target {
                    Target::Text(_, Some(glob)) => Some(Span::Pattern(glob)),
                    _ => None,
                };
            }
            Op::Ne => return None,
        };
        match &self.target {
            Target::Number(n) => Some(Span::Numbers(order, *n)),
            // Comparisons order text by the pattern as written.
            Target::Text(pattern, _) => Some(Span::Texts(order, pattern)),
            Target::Bool(b) => Some(Span::Bools(order, *b)),
            Target::Error(_) | Target::Picture(_) | Target::Empty { .. } => None,
        }
    }

    /// What a `<>` criterion with a value fails, when an index can count
    /// those cells.
    pub(super) fn unequal(&self) -> Option<Unequal<'_>> {
        if self.op != Op::Ne {
            return None;
        }
        match &self.target {
            Target::Number(n) => Some(Unequal::Number(*n)),
            Target::Text(pattern, None) => Some(Unequal::Text(pattern)),
            Target::Text(_, Some(glob)) => Some(Unequal::Pattern(glob)),
            Target::Bool(b) => Some(Unequal::Bool(*b)),
            Target::Error(_) | Target::Picture(_) | Target::Empty { .. } => None,
        }
    }

    /// Whether a cell (`None`: blank) passes.
    pub fn matches(&self, cell: Option<&CellValue>) -> bool {
        let op = self.op;
        let ord = match (&self.target, cell) {
            (Target::Empty { strict }, cell) => {
                let empty = match cell {
                    None => true,
                    Some(CellValue::Text(t)) => !strict && t.is_empty(),
                    Some(_) => false,
                };
                return match op {
                    Op::Eq => empty,
                    Op::Ne => !empty,
                    _ => false,
                };
            }
            (Target::Number(n), Some(CellValue::Number(x))) => Some(compare_numbers(*x, *n)),
            // Text that reads as the number counts as equal to it, but
            // never as more or less than it, nor as different from it.
            (Target::Number(n), Some(CellValue::Text(t))) => {
                return match op {
                    Op::Eq => text_as_number(t, self.dates)
                        .is_some_and(|x| compare_numbers(x, *n).is_eq()),
                    Op::Ne => true,
                    _ => false,
                };
            }
            (Target::Bool(b), Some(CellValue::Bool(x))) => Some(x.cmp(b)),
            (Target::Error(e), Some(CellValue::Error(x))) => (x == e).then_some(Ordering::Equal),
            (Target::Picture(p), Some(CellValue::Picture(x))) => {
                (x == p).then_some(Ordering::Equal)
            }
            (Target::Text(pattern, glob), Some(CellValue::Text(t))) => {
                if matches!(op, Op::Eq | Op::Ne) {
                    let hit = match glob {
                        Some(glob) => glob_match_folded(glob, t),
                        None => pattern.eq(t),
                    };
                    return hit == (op == Op::Eq);
                }
                Some(pattern.cmp_text(t))
            }
            // Different kinds of value never compare, so only `<>` holds.
            _ => None,
        };
        ord.map_or(op == Op::Ne, |ord| op.holds(ord))
    }
}

/// The number a criterion or the text in a cell reads as, which is how
/// arithmetic reads it: `Jan 49` is 1949 where typing it gives 2049. A
/// date is a serial in `dates`.
pub(crate) fn text_as_number(text: &str, dates: DateSystem) -> Option<f64> {
    number_from_text(text, Place::Operand, dates)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Glob {
    Any,
    One,
    Char(char),
}

pub(super) fn glob(pattern: &str) -> Vec<Glob> {
    let mut out = Vec::new();
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '*' => Glob::Any,
            '?' => Glob::One,
            // `~` makes the next character literal, so `~*` is a star. One
            // at the end is left out.
            '~' => match chars.next() {
                Some(c) => Glob::Char(c),
                None => break,
            },
            c => Glob::Char(c),
        });
    }
    out
}

/// Characters looked at, counted for the formula many at a time: of a
/// long text and a long pattern each may be looked at many times.
struct Steps(u64);

impl Steps {
    /// Counts one; `false` when the formula may take no more.
    #[inline]
    fn more(&mut self) -> bool {
        const MANY: u64 = 1 << 16;
        self.0 += 1;
        if self.0 < MANY {
            return true;
        }
        self.0 = 0;
        spend(MANY)
    }
}

impl Drop for Steps {
    fn drop(&mut self) {
        spend(self.0);
    }
}

fn glob_match(pattern: &[Glob], text: &[char]) -> bool {
    let (mut p, mut t) = (0, 0);
    // The last `*` seen and where in the text it started matching.
    let mut star: Option<(usize, usize)> = None;
    let mut steps = Steps(0);
    while t < text.len() {
        if !steps.more() {
            return false;
        }
        match pattern.get(p) {
            Some(Glob::One) => (p, t) = (p + 1, t + 1),
            Some(Glob::Char(c)) if *c == text[t] => (p, t) = (p + 1, t + 1),
            Some(Glob::Any) => {
                star = Some((p, t));
                p += 1;
            }
            // Let the last `*` take one more character and try again.
            _ => match star {
                Some((s, from)) => {
                    star = Some((s, from + 1));
                    (p, t) = (s + 1, from + 1);
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|g| *g == Glob::Any)
}

/// [`glob_match`] over the characters an iterator yields, so text can be
/// matched as it is folded, without collecting it first.
fn glob_match_chars<I: Iterator<Item = char> + Clone>(pattern: &[Glob], mut text: I) -> bool {
    let mut p = 0;
    // The last `*` seen and the text from where it started matching.
    let mut star: Option<(usize, I)> = None;
    let mut steps = Steps(0);
    loop {
        if !steps.more() {
            return false;
        }
        let mut rest = text.clone();
        let Some(c) = rest.next() else {
            break;
        };
        match pattern.get(p) {
            Some(Glob::One) => (p, text) = (p + 1, rest),
            Some(Glob::Char(g)) if *g == c => (p, text) = (p + 1, rest),
            Some(Glob::Any) => {
                star = Some((p, text.clone()));
                p += 1;
            }
            // Let the last `*` take one more character and try again.
            _ => match &mut star {
                Some((s, from)) => {
                    from.next();
                    (p, text) = (*s + 1, from.clone());
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|g| *g == Glob::Any)
}

/// Whether text matches a compiled, lower-cased pattern ignoring case.
/// Only text holding a capital sigma, which lower-cases by context, is
/// lower-cased into a new string first.
pub(super) fn glob_match_folded(pattern: &[Glob], text: &str) -> bool {
    if text.is_ascii() {
        glob_match_chars(pattern, text.chars().map(|c| c.to_ascii_lowercase()))
    } else if text.contains('Σ') {
        glob_match_chars(pattern, text.to_lowercase().chars())
    } else {
        glob_match_chars(pattern, text.chars().flat_map(char::to_lowercase))
    }
}

/// Whether all of `text` matches `pattern`, where `*` matches any run of
/// characters, `?` any one character, and `~` escapes the next one.
/// Case-sensitive: callers lower-case both sides to ignore case.
#[cfg(test)]
fn wildcard_match(pattern: &str, text: &str) -> bool {
    glob_match(&glob(pattern), &text.chars().collect::<Vec<_>>())
}

/// The fixed text a compiled pattern starts with, before its first `*`
/// or `?`: only text starting with it can match.
pub(super) fn glob_prefix(pattern: &[Glob]) -> String {
    pattern
        .iter()
        .map_while(|g| match g {
            Glob::Char(c) => Some(*c),
            Glob::Any | Glob::One => None,
        })
        .collect()
}

/// Whether text used as a lookup pattern has any wildcards in it.
pub(super) fn has_wildcards(text: &str) -> bool {
    text.contains(['*', '?', '~'])
}

/// The first character position at or after `from` where `pattern` (with
/// wildcards) matches the start of the rest of `text`.
pub(super) fn wildcard_find(pattern: &str, text: &str, from: usize) -> Option<usize> {
    let mut pattern = glob(pattern);
    pattern.push(Glob::Any);
    let text: Vec<char> = text.chars().collect();
    let star = pattern.iter().position(|g| *g == Glob::Any)?;
    let (head, rest) = pattern.split_at(star);
    let mut steps = Steps(0);
    let mut starts = |i: usize| {
        text.get(i..i + head.len()).is_some_and(|text| {
            head.iter()
                .zip(text)
                .all(|(g, c)| steps.more() && (matches!(g, Glob::One) || *g == Glob::Char(*c)))
        })
    };
    // What comes after the first `*` may be anywhere after the first
    // place the text before it is at. If it is not there, it is not after
    // a later one either.
    let at = (from..=text.len()).find(|&i| starts(i))?;
    glob_match(rest, &text[at + star..]).then_some(at)
}

/// The first non-empty run of `text` at or after character `from` that
/// `pattern` (with wildcards) matches, as a range of character positions.
/// A `*` takes as much as it can, so the longest match at the earliest
/// start wins, the way Find and Replace in other spreadsheets pick it.
pub(crate) fn wildcard_span(
    pattern: &str,
    text: &[char],
    from: usize,
) -> Option<std::ops::Range<usize>> {
    let exact = glob(pattern);
    let mut prefix = exact.clone();
    prefix.push(Glob::Any);
    (from..text.len())
        .filter(|&i| glob_match(&prefix, &text[i..]))
        .find_map(|i| {
            (i + 1..=text.len())
                .rev()
                .find(|&end| glob_match(&exact, &text[i..end]))
                .map(|end| i..end)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcards() {
        for (pattern, text, want) in [
            ("a*", "apple", true),
            ("*e", "apple", true),
            ("a?ple", "apple", true),
            ("a?ple", "aple", false),
            ("*p*l*", "apple", true),
            ("a*b*c", "aXbYbZc", true),
            ("a*b*c", "aXbYbZ", false),
            ("~*", "*", true),
            ("~*", "a", false),
            ("a~", "a", true),
            ("*~", "axb", true),
            ("", "", true),
            ("*", "", true),
            ("?", "", false),
        ] {
            assert_eq!(wildcard_match(pattern, text), want, "{pattern:?} {text:?}");
        }
        // Matching as text is folded gives what lower-casing both does.
        let texts = [
            "apple",
            "APPLE",
            "Apple pie",
            "aXbYbZc",
            "*",
            "a",
            "",
            "İx",
            "ΟΔΟΣ",
            "οδος",
            "ΣΑΣ",
            "straße",
            "\u{212A}b",
            "kb",
            "日本語",
        ];
        let patterns = [
            "a*", "*E", "a?ple", "*p*l*", "a*b*c", "~*", "", "*", "?", "i*", "i?x", "*ς", "*σ*",
            "οδοσ", "k?", "日*", "??",
        ];
        for pattern in patterns {
            let lower = pattern.to_lowercase();
            let compiled = glob(&lower);
            for text in texts {
                assert_eq!(
                    glob_match_folded(&compiled, text),
                    wildcard_match(&lower, &text.to_lowercase()),
                    "{pattern:?} {text:?}"
                );
            }
        }
        assert_eq!(wildcard_find("l?o", "hello", 0), Some(2));
        assert_eq!(wildcard_find("lo", "hello", 0), Some(3));
        assert_eq!(wildcard_find("x", "hello", 0), None);
        assert_eq!(wildcard_find("", "hi", 1), Some(1));
    }

    #[test]
    fn wildcard_spans() {
        let span = |pattern: &str, text: &str, from: usize| {
            wildcard_span(pattern, &text.chars().collect::<Vec<_>>(), from)
        };
        assert_eq!(span("l?o", "hello", 0), Some(2..5));
        assert_eq!(span("l", "hello", 3), Some(3..4));
        assert_eq!(span("l*", "hello", 0), Some(2..5), "a star is greedy");
        assert_eq!(span("a*c", "abcabc", 0), Some(0..6));
        assert_eq!(span("~*", "2*3", 0), Some(1..2));
        assert_eq!(span("x", "hello", 0), None);
        assert_eq!(span("*", "", 0), None, "empty matches do not count");
        assert_eq!(span("", "hi", 0), None);
    }

    #[test]
    fn criteria() {
        let n = |x: f64| Some(CellValue::Number(x));
        let t = |s: &str| Some(CellValue::Text(s.into()));
        let check = |crit: &str, cell: Option<CellValue>| {
            Criterion::parse(crit, DateSystem::default()).matches(cell.as_ref())
        };
        assert!(check(">5", n(6.)));
        assert!(!check(">5", n(5.)));
        assert!(check("<=5", n(5.)));
        assert!(check("<>5", n(4.)));
        assert!(check("<>5", None), "a blank is not 5");
        assert!(!check(">5", t("9")), "text never compares with numbers");
        assert!(
            check("5", t("5")),
            "text that reads as the number is equal to it"
        );
        assert!(check("=5", t("5.0")));
        assert!(check("<>5", t("5")), "but it is not unequal to it either");
        assert!(!check(">=5", t("5")));
        assert!(check("=apple", t("APPLE")));
        assert!(check("ap*", t("Apple pie")));
        assert!(check("<>ap*", t("banana")));
        assert!(check("<b", t("apple")));
        assert!(check(">=50%", n(0.5)));
        assert!(check("TRUE", Some(CellValue::Bool(true))));
        assert!(check("#N/A", Some(CellValue::Error(CellError::NA))));
        assert!(check("", None));
        assert!(check("", t("")));
        assert!(check("=", None));
        assert!(!check("=", t("")));
        assert!(check("<>", n(0.)));
        assert!(!check("<>", None));
        // A `~` is one unless the criterion has wildcards.
        assert!(check("a~b", t("a~b")) && !check("a~b", t("ab")));
        assert!(check("<>a~b", t("ab")) && check("~", t("~")));
        assert!(check("a~~*b", t("a~xb")) && !check("a~~b", t("a~b")));
        assert!(Criterion::equal_number(3.).matches(n(3.).as_ref()));
        assert!(!Criterion::equal_number(0.).matches(None));
    }
}
