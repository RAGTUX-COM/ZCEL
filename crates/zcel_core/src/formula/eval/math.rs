//! Rounding to multiples (CEILING, FLOOR, MROUND, EVEN, ODD), logarithms,
//! FACT, GCD, LCM, QUOTIENT, random numbers, and the information functions
//! ISEVEN, ISODD, TYPE, ERROR.TYPE and N.

use std::sync::atomic::{AtomicU64, Ordering};

use super::{Arg, Eval, Result, Value, round_half_away};
use crate::CellError;

/// `x` trimmed to the 15 significant digits spreadsheets keep, so that
/// `1.3 / 0.2` is exactly `6.5` before rounding to a multiple.
fn trim(x: f64) -> f64 {
    format!("{x:.14e}").parse().unwrap_or(x)
}

/// Integers above this lose precision, which GCD and LCM refuse.
const MAX_EXACT: f64 = 9_007_199_254_740_992.;

/// Binomial coefficient, kept exact as long as the product is, and
/// infinite once it is too large for a number.
fn choose(n: f64, k: f64) -> f64 {
    let k = k.min(n - k);
    let mut result = 1f64;
    for i in 0..k as u64 {
        result = result * (n - i as f64) / (i as f64 + 1.);
        // It only grows, up to half of `n`.
        if result.is_infinite() {
            break;
        }
    }
    result.round()
}

/// The product of the whole numbers from `low` to `high`, infinite once
/// it is too large for a number.
fn product(low: u64, high: u64) -> f64 {
    let mut result = 1f64;
    for i in low..=high {
        result *= i as f64;
        if result.is_infinite() {
            break;
        }
    }
    result
}

/// COMBIN takes less than this many things to choose from.
const MOST_CHOICES: f64 = 2_147_483_648.;

/// `n` in Roman numerals, `form` 0 classic to 4 most concise, as ROMAN.
fn roman(mut n: u32, form: u8) -> String {
    // Each form adds subtractive pairs that reach further back.
    const CLASSIC: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    const EXTRA: [&[(u32, &str)]; 5] = [
        &[],
        &[(950, "LM"), (450, "LD"), (95, "VC"), (45, "VL")],
        &[
            (990, "XM"),
            (950, "LM"),
            (490, "XD"),
            (450, "LD"),
            (99, "IC"),
            (95, "VC"),
            (49, "IL"),
            (45, "VL"),
        ],
        &[
            (995, "VM"),
            (990, "XM"),
            (950, "LM"),
            (495, "VD"),
            (490, "XD"),
            (450, "LD"),
            (99, "IC"),
            (95, "VC"),
            (49, "IL"),
            (45, "VL"),
        ],
        &[
            (999, "IM"),
            (995, "VM"),
            (990, "XM"),
            (950, "LM"),
            (499, "ID"),
            (495, "VD"),
            (490, "XD"),
            (450, "LD"),
            (99, "IC"),
            (95, "VC"),
            (49, "IL"),
            (45, "VL"),
        ],
    ];
    let mut table: Vec<(u32, &str)> = CLASSIC.to_vec();
    table.extend_from_slice(EXTRA[usize::from(form.min(4))]);
    table.sort_by_key(|entry| std::cmp::Reverse(entry.0));
    let mut out = String::new();
    for (value, text) in table {
        while n >= value {
            out.push_str(text);
            n -= value;
        }
    }
    out
}

/// The value of a Roman numeral, or `None` for text that is not one.
fn arabic(text: &str) -> Option<f64> {
    if text.is_empty() {
        return Some(0.);
    }
    let value = |c: char| -> Option<u32> {
        Some(match c.to_ascii_uppercase() {
            'I' => 1,
            'V' => 5,
            'X' => 10,
            'L' => 50,
            'C' => 100,
            'D' => 500,
            'M' => 1000,
            _ => return None,
        })
    };
    let values: Vec<u32> = text.chars().map(value).collect::<Option<_>>()?;
    let mut total = 0i64;
    for (i, v) in values.iter().enumerate() {
        if values.get(i + 1).is_some_and(|next| next > v) {
            total -= i64::from(*v);
        } else {
            total += i64::from(*v);
        }
    }
    Some(total as f64)
}

fn gcd(mut a: f64, mut b: f64) -> f64 {
    while b != 0. {
        (a, b) = (b, a % b);
    }
    a
}

/// A uniformly distributed number in `[0, 1)`.
pub(super) fn random() -> f64 {
    static STATE: AtomicU64 = AtomicU64::new(0);
    // Seeded from the clock the first time; splitmix64 steps after that.
    let seed = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x9E37_79B9_7F4A_7C15, |d| d.as_nanos() as u64)
    };
    let _ = STATE.compare_exchange(0, seed() | 1, Ordering::Relaxed, Ordering::Relaxed);
    let mut z = STATE
        .fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed)
        .wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

impl Eval<'_> {
    pub(super) fn math(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let one = || self.arg_scalar(&args[0]);
        let num = |i: usize| self.arg_scalar(&args[i]).to_number();
        let opt = |i: usize, default: f64| self.opt_number(args, i, default);
        Ok(Value::number(match name {
            // ECMA.CEILING is CEILING under the name ISO/IEC 29500 gives it.
            "CEILING" | "FLOOR" | "ECMA.CEILING" => {
                let (n, step) = (num(0)?, num(1)?);
                if step == 0. {
                    if name == "FLOOR" && n != 0. {
                        return Err(CellError::Div0);
                    }
                    return Ok(Value::Number(0.));
                }
                if n > 0. && step < 0. {
                    return Err(CellError::Num);
                }
                let q = trim(n / step);
                let q = if name != "FLOOR" { q.ceil() } else { q.floor() };
                q * step + 0.
            }
            "CEILING.MATH" | "FLOOR.MATH" | "CEILING.PRECISE" | "FLOOR.PRECISE" | "ISO.CEILING" => {
                let n = num(0)?;
                let step = opt(1, 1.)?.abs();
                let mode = if name.ends_with("MATH") {
                    opt(2, 0.)?
                } else {
                    0.
                };
                if step == 0. {
                    return Ok(Value::Number(0.));
                }
                let q = trim(n / step);
                // For negative numbers a mode other than 0 flips the direction.
                let up = name.contains("CEILING") != (n < 0. && mode != 0.);
                let q = if up { q.ceil() } else { q.floor() };
                q * step + 0.
            }
            "MROUND" => {
                let (n, step) = (num(0)?, num(1)?);
                if step == 0. {
                    return Ok(Value::Number(0.));
                }
                if n * step < 0. {
                    return Err(CellError::Num);
                }
                round_half_away(trim(n / step), 0.) * step
            }
            "EVEN" | "ODD" => {
                let n = num(0)?;
                let m = n.abs().ceil();
                let m = if name == "EVEN" {
                    (m / 2.).ceil() * 2.
                } else if m % 2. == 0. {
                    m + 1.
                } else {
                    m
                };
                if n < 0. { -m } else { m }
            }
            "LOG" | "LOG10" | "LN" => {
                let n = num(0)?;
                let base = match name {
                    "LOG" => opt(1, 10.)?,
                    "LOG10" => 10.,
                    _ => std::f64::consts::E,
                };
                if n <= 0. || base <= 0. {
                    return Err(CellError::Num);
                }
                if base == 1. {
                    return Err(CellError::Div0);
                }
                match name {
                    "LN" => n.ln(),
                    _ if base == 10. => n.log10(),
                    _ => n.ln() / base.ln(),
                }
            }
            "EXP" => num(0)?.exp(),
            "SIN" => num(0)?.sin(),
            "COS" => num(0)?.cos(),
            "TAN" => num(0)?.tan(),
            "ASIN" | "ACOS" => {
                let x = num(0)?;
                if !(-1. ..=1.).contains(&x) {
                    return Err(CellError::Num);
                }
                if name == "ASIN" { x.asin() } else { x.acos() }
            }
            "ATAN" => num(0)?.atan(),
            // Excel's argument order is (x, y).
            "ATAN2" => {
                let (x, y) = (num(0)?, num(1)?);
                if x == 0. && y == 0. {
                    return Err(CellError::Div0);
                }
                y.atan2(x)
            }
            "SINH" => num(0)?.sinh(),
            "COSH" => num(0)?.cosh(),
            "TANH" => num(0)?.tanh(),
            "ASINH" => num(0)?.asinh(),
            "ACOSH" => {
                let x = num(0)?;
                if x < 1. {
                    return Err(CellError::Num);
                }
                x.acosh()
            }
            "ATANH" => {
                let x = num(0)?;
                if x.abs() >= 1. {
                    return Err(CellError::Num);
                }
                x.atanh()
            }
            "ACOT" => {
                let x = num(0)?;
                std::f64::consts::FRAC_PI_2 - x.atan()
            }
            "COT" | "CSC" | "COTH" | "CSCH" => {
                let x = num(0)?;
                if x == 0. {
                    return Err(CellError::Div0);
                }
                match name {
                    "COT" => 1. / x.tan(),
                    "CSC" => 1. / x.sin(),
                    "COTH" => 1. / x.tanh(),
                    _ => 1. / x.sinh(),
                }
            }
            "SEC" => 1. / num(0)?.cos(),
            "SECH" => 1. / num(0)?.cosh(),
            "ACOTH" => {
                let x = num(0)?;
                if x.abs() <= 1. {
                    return Err(CellError::Num);
                }
                (1. / x).atanh()
            }
            "COMBIN" | "COMBINA" | "PERMUT" | "PERMUTATIONA" => {
                let (n, k) = (num(0)?.trunc(), num(1)?.trunc());
                if n < 0. || k < 0. || (name != "COMBINA" && name != "PERMUTATIONA" && k > n) {
                    return Err(CellError::Num);
                }
                match name {
                    "COMBIN" if n >= MOST_CHOICES => return Err(CellError::Num),
                    "COMBIN" => choose(n, k),
                    // Combinations with repetition: C(n + k - 1, k).
                    "COMBINA" => {
                        if n == 0. && k == 0. {
                            1.
                        } else if n == 0. {
                            return Err(CellError::Num);
                        } else {
                            choose(n + k - 1., k)
                        }
                    }
                    "PERMUT" => product((n - k + 1.) as u64, n as u64),
                    _ => n.powf(k),
                }
            }
            "ROMAN" => {
                let n = num(0)?.trunc();
                let form = match args.get(1) {
                    Some(Arg::Value(Value::Bool(true))) | None => 0,
                    Some(Arg::Value(Value::Bool(false))) => 4,
                    Some(_) => opt(1, 0.)?.trunc() as i64,
                };
                if !(0. ..=3999.).contains(&n) || !(0..=4).contains(&form) {
                    return Err(CellError::Value);
                }
                return Ok(Value::Text(roman(n as u32, form as u8)));
            }
            "ARABIC" => {
                let text = self.arg_scalar(&args[0]).to_text()?;
                let text = text.trim();
                let (negative, body) = match text.strip_prefix('-') {
                    Some(rest) => (true, rest),
                    None => (false, text),
                };
                if body.chars().count() > 255 {
                    return Err(CellError::Value);
                }
                let value = arabic(body).ok_or(CellError::Value)?;
                if negative { -value } else { value }
            }
            "BASE" => {
                let n = num(0)?.trunc();
                let radix = num(1)?.trunc();
                let min_length = opt(2, 0.)?.trunc();
                if !(0. ..2f64.powi(53)).contains(&n)
                    || !(2. ..=36.).contains(&radix)
                    || !(0. ..=255.).contains(&min_length)
                {
                    return Err(CellError::Num);
                }
                let (mut n, radix) = (n as u64, radix as u64);
                let mut digits = Vec::new();
                loop {
                    let d = (n % radix) as u32;
                    digits.push(std::char::from_digit(d, radix as u32).unwrap_or('0'));
                    n /= radix;
                    if n == 0 {
                        break;
                    }
                }
                while (digits.len() as f64) < min_length {
                    digits.push('0');
                }
                let text: String = digits.iter().rev().collect::<String>().to_ascii_uppercase();
                return Ok(Value::Text(text));
            }
            "DECIMAL" => {
                let text = self.arg_scalar(&args[0]).to_text()?;
                let radix = num(1)?.trunc();
                if !(2. ..=36.).contains(&radix) {
                    return Err(CellError::Num);
                }
                let text = text.trim();
                if text.is_empty() || text.chars().count() > 255 {
                    return Err(CellError::Num);
                }
                let mut value = 0f64;
                for c in text.chars() {
                    let d = c.to_digit(radix as u32).ok_or(CellError::Num)?;
                    value = value * radix + f64::from(d);
                }
                if value >= 2f64.powi(53) {
                    return Err(CellError::Num);
                }
                value
            }
            "DEGREES" => num(0)?.to_degrees(),
            "RADIANS" => num(0)?.to_radians(),
            "SQRTPI" => {
                let x = num(0)?;
                if x < 0. {
                    return Err(CellError::Num);
                }
                (x * std::f64::consts::PI).sqrt()
            }
            "FACT" => {
                let n = num(0)?.trunc();
                if n < 0. {
                    return Err(CellError::Num);
                }
                (1..=n.min(171.) as u32).map(f64::from).product()
            }
            "GCD" | "LCM" => {
                let mut all = Vec::new();
                self.numbers(args, |n| all.push(n.trunc()))?;
                if all.iter().any(|n| *n < 0. || *n >= MAX_EXACT) {
                    return Err(CellError::Num);
                }
                if name == "GCD" {
                    all.into_iter().fold(0., gcd)
                } else if all.contains(&0.) {
                    0.
                } else {
                    let multiple = all.into_iter().try_fold(1., |a, b| {
                        let multiple = a / gcd(a, b) * b;
                        (multiple < MAX_EXACT).then_some(multiple)
                    });
                    multiple.ok_or(CellError::Num)?
                }
            }
            "QUOTIENT" => {
                let (n, d) = (num(0)?, num(1)?);
                if d == 0. {
                    return Err(CellError::Div0);
                }
                (n / d).trunc()
            }
            "RAND" => {
                self.volatile.set(true);
                self.drawn.set(true);
                random()
            }
            "RANDBETWEEN" => {
                self.volatile.set(true);
                self.drawn.set(true);
                let (low, high) = (num(0)?.ceil(), num(1)?.floor());
                if low > high {
                    return Err(CellError::Num);
                }
                (low + (random() * (high - low + 1.)).floor()).min(high)
            }
            "ISEVEN" | "ISODD" => {
                let v = one().check()?;
                if matches!(v, Value::Bool(_)) {
                    return Err(CellError::Value);
                }
                let even = v.to_number()?.trunc() % 2. == 0.;
                return Ok(Value::Bool(even == (name == "ISEVEN")));
            }
            "TYPE" => match &args[0] {
                Arg::Range(_, r) if !r.is_single() => 64.,
                arg => match self.arg_scalar(arg) {
                    Value::Blank | Value::Number(_) => 1.,
                    Value::Text(_) => 2.,
                    Value::Bool(_) => 4.,
                    Value::Error(_) => 16.,
                    Value::Array(_) => 64.,
                    Value::Picture(_) | Value::Lambda(_) => 128.,
                },
            },
            "ERROR.TYPE" => match one() {
                Value::Error(e) => match e {
                    CellError::Null => 1.,
                    CellError::Div0 => 2.,
                    CellError::Value => 3.,
                    CellError::Ref => 4.,
                    CellError::Name => 5.,
                    CellError::Num => 6.,
                    CellError::NA => 7.,
                    CellError::GettingData => 8.,
                    CellError::Spill => 9.,
                    CellError::Connect => 10.,
                    CellError::Blocked => 11.,
                    CellError::Unknown => 12.,
                    CellError::Field => 13.,
                    CellError::Calc => 14.,
                    CellError::Circular => return Err(e),
                },
                _ => return Err(CellError::NA),
            },
            "N" => match one() {
                Value::Number(n) => n,
                Value::Bool(b) => f64::from(u8::from(b)),
                Value::Text(_) | Value::Blank | Value::Array(_) => 0.,
                Value::Error(e) => return Err(e),
                Value::Picture(_) | Value::Lambda(_) => return Err(CellError::Value),
            },
            _ => return Err(CellError::Name),
        }))
    }
}
