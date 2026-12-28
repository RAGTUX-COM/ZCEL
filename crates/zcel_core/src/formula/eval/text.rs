//! Character codes (CHAR, CODE, UNICHAR, UNICODE), CLEAN, ENCODEURL,
//! number-to-text (FIXED, DOLLAR), NUMBERVALUE and T.

use super::{Arg, Eval, Result, Value, round_half_away};
use crate::CellError;
use crate::entry::{Place, number_from_text};

/// Characters 128-159 of Windows-1252, the character set CHAR and CODE use
/// as Excel does on Windows. Gaps in the set keep their own code.
const WINDOWS_1252: [u32; 32] = [
    0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
    0x0152, 0x8D, 0x017D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014,
    0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
];

fn char_of(code: u32) -> char {
    let code = match code {
        128..=159 => WINDOWS_1252[code as usize - 128],
        c => c,
    };
    char::from_u32(code).unwrap_or('?')
}

fn code_of(c: char) -> u32 {
    match u32::from(c) {
        c @ (0..=127 | 160..=255) => c,
        c => WINDOWS_1252
            .iter()
            .position(|w| *w == c)
            .map_or(63, |i| i as u32 + 128),
    }
}

/// The digits of `n` (not negative) before and after the decimal point,
/// with `places` after it. Excel writes a number from its 15 significant
/// digits and fills the rest with zeros, where the binary value has other
/// digits there.
fn decimal_digits(n: f64, places: usize) -> (String, String) {
    let written = format!("{n:.14e}");
    let (mantissa, exponent) = written.split_once('e').unwrap_or((&written, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let digits: Vec<char> = mantissa.chars().filter(char::is_ascii_digit).collect();
    let digit = |i: i64| -> char {
        usize::try_from(i)
            .ok()
            .and_then(|i| digits.get(i).copied())
            .unwrap_or('0')
    };
    let whole = i64::from(exponent) + 1;
    let int: String = if whole > 0 {
        (0..whole).map(digit).collect()
    } else {
        "0".to_owned()
    };
    let frac = (0..places as i64).map(|i| digit(whole + i)).collect();
    (int, frac)
}

/// `n` rounded to `decimals` places (tens, hundreds... when negative) and
/// written with that many decimals, with thousands separators if `commas`.
pub(super) fn fixed(n: f64, decimals: f64, commas: bool) -> String {
    let rounded = round_half_away(n, decimals);
    let places = decimals.max(0.) as usize;
    let (int, frac) = decimal_digits(rounded.abs(), places);
    let mut out = String::new();
    if rounded < 0. {
        out.push('-');
    }
    for (i, c) in int.chars().enumerate() {
        if commas && i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if !frac.is_empty() {
        out.push('.');
        out.push_str(&frac);
    }
    out
}

/// The longest text FIXED and DOLLAR give; a longer one is `#VALUE!`.
const MAX_WRITTEN: usize = 255;

impl Eval<'_> {
    pub(super) fn text(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let num = |i: usize| self.arg_scalar(&args[i]).to_number();
        let text = |i: usize| self.arg_scalar(&args[i]).to_text();
        let decimals = |default: f64| -> Result<f64> {
            let d = self.opt_number(args, 1, default)?.trunc();
            if d > 127. {
                return Err(CellError::Value);
            }
            Ok(d)
        };
        Ok(match name {
            "CHAR" => {
                let n = num(0)?.trunc();
                if !(1. ..=255.).contains(&n) {
                    return Err(CellError::Value);
                }
                Value::Text(char_of(n as u32).to_string())
            }
            "UNICHAR" => {
                let n = num(0)?.trunc();
                if !(1. ..=f64::from(u32::from(char::MAX))).contains(&n) {
                    return Err(CellError::Value);
                }
                // Halves of surrogate pairs are not characters, nor are
                // the code points Unicode sets aside as noncharacters.
                let code = n as u32;
                if (0xFDD0..=0xFDEF).contains(&code) || code & 0xFFFE == 0xFFFE {
                    return Err(CellError::NA);
                }
                let c = char::from_u32(code).ok_or(CellError::NA)?;
                Value::Text(c.to_string())
            }
            "CODE" | "UNICODE" => {
                let c = text(0)?.chars().next().ok_or(CellError::Value)?;
                let code = if name == "CODE" {
                    code_of(c)
                } else {
                    u32::from(c)
                };
                Value::Number(f64::from(code))
            }
            "ENCODEURL" => {
                let mut out = String::new();
                for b in text(0)?.bytes() {
                    // Excel leaves letters, digits, `-`, `_` and `.` alone,
                    // and encodes `~`, which RFC 3986 would leave.
                    if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
                        out.push(char::from(b));
                    } else {
                        out.push_str(&format!("%{b:02X}"));
                    }
                }
                // One short of the longest text a cell holds, as in Excel.
                if out.len() >= super::MAX_TEXT {
                    return Err(CellError::Value);
                }
                Value::Text(out)
            }
            "CLEAN" => Value::Text(text(0)?.chars().filter(|c| u32::from(*c) >= 32).collect()),
            "FIXED" => {
                let n = num(0)?;
                let d = decimals(2.)?;
                let no_commas = match args.get(2) {
                    Some(Arg::Value(Value::Blank)) | None => false,
                    Some(a) => self.arg_scalar(a).to_bool()?,
                };
                let text = fixed(n, d, !no_commas);
                if text.len() > MAX_WRITTEN {
                    return Err(CellError::Value);
                }
                Value::Text(text)
            }
            "DOLLAR" | "USDOLLAR" => {
                let n = num(0)?;
                // No decimals where the argument is there and empty, two
                // where it is not there.
                let places = match args.get(1) {
                    None => 2.,
                    Some(_) => decimals(0.)?,
                };
                let text = fixed(n.abs(), places, true);
                if text.len() + 3 > MAX_WRITTEN {
                    return Err(CellError::Value);
                }
                // A negative amount keeps its parentheses when it rounds
                // to nothing.
                Value::Text(if n < 0. {
                    format!("(${text})")
                } else {
                    format!("${text}")
                })
            }
            "NUMBERVALUE" => {
                let s = match self.arg_scalar(&args[0]).check()? {
                    Value::Text(s) => s,
                    v => return Ok(Value::Number(v.to_number()?)),
                };
                let separator = |i: usize, default: char| -> Result<char> {
                    match args.get(i) {
                        Some(Arg::Value(Value::Blank)) | None => Ok(default),
                        Some(a) => self
                            .arg_scalar(a)
                            .to_text()?
                            .chars()
                            .next()
                            .ok_or(CellError::Value),
                    }
                };
                let (decimal, group) = (separator(1, '.')?, separator(2, ',')?);
                if decimal == group {
                    return Err(CellError::Value);
                }
                // The spaces go, and the group separators before the
                // decimal one; then it is read as VALUE reads it, dates
                // included.
                let mut plain = String::with_capacity(s.len());
                let mut point = false;
                for c in s.chars() {
                    if c == decimal && !point {
                        point = true;
                        plain.push('.');
                    } else if c == decimal || (c == group && point) {
                        return Err(CellError::Value);
                    } else if c != ' ' && c != group {
                        plain.push(c);
                    }
                }
                let mut percents = 0;
                while plain.ends_with('%') {
                    plain.pop();
                    percents += 1;
                }
                if plain.is_empty() {
                    return Ok(Value::Number(0.));
                }
                let n = number_from_text(&plain, Place::Function, self.cells.date_system())
                    .ok_or(CellError::Value)?;
                Value::number((0..percents).fold(n, |n, _| n / 100.))
            }
            "T" => match self.arg_scalar(&args[0]) {
                Value::Text(s) => Value::Text(s),
                Value::Error(e) => return Err(e),
                Value::Picture(_) => return Err(CellError::Value),
                _ => Value::Text(String::new()),
            },
            "TEXTBEFORE" | "TEXTAFTER" => return self.text_around(name == "TEXTBEFORE", args),
            "VALUETOTEXT" => {
                let strict = self.opt_number(args, 1, 0.)? == 1.;
                Value::Text(value_text(&self.arg_scalar(&args[0]), strict))
            }
            "ARRAYTOTEXT" => {
                let strict = self.opt_number(args, 1, 0.)? == 1.;
                let area = self.area(&args[0])?;
                area.read_whole(false)?;
                let mut out = String::new();
                if strict {
                    out.push('{');
                }
                for r in 0..area.rows() {
                    if r > 0 {
                        out.push_str(if strict { ";" } else { ", " });
                    }
                    for c in 0..area.cols() {
                        if c > 0 {
                            out.push_str(if strict { "," } else { ", " });
                        }
                        out.push_str(&value_text(&self.area_get(&area, r, c), strict));
                    }
                    // Four bytes a character at most.
                    if out.len() > 4 * super::MAX_TEXT {
                        return Err(CellError::Calc);
                    }
                }
                if strict {
                    out.push('}');
                }
                if out.chars().count() > super::MAX_TEXT {
                    return Err(CellError::Calc);
                }
                Value::Text(out)
            }
            _ => return Err(CellError::Name),
        })
    }

    /// TEXTBEFORE and TEXTAFTER: the text before (or after) the
    /// `instance_num`th delimiter, counted from the end when negative.
    /// `match_mode` 1 ignores case; `match_end` 1 lets the end of the text
    /// (the start, counting back) stand for a delimiter; `if_not_found`
    /// replaces `#N/A`.
    fn text_around(&self, before: bool, args: &[Arg]) -> Result<Value> {
        let text = self.arg_scalar(&args[0]).to_text()?;
        let delimiters: Vec<String> = match &args[1] {
            Arg::Value(Value::Array(a)) => a
                .values()
                .iter()
                .map(Value::to_text)
                .collect::<Result<Vec<_>>>()?,
            arg => vec![self.arg_scalar(arg).to_text()?],
        };
        let instance = self.opt_number(args, 2, 1.)?.trunc();
        let ignore_case = self.opt_number(args, 3, 0.)? != 0.;
        let match_end = self.opt_number(args, 4, 0.)? != 0.;
        if instance == 0. || instance.abs() > text.chars().count() as f64 + 1. {
            return Err(CellError::Value);
        }
        let not_found = || match args.get(5) {
            Some(Arg::Value(Value::Blank)) | None => Err(CellError::NA),
            Some(a) => Ok(self.arg_scalar(a)),
        };
        let (haystack, needles): (Vec<char>, Vec<Vec<char>>) = if ignore_case {
            (
                text.to_lowercase().chars().collect(),
                delimiters
                    .iter()
                    .map(|d| d.to_lowercase().chars().collect())
                    .collect(),
            )
        } else {
            (
                text.chars().collect(),
                delimiters.iter().map(|d| d.chars().collect()).collect(),
            )
        };
        let chars: Vec<char> = text.chars().collect();
        // Every (start, end) where a delimiter sits, in text order.
        let mut hits: Vec<(usize, usize)> = Vec::new();
        for i in 0..=haystack.len() {
            if let Some(n) = needles.iter().find(|n| haystack[i..].starts_with(n)) {
                hits.push((i, i + n.len()));
            }
        }
        let from_end = instance < 0.;
        let wanted = instance.abs() as usize;
        let hit = if from_end {
            hits.iter().rev().nth(wanted - 1).copied()
        } else {
            hits.get(wanted - 1).copied()
        };
        let (start, end) = match hit {
            Some(hit) => hit,
            // The far end of the text stands in for a missing delimiter.
            None if match_end && hits.len() + 1 == wanted => {
                if from_end {
                    (0, 0)
                } else {
                    (chars.len(), chars.len())
                }
            }
            None => return not_found(),
        };
        let out: String = if before {
            chars[..start].iter().collect()
        } else {
            chars[end..].iter().collect()
        };
        Ok(Value::Text(out))
    }
}

/// A value as VALUETOTEXT writes it: text in quotes (doubled inside) when
/// `strict`, numbers as General, booleans and errors by name.
fn value_text(v: &Value, strict: bool) -> String {
    match v {
        Value::Text(t) if strict => format!("\"{}\"", t.replace('"', "\"\"")),
        Value::Blank => String::new(),
        Value::Error(e) => e.to_string(),
        Value::Picture(p) => p.label().to_owned(),
        v => v.to_text().unwrap_or_default(),
    }
}
