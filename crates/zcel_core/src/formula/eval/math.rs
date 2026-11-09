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
            "CEILING" | "FLOOR" => {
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
                let q = if name == "CEILING" {
                    q.ceil()
                } else {
                    q.floor()
                };
                q * step + 0.
            }
            "CEILING.MATH" | "FLOOR.MATH" | "CEILING.PRECISE" | "FLOOR.PRECISE" => {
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
                let up = name.starts_with("CEILING") != (n < 0. && mode != 0.);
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
                    all.into_iter().fold(1., |a, b| a / gcd(a, b) * b)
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
                random()
            }
            "RANDBETWEEN" => {
                self.volatile.set(true);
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
            },
            _ => return Err(CellError::Name),
        }))
    }
}
