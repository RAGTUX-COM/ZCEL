//! What works along one row or column: Moving Average, Exponential
//! Smoothing, Fourier Analysis and Sampling.

use super::random::Rand;
use super::*;

/// How Sampling picks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SamplingMethod {
    /// Every so many values.
    Periodic { period: f64 },
    /// So many values at random, any of them more than once.
    Random { count: f64, seed: u32 },
}

const TOO_FEW: &str = "Input range must contain at least 4 data points.";

/// A series laid beside its input the way the input lies, for the
/// forecasts, with their standard errors next to them when asked.
struct Forecasts {
    input: Input,
    variable: Variable,
    by: GroupedBy,
    range: CellRange,
    count: u32,
}

impl Forecasts {
    fn read(page: &Page, input: Input, labels: bool) -> Result<Self, ToolError> {
        let variable = page.one_line(input, labels)?;
        Ok(Self {
            input,
            by: lies(input.range).unwrap_or_default(),
            range: variable.range,
            count: variable.count as u32,
            variable,
        })
    }

    /// Refuses the forecasts, and their errors, where they do not fit.
    fn room(&self, page: &Page, errors: bool) -> Result<(), ToolError> {
        let (rows, cols) = self.place(u32::from(errors), self.count - 1);
        page.room(u64::from(rows) + 1, u64::from(cols) + 1)
    }

    /// The cell of value `i`.
    fn actual(&self, i: u32) -> CellRef {
        let start = self.range.start;
        match self.by {
            GroupedBy::Columns => CellRef::new(start.row + i, start.col),
            GroupedBy::Rows => CellRef::new(start.row, start.col + i),
        }
    }

    /// Where forecast `i` goes (or its standard error, in `line` 1), by row
    /// and column of the report.
    fn place(&self, line: u32, i: u32) -> (u32, u32) {
        match self.by {
            GroupedBy::Columns => (i, line),
            GroupedBy::Rows => (line, i),
        }
    }

    fn put(&self, page: &mut Page, line: u32, i: u32, what: Written) {
        let (row, col) = self.place(line, i);
        page.put(row, col, what);
    }

    fn forecast(&self, page: &Page, i: u32) -> CellRef {
        let (row, col) = self.place(0, i);
        page.cell(row, col)
    }

    /// The standard error over `over` values and their forecasts ending
    /// with value `i`.
    fn error(&self, page: &Page, i: u32, over: u32) -> Written {
        let first = i + 1 - over;
        let actual = page.relative(self.input, self.actual(first), self.actual(i));
        let forecast = span(self.forecast(page, first), self.forecast(page, i));
        Written::Formula(format!("=SQRT(SUMXMY2({actual},{forecast})/{over})"))
    }

    /// The chart of the values and their forecasts.
    fn chart(&self, page: &mut Page, title: &str) {
        let made = CellRange::new(self.forecast(page, 0), self.forecast(page, self.count - 1));
        let actual = page.source(self.input, &self.variable);
        let series = vec![
            chart_series(0, Some("Actual"), None, actual),
            chart_series(
                1,
                Some("Forecast"),
                None,
                Source::reading(absolute(page.to, made)),
            ),
        ];
        let plots = vec![plot(ChartForm::LineMarkers, false, series)];
        let chart = chart(page.book, title, ("Data Point", "Value"), true, plots);
        page.beside(chart);
    }
}

pub(super) fn moving_average(
    page: &mut Page,
    input: Input,
    labels: bool,
    interval: f64,
    chart: bool,
    errors: bool,
) -> Result<(), ToolError> {
    let line = Forecasts::read(page, input, labels)?;
    if line.count < 4 {
        return refuse(TOO_FEW);
    }
    if interval.is_nan() || interval < 1. || interval.fract() != 0. {
        return refuse("Interval must be a positive integer.");
    }
    if interval > f64::from(line.count) {
        return refuse("Interval cannot be greater than the data points.");
    }
    let over = interval as u32;
    line.room(page, errors)?;
    for i in 0..line.count {
        page.step(i as usize, line.count as usize)?;
        let average = match i + 1 < over {
            true => Written::Error(CellError::NA),
            false => {
                let cells = page.relative(input, line.actual(i + 1 - over), line.actual(i));
                Written::Formula(format!("=AVERAGE({cells})"))
            }
        };
        line.put(page, 0, i, average);
        if errors {
            // The first with as many forecasts behind it.
            let error = match i + 2 < 2 * over {
                true => Written::Error(CellError::NA),
                false => line.error(page, i, over),
            };
            line.put(page, 1, i, error);
        }
    }
    if chart {
        line.chart(page, "Moving Average");
    }
    Ok(())
}

pub(super) fn smoothing(
    page: &mut Page,
    input: Input,
    labels: bool,
    damping: f64,
    chart: bool,
    errors: bool,
) -> Result<(), ToolError> {
    let line = Forecasts::read(page, input, labels)?;
    if damping.is_nan() || damping <= 0. {
        return refuse("Damping Factor must be a positive number.");
    }
    if errors && line.count < 5 {
        return refuse(
            "Input range must contain at least 5 data points when Standard Errors are checked.",
        );
    }
    if line.count < 4 {
        return refuse(TOO_FEW);
    }
    // Excel writes both factors as a cell of the usual width shows them:
    // in ten digits, the 0 before the point among them.
    let shown = |n: f64| {
        let whole = (n.abs().log10().floor() + 1.).max(1.);
        let scale = 10f64.powf((10. - whole).max(0.));
        crate::value::format_general((n * scale).round() / scale)
    };
    let (rest, damping) = (shown(1. - damping), shown(damping));
    line.room(page, errors)?;
    for i in 0..line.count {
        page.step(i as usize, line.count as usize)?;
        let before = |i: u32| page.relative(input, line.actual(i - 1), line.actual(i - 1));
        let smoothed = match i {
            0 => Written::Error(CellError::NA),
            1 => Written::Formula(format!("={}", before(i))),
            _ => Written::Formula(format!(
                "={rest}*{}+{damping}*{}",
                before(i),
                line.forecast(page, i - 1)
            )),
        };
        line.put(page, 0, i, smoothed);
        if errors {
            // Over the three values before this one.
            let error = match i < 4 {
                true => Written::Error(CellError::NA),
                false => line.error(page, i - 1, 3),
            };
            line.put(page, 1, i, error);
        }
    }
    if chart {
        line.chart(page, "Exponential Smoothing");
    }
    Ok(())
}

pub(super) fn fourier(
    page: &mut Page,
    input: Input,
    labels: bool,
    inverse: bool,
) -> Result<(), ToolError> {
    let by = lies(input.range).ok_or_else(|| ToolError(NOT_ONE_LINE.to_owned()))?;
    let start = input.range.start;
    let count = input.range.rows().max(input.range.cols()) - u32::from(labels);
    if count < 2 || !count.is_power_of_two() || count > 4096 {
        return refuse(
            "The number of input values must be a power of 2. For example : 2, 4, 8, 16, 32, 64, \
             128, ...",
        );
    }
    let mut values = Vec::new();
    let mut unit = 'i';
    for i in (0..count).map(|i| i + u32::from(labels)) {
        let at = match by {
            GroupedBy::Columns => CellRef::new(start.row + i, start.col),
            GroupedBy::Rows => CellRef::new(start.row, start.col + i),
        };
        let part = |name: &str, text: &str| stat(name, &[Given::Text(text)]);
        let value = match page.book.get(input.sheet, at) {
            Some(CellValue::Number(n)) => Some((*n, 0.)),
            Some(CellValue::Text(text)) => {
                let parts = part("IMREAL", text).ok().zip(part("IMAGINARY", text).ok());
                if parts.is_some() && text.trim_end().ends_with('j') {
                    unit = 'j';
                }
                parts.filter(|_| !text.trim().is_empty())
            }
            _ => None,
        };
        let Some(value) = value else {
            return refuse(
                "Input range contains invalid complex number. Complex number should have form \
                 x+yi or x+yj",
            );
        };
        values.push(value);
    }
    for (i, (re, im)) in transform(&values, inverse).into_iter().enumerate() {
        let text = match re.is_finite() && im.is_finite() {
            true => Written::Text(complex_text(re, im, unit)),
            false => Written::Error(CellError::Num),
        };
        match by {
            GroupedBy::Columns => page.put(i as u32, 0, text),
            GroupedBy::Rows => page.put(0, i as u32, text),
        }
    }
    Ok(())
}

/// A complex number as the tool writes it, which is not as COMPLEX does:
/// a part of less than 1E-10 is nought, and one below a tenth, or of more
/// than fifteen digits before the point, has an exponent of three digits
/// (`5E-002`).
fn complex_text(re: f64, im: f64, unit: char) -> String {
    let part = |n: f64| -> Option<String> {
        if n.abs() < 1e-10 {
            return None;
        }
        // The exponent of the number itself decides, before it is rounded
        // to fifteen digits.
        let exponent: i32 = format!("{n:e}").split_once('e')?.1.parse().ok()?;
        if (-1..=14).contains(&exponent) {
            let text = format!("{n:.*}", (14 - exponent) as usize);
            return Some(text.trim_end_matches('0').trim_end_matches('.').to_owned());
        }
        let text = format!("{n:.14e}");
        let (digits, exponent) = text.split_once('e')?;
        let digits = digits.trim_end_matches('0').trim_end_matches('.');
        let exponent: i32 = exponent.parse().ok()?;
        let sign = if exponent < 0 { '-' } else { '+' };
        Some(format!("{digits}E{sign}{:03}", exponent.abs()))
    };
    match (part(re), part(im)) {
        (None, None) => "0".to_owned(),
        (Some(re), None) => re,
        (re, Some(im)) => {
            // 1 and -1 are not written before the unit.
            let im = match im.as_str() {
                "1" if re.is_some() => "+".to_owned(),
                "1" => String::new(),
                "-1" => "-".to_owned(),
                _ if re.is_some() && !im.starts_with('-') => format!("+{im}"),
                _ => im,
            };
            format!("{}{im}{unit}", re.unwrap_or_default())
        }
    }
}

/// The discrete Fourier transform of a power of 2 of complex numbers, or
/// its inverse.
fn transform(values: &[(f64, f64)], inverse: bool) -> Vec<(f64, f64)> {
    let n = values.len();
    // The turn of `k` parts of `n`, exact at the quarters.
    let turn = |k: usize| {
        let k = k % n;
        let (quarter, rest) = (4 * k / n, k % (n / 4).max(1));
        let (sin, cos) = match rest == 0 || n < 4 {
            true => (0., 1.),
            false => (std::f64::consts::TAU * rest as f64 / n as f64).sin_cos(),
        };
        let quarter = match n {
            2 => 2 * k,
            _ => quarter,
        };
        match quarter {
            0 => (cos, sin),
            1 => (-sin, cos),
            2 => (-cos, -sin),
            _ => (sin, -cos),
        }
    };
    fn halves(
        values: &[(f64, f64)],
        step: usize,
        sign: f64,
        turn: &dyn Fn(usize) -> (f64, f64),
    ) -> Vec<(f64, f64)> {
        if values.len() == 1 {
            return values.to_vec();
        }
        let every = |from: usize| -> Vec<(f64, f64)> {
            values.iter().skip(from).step_by(2).copied().collect()
        };
        let even = halves(&every(0), 2 * step, sign, turn);
        let odd = halves(&every(1), 2 * step, sign, turn);
        let half = even.len();
        let mut out = vec![(0., 0.); values.len()];
        for k in 0..half {
            let (cos, sin) = turn(k * step);
            let sin = sign * sin;
            let (re, im) = odd[k];
            let (re, im) = (re * cos - im * sin, re * sin + im * cos);
            out[k] = (even[k].0 + re, even[k].1 + im);
            out[k + half] = (even[k].0 - re, even[k].1 - im);
        }
        out
    }
    let sign = if inverse { 1. } else { -1. };
    let over = if inverse { n as f64 } else { 1. };
    halves(values, 1, sign, &turn)
        .into_iter()
        .map(|(re, im)| (re / over, im / over))
        .collect()
}

pub(super) fn sampling(
    page: &mut Page,
    input: Input,
    labels: bool,
    method: SamplingMethod,
) -> Result<(), ToolError> {
    let variables = page.variables(input, GroupedBy::Columns, labels)?;
    let values: Option<Vec<Vec<f64>>> = variables.iter().map(Variable::full).collect();
    let values = values.map(|columns| columns.concat());
    let Some(values) = values.filter(|v| !v.is_empty()) else {
        return refuse("Input range cannot contain blank cells.");
    };
    let whole = |n: f64| n >= 1. && n.fract() == 0.;
    let picked: Vec<f64> = match method {
        SamplingMethod::Periodic { period } => {
            if !whole(period) {
                return refuse("Periodic interval must be an integer greater than zero.");
            }
            if period > values.len() as f64 {
                return refuse(
                    "The Periodic Interval cannot exceed the number of values in input range.",
                );
            }
            let every = period as usize;
            page.room((values.len() / every) as u64, 1)?;
            values
                .iter()
                .skip(every - 1)
                .step_by(every)
                .copied()
                .collect()
        }
        SamplingMethod::Random { count, seed } => {
            if !whole(count) {
                return refuse("Number of samples must be an integer greater than zero.");
            }
            page.room(count.min(1e9) as u64, 1)?;
            let mut rand = Rand::seeded(seed);
            (0..count as u32)
                .map(|_| values[rand.below(values.len())])
                .collect()
        }
    };
    for (i, value) in picked.into_iter().enumerate() {
        page.put(i as u32, 0, value);
    }
    Ok(())
}
