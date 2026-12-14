//! BAHTTEXT, and the ten Thai functions Excel lists beside it.
//!
//! BAHTTEXT writes an amount in Thai words as Excel does. The other ten
//! (THAIDIGIT, THAIYEAR, ROUNDBAHTUP and the rest) take one argument and
//! are `#VALUE!` in Excel 365 whatever it is, so that is what they are
//! here: a workbook that uses them shows what Excel shows.

use super::{Arg, Eval, Result, Value};
use crate::CellError;

const DIGITS: [&str; 10] = [
    "ศูนย์",
    "หนึ่ง",
    "สอง",
    "สาม",
    "สี่",
    "ห้า",
    "หก",
    "เจ็ด",
    "แปด",
    "เก้า",
];
/// Hundreds, thousands, ten thousands and hundred thousands.
const PLACES: [&str; 4] = ["ร้อย", "พัน", "หมื่น", "แสน"];
const TEN: &str = "สิบ";
const TWENTY: &str = "ยี่สิบ";
/// One in the last place of a number that has something before it.
const ONE_LAST: &str = "เอ็ด";
const MILLION: &str = "ล้าน";
const BAHT: &str = "บาท";
const SATANG: &str = "สตางค์";
const EXACT: &str = "ถ้วน";
const MINUS: &str = "ลบ";

/// The words of a whole number given as decimal digits, most significant
/// first. Each six digits are read alike and followed by "million", so a
/// million million is said with the word twice.
fn words(digits: &[u8]) -> String {
    let mut out = String::new();
    let first = digits.iter().position(|&d| d != 0).unwrap_or(digits.len());
    let digits = &digits[first..];
    for (i, &d) in digits.iter().enumerate() {
        let place = (digits.len() - 1 - i) % 6;
        match (place, d) {
            (_, 0) => {}
            (0, 1) if !out.is_empty() => out.push_str(ONE_LAST),
            (0, d) => out.push_str(DIGITS[usize::from(d)]),
            (1, 1) => out.push_str(TEN),
            (1, 2) => out.push_str(TWENTY),
            (1, d) => {
                out.push_str(DIGITS[usize::from(d)]);
                out.push_str(TEN);
            }
            (place, d) => {
                out.push_str(DIGITS[usize::from(d)]);
                out.push_str(PLACES[place - 2]);
            }
        }
        if place == 0 && i + 1 < digits.len() {
            out.push_str(MILLION);
        }
    }
    out
}

/// `n` as an amount of baht in Thai words: the number to its 15
/// significant digits, rounded to whole satang with halves away from
/// zero, the baht, then the satang or the word for "exactly".
pub(super) fn baht_text(n: f64) -> String {
    // "d.dddddddddddddde±x": fifteen digits and a power of ten.
    let written = format!("{:.14e}", n.abs());
    let (mantissa, exponent) = written.split_once('e').unwrap_or((&written, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let significant: Vec<u8> = mantissa
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|b| b - b'0')
        .collect();
    // The digits down to the thousandths, the point after all but three.
    let mut digits: Vec<u8> = Vec::new();
    let whole = usize::try_from(exponent + 1).unwrap_or(0);
    let leading = usize::try_from(-(exponent + 1)).unwrap_or(0);
    digits.extend((0..whole + 3).map(|i| {
        if whole > 0 {
            significant.get(i).copied().unwrap_or(0)
        } else {
            i.checked_sub(leading)
                .and_then(|j| significant.get(j))
                .copied()
                .unwrap_or(0)
        }
    }));
    let half = digits.pop().is_some_and(|d| d >= 5);
    if half {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, 1);
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let (baht, satang) = digits.split_at(digits.len() - 2);
    let (baht, satang) = (words(baht), words(satang));
    let mut out = String::new();
    if n < 0. {
        out.push_str(MINUS);
    }
    match (baht.is_empty(), satang.is_empty()) {
        (true, true) => {
            out.push_str(DIGITS[0]);
            out.push_str(BAHT);
            out.push_str(EXACT);
        }
        (true, false) => {
            out.push_str(&satang);
            out.push_str(SATANG);
        }
        (false, true) => {
            out.push_str(&baht);
            out.push_str(BAHT);
            out.push_str(EXACT);
        }
        (false, false) => {
            out.push_str(&baht);
            out.push_str(BAHT);
            out.push_str(&satang);
            out.push_str(SATANG);
        }
    }
    out
}

impl Eval<'_> {
    pub(super) fn thai(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let value = self.arg_scalar(&args[0]).check()?;
        if name == "BAHTTEXT" {
            return Ok(Value::Text(baht_text(value.to_number()?)));
        }
        Err(CellError::Value)
    }
}
