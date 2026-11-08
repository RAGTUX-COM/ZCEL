//! Character codes (CHAR, CODE, UNICHAR, UNICODE), CLEAN, number-to-text
//! (FIXED, DOLLAR), NUMBERVALUE and T.

use super::{Arg, Eval, Result, Value, round_half_away};
use crate::CellError;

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

/// `n` rounded to `decimals` places (tens, hundreds... when negative) and
/// written with that many decimals, with thousands separators if `commas`.
pub(super) fn fixed(n: f64, decimals: f64, commas: bool) -> String {
    let rounded = round_half_away(n, decimals);
    let places = decimals.max(0.) as usize;
    let text = format!("{:.*}", places, rounded.abs());
    let (int, frac) = text.split_once('.').unwrap_or((&text, ""));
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
        out.push_str(frac);
    }
    out
}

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
                // Halves of surrogate pairs are not characters.
                let c = char::from_u32(n as u32).ok_or(CellError::NA)?;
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
            "CLEAN" => Value::Text(text(0)?.chars().filter(|c| u32::from(*c) >= 32).collect()),
            "FIXED" => {
                let n = num(0)?;
                let d = decimals(2.)?;
                let no_commas = match args.get(2) {
                    Some(Arg::Value(Value::Blank)) | None => false,
                    Some(a) => self.arg_scalar(a).to_bool()?,
                };
                Value::Text(fixed(n, d, !no_commas))
            }
            "DOLLAR" => {
                let n = num(0)?;
                let text = fixed(n.abs(), decimals(2.)?, true);
                Value::Text(if round_half_away(n, decimals(2.)?) < 0. {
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
                let mut s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
                let mut scale = 1.;
                while let Some(rest) = s.strip_suffix('%') {
                    s.truncate(rest.len());
                    scale /= 100.;
                }
                if s.is_empty() {
                    return Ok(Value::Number(0.));
                }
                let (int, frac) = match s.split_once(decimal) {
                    Some((int, frac)) => (int, Some(frac)),
                    None => (s.as_str(), None),
                };
                if frac.is_some_and(|f| f.contains(decimal) || f.contains(group)) {
                    return Err(CellError::Value);
                }
                let mut plain: String = int.chars().filter(|c| *c != group).collect();
                if let Some(frac) = frac {
                    plain.push('.');
                    plain.push_str(frac);
                }
                let n = crate::value::parse_number(&plain)
                    .or_else(|| plain.ends_with('.').then(|| plain.parse().ok()).flatten())
                    .ok_or(CellError::Value)?;
                Value::number(n * scale)
            }
            "T" => match self.arg_scalar(&args[0]) {
                Value::Text(s) => Value::Text(s),
                Value::Error(e) => return Err(e),
                _ => Value::Text(String::new()),
            },
            _ => return Err(CellError::Name),
        })
    }
}
