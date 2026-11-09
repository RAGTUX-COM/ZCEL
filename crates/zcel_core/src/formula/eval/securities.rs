//! The remaining financial functions: rates (EFFECT, NOMINAL), cumulative
//! loan payments, MIRR, depreciation (SYD, VDB), ISPMT, PDURATION, RRI,
//! FVSCHEDULE, dollar fractions, and the bond and security functions
//! built on coupon schedules and day-count bases.

use super::dates::year_fraction;
use super::{Arg, Eval, Result, Value};
use crate::CellError;
use crate::format::{DateTime, date_serial, serial_to_datetime};

/// Newton's method with bisection as a fallback, for yields.
fn solve_root(f: impl Fn(f64) -> f64, mut lo: f64, mut hi: f64) -> Result<f64> {
    let (mut flo, mut fhi) = (f(lo), f(hi));
    // Widen until the root is bracketed.
    for _ in 0..60 {
        if flo.is_nan() || fhi.is_nan() {
            return Err(CellError::Num);
        }
        if flo * fhi <= 0. {
            break;
        }
        hi = hi * 2. + 1.;
        fhi = f(hi);
    }
    if flo * fhi > 0. {
        return Err(CellError::Num);
    }
    for _ in 0..200 {
        let mid = (lo + hi) / 2.;
        let fmid = f(mid);
        if fmid == 0. || (hi - lo).abs() < 1e-15 * (1. + mid.abs()) {
            return Ok(mid);
        }
        if flo * fmid < 0. {
            hi = mid;
            fhi = fmid;
        } else {
            lo = mid;
            flo = fmid;
        }
        let _ = fhi;
    }
    Ok((lo + hi) / 2.)
}

/// Days between two dates under a basis: 30/360 US (0), actual (1, 2, 3)
/// or 30/360 European (4).
fn days_between(from: f64, to: f64, basis: i64) -> f64 {
    match basis {
        0 | 4 => {
            let (a, b) = (
                serial_to_datetime(from).unwrap_or_default(),
                serial_to_datetime(to).unwrap_or_default(),
            );
            let (mut d1, mut d2) = (a.day as i64, b.day as i64);
            if basis == 4 {
                d1 = d1.min(30);
                d2 = d2.min(30);
            } else {
                if super::dates::last_of_february(&a) {
                    d1 = 30;
                }
                if d1 == 31 {
                    d1 = 30;
                }
                if d2 == 31 && d1 >= 30 {
                    d2 = 30;
                }
            }
            ((b.year - a.year) * 360 + (i64::from(b.month) - i64::from(a.month)) * 30 + d2 - d1)
                as f64
        }
        _ => to - from,
    }
}

/// The length of the year a basis counts in days, around `from..to`.
fn year_days(from: f64, to: f64, basis: i64) -> f64 {
    match basis {
        0 | 2 | 4 => 360.,
        3 => 365.,
        _ => {
            // Actual/actual: the length of the year(s) the dates span.
            let (a, b) = (
                serial_to_datetime(from).unwrap_or_default(),
                serial_to_datetime(to).unwrap_or_default(),
            );
            if a.year == b.year {
                if super::dates::is_leap(a.year) {
                    366.
                } else {
                    365.
                }
            } else {
                let years = (b.year - a.year + 1) as f64;
                (date_serial(b.year + 1, 1, 1) - date_serial(a.year, 1, 1)) / years
            }
        }
    }
}

/// `date` moved by `months`, keeping the day where it can and holding
/// to the end of the month when `date` is one, as coupon schedules do.
fn add_months(date: &DateTime, months: i64, end_of_month: bool) -> f64 {
    let month = i64::from(date.month) + months;
    let last = date_serial(date.year, month + 1, 0);
    if end_of_month {
        return last;
    }
    date_serial(date.year, month, i64::from(date.day)).min(last)
}

/// The coupon dates on either side of settlement: the one before (or on)
/// and the one after, counting back from maturity every 12/frequency
/// months.
fn coupon_dates(settlement: f64, maturity: f64, frequency: i64) -> Option<(f64, f64)> {
    let m = serial_to_datetime(maturity)?;
    let end_of_month = super::dates::last_of_february(&m) || m.day == 31 || {
        let next = date_serial(m.year, i64::from(m.month), i64::from(m.day) + 1);
        serial_to_datetime(next).is_some_and(|d| d.day == 1)
    };
    let step = 12 / frequency;
    let mut k = 0;
    loop {
        let date = add_months(&m, -step * k, end_of_month);
        if date <= settlement {
            let next = add_months(&m, -step * (k - 1), end_of_month);
            return Some((date, next));
        }
        k += 1;
        if k > 2000 {
            return None;
        }
    }
}

fn check_basis(basis: f64) -> Result<i64> {
    if basis.fract() != 0. || !(0. ..=4.).contains(&basis) {
        return Err(CellError::Num);
    }
    Ok(basis as i64)
}

fn check_frequency(frequency: f64) -> Result<i64> {
    match frequency.trunc() as i64 {
        f @ (1 | 2 | 4) => Ok(f),
        _ => Err(CellError::Num),
    }
}

/// A bond's price for a yield, from Excel's PRICE formula.
fn bond_price(
    settlement: f64,
    maturity: f64,
    rate: f64,
    yld: f64,
    redemption: f64,
    frequency: i64,
    basis: i64,
) -> Result<f64> {
    let (pcd, ncd) = coupon_dates(settlement, maturity, frequency).ok_or(CellError::Num)?;
    let f = frequency as f64;
    let e = coupon_period_days(pcd, ncd, frequency, basis);
    let a = days_between(pcd, settlement, basis);
    let dsc = e - a;
    let n = coupon_count(settlement, maturity, frequency).ok_or(CellError::Num)?;
    let coupon = 100. * rate / f;
    if n == 1. {
        let t = dsc / e;
        return Ok((redemption + coupon) / (1. + t * yld / f) - a / e * coupon);
    }
    let base = 1. + yld / f;
    let mut price = redemption / base.powf(n - 1. + dsc / e);
    for k in 1..=n as i64 {
        price += coupon / base.powf(k as f64 - 1. + dsc / e);
    }
    Ok(price - coupon * a / e)
}

/// Days in a coupon period under a basis.
fn coupon_period_days(pcd: f64, ncd: f64, frequency: i64, basis: i64) -> f64 {
    match basis {
        1 => ncd - pcd,
        3 => 365. / frequency as f64,
        _ => 360. / frequency as f64,
    }
}

/// Coupons left from settlement to maturity.
fn coupon_count(settlement: f64, maturity: f64, frequency: i64) -> Option<f64> {
    let (_, mut next) = coupon_dates(settlement, maturity, frequency)?;
    let m = serial_to_datetime(maturity)?;
    let mut count = 0.;
    while next <= maturity + 0.5 {
        count += 1.;
        if next >= maturity - 0.5 {
            break;
        }
        let d = serial_to_datetime(next)?;
        let end_of_month = m.day == 31 || super::dates::last_of_february(&m);
        next = add_months(&d, 12 / frequency, end_of_month);
    }
    Some(count)
}

impl Eval<'_> {
    pub(super) fn securities(&self, name: &str, args: &[Arg]) -> Result<Value> {
        let num = |i: usize| self.arg_scalar(&args[i]).to_number();
        let opt = |i: usize, default: f64| self.opt_number(args, i, default);
        let date = |i: usize| -> Result<f64> {
            let d = self.to_1900(num(i)?.trunc());
            if !(0. ..=super::MAX_DATE).contains(&d) {
                return Err(CellError::Num);
            }
            Ok(d)
        };
        Ok(Value::number(match name {
            "EFFECT" => {
                let (nominal, periods) = (num(0)?, num(1)?.trunc());
                if nominal <= 0. || periods < 1. {
                    return Err(CellError::Num);
                }
                (1. + nominal / periods).powf(periods) - 1.
            }
            "NOMINAL" => {
                let (effect, periods) = (num(0)?, num(1)?.trunc());
                if effect <= 0. || periods < 1. {
                    return Err(CellError::Num);
                }
                periods * ((1. + effect).powf(1. / periods) - 1.)
            }
            "CUMIPMT" | "CUMPRINC" => {
                let (rate, nper, pv) = (num(0)?, num(1)?, num(2)?);
                let (start, end, kind) = (num(3)?.ceil(), num(4)?.trunc(), num(5)?);
                if rate <= 0.
                    || nper <= 0.
                    || pv <= 0.
                    || start < 1.
                    || end < start
                    || end > nper
                    || !(kind == 0. || kind == 1.)
                {
                    return Err(CellError::Num);
                }
                let due = kind == 1.;
                let payment = super::financial::pmt(rate, nper, pv, 0., due);
                let mut total = 0.;
                for per in start as i64..=end as i64 {
                    let interest = super::financial::ipmt(rate, per as f64, nper, pv, 0., due);
                    total += if name == "CUMIPMT" {
                        interest
                    } else {
                        payment - interest
                    };
                }
                total
            }
            "MIRR" => {
                let values = self.numbers_list(&args[0])?;
                let (finance, reinvest) = (num(1)?, num(2)?);
                let n = values.len() as f64;
                let (mut negatives, mut positives) = (0., 0.);
                for (i, v) in (0..).zip(&values) {
                    if *v < 0. {
                        negatives += v / (1. + finance).powi(i);
                    } else {
                        positives += v * (1. + reinvest).powf(n - 1. - f64::from(i));
                    }
                }
                if negatives == 0. || positives == 0. || n < 2. {
                    return Err(CellError::Div0);
                }
                (-positives / negatives).powf(1. / (n - 1.)) - 1.
            }
            "SYD" => {
                let (cost, salvage, life, per) = (num(0)?, num(1)?, num(2)?, num(3)?);
                if life <= 0. || per < 1. || per > life {
                    return Err(CellError::Num);
                }
                (cost - salvage) * (life - per + 1.) * 2. / (life * (life + 1.))
            }
            "VDB" => {
                let (cost, salvage, life) = (num(0)?, num(1)?, num(2)?);
                let (start, end) = (num(3)?, num(4)?);
                let factor = opt(5, 2.)?;
                let no_switch = match args.get(6) {
                    Some(Arg::Value(Value::Blank)) | None => false,
                    Some(a) => self.arg_scalar(a).to_bool()?,
                };
                if cost < 0.
                    || salvage < 0.
                    || life <= 0.
                    || start < 0.
                    || end < start
                    || end > life
                    || factor <= 0.
                {
                    return Err(CellError::Num);
                }
                let rate = (factor / life).min(1.);
                let mut book = cost;
                let mut total = 0.;
                let first = start.floor() as i64;
                let last = end.ceil() as i64;
                for p in 0..last {
                    let ddb = (book * rate).min((book - salvage).max(0.));
                    let dep = if no_switch {
                        ddb
                    } else {
                        let straight = (book - salvage).max(0.) / (life - p as f64);
                        ddb.max(straight)
                    };
                    let (lo, hi) = (p as f64, p as f64 + 1.);
                    let overlap = (hi.min(end) - lo.max(start)).max(0.);
                    if p >= first {
                        total += dep * overlap;
                    }
                    book -= dep;
                }
                total
            }
            "ISPMT" => {
                let (rate, per, nper, pv) = (num(0)?, num(1)?, num(2)?, num(3)?);
                if nper == 0. {
                    return Err(CellError::Div0);
                }
                pv * rate * (per / nper - 1.)
            }
            "PDURATION" => {
                let (rate, pv, fv) = (num(0)?, num(1)?, num(2)?);
                if rate <= 0. || pv <= 0. || fv <= 0. {
                    return Err(CellError::Num);
                }
                (fv.ln() - pv.ln()) / (1. + rate).ln()
            }
            "RRI" => {
                let (nper, pv, fv) = (num(0)?, num(1)?, num(2)?);
                if nper <= 0. || pv == 0. || (fv / pv) < 0. {
                    return Err(CellError::Num);
                }
                (fv / pv).powf(1. / nper) - 1.
            }
            "FVSCHEDULE" => {
                let mut principal = num(0)?;
                for r in self.numbers_list(&args[1])? {
                    principal *= 1. + r;
                }
                principal
            }
            "DOLLARDE" | "DOLLARFR" => {
                let (dollar, fraction) = (num(0)?, num(1)?.trunc());
                if fraction < 0. {
                    return Err(CellError::Num);
                }
                if fraction == 0. {
                    return Err(CellError::Div0);
                }
                let digits = fraction.log10().ceil();
                let whole = dollar.trunc();
                let part = dollar - whole;
                if name == "DOLLARDE" {
                    whole + part * 10f64.powf(digits) / fraction
                } else {
                    whole + part * fraction / 10f64.powf(digits)
                }
            }
            "PRICE" | "YIELD" => {
                let (settlement, maturity) = (date(0)?, date(1)?);
                let rate = num(2)?;
                let third = num(3)?;
                let redemption = num(4)?;
                let frequency = check_frequency(num(5)?)?;
                let basis = check_basis(opt(6, 0.)?)?;
                if settlement >= maturity || rate < 0. || redemption <= 0. {
                    return Err(CellError::Num);
                }
                if name == "PRICE" {
                    if third < 0. {
                        return Err(CellError::Num);
                    }
                    bond_price(
                        settlement, maturity, rate, third, redemption, frequency, basis,
                    )?
                } else {
                    if third <= 0. {
                        return Err(CellError::Num);
                    }
                    let price_of = |y: f64| {
                        bond_price(settlement, maturity, rate, y, redemption, frequency, basis)
                            .map_or(f64::NAN, |p| p - third)
                    };
                    solve_root(price_of, 0., 1.)?
                }
            }
            "DURATION" | "MDURATION" => {
                let (settlement, maturity) = (date(0)?, date(1)?);
                let (coupon, yld) = (num(2)?, num(3)?);
                let frequency = check_frequency(num(4)?)?;
                let basis = check_basis(opt(5, 0.)?)?;
                if settlement >= maturity || coupon < 0. || yld < 0. {
                    return Err(CellError::Num);
                }
                let (pcd, ncd) =
                    coupon_dates(settlement, maturity, frequency).ok_or(CellError::Num)?;
                let f = frequency as f64;
                let e = coupon_period_days(pcd, ncd, frequency, basis);
                let dsc = e - days_between(pcd, settlement, basis);
                let n = coupon_count(settlement, maturity, frequency).ok_or(CellError::Num)?;
                let base = 1. + yld / f;
                let (mut weighted, mut total) = (0., 0.);
                for k in 1..=n as i64 {
                    let t = k as f64 - 1. + dsc / e;
                    let cash = 100. * coupon / f + if k as f64 == n { 100. } else { 0. };
                    let pv = cash / base.powf(t);
                    weighted += t / f * pv;
                    total += pv;
                }
                let duration = weighted / total;
                if name == "DURATION" {
                    duration
                } else {
                    duration / base
                }
            }
            "ACCRINT" => {
                let (issue, first_interest, settlement) = (date(0)?, date(1)?, date(2)?);
                let (rate, par) = (num(3)?, num(4)?);
                let frequency = check_frequency(num(5)?)?;
                let basis = check_basis(opt(6, 0.)?)?;
                if rate <= 0. || par <= 0. || issue >= settlement {
                    return Err(CellError::Num);
                }
                // Quasi-coupon periods counted back from the first interest
                // date; each adds the share of it that lies between issue
                // and settlement.
                let first = serial_to_datetime(first_interest).ok_or(CellError::Num)?;
                let step = 12 / frequency;
                let f = frequency as f64;
                let mut sum = 0.;
                let mut k = 0;
                loop {
                    let end = add_months(&first, -step * k, false);
                    let start = add_months(&first, -step * (k + 1), false);
                    if end <= issue {
                        break;
                    }
                    let lo = start.max(issue);
                    let hi = end.min(settlement);
                    if hi > lo {
                        let length = match basis {
                            1 => end - start,
                            3 => 365. / f,
                            _ => 360. / f,
                        };
                        sum += days_between(lo, hi, basis) / length;
                    }
                    k += 1;
                    if k > 2000 {
                        break;
                    }
                }
                par * rate / f * sum
            }
            "ACCRINTM" => {
                let (issue, settlement) = (date(0)?, date(1)?);
                let (rate, par) = (num(2)?, num(3)?);
                let basis = check_basis(opt(4, 0.)?)?;
                if rate <= 0. || par <= 0. || issue >= settlement {
                    return Err(CellError::Num);
                }
                par * rate * year_fraction(issue, settlement, basis)?
            }
            "COUPDAYBS" | "COUPDAYS" | "COUPDAYSNC" | "COUPNCD" | "COUPNUM" | "COUPPCD" => {
                let (settlement, maturity) = (date(0)?, date(1)?);
                let frequency = check_frequency(num(2)?)?;
                let basis = check_basis(opt(3, 0.)?)?;
                if settlement >= maturity {
                    return Err(CellError::Num);
                }
                let (pcd, ncd) =
                    coupon_dates(settlement, maturity, frequency).ok_or(CellError::Num)?;
                match name {
                    "COUPPCD" => self.to_book_serial(pcd),
                    "COUPNCD" => self.to_book_serial(ncd),
                    "COUPNUM" => {
                        coupon_count(settlement, maturity, frequency).ok_or(CellError::Num)?
                    }
                    "COUPDAYS" => coupon_period_days(pcd, ncd, frequency, basis),
                    "COUPDAYBS" => days_between(pcd, settlement, basis),
                    _ => match basis {
                        0 | 4 => {
                            coupon_period_days(pcd, ncd, frequency, basis)
                                - days_between(pcd, settlement, basis)
                        }
                        _ => ncd - settlement,
                    },
                }
            }
            "TBILLEQ" | "TBILLPRICE" | "TBILLYIELD" => {
                let (settlement, maturity) = (date(0)?, date(1)?);
                let third = num(2)?;
                let dsm = maturity - settlement;
                if settlement >= maturity || dsm > 365. || third <= 0. {
                    return Err(CellError::Num);
                }
                match name {
                    "TBILLEQ" => {
                        let d = 360. - third * dsm;
                        if d <= 0. {
                            return Err(CellError::Num);
                        }
                        365. * third / d
                    }
                    "TBILLPRICE" => {
                        let price = 100. * (1. - third * dsm / 360.);
                        if price <= 0. {
                            return Err(CellError::Num);
                        }
                        price
                    }
                    _ => (100. - third) / third * 360. / dsm,
                }
            }
            "PRICEDISC" | "YIELDDISC" | "DISC" | "INTRATE" | "RECEIVED" => {
                let (settlement, maturity) = (date(0)?, date(1)?);
                let (a, b) = (num(2)?, num(3)?);
                let basis = check_basis(opt(4, 0.)?)?;
                if settlement >= maturity || a <= 0. || (b <= 0. && name != "RECEIVED") {
                    return Err(CellError::Num);
                }
                let fraction = days_between(settlement, maturity, basis)
                    / year_days(settlement, maturity, basis);
                match name {
                    // (discount, redemption)
                    "PRICEDISC" => b - a * b * fraction,
                    // (price, redemption)
                    "YIELDDISC" => (b - a) / a / fraction,
                    // (price, redemption)
                    "DISC" => (b - a) / b / fraction,
                    // (investment, redemption)
                    "INTRATE" => (b - a) / a / fraction,
                    // (investment, discount)
                    _ => {
                        let d = 1. - b * fraction;
                        if d <= 0. {
                            return Err(CellError::Num);
                        }
                        a / d
                    }
                }
            }
            "PRICEMAT" | "YIELDMAT" => {
                let (settlement, maturity, issue) = (date(0)?, date(1)?, date(2)?);
                let (rate, fourth) = (num(3)?, num(4)?);
                let basis = check_basis(opt(5, 0.)?)?;
                if settlement >= maturity || issue >= settlement || rate < 0. || fourth < 0. {
                    return Err(CellError::Num);
                }
                let b = year_days(issue, maturity, basis);
                let dim = days_between(issue, maturity, basis) / b;
                let dsm = days_between(settlement, maturity, basis) / b;
                let a = days_between(issue, settlement, basis) / b;
                if name == "PRICEMAT" {
                    (100. + dim * rate * 100.) / (1. + dsm * fourth) - a * rate * 100.
                } else {
                    let price = fourth / 100. + a * rate;
                    ((1. + dim * rate) - price) / price / dsm
                }
            }
            _ => return Err(CellError::Name),
        }))
    }

    /// The numbers of an argument in order, skipping blanks and text in
    /// ranges and arrays.
    fn numbers_list(&self, arg: &Arg) -> Result<Vec<f64>> {
        let mut out = Vec::new();
        self.numbers(std::slice::from_ref(arg), |n| out.push(n))?;
        Ok(out)
    }
}
