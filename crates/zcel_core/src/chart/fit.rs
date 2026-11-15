//! The numbers behind what a chart draws over its series: trendlines
//! fitted the way Excel fits them, and how far error bars reach.

use super::{ErrorAmount, ErrorValues, TrendKind, Trendline};
use crate::NumberFormat;

/// A trendline fitted to a series.
#[derive(Debug, Clone, PartialEq)]
pub struct Fit {
    pub kind: TrendKind,
    /// The coefficients, lowest power first: `a + b·x` for a line, `a +
    /// b·x + c·x²...` for a polynomial, `a·e^(b·x)` for an exponential,
    /// `a + b·ln(x)` for a logarithm and `a·x^b` for a power. Empty for a
    /// moving average.
    pub coefficients: Vec<f64>,
    /// R², on the scale the fit is made on (logarithms of the values for
    /// an exponential or power fit), as Excel reports it.
    pub r_squared: f64,
    /// A moving average's points, `(x, y)`.
    pub points: Vec<(f64, f64)>,
}

impl Fit {
    /// The trendline's value at `x`, if it has one there.
    pub fn at(&self, x: f64) -> Option<f64> {
        let c = &self.coefficients;
        let y = match self.kind {
            TrendKind::Linear | TrendKind::Polynomial(_) => {
                c.iter().rev().fold(0., |acc, k| acc * x + k)
            }
            TrendKind::Exponential => c[0] * (c[1] * x).exp(),
            TrendKind::Logarithmic if x > 0. => c[0] + c[1] * x.ln(),
            TrendKind::Power if x > 0. => c[0] * x.powf(c[1]),
            _ => return None,
        };
        y.is_finite().then_some(y)
    }

    /// The equation as Excel's label shows it, in runs of text, each
    /// marked when it is raised (an exponent): `y = 1.2679x` `2` ` -
    /// 2.7036x + 4.9`. `format` is the label's number format.
    pub fn equation(&self, format: Option<&NumberFormat>) -> Vec<(String, bool)> {
        let num = |v: f64| number(v, format);
        let c = &self.coefficients;
        let mut runs: Vec<(String, bool)> = vec![("y = ".to_owned(), false)];
        fn push(runs: &mut Vec<(String, bool)>, text: String, raised: bool) {
            match runs.last_mut() {
                Some((last, r)) if *r == raised => last.push_str(&text),
                _ => runs.push((text, raised)),
            }
        }
        match self.kind {
            TrendKind::Linear | TrendKind::Polynomial(_) => {
                let mut first = true;
                for (power, k) in c.iter().enumerate().rev() {
                    if *k == 0. && !(first && power == 0) {
                        continue;
                    }
                    let sign = match (first, *k < 0.) {
                        (true, true) => "-",
                        (true, false) => "",
                        (false, true) => " - ",
                        (false, false) => " + ",
                    };
                    push(&mut runs, format!("{sign}{}", num(k.abs())), false);
                    if power >= 1 {
                        push(&mut runs, "x".to_owned(), false);
                    }
                    if power >= 2 {
                        push(&mut runs, power.to_string(), true);
                    }
                    first = false;
                }
            }
            TrendKind::Exponential => {
                push(&mut runs, format!("{}e", num(c[0])), false);
                push(&mut runs, format!("{}x", num(c[1])), true);
            }
            TrendKind::Logarithmic => {
                let sign = if c[0] < 0. { " - " } else { " + " };
                push(
                    &mut runs,
                    format!("{}ln(x){sign}{}", num(c[1]), num(c[0].abs())),
                    false,
                );
            }
            TrendKind::Power => {
                push(&mut runs, format!("{}x", num(c[0])), false);
                push(&mut runs, num(c[1]), true);
            }
            TrendKind::MovingAverage(_) => return Vec::new(),
        }
        runs
    }

    /// The R² line of the label.
    pub fn r_squared_text(&self, format: Option<&NumberFormat>) -> String {
        format!("R² = {}", number(self.r_squared, format))
    }
}

/// A number in a trendline label: the label's format, or Excel's own,
/// five significant digits but no more than four decimals.
fn number(v: f64, format: Option<&NumberFormat>) -> String {
    if let Some(f) = format.filter(|f| !f.is_general()) {
        return f.format(v);
    }
    if v == 0. || !v.is_finite() {
        return "0".to_owned();
    }
    let decimals = (4 - v.abs().log10().floor() as i32).clamp(0, 4) as usize;
    let text = format!("{v:.decimals$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        &text
    };
    if text == "-0" { "0" } else { text }.to_owned()
}

/// Fits `trend` to the points `(x, y)`, as Excel does; `None` where Excel
/// draws no line: too few points, or a logarithm of a value that has
/// none (a zero or negative value for an exponential or power fit, a
/// zero or negative x for a logarithmic or power fit).
pub fn fit(trend: &Trendline, points: &[(f64, f64)]) -> Option<Fit> {
    let kind = trend.kind;
    if let TrendKind::MovingAverage(period) = kind {
        let period = period.max(2) as usize;
        if points.len() < period {
            return None;
        }
        let points = points
            .windows(period)
            .map(|w| {
                let x = w[period - 1].0;
                (x, w.iter().map(|p| p.1).sum::<f64>() / period as f64)
            })
            .collect();
        return Some(Fit {
            kind,
            coefficients: Vec::new(),
            r_squared: 0.,
            points,
        });
    }
    let (log_x, log_y) = match kind {
        TrendKind::Exponential => (false, true),
        TrendKind::Logarithmic => (true, false),
        TrendKind::Power => (true, true),
        _ => (false, false),
    };
    let mut xs = Vec::with_capacity(points.len());
    let mut ys = Vec::with_capacity(points.len());
    for &(x, y) in points {
        if (log_x && x <= 0.) || (log_y && y <= 0.) {
            return None;
        }
        xs.push(if log_x { x.ln() } else { x });
        ys.push(if log_y { y.ln() } else { y });
    }
    let order = match kind {
        TrendKind::Polynomial(order) => usize::from(order.clamp(2, 6)),
        _ => 1,
    };
    // The intercept, when the trendline sets it, on the fitted scale.
    let fixed = match (kind, trend.intercept) {
        (TrendKind::Linear | TrendKind::Polynomial(_), Some(b)) => Some(b),
        (TrendKind::Exponential, Some(b)) if b > 0. => Some(b.ln()),
        _ => None,
    };
    if xs.len() < order + usize::from(fixed.is_none()) {
        return None;
    }
    let mut coefficients = least_squares(&xs, &ys, order, fixed)?;
    let predicted = |x: f64| coefficients.iter().rev().fold(0., |acc, k| acc * x + k);
    let n = ys.len() as f64;
    let residual: f64 = xs
        .iter()
        .zip(&ys)
        .map(|(x, y)| (y - predicted(*x)).powi(2))
        .sum();
    // R² as LINEST reports it: about the mean, or about zero when the
    // intercept is set.
    let total: f64 = if fixed.is_some() {
        ys.iter().map(|y| y * y).sum()
    } else {
        let mean = ys.iter().sum::<f64>() / n;
        ys.iter().map(|y| (y - mean).powi(2)).sum()
    };
    let r_squared = if total > 0. {
        1. - residual / total
    } else {
        1.
    };
    if log_y {
        coefficients[0] = coefficients[0].exp();
    }
    coefficients.iter().all(|c| c.is_finite()).then_some(Fit {
        kind,
        coefficients,
        r_squared,
        points: Vec::new(),
    })
}

/// The polynomial of `order` that fits the points best, lowest power
/// first, through `fixed` at zero when it is given.
fn least_squares(xs: &[f64], ys: &[f64], order: usize, fixed: Option<f64>) -> Option<Vec<f64>> {
    // The powers solved for: 0..=order, or 1..=order through a fixed point.
    let first = usize::from(fixed.is_some());
    let powers: Vec<usize> = (first..=order).collect();
    let k = powers.len();
    // The normal equations, solved in t = (x - shift) / scale so that
    // large x (dates) stay well conditioned. A fixed intercept is at
    // x = 0, so then x is only scaled.
    let n = xs.len() as f64;
    let shift = if fixed.is_some() {
        0.
    } else {
        xs.iter().sum::<f64>() / n
    };
    let scale = xs
        .iter()
        .map(|x| (x - shift).abs())
        .fold(0., f64::max)
        .max(f64::MIN_POSITIVE);
    let mut a = vec![vec![0.; k + 1]; k];
    for (x, y) in xs.iter().zip(ys) {
        let y = y - fixed.unwrap_or(0.);
        let t = (x - shift) / scale;
        let terms: Vec<f64> = powers.iter().map(|p| t.powi(*p as i32)).collect();
        for i in 0..k {
            for j in 0..k {
                a[i][j] += terms[i] * terms[j];
            }
            a[i][k] += terms[i] * y;
        }
    }
    // Gaussian elimination with partial pivoting.
    for col in 0..k {
        let pivot = (col..k).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-300 {
            return None;
        }
        a.swap(col, pivot);
        for row in 0..k {
            if row != col {
                let factor = a[row][col] / a[col][col];
                for j in col..=k {
                    a[row][j] -= factor * a[col][j];
                }
            }
        }
    }
    // Back from t to x: c·((x - shift) / scale)^j, multiplied out.
    let mut out = vec![0.; order + 1];
    if let Some(b) = fixed {
        out[0] = b;
    }
    for (i, &j) in powers.iter().enumerate() {
        let c = a[i][k] / a[i][i] / scale.powi(j as i32);
        let mut binomial = 1.;
        for (m, slot) in out.iter_mut().enumerate().take(j + 1) {
            if m > 0 {
                binomial = binomial * (j - m + 1) as f64 / m as f64;
            }
            *slot += c * binomial * (-shift).powi((j - m) as i32);
        }
    }
    Some(out)
}

/// How far error bars reach from each of `values`, below and above, as
/// `(minus, plus)` in the values' units; `custom` holds the cells a
/// custom amount reads, minus then plus. Standard deviation bars stand on
/// the series' mean rather than on each value, as Excel draws them, so
/// for those the result is where they end, not how far.
pub fn error_extents(
    amount: &ErrorAmount,
    values: &[Option<f64>],
    custom: &ErrorValues,
) -> Vec<Option<(f64, f64)>> {
    let present: Vec<f64> = values.iter().flatten().copied().collect();
    let n = present.len() as f64;
    let mean = present.iter().sum::<f64>() / n;
    let sd = if present.len() > 1 {
        (present.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.)).sqrt()
    } else {
        0.
    };
    values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let v = (*v)?;
            Some(match amount {
                ErrorAmount::Fixed(k) => (k.abs(), k.abs()),
                ErrorAmount::Percent(p) => {
                    let k = v.abs() * p.abs() / 100.;
                    (k, k)
                }
                ErrorAmount::StdDev(m) => {
                    let k = sd * m.abs();
                    // From the value to the mean's bars.
                    (v - (mean - k), (mean + k) - v)
                }
                ErrorAmount::StdErr => {
                    let k = sd / n.sqrt();
                    (k, k)
                }
                ErrorAmount::Custom { .. } => (
                    custom.0.get(i).copied().flatten().unwrap_or(0.),
                    custom.1.get(i).copied().flatten().unwrap_or(0.),
                ),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trend(kind: TrendKind) -> Trendline {
        Trendline {
            kind,
            ..Trendline::default()
        }
    }

    /// The scatter data of `chart-draw.xlsx` (Data!H2:I7).
    const XY: [(f64, f64); 6] = [
        (1., 3.),
        (2., 5.),
        (3., 9.),
        (4., 14.),
        (5., 22.),
        (6., 35.),
    ];

    fn text(runs: &[(String, bool)]) -> String {
        runs.iter().map(|r| r.0.as_str()).collect()
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-5 * b.abs().max(1.)
    }

    /// Excel's LINEST over the same data, on the Fit sheet of
    /// `chart-draw.xlsx`, and the equations Excel's trendline labels show.
    #[test]
    fn trendlines_fit_as_excels_linest_and_label_them_alike() {
        let linear = fit(&trend(TrendKind::Linear), &XY).unwrap();
        assert!(close(linear.coefficients[1], 6.171429));
        assert!(close(linear.coefficients[0], -6.93333));
        assert!((linear.r_squared - 0.913868).abs() < 1e-6);
        assert_eq!(text(&linear.equation(None)), "y = 6.1714x - 6.9333");
        assert_eq!(linear.r_squared_text(None), "R² = 0.9139");

        let poly = fit(&trend(TrendKind::Polynomial(2)), &XY).unwrap();
        for (got, excel) in poly.coefficients.iter().zip([4.9, -2.70357, 1.267857]) {
            assert!(close(*got, excel), "{:?}", poly.coefficients);
        }
        let runs = poly.equation(None);
        assert_eq!(text(&runs), "y = 1.2679x2 - 2.7036x + 4.9");
        assert_eq!(runs[1], ("2".to_owned(), true), "the power is raised");

        // LINEST of LN(y) on x gives ln a = 0.648088 and b = 0.490581.
        let exp = fit(&trend(TrendKind::Exponential), &XY).unwrap();
        assert!(close(exp.coefficients[0], 0.648088f64.exp()));
        assert!(close(exp.coefficients[1], 0.490581));
        assert_eq!(text(&exp.equation(None)), "y = 1.9119e0.4906x");

        let log = fit(&trend(TrendKind::Logarithmic), &XY).unwrap();
        assert!(close(log.coefficients[1], 15.66166) && close(log.coefficients[0], -2.507));
        assert_eq!(text(&log.equation(None)), "y = 15.662ln(x) - 2.507");

        let power = fit(&trend(TrendKind::Power), &XY).unwrap();
        assert!(close(power.coefficients[0], 0.880527f64.exp()));
        assert!(close(power.coefficients[1], 1.353887));
        assert_eq!(text(&power.equation(None)), "y = 2.4122x1.3539");
        assert!(close(
            power.at(2.).unwrap(),
            0.880527f64.exp() * 2f64.powf(1.353887)
        ));

        // A column chart's points sit at x = 1, 2, 3...
        let north: Vec<(f64, f64)> = [10., 40., 25., 35., 45., 30.]
            .iter()
            .enumerate()
            .map(|(i, y)| ((i + 1) as f64, *y))
            .collect();
        let line = fit(&trend(TrendKind::Linear), &north).unwrap();
        assert_eq!(text(&line.equation(None)), "y = 3.5714x + 18.333");
        let cubic = fit(&trend(TrendKind::Polynomial(3)), &north).unwrap();
        for (got, excel) in cubic
            .coefficients
            .iter()
            .zip([-8.33333, 26.53439, -4.6627, 0.231481])
        {
            assert!(close(*got, excel), "{:?}", cubic.coefficients);
        }
        assert_eq!(
            text(&cubic.equation(None)),
            "y = 0.2315x3 - 4.6627x2 + 26.534x - 8.3333"
        );
        let average = fit(&trend(TrendKind::MovingAverage(3)), &north).unwrap();
        assert_eq!(
            average.points,
            [(3., 25.), (4., 100. / 3.), (5., 35.), (6., 110. / 3.)]
        );
    }

    #[test]
    fn fits_excel_cannot_make_are_not_made() {
        let with_zero = [(1., 0.), (2., 5.), (3., 9.)];
        assert!(fit(&trend(TrendKind::Exponential), &with_zero).is_none());
        assert!(fit(&trend(TrendKind::Linear), &with_zero).is_some());
        let at_zero = [(0., 1.), (2., 5.)];
        assert!(fit(&trend(TrendKind::Logarithmic), &at_zero).is_none());
        assert!(fit(&trend(TrendKind::Linear), &[(1., 2.)]).is_none());
        assert!(fit(&trend(TrendKind::Polynomial(3)), &XY[..3]).is_none());
        assert!(fit(&trend(TrendKind::MovingAverage(4)), &XY[..3]).is_none());
        // A set intercept: the line passes through it.
        let through = Trendline {
            intercept: Some(0.),
            ..trend(TrendKind::Linear)
        };
        let f = fit(&through, &XY).unwrap();
        assert_eq!(f.coefficients[0], 0.);
        // Σxy / Σx² = 416 / 91.
        assert!(close(f.coefficients[1], 416. / 91.));
        assert_eq!(text(&f.equation(None)), "y = 4.5714x");
    }

    #[test]
    fn error_bars_reach_as_far_as_excel_draws_them() {
        let values = [
            Some(12.),
            Some(18.),
            Some(30.),
            Some(24.),
            Some(27.),
            Some(21.),
        ];
        let none = (Vec::new(), Vec::new());
        let at = |amount, i: usize| error_extents(&amount, &values, &none)[i].unwrap();
        assert_eq!(at(ErrorAmount::Fixed(5.), 0), (5., 5.));
        assert_eq!(at(ErrorAmount::Percent(20.), 2), (6., 6.));
        // STDEV.S of the values is 6.480741 (the Fit sheet); the bars
        // stand on the mean, 22, whatever the value.
        let (down, up) = at(ErrorAmount::StdDev(1.), 0);
        assert!(close(12. - down, 22. - 6.480741) && close(12. + up, 22. + 6.480741));
        // The standard error is STDEV.S / √n.
        let (down, _) = at(ErrorAmount::StdErr, 0);
        assert!(close(down, 6.480741 / 6f64.sqrt()));
        let custom = (vec![Some(1.), None], vec![Some(2.), Some(3.)]);
        let amount = ErrorAmount::Custom {
            plus: None,
            minus: None,
        };
        let got = error_extents(&amount, &[Some(5.), Some(6.), None], &custom);
        assert_eq!(got, [Some((1., 2.)), Some((0., 3.)), None]);
    }

    #[test]
    fn label_numbers_keep_five_digits_and_no_more_than_four_decimals() {
        assert_eq!(number(6.171428571, None), "6.1714");
        assert_eq!(number(15.66166, None), "15.662");
        assert_eq!(number(0.490581, None), "0.4906");
        assert_eq!(number(2.507, None), "2.507");
        assert_eq!(number(4.9, None), "4.9");
        assert_eq!(number(123456.7, None), "123457");
        assert_eq!(number(0., None), "0");
        let two = NumberFormat::new("0.00");
        assert_eq!(number(6.171428571, Some(&two)), "6.17");
    }
}
