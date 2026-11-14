//! The odd-period bond functions beyond Microsoft's examples (those are
//! in `excel.rs`). Every expected value is what Excel 365 for Windows
//! (build 20527) returns for the same formula. Excel departs from both
//! its documentation and Gnumeric on bases 2 and 3, month ends and
//! first coupons off maturity's schedule; `securities.rs` describes how,
//! and `zcel_io`'s `excel-oracle/bonds.xlsx` holds 540 more cases.

use super::check;

/// A short first period on every basis and frequency.
#[test]
fn odd_short_first_period() {
    let f = "ODDFPRICE(DATE(2008,11,11),DATE(2021,3,1),DATE(2008,10,15),DATE(2009,3,1),0.0785,0.0625,100";
    check(&[
        (&format!("ROUND({f},2,0),8)"), "113.59920583"),
        (&format!("ROUND({f},2),8)"), "113.59920583"),
        (&format!("ROUND({f},2,2),8)"), "113.59879961"),
        (&format!("ROUND({f},2,3),8)"), "113.5961126"),
        (&format!("ROUND({f},2,4),8)"), "113.59920583"),
        (&format!("ROUND({f},4,1),8)"), "113.65002161"),
        (&format!("ROUND({f},1,1),8)"), "113.49458555"),
    ]);
}

/// A long first period, spanning several quasi-coupon periods.
#[test]
fn odd_long_first_period() {
    let early = "DATE(2008,7,11),DATE(2021,3,1),DATE(2008,6,15),DATE(2009,3,1),0.0785";
    let late = "DATE(2008,12,11),DATE(2021,3,1),DATE(2008,6,15),DATE(2009,3,1),0.0785";
    let quarterly = "DATE(2008,1,20),DATE(2015,3,15),DATE(2007,11,1),DATE(2008,9,15),0.06,0.05,100";
    check(&[
        (
            &format!("ROUND(ODDFPRICE({early},0.0625,100,2,0),8)"),
            "113.79678833",
        ),
        (
            &format!("ROUND(ODDFPRICE({early},0.0625,100,2,1),8)"),
            "113.79849333",
        ),
        (
            &format!("ROUND(ODDFPRICE({early},0.0625,100,2,4),8)"),
            "113.79678833",
        ),
        (
            &format!("ROUND(ODDFPRICE({late},0.0625,100,2,0),8)"),
            "113.4965141",
        ),
        (
            &format!("ROUND(ODDFPRICE({quarterly},4,1),8)"),
            "105.90127746",
        ),
        (
            &format!("ROUND(ODDFPRICE({quarterly},4,0),8)"),
            "105.90214923",
        ),
        (
            // Annual coupons from Sep 15 never reach a Mar 15 maturity.
            &format!("ROUND(ODDFPRICE({quarterly},1,0),8)"),
            "#NUM!",
        ),
        (
            &format!("ROUND(ODDFYIELD({early},110,100,2,1),10)"),
            "0.0666190508",
        ),
        (
            &format!("ROUND(ODDFYIELD({late},110,100,2,0),10)"),
            "0.0663793632",
        ),
        // Bases 2 and 3: whole quasi-coupon periods count as one coupon
        // each, not as their actual days over 360/f or 365/f.
        (
            &format!("ROUND(ODDFPRICE({early},0.0625,100,2,2),8)"),
            "113.7996085",
        ),
        (
            &format!("ROUND(ODDFPRICE({early},0.0625,100,2,3),8)"),
            "113.7989069",
        ),
        (
            &format!("ROUND(ODDFPRICE({late},0.0625,100,2,1),8)"),
            "113.49565271",
        ),
        // A first coupon on a month end: Excel counts a period more
        // before it when settlement is mid-month in another month.
        (
            "ROUND(ODDFPRICE(DATE(2008,1,20),DATE(2015,3,31),DATE(2007,11,1),DATE(2008,9,30),0.06,0.05,100,4,1),8)",
            "104.58244046",
        ),
    ]);
}

/// ODDFYIELD inverts ODDFPRICE, short or long, on every basis.
#[test]
fn odd_first_yield_inverts_price() {
    for basis in 0..=4 {
        for (dates, frequency) in [
            (
                "DATE(2008,11,11),DATE(2021,3,1),DATE(2008,10,15),DATE(2009,3,1)",
                2,
            ),
            (
                "DATE(2008,7,11),DATE(2021,3,1),DATE(2008,6,15),DATE(2009,3,1)",
                2,
            ),
            (
                "DATE(2008,1,20),DATE(2015,3,15),DATE(2007,11,1),DATE(2008,9,15)",
                4,
            ),
            (
                "DATE(2008,1,20),DATE(2015,9,15),DATE(2007,11,1),DATE(2008,9,15)",
                1,
            ),
        ] {
            for yld in ["0", "0.03", "0.0625", "0.2"] {
                let price = format!("ODDFPRICE({dates},0.05,{yld},100,{frequency},{basis})");
                let src =
                    format!("ROUND(ODDFYIELD({dates},0.05,{price},100,{frequency},{basis}),9)");
                check(&[(&src, yld)]);
            }
        }
    }
}

/// An odd last period on every basis and frequency, and ODDLYIELD
/// inverting ODDLPRICE.
#[test]
fn odd_last_period() {
    let p = "ODDLPRICE(DATE(2008,2,7),DATE(2008,6,15),DATE(2007,10,15),0.0375,0.0405,100";
    let y = "ODDLYIELD(DATE(2008,4,20),DATE(2008,6,15),DATE(2007,12,24),0.0375,99.875,100";
    check(&[
        // Bases 2 and 3 measure each period by its actual days, as basis 1.
        (&format!("ROUND({p},2,1),8)"), "99.87916768"),
        (&format!("ROUND({p},2,2),8)"), "99.87916768"),
        (&format!("ROUND({p},2,3),8)"), "99.87916768"),
        (&format!("ROUND({p},2,4),8)"), "99.87828601"),
        (&format!("ROUND({p},4,1),8)"), "99.87856733"),
        (&format!("ROUND({p},1,1),8)"), "99.87916768"),
        (&format!("ROUND({y},2,1),10)"), "0.0451798855"),
        (&format!("ROUND({y},4,3),10)"), "0.0452224303"),
    ]);
    for basis in 0..=4 {
        for frequency in [1, 2, 4] {
            let dates = "DATE(2008,2,7),DATE(2008,9,30),DATE(2007,10,15)";
            let price = format!("ODDLPRICE({dates},0.05,0.07,100,{frequency},{basis})");
            let src = format!("ROUND(ODDLYIELD({dates},0.05,{price},100,{frequency},{basis}),12)");
            check(&[(&src, "0.07")]);
        }
    }
}

/// The #NUM! and #VALUE! conditions in Excel's documentation: dates in
/// order (maturity > first coupon > settlement > issue, or maturity >
/// settlement > last interest), a rate and yield that are not negative,
/// a price above zero, frequency 1, 2 or 4 and basis 0 to 4.
#[test]
fn odd_period_arguments() {
    let d = |y, m, day| format!("DATE({y},{m},{day})");
    let (s, m, i, fc) = (
        d(2008, 11, 11),
        d(2021, 3, 1),
        d(2008, 10, 15),
        d(2009, 3, 1),
    );
    let oddf = |name: &str, s: &str, m: &str, i: &str, fc: &str, rest: &str| {
        format!("{name}({s},{m},{i},{fc},{rest})")
    };
    let ok = "0.0785,0.0625,100,2,1";
    let mut cases = vec![];
    for name in ["ODDFPRICE", "ODDFYIELD"] {
        let ok = if name == "ODDFYIELD" {
            "0.0785,110,100,2,1"
        } else {
            ok
        };
        for (args, want) in [
            (oddf(name, &s, &m, &s, &fc, ok), "#NUM!"),
            (oddf(name, &i, &m, &i, &fc, ok), "#NUM!"),
            (oddf(name, &fc, &m, &i, &fc, ok), "#NUM!"),
            (oddf(name, &s, &fc, &i, &fc, ok), "#NUM!"),
            (oddf(name, &s, &m, &fc, &i, ok), "#NUM!"),
            (oddf(name, &s, &m, &i, &fc, "-0.01,0.0625,100,2,1"), "#NUM!"),
            (oddf(name, &s, &m, &i, &fc, "0.0785,-0.01,100,2,1"), "#NUM!"),
            (oddf(name, &s, &m, &i, &fc, "0.0785,0.0625,0,2,1"), "#NUM!"),
            (
                oddf(name, &s, &m, &i, &fc, "0.0785,0.0625,100,3,1"),
                "#NUM!",
            ),
            (
                oddf(name, &s, &m, &i, &fc, "0.0785,0.0625,100,2,5"),
                "#NUM!",
            ),
            (
                oddf(name, &s, &m, &i, &fc, "0.0785,0.0625,100,2,-1"),
                "#NUM!",
            ),
            (oddf(name, "\"x\"", &m, &i, &fc, ok), "#VALUE!"),
            (
                oddf(name, &s, &m, &i, &fc, "0.0785,\"x\",100,2,1"),
                "#VALUE!",
            ),
        ] {
            cases.push((args, want));
        }
    }
    cases.push((
        oddf("ODDFYIELD", &s, &m, &i, &fc, "0.0785,0,100,2,1"),
        "#NUM!",
    ));
    cases.push((oddf("ODDFPRICE", &s, &m, &i, &fc, "0,0,100,2,1"), "100"));
    let (s, m, l) = (d(2008, 2, 7), d(2008, 6, 15), d(2007, 10, 15));
    for name in ["ODDLPRICE", "ODDLYIELD"] {
        let ok = if name == "ODDLYIELD" {
            "99.875"
        } else {
            "0.0405"
        };
        let oddl = |s: &str, m: &str, l: &str, rest: &str| format!("{name}({s},{m},{l},{rest})");
        for (args, want) in [
            (oddl(&s, &m, &s, &format!("0.0375,{ok},100,2,0")), "#NUM!"),
            (oddl(&m, &m, &l, &format!("0.0375,{ok},100,2,0")), "#NUM!"),
            (oddl(&l, &m, &s, &format!("0.0375,{ok},100,2,0")), "#NUM!"),
            (oddl(&s, &m, &l, &format!("-0.01,{ok},100,2,0")), "#NUM!"),
            (oddl(&s, &m, &l, "0.0375,-0.01,100,2,0"), "#NUM!"),
            (oddl(&s, &m, &l, &format!("0.0375,{ok},0,2,0")), "#NUM!"),
            (oddl(&s, &m, &l, &format!("0.0375,{ok},100,12,0")), "#NUM!"),
            (oddl(&s, &m, &l, &format!("0.0375,{ok},100,2,5")), "#NUM!"),
            (
                oddl(&s, &m, "\"x\"", &format!("0.0375,{ok},100,2,0")),
                "#VALUE!",
            ),
        ] {
            cases.push((args, want));
        }
    }
    cases.push((format!("ODDLYIELD({s},{m},{l},0.0375,0,100,2,0)"), "#NUM!"));
    cases.push((format!("ODDLPRICE({s},{m},{l},0,0,100,2,0)"), "100"));
    let cases: Vec<(&str, &str)> = cases.iter().map(|(a, w)| (a.as_str(), *w)).collect();
    check(&cases);
}
