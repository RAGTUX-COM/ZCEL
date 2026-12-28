//! Probability distributions and the statistical tests built on them:
//! the normal, Student's t, chi-squared, F, binomial, negative binomial,
//! Poisson, exponential, gamma, beta, log-normal, Weibull and
//! hypergeometric distributions, confidence intervals, Z.TEST, T.TEST,
//! CHISQ.TEST, F.TEST, PROB and Fisher's transformation. The numerics
//! are the standard ones: Lanczos for the gamma function, series and
//! continued fractions for the incomplete gamma and beta functions, and
//! Wichura's AS241 for the inverse normal.

// AS241's coefficients are the paper's, to the digit.
#![allow(clippy::excessive_precision)]

use super::engineering::erfc;
use super::{Arg, Eval, Result, Value, spend};
use crate::CellError;

const LANCZOS_G: f64 = 7.;
const LANCZOS: [f64; 9] = [
    0.999_999_999_999_809_9,
    676.520_368_121_885_1,
    -1_259.139_216_722_402_8,
    771.323_428_777_653_1,
    -176.615_029_162_140_6,
    12.507_343_278_686_905,
    -0.138_571_095_265_720_12,
    9.984_369_578_019_572e-6,
    1.505_632_735_149_311_6e-7,
];

/// ln Γ(x) for x > 0.
pub(super) fn ln_gamma(x: f64) -> f64 {
    if x < 0.5 {
        // Reflection, for accuracy near zero.
        let s = (std::f64::consts::PI * x).sin();
        return (std::f64::consts::PI / s.abs()).ln() - ln_gamma(1. - x);
    }
    let x = x - 1.;
    let mut a = LANCZOS[0];
    let t = x + LANCZOS_G + 0.5;
    for (i, c) in LANCZOS.iter().enumerate().skip(1) {
        a += c / (x + i as f64);
    }
    0.5 * (2. * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + a.ln()
}

/// Γ(x), `None` at the poles and past the overflow point.
pub(super) fn gamma(x: f64) -> Option<f64> {
    if x <= 0. && x.fract() == 0. {
        return None;
    }
    if x > 171.624 {
        return None;
    }
    if x < 0.5 {
        let s = (std::f64::consts::PI * x).sin();
        return Some(std::f64::consts::PI / (s * gamma(1. - x)?));
    }
    // Exact for small integers, where the factorial is.
    if x.fract() == 0. && x <= 171. {
        return Some((1..x as u64).map(|i| i as f64).product());
    }
    Some(ln_gamma(x).exp())
}

/// The regularised lower incomplete gamma function P(a, x).
pub(super) fn gamma_p(a: f64, x: f64) -> f64 {
    if x <= 0. {
        return 0.;
    }
    if x < a + 1. {
        // Series.
        let mut sum = 1. / a;
        let mut term = sum;
        let mut n = a;
        for _ in 0..1000 {
            n += 1.;
            term *= x / n;
            sum += term;
            if term.abs() < sum.abs() * 1e-16 {
                break;
            }
        }
        (sum.ln() - x + a * x.ln() - ln_gamma(a)).exp()
    } else {
        1. - gamma_q_fraction(a, x)
    }
}

/// Q(a, x) = 1 - P(a, x) by continued fraction, for x >= a + 1.
fn gamma_q_fraction(a: f64, x: f64) -> f64 {
    let tiny = 1e-300;
    let mut b = x + 1. - a;
    let mut c = 1. / tiny;
    let mut d = 1. / b;
    let mut h = d;
    for i in 1..1000 {
        let an = -(i as f64) * (i as f64 - a);
        b += 2.;
        d = an * d + b;
        if d.abs() < tiny {
            d = tiny;
        }
        c = b + an / c;
        if c.abs() < tiny {
            c = tiny;
        }
        d = 1. / d;
        let delta = d * c;
        h *= delta;
        if (delta - 1.).abs() < 1e-16 {
            break;
        }
    }
    (-x + a * x.ln() - ln_gamma(a)).exp() * h
}

pub(super) fn gamma_q(a: f64, x: f64) -> f64 {
    if x <= 0. {
        return 1.;
    }
    if x < a + 1. {
        1. - gamma_p(a, x)
    } else {
        gamma_q_fraction(a, x)
    }
}

/// The regularised incomplete beta function I_x(a, b).
pub(super) fn beta_i(x: f64, a: f64, b: f64) -> f64 {
    if x <= 0. {
        return 0.;
    }
    if x >= 1. {
        return 1.;
    }
    // Whole-number shapes make it a binomial tail, which a running
    // product keeps exact where the continued fraction drifts.
    if a.fract() == 0. && b.fract() == 0. && a + b <= 2000. {
        if x > 0.5 {
            return 1. - beta_i(1. - x, b, a);
        }
        let n = a + b - 1.;
        let mut term = (1. - x).powf(n);
        let mut sum = if a == 0. { term } else { 0. };
        let mut j = 0.;
        while j < n {
            term *= (n - j) / (j + 1.) * x / (1. - x);
            j += 1.;
            if j >= a {
                sum += term;
            }
        }
        return sum.min(1.);
    }
    let front =
        (ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1. - x).ln()).exp();
    if x < (a + 1.) / (a + b + 2.) {
        front * beta_fraction(x, a, b) / a
    } else {
        1. - front * beta_fraction(1. - x, b, a) / b
    }
}

/// Lentz's continued fraction for the incomplete beta function.
fn beta_fraction(x: f64, a: f64, b: f64) -> f64 {
    let tiny = 1e-300;
    let qab = a + b;
    let qap = a + 1.;
    let qam = a - 1.;
    let mut c = 1.;
    let mut d = 1. - qab * x / qap;
    if d.abs() < tiny {
        d = tiny;
    }
    d = 1. / d;
    let mut h = d;
    for m in 1..1000 {
        let m = m as f64;
        let m2 = 2. * m;
        let aa = m * (b - m) * x / ((qam + m2) * (a + m2));
        d = 1. + aa * d;
        if d.abs() < tiny {
            d = tiny;
        }
        c = 1. + aa / c;
        if c.abs() < tiny {
            c = tiny;
        }
        d = 1. / d;
        h *= d * c;
        let aa = -(a + m) * (qab + m) * x / ((a + m2) * (qap + m2));
        d = 1. + aa * d;
        if d.abs() < tiny {
            d = tiny;
        }
        c = 1. + aa / c;
        if c.abs() < tiny {
            c = tiny;
        }
        d = 1. / d;
        let delta = d * c;
        h *= delta;
        if (delta - 1.).abs() < 1e-16 {
            break;
        }
    }
    h
}

/// The standard normal cumulative distribution.
pub(super) fn normal_cdf(z: f64) -> f64 {
    0.5 * erfc(-z / std::f64::consts::SQRT_2)
}

pub(super) fn normal_pdf(z: f64) -> f64 {
    (-0.5 * z * z).exp() / (2. * std::f64::consts::PI).sqrt()
}

/// The inverse of the standard normal distribution (Wichura, AS241).
pub(super) fn normal_inv(p: f64) -> Option<f64> {
    if !(0. ..=1.).contains(&p) || p == 0. || p == 1. {
        return None;
    }
    let q = p - 0.5;
    if q.abs() <= 0.425 {
        let r = 0.180_625 - q * q;
        let num = (((((((2_509.080_928_730_122_7 * r + 33_430.575_583_588_13) * r
            + 67_265.770_927_008_7)
            * r
            + 45_921.953_931_549_87)
            * r
            + 13_731.693_765_509_461)
            * r
            + 1_971.590_950_306_551_3)
            * r
            + 133.141_667_891_784_38)
            * r
            + 3.387_132_872_796_366_5)
            * q;
        let den = ((((((5_226.495_278_852_854_6 * r + 28_729.085_735_721_943) * r
            + 39_307.895_800_092_71)
            * r
            + 21_213.794_301_586_595)
            * r
            + 5_394.196_021_424_751)
            * r
            + 687.187_007_492_057_9)
            * r
            + 42.313_330_701_600_91)
            * r
            + 1.;
        return Some(num / den);
    }
    let r = if q < 0. { p } else { 1. - p };
    let mut r = (-r.ln()).sqrt();
    let value = if r <= 5. {
        r -= 1.6;
        let num = ((((((7.745_450_142_783_414e-4 * r + 0.022_723_844_989_269_184) * r
            + 0.241_780_725_177_450_6)
            * r
            + 1.270_458_252_452_368_4)
            * r
            + 3.647_848_324_763_204_5)
            * r
            + 5.769_497_221_460_691)
            * r
            + 4.630_337_846_156_546)
            * r
            + 1.423_437_110_749_683_6;
        let den = ((((((1.050_750_071_644_416_9e-9 * r + 5.475_938_084_995_345e-4) * r
            + 0.015_198_666_563_616_457)
            * r
            + 0.148_103_976_427_480_08)
            * r
            + 0.689_767_334_985_100_1)
            * r
            + 1.676_384_830_183_803_8)
            * r
            + 2.053_191_626_637_758_9)
            * r
            + 1.;
        num / den
    } else {
        r -= 5.;
        let num = ((((((2.010_334_399_292_288_1e-7 * r + 2.711_555_568_743_487_6e-5) * r
            + 0.001_242_660_947_388_078_4)
            * r
            + 0.026_532_189_526_576_124)
            * r
            + 0.296_560_571_828_504_87)
            * r
            + 1.784_826_539_917_291_3)
            * r
            + 5.463_784_911_164_114)
            * r
            + 6.657_904_643_501_103;
        let den = ((((((2.044_263_103_389_939_7e-15 * r + 1.421_511_758_316_445_9e-7) * r
            + 1.846_318_317_510_054_8e-5)
            * r
            + 7.868_691_311_456_132e-4)
            * r
            + 0.014_875_361_290_850_615)
            * r
            + 0.136_929_880_922_735_8)
            * r
            + 0.599_832_206_555_887_8)
            * r
            + 1.;
        num / den
    };
    Some(if q < 0. { -value } else { value })
}

/// Finds x in `[lo, hi]` with `f(x) = target` for an increasing `f`, by
/// bisection to full precision.
fn invert(f: impl Fn(f64) -> f64, target: f64, mut lo: f64, mut hi: f64) -> f64 {
    // Widen the bracket until it holds the target.
    for _ in 0..200 {
        if f(hi) >= target {
            break;
        }
        lo = hi;
        hi *= 2.;
    }
    for _ in 0..300 {
        let mid = 0.5 * (lo + hi);
        if mid <= lo || mid >= hi {
            break;
        }
        if f(mid) < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

fn ln_choose(n: f64, k: f64) -> f64 {
    ln_gamma(n + 1.) - ln_gamma(k + 1.) - ln_gamma(n - k + 1.)
}

fn binomial_pmf(k: f64, n: f64, p: f64) -> f64 {
    if p == 0. {
        return if k == 0. { 1. } else { 0. };
    }
    if p == 1. {
        return if k == n { 1. } else { 0. };
    }
    (ln_choose(n, k) + k * p.ln() + (n - k) * (1. - p).ln()).exp()
}

fn binomial_cdf(k: f64, n: f64, p: f64) -> f64 {
    if k < 0. {
        return 0.;
    }
    if k >= n {
        return 1.;
    }
    // The tail of the incomplete beta function.
    1. - beta_i(p, k + 1., n - k)
}

fn t_cdf(t: f64, df: f64) -> f64 {
    let x = df / (df + t * t);
    let tail = 0.5 * beta_i(x, df / 2., 0.5);
    if t >= 0. { 1. - tail } else { tail }
}

/// The right tail, to its last digit however far out: what is left of 1
/// is not.
fn t_right(t: f64, df: f64) -> f64 {
    t_cdf(-t, df)
}

fn t_pdf(t: f64, df: f64) -> f64 {
    (ln_gamma((df + 1.) / 2.)
        - ln_gamma(df / 2.)
        - 0.5 * (df * std::f64::consts::PI).ln()
        - (df + 1.) / 2. * (1. + t * t / df).ln())
    .exp()
}

/// The left-tail inverse of Student's t.
fn t_inv(p: f64, df: f64) -> f64 {
    if p == 0.5 {
        return 0.;
    }
    let lower = p < 0.5;
    let q = if lower { p } else { 1. - p };
    // The beta inverse gives x = df / (df + t^2).
    let x = beta_inv(2. * q, df / 2., 0.5);
    let t = (df * (1. - x) / x).sqrt();
    if lower { -t } else { t }
}

fn beta_inv(p: f64, a: f64, b: f64) -> f64 {
    if p <= 0. {
        return 0.;
    }
    if p >= 1. {
        return 1.;
    }
    invert(|x| beta_i(x, a, b), p, 0., 1.)
}

fn gamma_inv(p: f64, k: f64, theta: f64) -> f64 {
    if p <= 0. {
        return 0.;
    }
    invert(|x| gamma_p(k, x / theta), p, 0., k.max(1.) * theta * 2.)
}

fn f_cdf(x: f64, d1: f64, d2: f64) -> f64 {
    if x <= 0. {
        return 0.;
    }
    beta_i(d1 * x / (d1 * x + d2), d1 / 2., d2 / 2.)
}

/// The right tail, worked out as itself for the same reason as
/// [`t_right`].
fn f_right(x: f64, d1: f64, d2: f64) -> f64 {
    if x <= 0. {
        return 1.;
    }
    beta_i(d2 / (d1 * x + d2), d2 / 2., d1 / 2.)
}

fn f_pdf(x: f64, d1: f64, d2: f64) -> f64 {
    if x < 0. {
        return 0.;
    }
    if x == 0. {
        return if d1 < 2. {
            f64::INFINITY
        } else if d1 == 2. {
            1.
        } else {
            0.
        };
    }
    (0.5 * (d1 * (d1 * x).ln() + d2 * d2.ln() - (d1 + d2) * (d1 * x + d2).ln())
        - x.ln()
        - ln_gamma(d1 / 2.)
        - ln_gamma(d2 / 2.)
        + ln_gamma((d1 + d2) / 2.))
    .exp()
}

fn f_inv(p: f64, d1: f64, d2: f64) -> f64 {
    if p <= 0. {
        return 0.;
    }
    let x = beta_inv(p, d1 / 2., d2 / 2.);
    if x >= 1. {
        return f64::INFINITY;
    }
    d2 * x / (d1 * (1. - x))
}

/// The most trials, and the largest population, the binomial and the
/// hypergeometric distribution are worked out for: Excel gives `#NUM!`
/// for more.
const MOST_TRIALS: f64 = 2_147_483_647.;

/// How many terms of a distribution are added up one by one, before it is
/// worked out as a whole.
const MOST_TERMS: f64 = 1000.;

/// The chances of the counts a distribution gives, as shares of one
/// another: from the likeliest count down and up for as long as they add
/// anything.
struct Shares {
    first: f64,
    shares: Vec<f64>,
}

impl Shares {
    /// Of the counts `low` to `high`, `ratio` giving how many times as
    /// likely as a count the one after it is.
    fn new(low: f64, high: f64, likeliest: f64, ratio: impl Fn(f64) -> f64) -> Self {
        /// A share too small to change the sum of the others.
        const NOTHING: f64 = 1e-20;
        let likeliest = likeliest.clamp(low, high);
        let mut shares = Vec::new();
        let (mut share, mut k) = (1., likeliest);
        while k > low && share > NOTHING {
            k -= 1.;
            share /= ratio(k);
            shares.push(share);
        }
        shares.reverse();
        shares.push(1.);
        let (first, mut share, mut k) = (k, 1., likeliest);
        while k < high && share > NOTHING {
            share *= ratio(k);
            shares.push(share);
            k += 1.;
        }
        // At most a few hundred thousand, of the largest numbers taken.
        spend(16 * shares.len() as u64);
        Self { first, shares }
    }

    /// Of successes in `n` trials.
    fn binomial(n: f64, p: f64) -> Self {
        let odds = p / (1. - p);
        Self::new(0., n, ((n + 1.) * p).floor(), |k| (n - k) / (k + 1.) * odds)
    }

    /// The chance of `low` to `high`.
    fn between(&self, low: f64, high: f64) -> f64 {
        let place = |k: f64| (k - self.first).clamp(0., self.shares.len() as f64) as usize;
        let (from, to) = (place(low), place(high + 1.));
        let all: f64 = self.shares.iter().sum();
        self.shares[from..to].iter().sum::<f64>() / all
    }

    /// The fewest that are, with all fewer, as likely as `alpha`.
    fn fewest(&self, alpha: f64) -> f64 {
        let wanted = alpha * self.shares.iter().sum::<f64>();
        let mut sum = 0.;
        let fewer = self.shares.iter().take_while(|share| {
            sum += *share;
            sum < wanted
        });
        self.first + fewer.count() as f64
    }
}

/// The chance of `low` to `high` successes in `n` trials.
fn binomial_range(low: f64, high: f64, n: f64, p: f64) -> f64 {
    if high - low >= MOST_TERMS && p > 0. && p < 1. {
        return Shares::binomial(n, p).between(low, high);
    }
    let mut sum = 0.;
    let mut k = low;
    while k <= high {
        sum += binomial_pmf(k, n, p);
        k += 1.;
    }
    sum
}

/// The chance of `low` to `x` successes, of which `low` is the fewest
/// there can be.
fn hypergeometric_cdf(x: f64, low: f64, n: f64, successes: f64, population: f64) -> f64 {
    if x - low >= MOST_TERMS {
        let likeliest = ((n + 1.) * (successes + 1.) / (population + 2.)).floor();
        let shares = Shares::new(low, n.min(successes), likeliest, |k| {
            (n - k) * (successes - k) / ((k + 1.) * (population - successes - n + k + 1.))
        });
        return shares.between(low, x);
    }
    let mut sum = 0.;
    let mut k = low;
    while k <= x {
        sum += hypergeometric_pmf(k, n, successes, population);
        k += 1.;
    }
    sum
}

fn hypergeometric_pmf(x: f64, n: f64, successes: f64, population: f64) -> f64 {
    (ln_choose(successes, x) + ln_choose(population - successes, n - x) - ln_choose(population, n))
        .exp()
}

impl Eval<'_> {
    /// The numbers of a range or array, every cell required to be one.
    fn sample(&self, arg: &Arg) -> Result<Vec<f64>> {
        let mut out = Vec::new();
        self.numbers(std::slice::from_ref(arg), |n| out.push(n))?;
        Ok(out)
    }

    pub(super) fn distribution(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let num = |i: usize| self.arg_scalar(&args[i]).to_number();
        let opt = |i: usize, default: f64| self.opt_number(args, i, default);
        let flag = |i: usize, default: bool| -> Result<bool> {
            match args.get(i) {
                Some(Arg::Value(Value::Blank)) | None => Ok(default),
                Some(a) => self.arg_scalar(a).to_bool(),
            }
        };
        let num_err = CellError::Num;
        let value = match name {
            "NORM.DIST" | "NORMDIST" => {
                let (x, mean, sd) = (num(0)?, num(1)?, num(2)?);
                let cumulative = flag(3, true)?;
                if sd <= 0. {
                    return Err(num_err);
                }
                let z = (x - mean) / sd;
                if cumulative {
                    normal_cdf(z)
                } else {
                    normal_pdf(z) / sd
                }
            }
            "NORM.S.DIST" => {
                let z = num(0)?;
                if flag(1, true)? {
                    normal_cdf(z)
                } else {
                    normal_pdf(z)
                }
            }
            "NORMSDIST" => normal_cdf(num(0)?),
            "PHI" => normal_pdf(num(0)?),
            "GAUSS" => normal_cdf(num(0)?) - 0.5,
            "NORM.INV" | "NORMINV" => {
                let (p, mean, sd) = (num(0)?, num(1)?, num(2)?);
                if sd <= 0. {
                    return Err(num_err);
                }
                mean + sd * normal_inv(p).ok_or(num_err)?
            }
            "NORM.S.INV" | "NORMSINV" => normal_inv(num(0)?).ok_or(num_err)?,
            "STANDARDIZE" => {
                let (x, mean, sd) = (num(0)?, num(1)?, num(2)?);
                if sd <= 0. {
                    return Err(num_err);
                }
                (x - mean) / sd
            }
            "T.DIST" => {
                let (x, df) = (num(0)?, num(1)?.trunc());
                let cumulative = flag(2, true)?;
                if df < 1. {
                    return Err(num_err);
                }
                if cumulative {
                    t_cdf(x, df)
                } else {
                    t_pdf(x, df)
                }
            }
            "T.DIST.2T" | "T.DIST.RT" | "TDIST" => {
                let (x, df) = (num(0)?, num(1)?.trunc());
                if df < 1. {
                    return Err(num_err);
                }
                let tails = match name {
                    "TDIST" => num(2)?.trunc(),
                    "T.DIST.2T" => 2.,
                    _ => 1.,
                };
                if name != "T.DIST.RT" && x < 0. {
                    return Err(num_err);
                }
                if !(tails == 1. || tails == 2.) {
                    return Err(num_err);
                }
                let upper = t_right(x, df);
                if tails == 2. { 2. * upper } else { upper }
            }
            "T.INV" => {
                let (p, df) = (num(0)?, num(1)?.trunc());
                if p <= 0. || p >= 1. || df < 1. {
                    return Err(num_err);
                }
                t_inv(p, df)
            }
            "T.INV.2T" | "TINV" => {
                let (p, df) = (num(0)?, num(1)?.trunc());
                if p <= 0. || p > 1. || df < 1. {
                    return Err(num_err);
                }
                -t_inv(p / 2., df)
            }
            "CHISQ.DIST" => {
                let (x, df) = (num(0)?, num(1)?.trunc());
                let cumulative = flag(2, true)?;
                if x < 0. || df < 1. || df > 1e10 {
                    return Err(num_err);
                }
                if cumulative {
                    gamma_p(df / 2., x / 2.)
                } else if x == 0. {
                    if df < 2. {
                        return Err(num_err);
                    } else if df == 2. {
                        0.5
                    } else {
                        0.
                    }
                } else {
                    ((df / 2. - 1.) * x.ln() - x / 2. - (df / 2.) * 2f64.ln() - ln_gamma(df / 2.))
                        .exp()
                }
            }
            "CHISQ.DIST.RT" | "CHIDIST" => {
                let (x, df) = (num(0)?, num(1)?.trunc());
                if x < 0. || df < 1. || df > 1e10 {
                    return Err(num_err);
                }
                gamma_q(df / 2., x / 2.)
            }
            "CHISQ.INV" | "CHISQ.INV.RT" | "CHIINV" => {
                let (p, df) = (num(0)?, num(1)?.trunc());
                if p < 0. || p > 1. || df < 1. || df > 1e10 {
                    return Err(num_err);
                }
                let left = if name == "CHISQ.INV" { p } else { 1. - p };
                if left >= 1. {
                    return Err(num_err);
                }
                gamma_inv(left, df / 2., 2.)
            }
            "CHISQ.TEST" | "CHITEST" => {
                let (actual, expected) = (self.area(&args[0])?, self.area(&args[1])?);
                let (rows, cols) = (actual.rows(), actual.cols());
                if (expected.rows(), expected.cols()) != (rows, cols) {
                    return Err(CellError::NA);
                }
                actual.read_whole(false)?;
                let mut statistic = 0.;
                for r in 0..rows {
                    for c in 0..cols {
                        let a = self.area_get(&actual, r, c).to_number()?;
                        let e = self.area_get(&expected, r, c).to_number()?;
                        if e == 0. {
                            return Err(CellError::Div0);
                        }
                        statistic += (a - e) * (a - e) / e;
                    }
                }
                let df = if rows == 1 || cols == 1 {
                    f64::from(rows * cols) - 1.
                } else {
                    f64::from((rows - 1) * (cols - 1))
                };
                if df < 1. {
                    return Err(num_err);
                }
                gamma_q(df / 2., statistic / 2.)
            }
            "F.DIST" => {
                let (x, d1, d2) = (num(0)?, num(1)?.trunc(), num(2)?.trunc());
                let cumulative = flag(3, true)?;
                if x < 0. || d1 < 1. || d2 < 1. || d1 > 1e10 || d2 > 1e10 {
                    return Err(num_err);
                }
                if cumulative {
                    f_cdf(x, d1, d2)
                } else {
                    f_pdf(x, d1, d2)
                }
            }
            "F.DIST.RT" | "FDIST" => {
                let (x, d1, d2) = (num(0)?, num(1)?.trunc(), num(2)?.trunc());
                if x < 0. || d1 < 1. || d2 < 1. || d1 > 1e10 || d2 > 1e10 {
                    return Err(num_err);
                }
                f_right(x, d1, d2)
            }
            "F.INV" | "F.INV.RT" | "FINV" => {
                let (p, d1, d2) = (num(0)?, num(1)?.trunc(), num(2)?.trunc());
                if p <= 0. || p > 1. || d1 < 1. || d2 < 1. || d1 > 1e10 || d2 > 1e10 {
                    return Err(num_err);
                }
                if name == "F.INV" {
                    f_inv(p, d1, d2)
                } else {
                    // The left tail of the ratio turned over.
                    1. / f_inv(p, d2, d1)
                }
            }
            "F.TEST" | "FTEST" => {
                let (a, b) = (self.sample(&args[0])?, self.sample(&args[1])?);
                if a.len() < 2 || b.len() < 2 {
                    return Err(CellError::Div0);
                }
                let var = |v: &[f64]| {
                    let n = v.len() as f64;
                    let mean = v.iter().sum::<f64>() / n;
                    v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.)
                };
                let (va, vb) = (var(&a), var(&b));
                if va == 0. || vb == 0. {
                    return Err(CellError::Div0);
                }
                let f = va / vb;
                let p = f_cdf(f, a.len() as f64 - 1., b.len() as f64 - 1.);
                2. * p.min(1. - p)
            }
            "BINOM.DIST" | "BINOMDIST" => {
                let (s, n, p) = (num(0)?.trunc(), num(1)?.trunc(), num(2)?);
                let cumulative = flag(3, true)?;
                if s < 0. || s > n || !(0. ..=1.).contains(&p) {
                    return Err(num_err);
                }
                if cumulative {
                    binomial_cdf(s, n, p)
                } else {
                    binomial_pmf(s, n, p)
                }
            }
            "BINOM.DIST.RANGE" => {
                let (n, p, s) = (num(0)?.trunc(), num(1)?, num(2)?.trunc());
                let s2 = opt(3, s)?.trunc();
                if !(0. ..=MOST_TRIALS).contains(&n)
                    || !(0. ..=1.).contains(&p)
                    || s < 0.
                    || s > n
                    || s2 < s
                    || s2 > n
                {
                    return Err(num_err);
                }
                binomial_range(s, s2, n, p)
            }
            "BINOM.INV" | "CRITBINOM" => {
                let (n, p, alpha) = (num(0)?.trunc(), num(1)?, num(2)?);
                if !(0. ..=MOST_TRIALS).contains(&n)
                    || !(0. ..=1.).contains(&p)
                    || alpha <= 0.
                    || alpha >= 1.
                {
                    return Err(num_err);
                }
                if n > MOST_TERMS && p > 0. && p < 1. {
                    return Ok(Value::Number(Shares::binomial(n, p).fewest(alpha)));
                }
                let mut k = 0.;
                let mut cdf = binomial_pmf(0., n, p);
                while cdf < alpha && k < n {
                    k += 1.;
                    cdf += binomial_pmf(k, n, p);
                }
                k
            }
            "NEGBINOM.DIST" | "NEGBINOMDIST" => {
                let (f, s, p) = (num(0)?.trunc(), num(1)?.trunc(), num(2)?);
                let cumulative = name == "NEGBINOM.DIST" && flag(3, true)?;
                if f < 0. || s < 1. || !(0. ..=1.).contains(&p) {
                    return Err(num_err);
                }
                let pmf =
                    |k: f64| (ln_choose(k + s - 1., k) + s * p.ln() + k * (1. - p).ln()).exp();
                if cumulative && f > MOST_TERMS {
                    beta_i(p, s, f + 1.)
                } else if cumulative {
                    let mut sum = 0.;
                    let mut k = 0.;
                    while k <= f {
                        sum += pmf(k);
                        k += 1.;
                    }
                    sum
                } else {
                    pmf(f)
                }
            }
            "POISSON.DIST" | "POISSON" => {
                let (x, mean) = (num(0)?.trunc(), num(1)?);
                let cumulative = flag(2, true)?;
                if x < 0. || mean < 0. {
                    return Err(num_err);
                }
                if cumulative {
                    gamma_q(x + 1., mean)
                } else {
                    (x * mean.ln() - mean - ln_gamma(x + 1.)).exp()
                }
            }
            "EXPON.DIST" | "EXPONDIST" => {
                let (x, lambda) = (num(0)?, num(1)?);
                let cumulative = flag(2, true)?;
                if x < 0. || lambda <= 0. {
                    return Err(num_err);
                }
                if cumulative {
                    1. - (-lambda * x).exp()
                } else {
                    lambda * (-lambda * x).exp()
                }
            }
            "GAMMA.DIST" | "GAMMADIST" => {
                let (x, k, theta) = (num(0)?, num(1)?, num(2)?);
                let cumulative = flag(3, true)?;
                if x < 0. || k <= 0. || theta <= 0. {
                    return Err(num_err);
                }
                if cumulative {
                    gamma_p(k, x / theta)
                } else if x == 0. {
                    if k < 1. {
                        return Err(num_err);
                    } else if k == 1. {
                        1. / theta
                    } else {
                        0.
                    }
                } else {
                    ((k - 1.) * x.ln() - x / theta - k * theta.ln() - ln_gamma(k)).exp()
                }
            }
            "GAMMA.INV" | "GAMMAINV" => {
                let (p, k, theta) = (num(0)?, num(1)?, num(2)?);
                if p < 0. || p >= 1. || k <= 0. || theta <= 0. {
                    return Err(num_err);
                }
                gamma_inv(p, k, theta)
            }
            "GAMMA" => gamma(num(0)?).ok_or(num_err)?,
            "GAMMALN" | "GAMMALN.PRECISE" => {
                let x = num(0)?;
                if x <= 0. {
                    return Err(num_err);
                }
                ln_gamma(x)
            }
            "BETA.DIST" | "BETADIST" => {
                let (x, a, b) = (num(0)?, num(1)?, num(2)?);
                let modern = name == "BETA.DIST";
                let cumulative = if modern { flag(3, true)? } else { true };
                let shift = if modern { 4 } else { 3 };
                let (lo, hi) = (opt(shift, 0.)?, opt(shift + 1, 1.)?);
                if a <= 0. || b <= 0. || x < lo || x > hi || lo == hi {
                    return Err(num_err);
                }
                let t = (x - lo) / (hi - lo);
                if cumulative {
                    beta_i(t, a, b)
                } else {
                    ((a - 1.) * t.ln() + (b - 1.) * (1. - t).ln() + ln_gamma(a + b)
                        - ln_gamma(a)
                        - ln_gamma(b))
                    .exp()
                        / (hi - lo)
                }
            }
            "BETA.INV" | "BETAINV" => {
                let (p, a, b) = (num(0)?, num(1)?, num(2)?);
                let (lo, hi) = (opt(3, 0.)?, opt(4, 1.)?);
                if p <= 0. || p > 1. || a <= 0. || b <= 0. || lo == hi {
                    return Err(num_err);
                }
                lo + (hi - lo) * beta_inv(p, a, b)
            }
            "LOGNORM.DIST" | "LOGNORMDIST" => {
                let (x, mean, sd) = (num(0)?, num(1)?, num(2)?);
                let cumulative = name == "LOGNORMDIST" || flag(3, true)?;
                if x <= 0. || sd <= 0. {
                    return Err(num_err);
                }
                let z = (x.ln() - mean) / sd;
                if cumulative {
                    normal_cdf(z)
                } else {
                    normal_pdf(z) / (x * sd)
                }
            }
            "LOGNORM.INV" | "LOGINV" => {
                let (p, mean, sd) = (num(0)?, num(1)?, num(2)?);
                if sd <= 0. {
                    return Err(num_err);
                }
                (mean + sd * normal_inv(p).ok_or(num_err)?).exp()
            }
            "WEIBULL.DIST" | "WEIBULL" => {
                let (x, alpha, beta) = (num(0)?, num(1)?, num(2)?);
                let cumulative = flag(3, true)?;
                if x < 0. || alpha <= 0. || beta <= 0. {
                    return Err(num_err);
                }
                let t = (x / beta).powf(alpha);
                if cumulative {
                    1. - (-t).exp()
                } else {
                    alpha / beta * (x / beta).powf(alpha - 1.) * (-t).exp()
                }
            }
            "HYPGEOM.DIST" | "HYPGEOMDIST" => {
                let (x, n, successes, population) = (
                    num(0)?.trunc(),
                    num(1)?.trunc(),
                    num(2)?.trunc(),
                    num(3)?.trunc(),
                );
                let cumulative = name == "HYPGEOM.DIST" && flag(4, true)?;
                if x < 0.
                    || x > n.min(successes)
                    || x < (n - population + successes).max(0.)
                    || n <= 0.
                    || n > population
                    || successes <= 0.
                    || successes > population
                    || population <= 0.
                    || population > MOST_TRIALS
                {
                    return Err(num_err);
                }
                if cumulative {
                    let low = (n - population + successes).max(0.);
                    hypergeometric_cdf(x, low, n, successes, population)
                } else {
                    hypergeometric_pmf(x, n, successes, population)
                }
            }
            "CONFIDENCE.NORM" | "CONFIDENCE" => {
                let (alpha, sd, n) = (num(0)?, num(1)?, num(2)?.trunc());
                if alpha <= 0. || alpha >= 1. || sd <= 0. || n < 1. {
                    return Err(num_err);
                }
                normal_inv(1. - alpha / 2.).ok_or(num_err)? * sd / n.sqrt()
            }
            "CONFIDENCE.T" => {
                let (alpha, sd, n) = (num(0)?, num(1)?, num(2)?.trunc());
                if alpha <= 0. || alpha >= 1. || sd <= 0. || n < 1. {
                    return Err(num_err);
                }
                if n == 1. {
                    return Err(CellError::Div0);
                }
                t_inv(1. - alpha / 2., n - 1.) * sd / n.sqrt()
            }
            "Z.TEST" | "ZTEST" => {
                let sample = self.sample(&args[0])?;
                let x = num(1)?;
                let n = sample.len() as f64;
                if sample.is_empty() {
                    return Err(CellError::NA);
                }
                let mean = sample.iter().sum::<f64>() / n;
                let sigma = match args.get(2) {
                    Some(Arg::Value(Value::Blank)) | None => {
                        if n < 2. {
                            return Err(CellError::Div0);
                        }
                        (sample.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.)).sqrt()
                    }
                    Some(a) => self.arg_scalar(a).to_number()?,
                };
                if sigma <= 0. {
                    return Err(num_err);
                }
                1. - normal_cdf((mean - x) / (sigma / n.sqrt()))
            }
            "T.TEST" | "TTEST" => {
                let (a, b) = (self.sample(&args[0])?, self.sample(&args[1])?);
                let (tails, kind) = (num(2)?.trunc(), num(3)?.trunc());
                if !(tails == 1. || tails == 2.) || !(1. ..=3.).contains(&kind) {
                    return Err(num_err);
                }
                let (na, nb) = (a.len() as f64, b.len() as f64);
                let stats = |v: &[f64]| {
                    let n = v.len() as f64;
                    let mean = v.iter().sum::<f64>() / n;
                    let var = v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.);
                    (mean, var)
                };
                let (t, df) = match kind as i64 {
                    1 => {
                        if a.len() != b.len() {
                            return Err(CellError::NA);
                        }
                        let d: Vec<f64> = a.iter().zip(&b).map(|(x, y)| x - y).collect();
                        let (mean, var) = stats(&d);
                        if var == 0. {
                            return Err(CellError::Div0);
                        }
                        (mean / (var / na).sqrt(), na - 1.)
                    }
                    2 => {
                        let ((ma, va), (mb, vb)) = (stats(&a), stats(&b));
                        let pooled = ((na - 1.) * va + (nb - 1.) * vb) / (na + nb - 2.);
                        if pooled == 0. {
                            return Err(CellError::Div0);
                        }
                        (
                            (ma - mb) / (pooled * (1. / na + 1. / nb)).sqrt(),
                            na + nb - 2.,
                        )
                    }
                    _ => {
                        let ((ma, va), (mb, vb)) = (stats(&a), stats(&b));
                        let (sa, sb) = (va / na, vb / nb);
                        if sa + sb == 0. {
                            return Err(CellError::Div0);
                        }
                        let df = (sa + sb).powi(2) / (sa * sa / (na - 1.) + sb * sb / (nb - 1.));
                        ((ma - mb) / (sa + sb).sqrt(), df)
                    }
                };
                // Excel keeps the Welch degrees of freedom unrounded.
                let upper = 1. - t_cdf(t.abs(), df);
                if tails == 2. { 2. * upper } else { upper }
            }
            "PROB" => {
                let (xs, ps) = (self.sample(&args[0])?, self.sample(&args[1])?);
                if xs.len() != ps.len() {
                    return Err(CellError::NA);
                }
                let total: f64 = ps.iter().sum();
                if ps.iter().any(|p| !(0. ..=1.).contains(p)) || (total - 1.).abs() > 1e-9 {
                    return Err(num_err);
                }
                let lower = num(2)?;
                let upper = opt(3, lower)?;
                xs.iter()
                    .zip(&ps)
                    .filter(|(x, _)| **x >= lower && **x <= upper)
                    .map(|(_, p)| p)
                    .sum()
            }
            "FISHER" => {
                let x = num(0)?;
                if x <= -1. || x >= 1. {
                    return Err(num_err);
                }
                0.5 * ((1. + x) / (1. - x)).ln()
            }
            "FISHERINV" => {
                let y = num(0)?;
                let e = (2. * y).exp();
                (e - 1.) / (e + 1.)
            }
            _ => return Err(CellError::Name),
        };
        Ok(Value::number(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_functions_agree_with_reference_values() {
        assert!((ln_gamma(4.) - 1.791_759_469_228_055).abs() < 1e-14);
        assert!((gamma(0.5).unwrap().powi(2) - std::f64::consts::PI).abs() < 1e-14);
        assert!((gamma(2.5).unwrap() - 1.329_340_388_179_137).abs() < 1e-14);
        assert!((normal_inv(0.908789).unwrap() - 1.333_334_673_044_107_1).abs() < 1e-13);
        assert!((normal_cdf(1.333333) - 0.908_788_725_604_095_1).abs() < 1e-14);
        assert!((gamma_p(9., 5.000_005_655) - 0.068_094_003_869_787_34).abs() < 1e-12);
        assert!((beta_i(0.5, 2., 3.) - 0.6875).abs() < 1e-14);
        assert!((t_cdf(1.959_999_998, 60.) - (1. - 0.027_322_464_987_960_48)).abs() < 1e-12);
    }
}
