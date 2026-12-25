//! Descriptive Statistics, Histogram, and Rank and Percentile.

use super::*;

/// What Descriptive Statistics is asked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Describe {
    pub input: Input,
    pub by: GroupedBy,
    pub labels: bool,
    pub summary: bool,
    pub largest: Option<f64>,
    pub smallest: Option<f64>,
    /// The confidence level for the mean, in percent.
    pub confidence: Option<f64>,
}

/// What Histogram is asked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Histogram {
    pub input: Input,
    /// The upper ends of the bins; without them the tool makes its own.
    pub bins: Option<Input>,
    pub labels: bool,
    pub pareto: bool,
    pub cumulative: bool,
    pub chart: bool,
}

const NO_POINTS: &str = "Input range must contain at least one data point.";

/// Refuses a confidence level that is not one.
pub(super) fn check_confidence(percent: f64) -> Result<(), ToolError> {
    match percent > 0. && percent < 100. {
        true => Ok(()),
        false => refuse("Confidence must be a number between 0 and 100."),
    }
}

/// `95.0%`, as the tools write a level in a heading.
pub(super) fn level(percent: f64) -> String {
    format!("{percent:.1}%")
}

pub(super) fn describe(page: &mut Page, asked: &Describe) -> Result<(), ToolError> {
    let (count, _) = page.size(asked.input, asked.by, asked.labels);
    page.room(1, 2 * count)?;
    let variables = page.variables(asked.input, asked.by, asked.labels)?;
    if !asked.summary
        && asked.largest.is_none()
        && asked.smallest.is_none()
        && asked.confidence.is_none()
    {
        return refuse("Please choose at least one statistical option.");
    }
    if let Some(percent) = asked.confidence {
        check_confidence(percent)?;
    }
    let numbers: Vec<Vec<f64>> = variables.iter().map(Variable::numbers).collect();
    if numbers.iter().all(Vec::is_empty) {
        return refuse(NO_POINTS);
    }
    for (k, which) in [(asked.largest, "Largest"), (asked.smallest, "Smallest")] {
        let fits = |k: f64| {
            let points = numbers.iter().filter(|v| !v.is_empty());
            k >= 1. && k.fract() == 0. && points.map(Vec::len).all(|n| k <= n as f64)
        };
        if k.is_some_and(|k| !fits(k)) {
            return Err(ToolError(format!(
                "Kth {which} must be a positive integer greater than 0 and cannot exceed the \
                 number of data points."
            )));
        }
    }
    for (i, (variable, values)) in variables.iter().zip(&numbers).enumerate() {
        page.stage(i, variables.len())?;
        let col = 2 * i as u32;
        let name = || format!("{}{}", asked.by.word(), i + 1);
        page.put_some(0, col, variable.name(asked.labels, name));
        let rows = statistics(values, asked);
        for (row, (label, value)) in rows.iter().enumerate() {
            page.put(2 + row as u32, col, label.as_str());
            page.put(2 + row as u32, col + 1, *value);
        }
        page.foot(1 + rows.len() as u32, col, 2);
    }
    // Alone, a title lies across its two columns.
    let titles = variables.iter().enumerate().filter(|(i, v)| {
        let name = || format!("{}{}", asked.by.word(), i + 1);
        v.name(asked.labels, name).is_some()
    });
    let align = match titles.count() {
        0 | 1 => HAlign::CenterAcross,
        _ => HAlign::Center,
    };
    page.heading(0, 0, 2 * variables.len() as u32, align);
    Ok(())
}

/// The rows of a variable's table.
fn statistics(values: &[f64], asked: &Describe) -> Vec<(String, Stat)> {
    let n = values.len();
    let error = match n {
        0 | 1 => Ok(0.),
        _ => of("STDEV.S", values).map(|s| s / (n as f64).sqrt()),
    };
    // Of no numbers the sums are 0, as the functions have them for cells.
    let some = |name: &str| match n {
        0 => Ok(0.),
        _ => of(name, values),
    };
    let any = |name: &str, none: CellError| match n {
        0 => Err(none),
        _ => of(name, values),
    };
    let mut rows: Vec<(String, Stat)> = Vec::new();
    let mut row = |label: &str, value: Stat| rows.push((label.to_owned(), value));
    if asked.summary {
        row("Mean", any("AVERAGE", CellError::Div0));
        row("Standard Error", error);
        row("Median", any("MEDIAN", CellError::Num));
        row("Mode", any("MODE.SNGL", CellError::NA));
        row("Standard Deviation", any("STDEV.S", CellError::Div0));
        row("Sample Variance", any("VAR.S", CellError::Div0));
        row("Kurtosis", any("KURT", CellError::Div0));
        row("Skewness", any("SKEW", CellError::Div0));
        let range = some("MAX").and_then(|max| Ok(max - some("MIN")?));
        row("Range", range);
        row("Minimum", some("MIN"));
        row("Maximum", some("MAX"));
        row("Sum", some("SUM"));
        row("Count", Ok(n as f64));
    }
    for (k, label, name) in [
        (asked.largest, "Largest", "LARGE"),
        (asked.smallest, "Smallest", "SMALL"),
    ] {
        if let Some(k) = k {
            let value = match n {
                0 => Err(CellError::Num),
                _ => stat(
                    name,
                    &[Given::Columns(&[values.to_vec()]), Given::Number(k)],
                ),
            };
            row(&format!("{label}({k})"), value);
        }
    }
    if let Some(percent) = asked.confidence {
        let half = match n {
            0 | 1 => Err(CellError::Num),
            _ => {
                with("T.INV.2T", &[1. - percent / 100., n as f64 - 1.]).and_then(|t| Ok(t * error?))
            }
        };
        row(&format!("Confidence Level({})", level(percent)), half);
    }
    rows
}

pub(super) fn histogram(page: &mut Page, asked: &Histogram) -> Result<(), ToolError> {
    let variables = page.variables(asked.input, GroupedBy::Columns, asked.labels)?;
    let values: Vec<f64> = variables.iter().flat_map(Variable::numbers).collect();
    if values.is_empty() {
        return refuse(NO_POINTS);
    }
    let (label, mut bins) = match asked.bins {
        Some(input) => {
            let by = lies(input.range).unwrap_or_default();
            let given = page
                .variables(input, by, asked.labels)
                .map_err(|_| ToolError("Bin Range cannot have non-numeric data.".to_owned()))?;
            let label = given.first().and_then(|v| v.label.clone());
            // A blank cell among the bins is none of them.
            let bins: Vec<f64> = given.iter().flat_map(Variable::numbers).collect();
            (label, bins)
        }
        None => {
            // As many as the square root of the input's longer side.
            let long = variables[0].count.max(variables.len());
            (None, own_bins(&values, long))
        }
    };
    if bins.is_empty() {
        return refuse("Bin range cannot be empty.");
    }
    let width = 2 + u32::from(asked.cumulative);
    let across = width * (1 + u32::from(asked.pareto));
    page.room(bins.len() as u64 + 2, across.into())?;
    page.stage(0, 1)?;
    bins.sort_by(f64::total_cmp);
    // Counted from the values in order, for many bins of many values not
    // to take the square of their number.
    let mut sorted = values.clone();
    sorted.sort_by(f64::total_cmp);
    let mut rows: Vec<(Option<f64>, usize)> = Vec::new();
    let mut below = 0;
    for &bin in &bins {
        let up_to = sorted.partition_point(|v| *v <= bin).max(below);
        rows.push((Some(bin), up_to - below));
        below = up_to;
    }
    rows.push((None, sorted.len() - below));
    let label = label.unwrap_or_else(|| "Bin".into());
    frequencies(page, 0, &label, &rows, values.len(), asked.cumulative);
    let mut from = 0;
    if asked.pareto {
        rows.sort_by_key(|row| std::cmp::Reverse(row.1));
        from = width;
        frequencies(page, from, &label, &rows, values.len(), asked.cumulative);
    }
    if asked.chart {
        let last = rows.len() as u32;
        let bins = || Some(page.column(from, 1, last));
        let mut plots = vec![plot(
            ChartForm::ClusteredColumn,
            false,
            vec![chart_series(
                0,
                Some("Frequency"),
                bins(),
                page.column(from + 1, 1, last),
            )],
        )];
        if asked.cumulative {
            plots.push(plot(
                ChartForm::LineMarkers,
                true,
                vec![chart_series(
                    1,
                    Some("Cumulative %"),
                    bins(),
                    page.column(from + 2, 1, last),
                )],
            ));
        }
        let axes = (shown(Some(&label)), "Frequency");
        let chart = chart(page.book, "Histogram", (&axes.0, axes.1), true, plots);
        page.beside(chart);
    }
    Ok(())
}

/// The bins the tool makes when it is given none: evenly apart from the
/// least value on, the last one's end short of the greatest.
fn own_bins(values: &[f64], long: usize) -> Vec<f64> {
    if values.len() < 2 {
        return Vec::new();
    }
    let min = values.iter().copied().fold(f64::INFINITY, f64::min);
    let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if min == max {
        return vec![min];
    }
    let count = ((long as f64).sqrt().floor()).max(1.);
    (0..count as u32)
        .map(|i| min + f64::from(i) * (max - min) / count)
        .collect()
}

/// A table of how many values are in each bin.
fn frequencies(
    page: &mut Page,
    col: u32,
    label: &Written,
    rows: &[(Option<f64>, usize)],
    total: usize,
    cumulative: bool,
) {
    let width = 2 + u32::from(cumulative);
    page.put(0, col, label.clone());
    page.put(0, col + 1, "Frequency");
    if cumulative {
        page.put(0, col + 2, "Cumulative %");
    }
    let mut so_far = 0;
    for (i, (bin, count)) in rows.iter().enumerate() {
        let row = 1 + i as u32;
        match bin {
            Some(bin) => page.put(row, col, *bin),
            None => page.put(row, col, "More"),
        }
        page.put(row, col + 1, *count);
        so_far += count;
        if cumulative {
            page.put(row, col + 2, so_far as f64 / total as f64);
            page.percent(row, col + 2);
        }
    }
    page.head(0, col, width);
    page.foot(rows.len() as u32, col, width);
}

pub(super) fn rank(
    page: &mut Page,
    input: Input,
    by: GroupedBy,
    labels: bool,
) -> Result<(), ToolError> {
    let (count, cells) = page.size(input, by, labels);
    page.room(1 + cells, 4 * count)?;
    let variables = page.variables(input, by, labels)?;
    if variables.iter().all(|v| v.numbers().is_empty()) {
        return refuse(NO_POINTS);
    }
    let of = (count * cells) as usize;
    for (i, variable) in variables.iter().enumerate() {
        let col = 4 * i as u32;
        page.put(0, col, "Point");
        let name = || format!("{}{}", by.word(), i + 1);
        page.put_some(0, col + 1, variable.name(labels, name));
        page.put_row(0, col + 2, &["Rank", "Percent"]);
        let mut sorted = variable.numbers();
        sorted.sort_by(f64::total_cmp);
        let mut points: Vec<(usize, Option<f64>)> = (variable
            .values
            .iter()
            .copied()
            .chain(std::iter::repeat(None)))
        .take(variable.count)
        .enumerate()
        .collect();
        // The blank cells after the rest.
        points.sort_by(|a, b| match (a.1, b.1) {
            (Some(a), Some(b)) => b.total_cmp(&a),
            (a, b) => b.is_some().cmp(&a.is_some()),
        });
        for (j, (point, value)) in points.iter().enumerate() {
            page.step(i * variable.count + j, of)?;
            let row = 1 + j as u32;
            page.put(row, col, point + 1);
            match value {
                Some(value) => {
                    page.put(row, col + 1, *value);
                    // The value is shown as its cell shows it.
                    let start = variable.range.start;
                    let from = match by {
                        GroupedBy::Columns => CellRef::new(start.row + *point as u32, start.col),
                        GroupedBy::Rows => CellRef::new(start.row, start.col + *point as u32),
                    };
                    page.format_of(row, col + 1, input, from);
                    let above = sorted.len() - sorted.partition_point(|v| v <= value);
                    page.put(row, col + 2, 1 + above);
                    page.put(row, col + 3, percent_rank(&sorted, *value));
                }
                None => {
                    page.put(row, col + 2, Written::Error(CellError::NA));
                    page.put(row, col + 3, Written::Error(CellError::NA));
                }
            }
            page.percent(row, col + 3);
        }
        page.head(0, col, 4);
        page.foot(points.len() as u32, col, 4);
    }
    Ok(())
}

/// What PERCENTRANK.INC gives for one of the values themselves: the share
/// of the others below it, cut to three digits. The values are in order,
/// so that a long column is ranked without reading all of it for each of
/// its cells.
fn percent_rank(sorted: &[f64], value: f64) -> f64 {
    let below = sorted.partition_point(|v| *v < value) as f64;
    let share = match sorted.len() {
        1 => 1.,
        n => below / (n as f64 - 1.),
    };
    (share * 1000.).floor() / 1000.
}
