//! Regression.

use super::summary::{check_confidence, level};
use super::*;

/// What Regression is asked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Regression {
    pub y: Input,
    /// A column for each variable.
    pub x: Input,
    pub labels: bool,
    /// The line goes through the origin.
    pub zero_constant: bool,
    /// The confidence level, in percent, of a second pair of bounds.
    pub confidence: f64,
    pub residuals: bool,
    pub standardized: bool,
    pub residual_plots: bool,
    pub line_plots: bool,
    pub probability_plot: bool,
}

/// Excel takes no more.
const MAX_VARIABLES: usize = 16;

pub(super) fn run(page: &mut Page, asked: &Regression) -> Result<(), ToolError> {
    if asked.y.sheet == asked.x.sheet && asked.y.range.intersection(&asked.x.range).is_some() {
        return refuse("X range and Y range cannot overlap.");
    }
    let y = page.one_line(asked.y, asked.labels)?;
    // The y may lie across; the x then do too.
    let by = lies(asked.y.range)
        .filter(|_| !asked.y.range.is_single())
        .unwrap_or_default();
    let xs = page.variables(asked.x, by, asked.labels)?;
    if xs.len() > MAX_VARIABLES {
        return refuse("Input X Range cannot contain more than 16 variables (columns).");
    }
    let n = y.count;
    if xs[0].count != n {
        return refuse(
            "X Range and Y Range must have the same number of rows (sample values), regardless of \
             labels.",
        );
    }
    check_confidence(asked.confidence)?;
    let full = |v: &Variable| -> Result<Vec<f64>, ToolError> {
        v.full().ok_or_else(|| ToolError(NOT_NUMBERS.to_owned()))
    };
    let ys = full(&y)?;
    let columns = xs.iter().map(full).collect::<Result<Vec<_>, _>>()?;
    let k = columns.len();
    if n <= k {
        return refuse("The number of rows and columns in X range cannot be the same.");
    }
    if with_residuals(asked) || asked.probability_plot {
        page.room(19 + k as u64 + n as u64, 6)?;
    }
    page.stage(0, 2)?;
    let constant = !asked.zero_constant;
    let fit = Fit::new(&ys, &columns, constant)?;

    // The figures of the whole fit.
    page.put(0, 0, "SUMMARY OUTPUT");
    page.put(2, 0, "Regression Statistics");
    page.title(2, 0);
    let (nf, kf) = (n as f64, k as f64);
    let adjusted = ratio((nf - 1.) * fit.r_squared - kf, fit.df);
    for (i, (label, value)) in [
        ("Multiple R", Ok(fit.r_squared.max(0.).sqrt())),
        ("R Square", Ok(fit.r_squared)),
        ("Adjusted R Square", adjusted),
        ("Standard Error", Ok(fit.error)),
        ("Observations", Ok(nf)),
    ]
    .into_iter()
    .enumerate()
    {
        page.put(3 + i as u32, 0, label);
        page.put(3 + i as u32, 1, value);
    }
    page.foot(7, 0, 2);
    page.put(9, 0, "ANOVA");
    page.put_row(10, 0, &["", "df", "SS", "MS", "F", "Significance F"]);
    page.head(10, 0, 6);
    // Excel asks for the significance with the constant's degree of
    // freedom taken off whether there is a constant or not.
    let significance = fit
        .f
        .and_then(|f| with("F.DIST.RT", &[f, kf, nf - kf - 1.]));
    let rows: [(&str, &[Stat]); 3] = [
        (
            "Regression",
            &[
                Ok(kf),
                Ok(fit.explained),
                Ok(fit.explained / kf),
                fit.f,
                significance,
            ],
        ),
        (
            "Residual",
            &[Ok(fit.df), Ok(fit.left), ratio(fit.left, fit.df)],
        ),
        ("Total", &[Ok(kf + fit.df), Ok(fit.explained + fit.left)]),
    ];
    for (i, (label, values)) in rows.into_iter().enumerate() {
        page.put(11 + i as u32, 0, label);
        for (j, value) in values.iter().enumerate() {
            page.put(11 + i as u32, 1 + j as u32, *value);
        }
    }
    page.foot(13, 0, 6);

    // The coefficients.
    let (lower, upper) = (
        format!("Lower {}", level(asked.confidence)),
        format!("Upper {}", level(asked.confidence)),
    );
    let heads = [
        "",
        "Coefficients",
        "Standard Error",
        "t Stat",
        "P-value",
        "Lower 95%",
        "Upper 95%",
        &lower,
        &upper,
    ];
    page.put_row(15, 0, &heads);
    page.head(15, 0, 9);
    page.put(16, 0, "Intercept");
    match constant {
        true => coefficient(page, 16, fit.constant, fit.df, asked.confidence),
        false => {
            page.put(16, 1, 0.);
            for col in 2..9 {
                page.put(16, col, Written::Error(CellError::NA));
            }
        }
    }
    let names: Vec<Option<Written>> = (xs.iter().enumerate())
        .map(|(i, x)| x.name(asked.labels, || format!("X Variable {}", i + 1)))
        .collect();
    for (i, name) in names.iter().enumerate() {
        page.put_some(17 + i as u32, 0, name.clone());
        let row = 17 + i as u32;
        coefficient(page, row, fit.coefficients[i], fit.df, asked.confidence);
    }
    let last = 16 + k as u32;
    page.foot(last, 0, 9);

    let y_name = y.name(asked.labels, || "Y".to_owned());
    page.stage(1, 2)?;
    tables(page, asked, &fit, last + 4, &y_name, &ys, &columns);
    page.stage(2, 2)?;
    charts(page, asked, last + 4, n as u32, &y, &y_name, &xs, &names);
    Ok(())
}

/// Whether the residuals are written: the plots are drawn from them.
fn with_residuals(asked: &Regression) -> bool {
    asked.residuals || asked.standardized || asked.residual_plots || asked.line_plots
}

/// The column the probability output starts in.
fn probability_col(asked: &Regression) -> u32 {
    match with_residuals(asked) {
        true => 4 + u32::from(asked.standardized),
        false => 0,
    }
}

/// The residuals, and the values in order for the probability plot.
fn tables(
    page: &mut Page,
    asked: &Regression,
    fit: &Fit,
    top: u32,
    y_name: &Option<Written>,
    ys: &[f64],
    columns: &[Vec<f64>],
) {
    let n = ys.len();
    let (head, foot) = (top + 2, top + 2 + n as u32);
    if with_residuals(asked) {
        page.put(top, 0, "RESIDUAL OUTPUT");
        page.put(head, 0, "Observation");
        page.put(head, 1, format!("Predicted {}", shown(y_name.as_ref())));
        page.put(head, 2, "Residuals");
        if asked.standardized {
            page.put(head, 3, "Standard Residuals");
        }
        let freedom = n as f64 - f64::from(u8::from(!asked.zero_constant));
        let deviation = (fit.left / freedom).sqrt();
        for (i, y) in ys.iter().enumerate() {
            let row = head + 1 + i as u32;
            let predicted = fit.at(columns, i);
            page.put(row, 0, i + 1);
            page.put(row, 1, predicted);
            page.put(row, 2, y - predicted);
            if asked.standardized {
                page.put(row, 3, ratio(y - predicted, deviation));
            }
        }
        let width = 3 + u32::from(asked.standardized);
        page.head(head, 0, width);
        page.foot(foot, 0, width);
    }
    if asked.probability_plot {
        let col = probability_col(asked);
        page.put(top, col, "PROBABILITY OUTPUT");
        page.put(head, col, "Percentile");
        page.put_some(head, col + 1, y_name.clone());
        let mut sorted = ys.to_vec();
        sorted.sort_by(f64::total_cmp);
        for (i, y) in sorted.into_iter().enumerate() {
            let row = head + 1 + i as u32;
            page.put(row, col, 100. / n as f64 * (i as f64 + 0.5));
            page.put(row, col + 1, y);
        }
        page.head(head, col, 2);
        page.foot(foot, col, 2);
    }
}

/// The plots asked for, each a column right of and two rows below the one
/// before.
#[allow(clippy::too_many_arguments)]
fn charts(
    page: &mut Page,
    asked: &Regression,
    top: u32,
    n: u32,
    y: &Variable,
    y_name: &Option<Written>,
    xs: &[Variable],
    names: &[Option<Written>],
) {
    let (first, last) = (top + 3, top + 2 + n);
    let y_name = shown(y_name.as_ref());
    let points = |series| vec![plot(ChartForm::Scatter, false, series)];
    let mut made = Vec::new();
    if asked.residual_plots {
        for (x, name) in xs.iter().zip(names) {
            let name = shown(name.as_ref());
            let cells = page.source(asked.x, x);
            let series = chart_series(0, None, Some(cells), page.column(2, first, last));
            made.push(chart(
                page.book,
                &format!("{name}  Residual Plot"),
                (&name, "Residuals"),
                false,
                points(vec![series]),
            ));
        }
    }
    if asked.line_plots {
        for (x, name) in xs.iter().zip(names) {
            let name = shown(name.as_ref());
            let cells = || Some(page.source(asked.x, x));
            let predicted = format!("Predicted {y_name}");
            let series = vec![
                chart_series(0, Some(&y_name), cells(), page.source(asked.y, y)),
                chart_series(1, Some(&predicted), cells(), page.column(1, first, last)),
            ];
            made.push(chart(
                page.book,
                &format!("{name} Line Fit  Plot"),
                (&name, &y_name),
                true,
                points(series),
            ));
        }
    }
    if asked.probability_plot {
        let col = probability_col(asked);
        let series = chart_series(
            0,
            None,
            Some(page.column(col, first, last)),
            page.column(col + 1, first, last),
        );
        made.push(chart(
            page.book,
            "Normal Probability Plot",
            ("Sample Percentile", &y_name),
            false,
            points(vec![series]),
        ));
    }
    for (i, chart) in made.into_iter().enumerate() {
        let i = i as u32;
        page.charts.push((1 + 2 * i, page.cols + i, chart));
    }
}

/// A coefficient's line: it, its error, its t and what that is worth, and
/// the bounds at 95% and at the level asked.
fn coefficient(page: &mut Page, row: u32, (value, error): (f64, f64), df: f64, confidence: f64) {
    page.put(row, 1, value);
    page.put(row, 2, error);
    let t = ratio(value, error);
    page.put(row, 3, t);
    let p = t.and_then(|t| with("T.DIST.2T", &[t.abs(), df]));
    page.put(row, 4, p);
    for (col, percent) in [(5, 95.), (7, confidence)] {
        let half = match error == 0. {
            true => Ok(0.),
            false => with("T.INV.2T", &[1. - percent / 100., df]).map(|t| t * error),
        };
        page.put(row, col, half.map(|h| value - h));
        page.put(row, col + 1, half.map(|h| value + h));
    }
}

/// What LINEST finds.
struct Fit {
    /// Each with its standard error.
    coefficients: Vec<(f64, f64)>,
    constant: (f64, f64),
    r_squared: f64,
    error: f64,
    f: Stat,
    df: f64,
    explained: f64,
    left: f64,
}

impl Fit {
    fn new(ys: &[f64], columns: &[Vec<f64>], constant: bool) -> Result<Self, ToolError> {
        let args = [
            Given::Columns(&[ys.to_vec()]),
            Given::Columns(columns),
            Given::Truth(constant),
            Given::Truth(true),
        ];
        let table = call_function("LINEST", &args)
            .map_err(|_| ToolError("No line fits this input.".to_owned()))?;
        let cell = |row: usize, col: usize| match table[row][col] {
            CellValue::Number(n) => Ok(n),
            CellValue::Error(e) => Err(e),
            _ => Err(CellError::Value),
        };
        let number = |row: usize, col: usize| cell(row, col).unwrap_or(0.);
        // The last variable first, then the constant.
        let k = columns.len();
        let of = |col: usize| (number(0, col), number(1, col));
        Ok(Self {
            coefficients: (0..k).map(|i| of(k - 1 - i)).collect(),
            constant: of(k),
            r_squared: number(2, 0),
            error: number(2, 1),
            f: cell(3, 0),
            df: number(3, 1),
            explained: number(4, 0),
            left: number(4, 1),
        })
    }

    /// The y the fit gives for observation `i`.
    fn at(&self, columns: &[Vec<f64>], i: usize) -> f64 {
        let along = self.coefficients.iter().zip(columns);
        self.constant.0 + along.map(|(c, x)| c.0 * x[i]).sum::<f64>()
    }
}
