//! BESSELJ, BESSELY, BESSELI and BESSELK as Excel computes them.
//!
//! Excel does not evaluate the Bessel functions to full precision: it uses
//! the rational and polynomial approximations of Abramowitz and Stegun
//! (9.4 and 9.8) for orders 0 and 1, as they are commonly programmed, and
//! recurrence from those for the higher orders. Its results are right to
//! about eight digits, less near a zero of the function, and BESSELJ(0, 0)
//! is 1.00000000283141. A workbook that compares or rounds such results
//! depends on those digits, so this follows the same method, constant for
//! constant, including three coefficients that differ in Excel from the
//! published ones (marked below); `tests/oracle/bessel.txt` holds Excel's
//! values.

/// The largest order Excel computes; past it every function is `#NUM!`.
const MAX_ORDER: f64 = 10_000_000.;

/// Excel's sine and cosine refuse an angle this large, and with them the
/// Bessel functions of the first and second kind.
const MAX_ANGLE: f64 = 134_217_727.;

/// 2/pi and the phases pi/4 and 3pi/4, to the digits the approximations
/// were published with.
#[allow(clippy::approx_constant)] // Excel's digits, not the constant's.
const TWO_OVER_PI: f64 = 0.636619772;
const PHASE_0: f64 = 0.785398164;
const PHASE_1: f64 = 2.356194491;

/// `c[0] + y (c[1] + y (c[2] + ...))`.
fn poly(y: f64, c: &[f64]) -> f64 {
    c.iter().rev().fold(0., |acc, &k| k + y * acc)
}

/// Excel's arithmetic here gives 0 where the result would be subnormal.
fn flush(v: f64) -> f64 {
    if v.abs() < f64::MIN_POSITIVE { 0. } else { v }
}

/// The amplitude, cosine and sine of the form the functions take for a
/// large argument, or `None` where Excel's trigonometry gives up.
fn wave(ax: f64, phase: f64) -> Option<(f64, f64, f64)> {
    let xx = ax - phase;
    if xx >= MAX_ANGLE {
        return None;
    }
    Some(((TWO_OVER_PI / ax).sqrt(), xx.cos(), xx.sin()))
}

const Q0: [f64; 5] = [
    -0.1562499995e-1,
    0.1430488765e-3,
    -0.6911147651e-5,
    0.7621095161e-6,
    -0.934935152e-7,
];
const P1: [f64; 5] = [
    1.0,
    0.183105e-2,
    -0.3516396496e-4,
    0.2457520174e-5,
    -0.240337019e-6,
];
const Q1: [f64; 5] = [
    0.04687499995,
    -0.2002690873e-3,
    0.8449199096e-5,
    -0.88228987e-6,
    0.105787412e-6,
];

fn j0(x: f64) -> Option<f64> {
    let ax = x.abs();
    if ax < 8. {
        let y = x * x;
        let top = poly(
            y,
            &[
                57568490574.0,
                -13362590354.0,
                651619640.7,
                -11214424.18,
                77392.33017,
                -184.9052456,
            ],
        );
        let bottom = poly(
            y,
            &[
                57568490411.0,
                1029532985.0,
                9494680.718,
                59272.64853,
                267.8532712,
                1.0,
            ],
        );
        return Some(top / bottom);
    }
    let z = 8. / ax;
    let y = z * z;
    let (amp, cos, sin) = wave(ax, PHASE_0)?;
    // Excel: the published second coefficient is -0.1098628627e-2.
    let p = poly(
        y,
        &[
            1.0,
            -0.1098628267e-2,
            0.2734510407e-4,
            -0.2073370639e-5,
            0.2093887211e-6,
        ],
    );
    Some(amp * (cos * p - z * sin * poly(y, &Q0)))
}

fn j1(x: f64) -> Option<f64> {
    let ax = x.abs();
    if ax < 8. {
        let y = x * x;
        let top = x * poly(
            y,
            &[
                72362614232.0,
                -7895059235.0,
                242396853.1,
                -2972611.439,
                15704.48260,
                -30.16036606,
            ],
        );
        let bottom = poly(
            y,
            &[
                144725228442.0,
                2300535178.0,
                18583304.74,
                99447.43394,
                376.9991397,
                1.0,
            ],
        );
        return Some(top / bottom);
    }
    let z = 8. / ax;
    let y = z * z;
    let (amp, cos, sin) = wave(ax, PHASE_1)?;
    // Excel: the third coefficient stands twice, which costs BESSELJ of
    // order 1 its digits past the fifth between 8 and about 30.
    let p = poly(y, &[P1[0], P1[1], P1[2], P1[2], P1[3], P1[4]]);
    let ans = amp * (cos * p - z * sin * poly(y, &Q1));
    Some(if x < 0. { -ans } else { ans })
}

/// For a positive `x`.
fn y0(x: f64) -> Option<f64> {
    if x < 8. {
        let y = x * x;
        let top = poly(
            y,
            &[
                -2957821389.0,
                7062834065.0,
                -512359803.6,
                10879881.29,
                -86327.92757,
                228.4622733,
            ],
        );
        let bottom = poly(
            y,
            &[
                40076544269.0,
                745249964.8,
                7189466.438,
                47447.26470,
                226.1030244,
                1.0,
            ],
        );
        return Some(top / bottom + TWO_OVER_PI * j0(x)? * x.ln());
    }
    let z = 8. / x;
    let y = z * z;
    let (amp, cos, sin) = wave(x, PHASE_0)?;
    let p = poly(
        y,
        &[
            1.0,
            -0.1098628627e-2,
            0.2734510407e-4,
            -0.2073370639e-5,
            0.2093887211e-6,
        ],
    );
    // Excel: the published last coefficient is -0.934935152e-7.
    let q = poly(y, &[Q0[0], Q0[1], Q0[2], Q0[3], -0.934945152e-7]);
    Some(amp * (sin * p + z * cos * q))
}

/// For a positive `x`.
fn y1(x: f64) -> Option<f64> {
    if x < 8. {
        let y = x * x;
        let top = x * poly(
            y,
            &[
                -0.4900604943e13,
                0.1275274390e13,
                -0.5153438139e11,
                0.7349264551e9,
                -0.4237922726e7,
                0.8511937935e4,
            ],
        );
        let bottom = poly(
            y,
            &[
                0.2499580570e14,
                0.4244419664e12,
                0.3733650367e10,
                0.2245904002e8,
                0.1020426050e6,
                0.3549632885e3,
                1.0,
            ],
        );
        return Some(top / bottom + TWO_OVER_PI * (j1(x)? * x.ln() - 1. / x));
    }
    let z = 8. / x;
    let y = z * z;
    let (amp, cos, sin) = wave(x, PHASE_1)?;
    Some(amp * (sin * poly(y, &P1) + z * cos * poly(y, &Q1)))
}

fn i0(x: f64) -> f64 {
    let ax = x.abs();
    if ax < 3.75 {
        let y = (x / 3.75) * (x / 3.75);
        return poly(
            y,
            &[
                1.0,
                3.5156229,
                3.0899424,
                1.2067492,
                0.2659732,
                0.360768e-1,
                0.45813e-2,
            ],
        );
    }
    let y = 3.75 / ax;
    (ax.exp() / ax.sqrt())
        * poly(
            y,
            &[
                0.39894228,
                0.1328592e-1,
                0.225319e-2,
                -0.157565e-2,
                0.916281e-2,
                -0.2057706e-1,
                0.2635537e-1,
                -0.1647633e-1,
                0.392377e-2,
            ],
        )
}

fn i1(x: f64) -> f64 {
    let ax = x.abs();
    let ans = if ax < 3.75 {
        let y = (x / 3.75) * (x / 3.75);
        ax * poly(
            y,
            &[
                0.5,
                0.87890594,
                0.51498869,
                0.15084934,
                0.2658733e-1,
                0.301532e-2,
                0.32411e-3,
            ],
        )
    } else {
        let y = 3.75 / ax;
        poly(
            y,
            &[
                0.39894228,
                -0.3988024e-1,
                -0.362018e-2,
                0.163801e-2,
                -0.1031555e-1,
                0.2282967e-1,
                -0.2895312e-1,
                0.1787654e-1,
                -0.420059e-2,
            ],
        ) * (ax.exp() / ax.sqrt())
    };
    if x < 0. { -ans } else { ans }
}

/// For a positive `x`.
fn k0(x: f64) -> f64 {
    if x <= 2. {
        let y = x * x / 4.;
        return (-(x / 2.).ln() * i0(x))
            + poly(
                y,
                &[
                    -0.57721566,
                    0.42278420,
                    0.23069756,
                    0.3488590e-1,
                    0.262698e-2,
                    0.10750e-3,
                    0.74e-5,
                ],
            );
    }
    let y = 2. / x;
    ((-x).exp() / x.sqrt())
        * poly(
            y,
            &[
                1.25331414,
                -0.7832358e-1,
                0.2189568e-1,
                -0.1062446e-1,
                0.587872e-2,
                -0.251540e-2,
                0.53208e-3,
            ],
        )
}

/// For a positive `x`.
fn k1(x: f64) -> f64 {
    if x <= 2. {
        let y = x * x / 4.;
        return ((x / 2.).ln() * i1(x))
            + (1. / x)
                * poly(
                    y,
                    &[
                        1.0,
                        0.15443144,
                        -0.67278579,
                        -0.18156897,
                        -0.1919402e-1,
                        -0.110404e-2,
                        -0.4686e-4,
                    ],
                );
    }
    let y = 2. / x;
    ((-x).exp() / x.sqrt())
        * poly(
            y,
            &[
                1.25331414,
                0.23498619,
                -0.3655620e-1,
                0.1504268e-1,
                -0.780353e-2,
                0.325614e-2,
                -0.68245e-3,
            ],
        )
}

/// What decides where the downward recurrences start, and the size at
/// which they are scaled back.
const ACCURACY: f64 = 40.;
const BIG: f64 = 1e10;
const SMALL: f64 = 1e-10;

fn jn(n: u32, x: f64) -> Option<f64> {
    match n {
        0 => return j0(x),
        1 => return j1(x),
        _ => {}
    }
    let ax = x.abs();
    if ax == 0. {
        return Some(0.);
    }
    let tox = 2. / ax;
    let ans = if ax > f64::from(n) {
        let (mut below, mut at) = (j0(ax)?, j1(ax)?);
        for j in 1..n {
            let above = f64::from(j) * tox * at - below;
            below = at;
            at = above;
        }
        at
    } else {
        let start = 2 * ((n + (ACCURACY * f64::from(n)).sqrt() as u32) / 2);
        let (mut above, mut at) = (0., 1.);
        let (mut ans, mut sum, mut even) = (0., 0., false);
        for j in (1..=start).rev() {
            let below = f64::from(j) * tox * at - above;
            above = at;
            at = below;
            if at.abs() > BIG {
                at *= SMALL;
                above *= SMALL;
                ans *= SMALL;
                sum *= SMALL;
            }
            if even {
                sum += at;
            }
            even = !even;
            if j == n {
                ans = above;
            }
        }
        ans / (2. * sum - at)
    };
    Some(if x < 0. && n % 2 == 1 { -ans } else { ans })
}

fn yn(n: u32, x: f64) -> Option<f64> {
    match n {
        0 => return y0(x),
        1 => return y1(x),
        _ => {}
    }
    let tox = 2. / x;
    let (mut below, mut at) = (y0(x)?, y1(x)?);
    for j in 1..n {
        let above = f64::from(j) * tox * at - below;
        below = at;
        at = above;
    }
    Some(at)
}

fn i_n(n: u32, x: f64) -> Option<f64> {
    match n {
        0 => return Some(i0(x)),
        1 => return Some(i1(x)),
        _ => {}
    }
    if x == 0. {
        return Some(0.);
    }
    let tox = 2. / x.abs();
    let (mut above, mut at, mut ans) = (0., 1., 0.);
    let start = 2 * (n + (ACCURACY * f64::from(n)).sqrt() as u32);
    for j in (1..=start).rev() {
        let below = above + f64::from(j) * tox * at;
        above = at;
        at = below;
        if at.abs() > BIG {
            ans *= SMALL;
            at *= SMALL;
            above *= SMALL;
        }
        if j == n {
            ans = above;
        }
    }
    // An overflow on the way is an error in Excel, though the result
    // it would lead to is only 0.
    if at.is_infinite() {
        return None;
    }
    ans *= i0(x) / at;
    Some(if x < 0. && n % 2 == 1 { -ans } else { ans })
}

fn kn(n: u32, x: f64) -> f64 {
    match n {
        0 => return k0(x),
        1 => return k1(x),
        _ => {}
    }
    let tox = 2. / x;
    let (mut below, mut at) = (k0(x), k1(x));
    for j in 1..n {
        let above = below + flush(f64::from(j) * tox * at);
        below = at;
        at = above;
    }
    at
}

/// The Bessel function `kind` (`J`, `Y`, `I` or `K`) of `x` at the order
/// `order` cut to a whole number, or `None` where Excel gives `#NUM!`: a
/// negative order or one past ten million, `x` not positive for Y and K,
/// an `x` too large for Excel's sine, and a result that overflows on the
/// way.
pub(super) fn bessel(kind: char, x: f64, order: f64) -> Option<f64> {
    if order < 0. || order.trunc() > MAX_ORDER || order.is_nan() {
        return None;
    }
    let n = order.trunc() as u32;
    // The recurrence takes a step for each order, or two.
    if !super::spend(8 * u64::from(n)) {
        return None;
    }
    if matches!(kind, 'Y' | 'K') && x <= 0. {
        return None;
    }
    let v = match kind {
        'J' => jn(n, x)?,
        'Y' => yn(n, x)?,
        'I' => i_n(n, x)?,
        _ => kn(n, x),
    };
    v.is_finite().then(|| flush(v))
}
