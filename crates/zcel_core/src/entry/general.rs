//! A number as the General format writes it.
//!
//! Excel turns a number into text in one way with three widths. It first
//! rounds the number to fifteen significant digits, from its exact binary
//! value, a tie staying down (`123456789012345.5` is `123456789012345`).
//! Then it writes those digits in as many characters as the place has
//! room for, the sign not counted:
//!
//! - 20 where a number is joined to text (`&`, CONCAT, LEFT and the other
//!   text functions, VALUETOTEXT);
//! - 21 in the formula bar and in a cell being edited;
//! - 11 in a cell wide enough, in TEXT with `"General"` or `"@"`, and in
//!   a CSV file whatever the column's width.
//!
//! A cell narrower than the number needs has as many characters as
//! digits fit across it, and there the sign takes one.
//!
//! Within the room it has, the number is written as a decimal when its
//! whole part fits, losing decimals to rounding; a number below one is
//! written as a decimal only when that shows no fewer of its digits than
//! scientific notation would. Scientific notation keeps as many digits as
//! fit beside its exponent, and where not even one does, the cell shows
//! `#` marks.
//!
//! All of this was fitted to 7,067 numbers through every power of ten
//! Excel holds, each in the three places and in a cell at fifteen widths,
//! and agrees on all of them. `oracle/general.txt` keeps a quarter.

/// The significant digits of a number: at most fifteen, the first not
/// zero and the last not zero, with the power of ten of the first.
struct Digits {
    negative: bool,
    digits: Vec<u8>,
    exp: i32,
}

/// The digits and exponent of `text`, which `{:e}` wrote.
fn split(text: &str) -> (Vec<u8>, i32) {
    let (mantissa, exp) = text.split_once('e').unwrap_or((text, "0"));
    let digits = mantissa
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|b| b - b'0')
        .collect();
    (digits, exp.parse().unwrap_or(0))
}

/// Adds one in the last place of `digits`, returning whether the carry
/// ran off the front (the digits are then `1` and zeros, one power up).
fn bump(digits: &mut [u8]) -> bool {
    for d in digits.iter_mut().rev() {
        if *d < 9 {
            *d += 1;
            return false;
        }
        *d = 0;
    }
    if let Some(first) = digits.first_mut() {
        *first = 1;
    }
    true
}

fn trimmed(mut digits: Vec<u8>) -> Vec<u8> {
    while digits.len() > 1 && digits.last() == Some(&0) {
        digits.pop();
    }
    digits
}

impl Digits {
    /// `n` rounded to fifteen significant digits, a tie staying down, or
    /// `None` for zero and for what is not a number.
    fn of(n: f64) -> Option<Self> {
        if n == 0. || !n.is_finite() {
            return None;
        }
        let a = n.abs();
        // Sixteen digits, rounded from the exact value: the sixteenth
        // decides, unless it is a five, which the rounding may have made
        // of something just below or just above.
        let (mut digits, mut exp) = split(&format!("{a:.15e}"));
        let up = match digits.get(15).copied().unwrap_or(0) {
            5 => {
                // The exact digits further on tell a tie from more.
                let (long, e) = split(&format!("{a:.60e}"));
                exp = e;
                let more = long
                    .get(16..)
                    .is_some_and(|rest| rest.iter().any(|d| *d != 0));
                let fifteenth_on = long.get(15).copied().unwrap_or(0);
                digits = long;
                fifteenth_on > 5 || (fifteenth_on == 5 && more)
            }
            d => d > 5,
        };
        digits.truncate(15);
        if up && bump(&mut digits) {
            exp += 1;
        }
        Some(Self {
            negative: n < 0.,
            digits: trimmed(digits),
            exp,
        })
    }

    /// These digits rounded half up to `keep` significant ones. With
    /// `keep` zero the number rounds to one in the place above its first
    /// digit, or to nothing, which the empty digits stand for.
    fn rounded(&self, keep: usize) -> (Vec<u8>, i32) {
        if self.digits.len() <= keep {
            return (self.digits.clone(), self.exp);
        }
        let up = self.digits[keep] >= 5;
        let mut digits = self.digits[..keep].to_vec();
        let mut exp = self.exp;
        if keep == 0 {
            return if up {
                (vec![1], exp + 1)
            } else {
                (Vec::new(), exp)
            };
        }
        if up && bump(&mut digits) {
            exp += 1;
        }
        (trimmed(digits), exp)
    }
}

fn text_of(digits: &[u8]) -> String {
    digits.iter().map(|d| char::from(b'0' + d)).collect()
}

/// Digits as a decimal: `123.45`, `0.00012`, `1200`.
fn decimal_form(digits: &[u8], exp: i32) -> String {
    if digits.is_empty() {
        return "0".to_owned();
    }
    if exp < 0 {
        return format!("0.{}{}", "0".repeat((-exp - 1) as usize), text_of(digits));
    }
    let whole = exp as usize + 1;
    if digits.len() <= whole {
        return format!("{}{}", text_of(digits), "0".repeat(whole - digits.len()));
    }
    format!(
        "{}.{}",
        text_of(&digits[..whole]),
        text_of(&digits[whole..])
    )
}

/// Digits in scientific notation: `1.2345E+20`, `1E-07`.
fn scientific_form(digits: &[u8], exp: i32) -> String {
    let mut out = text_of(&digits[..1]);
    if digits.len() > 1 {
        out.push('.');
        out.push_str(&text_of(&digits[1..]));
    }
    let sign = if exp < 0 { '-' } else { '+' };
    format!("{out}E{sign}{:02}", exp.abs())
}

/// The characters Excel sets aside for an exponent: `E`, its sign and
/// two digits, or as many as the exponent one further on would have, so
/// that `E-99` and `E+99` are given the room of three.
fn exponent_room(exp: i32) -> usize {
    2 + (exp.unsigned_abs() + 1).to_string().len().max(2)
}

/// How many digits scientific notation shows in `room` characters: what
/// is left beside the exponent, less the point when there is more than
/// one digit, and one in any case, to be tried.
fn scientific_digits(room: usize, exp: i32) -> usize {
    match room.saturating_sub(exponent_room(exp)) {
        0..=2 => 1,
        left => left - 1,
    }
}

/// `n` in the General format within `room` characters, the sign counted
/// among them when `sign_counts`. `None` when not even one digit and an
/// exponent fit, where a cell shows `#` marks.
pub fn general_in(n: f64, room: usize, sign_counts: bool) -> Option<String> {
    let Some(number) = Digits::of(n) else {
        return Some("0".to_owned());
    };
    let sign = if number.negative { "-" } else { "" };
    let room = if number.negative && sign_counts {
        room.checked_sub(1)?
    } else {
        room
    };
    let exp = number.exp;
    let scientific = |room: usize| -> Option<String> {
        let (digits, exp) = number.rounded(scientific_digits(room, exp));
        let text = scientific_form(&digits, exp);
        (text.len() <= room).then(|| format!("{sign}{text}"))
    };
    if exp >= 0 {
        // The whole part and as many decimals as fit after a point.
        let whole = exp as usize + 1;
        if whole <= room {
            let decimals = room.saturating_sub(whole + 1);
            let (digits, exp) = number.rounded(whole + decimals);
            let text = decimal_form(&digits, exp);
            if text.len() <= room {
                return Some(format!("{sign}{text}"));
            }
        }
        return scientific(room);
    }
    // Below one: `0.`, the zeros, then what digits there is room for.
    let lead = 2 + (-exp - 1) as usize;
    let as_decimal = room.saturating_sub(lead);
    let as_scientific = match room.saturating_sub(exponent_room(exp)) {
        0 => 0,
        _ => scientific_digits(room, exp),
    };
    let needed = number.digits.len();
    if as_decimal >= 1 && needed.min(as_decimal) >= needed.min(as_scientific) {
        let (digits, exp) = number.rounded(as_decimal);
        let text = decimal_form(&digits, exp);
        if text.len() <= room {
            return Some(format!("{sign}{text}"));
        }
    }
    if room < 5 {
        // No scientific form is this short: the decimals that fit, which
        // may leave nothing but a zero, with its sign.
        let decimals = room as i32 - 2;
        let keep = (exp + 1 + decimals.max(0)).max(0) as usize;
        let (digits, exp) = if exp + 1 + decimals.max(0) < 0 {
            (Vec::new(), exp)
        } else {
            number.rounded(keep)
        };
        return Some(format!("{sign}{}", decimal_form(&digits, exp)));
    }
    scientific(room)
}

/// A number as text where it is joined to text: `1.5E-10&""` is
/// `0.00000000015`.
pub fn general_text(n: f64) -> String {
    general_in(n, 20, false).unwrap_or_default()
}

/// A number as a cell wide enough shows it in the General format, as
/// TEXT with `"General"` gives it. Excel writes it so to a CSV file too;
/// zcel keeps all fifteen digits there, see [`general_edit`].
pub fn general_shown(n: f64) -> String {
    general_in(n, 11, false).unwrap_or_default()
}

/// A number as the formula bar shows it, and as it is edited. It is also
/// how zcel writes one to a CSV file, as it never drops a digit of the
/// fifteen.
pub fn general_edit(n: f64) -> String {
    general_in(n, 21, false).unwrap_or_default()
}

/// A number as a cell `chars` digits wide shows it in the General
/// format, or `None` where the cell shows `#` marks.
pub fn general_in_width(n: f64, chars: usize) -> Option<String> {
    let most = if n < 0. { 12 } else { 11 };
    general_in(n, chars.min(most), true)
}

/// A number as a cell shows it in the General format, the cell's width
/// given by `fits`, which tells whether a text fits across it. Excel
/// counts a cell's room in digits, so the room is the longest run of
/// digits that fits. `None` where the cell shows `#` marks.
pub fn general_fitting(n: f64, fits: impl Fn(&str) -> bool) -> Option<String> {
    let chars = (1..=12).rev().find(|c| fits(&"0".repeat(*c))).unwrap_or(0);
    general_in_width(n, chars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_widths() {
        assert_eq!(general_text(1.5e-10), "0.00000000015");
        assert_eq!(general_shown(1.5e-10), "1.5E-10");
        assert_eq!(general_edit(1e-19), "0.0000000000000000001");
        assert_eq!(general_text(1e-19), "1E-19");
        assert_eq!(general_text(1e20), "1E+20");
        assert_eq!(general_edit(1e20), "100000000000000000000");
        assert_eq!(general_shown(123456789012.), "1.23457E+11");
        assert_eq!(general_shown(12345678901.), "12345678901");
        assert_eq!(general_shown(0.1 + 0.2), "0.3");
        assert_eq!(general_text(1. / 3.), "0.333333333333333");
        assert_eq!(general_shown(1. / 3.), "0.333333333");
        assert_eq!(general_text(-0.5), "-0.5");
        assert_eq!(general_text(0.), "0");
    }

    #[test]
    fn a_tie_at_the_fifteenth_digit_stays_down() {
        assert_eq!(general_text(123_456_789_012_345.5), "123456789012345");
        assert_eq!(general_text(999_999_999_999_999.5), "999999999999999");
        assert_eq!(general_text(1_234_567_890_123_455.), "1234567890123450");
        assert_eq!(general_text(1_234_567_890_123_456.), "1234567890123460");
    }

    #[test]
    fn a_narrow_cell() {
        assert_eq!(
            general_in_width(1234567890.1234567, 9).as_deref(),
            Some("1.235E+09")
        );
        assert_eq!(
            general_in_width(1234567890.1234567, 5).as_deref(),
            Some("1E+09")
        );
        assert_eq!(general_in_width(1234567890.1234567, 4), None);
        assert_eq!(general_in_width(1e-307, 5), None);
        assert_eq!(general_in_width(1e-307, 4).as_deref(), Some("0"));
        assert_eq!(general_in_width(-1.5e-301, 4).as_deref(), Some("-0"));
        assert_eq!(general_in_width(1.5e-99, 7).as_deref(), Some("2E-99"));
        assert_eq!(
            general_fitting(1234.5678, |t| t.len() <= 6).as_deref(),
            Some("1234.6")
        );
    }

    /// Every number of `oracle/general.txt`, in every place Excel was
    /// asked for it.
    #[test]
    fn numbers_become_text_as_in_excel() {
        let file = include_str!("oracle/general.txt");
        let mut widths: Vec<f64> = Vec::new();
        let (mut count, mut wrong) = (0, Vec::new());
        for line in file.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            match parts[..] {
                ["W", ref w @ ..] => {
                    widths = w.iter().map(|w| w.parse().expect("a width")).collect();
                }
                ["G", number, joined, text, bar, at, csv, ref shown @ ..] => {
                    count += 1;
                    let n: f64 = number.parse().expect("a number");
                    let mut check = |place: String, got: String, want: &str| {
                        if got != want {
                            wrong.push(format!("{number} {place}: zcel {got}, Excel {want}"));
                        }
                    };
                    check("joined to text".to_owned(), general_text(n), joined);
                    check("in TEXT General".to_owned(), general_shown(n), text);
                    check("in TEXT @".to_owned(), general_shown(n), at);
                    check("in a CSV file".to_owned(), general_shown(n), csv);
                    check("in the formula bar".to_owned(), general_edit(n), bar);
                    assert_eq!(shown.len(), widths.len());
                    for (width, want) in widths.iter().zip(shown) {
                        let chars = width.floor() as usize;
                        let got = general_in_width(n, chars).unwrap_or_else(|| "#".repeat(chars));
                        check(format!("in a cell {width} wide"), got, want);
                    }
                }
                _ => panic!("line {line:?}"),
            }
        }
        assert!(count >= 1700, "{count} numbers");
        assert!(
            wrong.is_empty(),
            "{} differ from Excel:\n{}",
            wrong.len(),
            wrong
                .iter()
                .take(40)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}
