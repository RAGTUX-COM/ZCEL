//! The double-byte text functions: ASC and DBCS, PHONETIC, and LENB,
//! LEFTB, RIGHTB, MIDB, REPLACEB, FINDB and SEARCHB.
//!
//! These are as Excel computes them where no double-byte language
//! (Japanese, Chinese, Korean) is the default one, which is all zcel
//! offers. There ASC and DBCS return their text as it is, PHONETIC has no
//! furigana to give and is `#N/A`, and the B functions count each
//! character as one byte. "Character" is not the same for all of them:
//! LEFTB and RIGHTB count whole characters as LEFT and RIGHT do, and the
//! others count UTF-16 code units, so that a character outside the Basic
//! Multilingual Plane is two and can be cut in half; a half shows as the
//! replacement character.
//!
//! With a double-byte default language Excel counts two for each
//! full-width character in the B functions, ASC and DBCS convert letters,
//! digits and katakana between half and full width, and PHONETIC returns
//! the furigana of its cell. None of that is done here.

use super::{Arg, Eval, Result, Value, criteria};
use crate::CellError;

/// A position or count Excel does not take: it reads them as 32-bit
/// integers.
const TOO_LARGE: f64 = 2_147_483_648.;

/// The text of UTF-16 units, a half of a pair becoming U+FFFD.
fn from_units(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

/// The number of UTF-16 units before the character at `index`.
fn units_before(chars: &[char], index: usize) -> usize {
    chars[..index].iter().map(|c| c.len_utf16()).sum()
}

impl Eval<'_> {
    /// A count argument: 1 when it is not there at all, 0 when it is left
    /// empty, cut to a whole number.
    fn count_arg(&self, args: &[Arg], i: usize) -> Result<f64> {
        match args.get(i) {
            None => Ok(1.),
            Some(a) => Ok(self.arg_scalar(a).to_number()?.trunc()),
        }
    }

    pub(super) fn double_byte(&self, name: &str, args: &[Arg]) -> Result<Value> {
        if name == "PHONETIC" {
            return Err(CellError::NA);
        }
        let text = |i: usize| self.arg_scalar(&args[i]).to_text();
        let whole =
            |i: usize| -> Result<f64> { Ok(self.arg_scalar(&args[i]).to_number()?.trunc()) };
        Ok(match name {
            "ASC" | "DBCS" => Value::Text(text(0)?),
            "LENB" => Value::Number(text(0)?.encode_utf16().count() as f64),
            "LEFTB" | "RIGHTB" => {
                let s = text(0)?;
                let n = self.count_arg(args, 1)?;
                if n < 0. {
                    return Err(CellError::Value);
                }
                let len = s.chars().count();
                let n = (n as usize).min(len);
                Value::Text(if name == "LEFTB" {
                    s.chars().take(n).collect()
                } else {
                    s.chars().skip(len - n).collect()
                })
            }
            "MIDB" | "REPLACEB" => {
                let units: Vec<u16> = text(0)?.encode_utf16().collect();
                let (start, n) = (whole(1)?, whole(2)?);
                if start < 1. || n < 0. || start >= TOO_LARGE || n >= TOO_LARGE {
                    return Err(CellError::Value);
                }
                let from = (start as usize - 1).min(units.len());
                let to = from.saturating_add(n as usize).min(units.len());
                Value::Text(if name == "MIDB" {
                    from_units(&units[from..to])
                } else {
                    from_units(&units[..from]) + &text(3)? + &from_units(&units[to..])
                })
            }
            "FINDB" | "SEARCHB" => {
                let (needle, haystack) = (text(0)?, text(1)?);
                let start = self.count_arg(args, 2)?;
                let length = haystack.encode_utf16().count() as f64;
                // FINDB finds empty text just past the end; SEARCHB does
                // not look there.
                let last = if name == "FINDB" { length + 1. } else { length };
                if start < 1. || start > last {
                    return Err(CellError::Value);
                }
                let chars: Vec<char> = haystack.chars().collect();
                // The first character that starts at or after `start`.
                let from = (0..=chars.len())
                    .find(|&i| units_before(&chars, i) + 1 >= start as usize)
                    .unwrap_or(chars.len());
                let found = if name == "FINDB" {
                    let needle: Vec<char> = needle.chars().collect();
                    (from..=chars.len()).find(|&i| chars[i..].starts_with(&needle))
                } else {
                    // Lowered character by character, to keep positions.
                    let lower = |s: &str| -> String {
                        s.chars()
                            .map(|c| c.to_lowercase().next().unwrap_or(c))
                            .collect()
                    };
                    criteria::wildcard_find(&lower(&needle), &lower(&haystack), from)
                };
                let at = found.ok_or(CellError::Value)?;
                Value::Number(units_before(&chars, at) as f64 + 1.)
            }
            _ => return Err(CellError::Name),
        })
    }
}
