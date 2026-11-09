//! REGEXTEST, REGEXEXTRACT and REGEXREPLACE, on Rust's regex syntax,
//! which covers Excel's patterns short of look-around and
//! back-references (those are `#VALUE!`, as an invalid pattern is).

use regex::{Captures, Regex};

use super::array::Array;
use super::{Arg, Eval, Result, Value};
use crate::CellError;

/// Every match in order, the way Perl and Excel find them: after a match
/// the search goes on from its end, so an empty match right after a
/// non-empty one counts (`a*` on `aaa` matches twice), and an empty match
/// moves on by one character.
fn all_matches<'t>(re: &Regex, text: &'t str) -> Vec<Captures<'t>> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos <= text.len() {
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

/// `text` with each of `matches` replaced by `replacement` expanded.
fn replace_matches(text: &str, matches: &[&Captures<'_>], replacement: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for caps in matches {
        let whole = caps.get(0).expect("group 0 always matches");
        out.push_str(&text[copied..whole.start()]);
        caps.expand(replacement, &mut out);
        copied = whole.end();
    }
    out.push_str(&text[copied..]);
    out
}

impl Eval<'_> {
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
        let re = Regex::new(&source).map_err(|_| CellError::Value)?;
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
                    return Ok(Value::Text(replace_matches(&text, &all, &replacement)));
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
                    Some(caps) => Value::Text(replace_matches(&text, &[caps], &replacement)),
                    None => Value::Text(text),
                }
            }
        })
    }
}
