//! REGEXTEST, REGEXEXTRACT and REGEXREPLACE, on Rust's regex syntax,
//! which covers Excel's patterns short of look-around and
//! back-references (those are `#VALUE!`, as an invalid pattern is).

use regex::{Captures, Regex};

use super::array::Array;
use super::{Arg, Eval, MAX_TEXT, Result, Value, is_out, spend};
use crate::CellError;

/// The longest text REGEXREPLACE makes: twice what a cell holds, though
/// no cell shows it. A longer one is `#CALC!`.
const MOST_REPLACED: usize = 2 * MAX_TEXT;

/// A regular expression ready to use.
pub(super) struct Compiled {
    source: String,
    regex: Regex,
    /// About how many states it has.
    size: u64,
}

/// About how many states a pattern compiles to: one for each character,
/// more for a class of them, times the repeats asked for by `{n}`. A few
/// letters can ask for millions.
fn size_of_pattern(pattern: &str) -> u64 {
    // The size so far of each open group, and of its last part.
    let mut open: Vec<(u64, u64)> = vec![(0, 0)];
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        let depth = open.len();
        let last = open.last_mut().expect("the whole pattern is never closed");
        let part = match c {
            '(' => {
                open.push((0, 0));
                continue;
            }
            ')' if depth > 1 => {
                let (size, _) = open.pop().unwrap_or_default();
                let last = open.last_mut().expect("more than one was open");
                *last = (last.0.saturating_add(size), size);
                continue;
            }
            '{' => {
                let counts: String = std::iter::from_fn(|| chars.next_if(|c| *c != '}')).collect();
                let most = counts
                    .split(',')
                    .filter_map(|n| n.trim().parse::<u64>().ok())
                    .max()
                    .unwrap_or(1)
                    .max(1);
                let repeated = last.1.saturating_mul(most);
                *last = (last.0.saturating_add(repeated - last.1), repeated);
                continue;
            }
            '\\' => match chars.next() {
                Some('w' | 'W' | 'd' | 'D' | 's' | 'S' | 'p' | 'P' | 'b' | 'B') => 64,
                _ => 1,
            },
            '.' | '[' => 16,
            _ => 1,
        };
        *last = (last.0.saturating_add(part), part);
    }
    open.iter()
        .fold(0, |all, (size, _)| all.saturating_add(*size))
}

/// Every match in order, the way Perl and Excel find them: after a match
/// the search goes on from its end, so an empty match right after a
/// non-empty one counts (`a*` on `aaa` matches twice), and an empty match
/// moves on by one character.
fn all_matches<'t>(re: &Regex, text: &'t str) -> Vec<Captures<'t>> {
    let mut out = Vec::new();
    let mut pos = 0;
    // Finding each may mean going through all of the text that is left.
    while pos <= text.len() && spend(64 + (text.len() - pos) as u64 / 16) {
        let Some(caps) = re.captures_at(text, pos) else {
            break;
        };
        let whole = caps.get(0).expect("group 0 always matches");
        let (start, end) = (whole.start(), whole.end());
        out.push(caps);
        if end > start {
            pos = end;
        } else {
            // Step over one character after an empty match.
            pos = match text[end..].chars().next() {
                Some(c) => end + c.len_utf8(),
                None => break,
            };
        }
    }
    out
}

/// `text` with each of `matches` replaced by `replacement` expanded;
/// `#CALC!` when that is too long.
fn replace_matches(text: &str, matches: &[&Captures<'_>], replacement: &str) -> Result<String> {
    // Of up to four bytes a character.
    let most = 4 * MOST_REPLACED;
    let groups = replacement.matches('$').count();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for caps in matches {
        let whole = caps.get(0).expect("group 0 always matches");
        out.push_str(&text[copied..whole.start()]);
        // Each `$1` is replaced by no more than the whole match.
        if out.len() + groups * whole.len() > most.max(replacement.len()) * 4 {
            return Err(CellError::Calc);
        }
        caps.expand(replacement, &mut out);
        copied = whole.end();
        if out.len() > most {
            return Err(CellError::Calc);
        }
    }
    out.push_str(&text[copied..]);
    if out.chars().count() > MOST_REPLACED {
        return Err(CellError::Calc);
    }
    Ok(out)
}

impl Eval<'_> {
    /// The regular expression written `source`, which is most often the
    /// one used last.
    fn compiled(&self, source: String) -> Result<(Regex, u64)> {
        let mut last = self.regex.borrow_mut();
        if let Some(c) = last.as_ref().filter(|c| c.source == source) {
            return Ok((c.regex.clone(), c.size));
        }
        let size = size_of_pattern(&source);
        // The library gives up on one that takes more than 10 MB.
        if !spend(10_000 + 200 * size.min(100_000)) {
            return Err(CellError::Num);
        }
        let regex = Regex::new(&source).map_err(|_| CellError::Value)?;
        *last = Some(Compiled {
            source,
            regex: regex.clone(),
            size,
        });
        Ok((regex, size))
    }

    pub(super) fn regex(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let text = self.arg_scalar(&args[0]).to_text()?;
        let pattern = self.arg_scalar(&args[1]).to_text()?;
        let case_at = match name {
            "REGEXTEST" => 2,
            "REGEXEXTRACT" => 3,
            _ => 4,
        };
        let case = self.opt_number(args, case_at, 0.)?;
        if case != 0. && case != 1. {
            return Err(CellError::Value);
        }
        let insensitive = case == 1.;
        let source = if insensitive {
            format!("(?i){pattern}")
        } else {
            pattern
        };
        let (re, size) = self.compiled(source)?;
        spend(text.len() as u64 * (1 + size));
        if is_out() {
            return Err(CellError::Num);
        }
        Ok(match name {
            "REGEXTEST" => Value::Bool(re.is_match(&text)),
            "REGEXEXTRACT" => {
                let mode = self.opt_number(args, 2, 0.)?;
                if mode.fract() != 0. {
                    return Err(CellError::Value);
                }
                match mode as i64 {
                    // The first match.
                    0 => match re.find(&text) {
                        Some(found) => Value::Text(found.as_str().to_owned()),
                        None => return Err(CellError::NA),
                    },
                    // Every match, as a row.
                    1 => {
                        let found: Vec<Value> = all_matches(&re, &text)
                            .iter()
                            .map(|c| Value::Text(c[0].to_owned()))
                            .collect();
                        if found.is_empty() {
                            return Err(CellError::NA);
                        }
                        Array::new(1, found.len() as u32, found).into_value()
                    }
                    // The first match's capture groups, as a row; a group
                    // that took part in no match is `#N/A`.
                    2 => {
                        let caps = re.captures(&text).ok_or(CellError::NA)?;
                        if caps.len() == 1 {
                            return Ok(Value::Text(caps[0].to_owned()));
                        }
                        let groups: Vec<Value> = caps
                            .iter()
                            .skip(1)
                            .map(|g| match g {
                                Some(g) => Value::Text(g.as_str().to_owned()),
                                None => Value::Error(CellError::NA),
                            })
                            .collect();
                        Array::new(1, groups.len() as u32, groups).into_value()
                    }
                    _ => return Err(CellError::Value),
                }
            }
            _ => {
                let replacement = self.arg_scalar(&args[2]).to_text()?;
                let occurrence = self.opt_number(args, 3, 0.)?.trunc();
                let matches = all_matches(&re, &text);
                if occurrence == 0. {
                    let all: Vec<&Captures> = matches.iter().collect();
                    return replace_matches(&text, &all, &replacement).map(Value::Text);
                }
                // Only the nth match (from the end when negative).
                let index = if occurrence > 0. {
                    occurrence as usize - 1
                } else {
                    let back = (-occurrence) as usize;
                    if back > matches.len() {
                        return Ok(Value::Text(text));
                    }
                    matches.len() - back
                };
                match matches.get(index) {
                    Some(caps) => Value::Text(replace_matches(&text, &[caps], &replacement)?),
                    None => Value::Text(text),
                }
            }
        })
    }
}
