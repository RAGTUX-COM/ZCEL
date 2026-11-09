//! Criteria as SUMIF, COUNTIF and friends take them (`5`, `">=10"`,
//! `"app*"`, `"<>"`), and wildcard text matching.

use std::cmp::Ordering;

use super::compare_numbers;
use crate::{CellError, CellValue};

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
    /// Lower-cased; `=` and `<>` treat it as a wildcard pattern.
    Text(String),
    Bool(bool),
    Error(CellError),
    /// An empty criterion: `""` matches blank cells and empty text, while
    /// `"="` (strict) matches only blank cells.
    Empty {
        strict: bool,
    },
}

/// A test applied to each cell of a criteria range.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Criterion {
    op: Op,
    target: Target,
}

impl Criterion {
    pub fn equal_number(n: f64) -> Self {
        Self {
            op: Op::Eq,
            target: Target::Number(n),
        }
    }

    pub fn equal_bool(b: bool) -> Self {
        Self {
            op: Op::Eq,
            target: Target::Bool(b),
        }
    }

    /// A text criterion: an optional comparison (`<`, `<=`, `>`, `>=`, `=`,
    /// `<>`) and a value, read the way typed input is, so `">=50%"` and
    /// `"<2026-01-01"` compare numbers.
    pub fn parse(text: &str) -> Self {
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
            match CellValue::parse_input(rest) {
                Some(CellValue::Number(n)) => Target::Number(n),
                Some(CellValue::Bool(b)) => Target::Bool(b),
                Some(CellValue::Error(e)) => Target::Error(e),
                _ => Target::Text(rest.to_lowercase()),
            }
        };
        Self {
            op: op.unwrap_or(Op::Eq),
            target,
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
                let as_number = match CellValue::parse_input(t) {
                    Some(CellValue::Number(x)) => compare_numbers(x, *n).is_eq(),
                    _ => false,
                };
                return match op {
                    Op::Eq => as_number,
                    Op::Ne => true,
                    _ => false,
                };
            }
            (Target::Bool(b), Some(CellValue::Bool(x))) => Some(x.cmp(b)),
            (Target::Error(e), Some(CellValue::Error(x))) => (x == e).then_some(Ordering::Equal),
            (Target::Text(pattern), Some(CellValue::Text(t))) => {
                let t = t.to_lowercase();
                if matches!(op, Op::Eq | Op::Ne) {
                    return wildcard_match(pattern, &t) == (op == Op::Eq);
                }
                Some(t.as_str().cmp(pattern.as_str()))
            }
            // Different kinds of value never compare, so only `<>` holds.
            _ => None,
        };
        ord.map_or(op == Op::Ne, |ord| op.holds(ord))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Glob {
    Any,
    One,
    Char(char),
}

fn glob(pattern: &str) -> Vec<Glob> {
    let mut out = Vec::new();
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '*' => Glob::Any,
            '?' => Glob::One,
            // `~` makes the next character literal, so `~*` is a star.
            '~' => Glob::Char(chars.next().unwrap_or('~')),
            c => Glob::Char(c),
        });
    }
    out
}

fn glob_match(pattern: &[Glob], text: &[char]) -> bool {
    let (mut p, mut t) = (0, 0);
    // The last `*` seen and where in the text it started matching.
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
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

/// Whether all of `text` matches `pattern`, where `*` matches any run of
/// characters, `?` any one character, and `~` escapes the next one.
/// Case-sensitive: callers lower-case both sides to ignore case.
pub(super) fn wildcard_match(pattern: &str, text: &str) -> bool {
    glob_match(&glob(pattern), &text.chars().collect::<Vec<_>>())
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
    (from..=text.len()).find(|&i| glob_match(&pattern, &text[i..]))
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
            ("", "", true),
            ("*", "", true),
            ("?", "", false),
        ] {
            assert_eq!(wildcard_match(pattern, text), want, "{pattern:?} {text:?}");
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
        let check =
            |crit: &str, cell: Option<CellValue>| Criterion::parse(crit).matches(cell.as_ref());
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
        assert!(Criterion::equal_number(3.).matches(n(3.).as_ref()));
        assert!(!Criterion::equal_number(0.).matches(None));
    }
}
