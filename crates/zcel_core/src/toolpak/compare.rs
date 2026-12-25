//! What compares variables: correlation, covariance, and the t-, z- and
//! F-tests of two samples.

use super::*;

/// The lower half of a table of every two variables: their correlations,
/// or their covariances with the variances down the diagonal.
pub(super) fn matrix(
    page: &mut Page,
    input: Input,
    by: GroupedBy,
    labels: bool,
    covariance: bool,
) -> Result<(), ToolError> {
    let (count, _) = page.size(input, by, labels);
    page.room(count + 1, count + 1)?;
    let variables = page.variables(input, by, labels)?;
    if variables.iter().all(|v| v.numbers().is_empty()) {
        return refuse("Input range must contain at least one data point.");
    }
    let count = variables.len() as u32;
    for (i, variable) in variables.iter().enumerate() {
        let row = 1 + i as u32;
        let name = variable.name(labels, || format!("{} {}", by.word(), i + 1));
        page.put_some(0, row, name.clone());
        page.put_some(row, 0, name);
        for (j, other) in variables[..i].iter().enumerate() {
            page.stage(i * i + 2 * j, variables.len() * variables.len())?;
            let (a, b) = pairs(&other.values, &variable.values);
            let name = match covariance {
                true => "COVARIANCE.P",
                false => "CORREL",
            };
            page.put(row, 1 + j as u32, both(name, &a, &b));
        }
        match covariance {
            true if page.apart => page.put(row, row, of("VAR.P", &variable.numbers())),
            true => {
                let cells = page.absolute(input, variable.range);
                page.put(row, row, Written::Formula(format!("=VARP({cells})")));
            }
            false => page.put(row, row, 1.),
        }
    }
    page.head(0, 0, count + 1);
    page.foot(count, 0, count + 1);
    Ok(())
}

/// The values two variables both have.
fn pairs(a: &[Option<f64>], b: &[Option<f64>]) -> (Vec<f64>, Vec<f64>) {
    a.iter().zip(b).filter_map(|(a, b)| (*a).zip(*b)).unzip()
}

/// A worksheet function of two lists of numbers.
fn both(name: &str, a: &[f64], b: &[f64]) -> Stat {
    if a.is_empty() {
        return Err(CellError::Div0);
    }
    stat(
        name,
        &[Given::Columns(&[a.to_vec()]), Given::Columns(&[b.to_vec()])],
    )
}

/// Refuses a difference below nought, as Excel's tests of means do.
fn check_difference(difference: f64) -> Result<(), ToolError> {
    match difference < 0. {
        true => refuse("The Mean Difference should be a positive number."),
        false => Ok(()),
    }
}

/// The two variables of a test, and the title and headings over them.
fn samples(page: &mut Page, title: &str, asked: &Samples) -> Result<[Variable; 2], ToolError> {
    let first = page.one_line(asked.first, asked.labels)?;
    let second = page.one_line(asked.second, asked.labels)?;
    if first.numbers().is_empty() || second.numbers().is_empty() {
        return refuse("Input range must contain at least one data point.");
    }
    if !(0. ..=1.).contains(&asked.alpha) {
        return refuse("Alpha must be a number between 0 and 1.");
    }
    page.put(0, 0, title);
    for (i, variable) in [&first, &second].into_iter().enumerate() {
        let name = || format!("Variable {}", i + 1);
        page.put_some(2, 1 + i as u32, variable.name(asked.labels, name));
    }
    Ok([first, second])
}

/// Writes the rows of a test's table under its headings.
fn table(page: &mut Page, rows: Vec<(&str, Stat, Option<Stat>)>) {
    page.head(2, 0, 3);
    for (i, (label, first, second)) in rows.iter().enumerate() {
        let row = 3 + i as u32;
        page.put(row, 0, *label);
        page.put(row, 1, *first);
        if let Some(second) = second {
            page.put(row, 2, *second);
        }
    }
    page.foot(2 + rows.len() as u32, 0, 3);
}

pub(super) fn t_test(
    page: &mut Page,
    kind: TTest,
    asked: &Samples,
    difference: f64,
) -> Result<(), ToolError> {
    let title = Tool::TTest {
        kind,
        samples: *asked,
        difference,
    }
    .name();
    check_difference(difference)?;
    let [first, second] = samples(page, title, asked)?;
    let (a, b) = (first.numbers(), second.numbers());
    if kind == TTest::Paired {
        if first.count != second.count || a.len() != b.len() {
            return refuse("Variable ranges must have the same number of data points.");
        }
        if a.len() < 2 {
            return refuse("Variable ranges must have at least two data points.");
        }
    }
    let (n1, n2) = (a.len() as f64, b.len() as f64);
    let (mean1, mean2) = (of("AVERAGE", &a), of("AVERAGE", &b));
    let (var1, var2) = (of("VAR.S", &a), of("VAR.S", &b));
    let apart = |mean1: f64, mean2: f64| mean1 - mean2 - difference;
    let mut rows = vec![
        ("Mean", mean1, Some(mean2)),
        ("Variance", var1, Some(var2)),
        ("Observations", Ok(n1), Some(Ok(n2))),
    ];
    let (df, t) = match kind {
        TTest::Paired => {
            let (x, y) = pairs(&first.values, &second.values);
            rows.push(("Pearson Correlation", both("CORREL", &x, &y), None));
            let gaps: Vec<f64> = x.iter().zip(&y).map(|(x, y)| x - y).collect();
            // Cells blank against a number leave the pairs uneven, and
            // Excel gives no statistic for them.
            let t = match gaps.len() == a.len() {
                false => Err(CellError::Div0),
                true => of("STDEV.S", &gaps).and_then(|s| match s == 0. {
                    true => Err(CellError::Div0),
                    false => Ok(apart(mean1?, mean2?) / (s / n1.sqrt())),
                }),
            };
            (Ok(n1 - 1.), t)
        }
        TTest::EqualVariances => {
            let df = n1 + n2 - 2.;
            // Of one value there is no variance, and Excel's sum of the
            // two fails with it.
            let pooled = match (var1, var2) {
                (Ok(v1), Ok(v2)) => Ok(((n1 - 1.) * v1 + (n2 - 1.) * v2) / df),
                _ => Err(CellError::Value),
            };
            rows.push(("Pooled Variance", pooled, None));
            // Samples that do not vary have no statistic: #NUM!, where
            // the paired test's is #DIV/0!.
            let t = pooled.and_then(|v| {
                let error = (v * (1. / n1 + 1. / n2)).sqrt();
                match error == 0. {
                    true => Err(CellError::Num),
                    false => Ok(apart(mean1?, mean2?) / error),
                }
            });
            (Ok(df), t)
        }
        TTest::UnequalVariances => {
            let parts = var1.and_then(|v1| Ok((v1 / n1, var2? / n2)));
            let df = parts.and_then(|(a, b)| {
                let squares = a * a / (n1 - 1.) + b * b / (n2 - 1.);
                match squares == 0. {
                    true => Err(CellError::Num),
                    false => Ok(((a + b) * (a + b) / squares).round()),
                }
            });
            let t = parts.and_then(|(a, b)| match a + b == 0. {
                true => Err(CellError::Num),
                false => Ok(apart(mean1?, mean2?) / (a + b).sqrt()),
            });
            (df, t)
        }
    };
    rows.push(("Hypothesized Mean Difference", Ok(difference), None));
    rows.push(("df", df, None));
    let two = t.and_then(|t| with("T.DIST.2T", &[t.abs(), df?]));
    let critical = |alpha: f64| {
        // A paired test without a statistic has no critical value either.
        if kind == TTest::Paired {
            t?;
        }
        with("T.INV.2T", &[alpha, df?])
    };
    // Past one half the one-tailed value lies below nought.
    let one_tail = match asked.alpha > 0.5 && asked.alpha < 1. {
        true => critical(2. * (1. - asked.alpha)).map(|t| -t),
        false => critical(2. * asked.alpha),
    };
    rows.push(("t Stat", t, None));
    rows.push(("P(T<=t) one-tail", two.map(|p| p / 2.), None));
    rows.push(("t Critical one-tail", one_tail, None));
    rows.push(("P(T<=t) two-tail", two, None));
    rows.push(("t Critical two-tail", critical(asked.alpha), None));
    table(page, rows);
    Ok(())
}

pub(super) fn z_test(
    page: &mut Page,
    asked: &Samples,
    difference: f64,
    variances: (f64, f64),
) -> Result<(), ToolError> {
    for (variance, which) in [(variances.0, 1), (variances.1, 2)] {
        if variance.is_nan() || variance <= 0. {
            return Err(ToolError(format!(
                "Variance {which} must be a number greater than zero."
            )));
        }
    }
    check_difference(difference)?;
    let [first, second] = samples(page, "z-Test: Two Sample for Means", asked)?;
    let (a, b) = (first.numbers(), second.numbers());
    let (n1, n2) = (a.len() as f64, b.len() as f64);
    let (mean1, mean2) = (of("AVERAGE", &a), of("AVERAGE", &b));
    let error = (variances.0 / n1 + variances.1 / n2).sqrt();
    let z = mean1.and_then(|m| Ok((m - mean2? - difference) / error));
    let one = z.and_then(|z| {
        let given = [Given::Number(-z.abs()), Given::Truth(true)];
        stat("NORM.S.DIST", &given)
    });
    let critical = |p: f64| with("NORM.S.INV", &[p]).map(|z| -z);
    table(
        page,
        vec![
            ("Mean", mean1, Some(mean2)),
            ("Known Variance", Ok(variances.0), Some(Ok(variances.1))),
            ("Observations", Ok(n1), Some(Ok(n2))),
            ("Hypothesized Mean Difference", Ok(difference), None),
            ("z", z, None),
            ("P(Z<=z) one-tail", one, None),
            ("z Critical one-tail", critical(asked.alpha), None),
            ("P(Z<=z) two-tail", one.map(|p| 2. * p), None),
            ("z Critical two-tail", critical(asked.alpha / 2.), None),
        ],
    );
    Ok(())
}

pub(super) fn f_test(page: &mut Page, asked: &Samples) -> Result<(), ToolError> {
    let [first, second] = samples(page, "F-Test Two-Sample for Variances", asked)?;
    let (a, b) = (first.numbers(), second.numbers());
    let (var1, var2) = (of("VAR.S", &a), of("VAR.S", &b));
    let (df1, df2) = (a.len() as f64 - 1., b.len() as f64 - 1.);
    let f = var1.and_then(|v1| match var2? {
        0. => Err(CellError::Div0),
        v2 => Ok(v1 / v2),
    });
    // The tail on the side the ratio is on; equal variances are on the
    // lower.
    let p = f.and_then(|f| match f <= 1. {
        true => {
            let given = [f, df1, df2].map(Given::Number);
            let given = [given[0], given[1], given[2], Given::Truth(true)];
            stat("F.DIST", &given)
        }
        false => with("F.DIST.RT", &[f, df1, df2]),
    });
    let critical = f.and_then(|f| match f <= 1. {
        true => with("F.INV", &[asked.alpha, df1, df2]),
        false => with("F.INV.RT", &[asked.alpha, df1, df2]),
    });
    table(
        page,
        vec![
            ("Mean", of("AVERAGE", &a), Some(of("AVERAGE", &b))),
            ("Variance", var1, Some(var2)),
            ("Observations", Ok(a.len() as f64), Some(Ok(b.len() as f64))),
            ("df", Ok(df1), Some(Ok(df2))),
            ("F", f, None),
            ("P(F<=f) one-tail", p, None),
            ("F Critical one-tail", critical, None),
        ],
    );
    Ok(())
}
