//! The three analyses of variance.

use super::*;

/// A source of variation: its name, the sum of squares and the degrees of
/// freedom.
type Term = (&'static str, f64, f64);

/// The analysis itself: the terms tested against the last of them, and the
/// total.
fn analysis(page: &mut Page, row: u32, terms: &[Term], alpha: f64) {
    page.put(row, 0, "ANOVA");
    let heads = [
        "Source of Variation",
        "SS",
        "df",
        "MS",
        "F",
        "P-value",
        "F crit",
    ];
    page.put_row(row + 1, 0, &heads);
    page.head(row + 1, 0, 7);
    let Some((&(_, error, error_df), tested)) = terms.split_last() else {
        return;
    };
    let mean_error = ratio(error, error_df);
    for (i, &(name, squares, df)) in terms.iter().enumerate() {
        let row = row + 2 + i as u32;
        let mean = ratio(squares, df);
        page.put(row, 0, name);
        page.put(row, 1, squares);
        page.put(row, 2, df);
        page.put(row, 3, mean);
        if i < tested.len() {
            let f = mean.and_then(|m| ratio(m, mean_error?));
            page.put(row, 4, f);
            page.put(
                row,
                5,
                f.and_then(|f| with("F.DIST.RT", &[f, df, error_df])),
            );
            // The critical value needs no F: it is there beside one that
            // is an error.
            page.put(row, 6, with("F.INV.RT", &[alpha, df, error_df]));
        }
    }
    // A line is left before the total.
    let last = row + 3 + terms.len() as u32;
    page.put(last, 0, "Total");
    page.put(last, 1, terms.iter().map(|t| t.1).sum::<f64>());
    page.put(last, 2, terms.iter().map(|t| t.2).sum::<f64>());
    page.foot(last, 0, 7);
}

fn check_alpha(alpha: f64) -> Result<(), ToolError> {
    match (0. ..=1.).contains(&alpha) {
        true => Ok(()),
        false => refuse("Alpha must be a number between 0 and 1."),
    }
}

const TWO_BLOCKS: &str =
    "Input range should contain two or more blocks of data arranged in rows or columns.";

fn sum(values: &[f64]) -> f64 {
    values.iter().sum()
}

/// How far the values are from `mean`, squared and added up.
fn squares(values: &[f64], mean: f64) -> f64 {
    values.iter().map(|v| (v - mean) * (v - mean)).sum()
}

/// The count, sum, average and variance of a group.
fn group(values: &[f64]) -> [Stat; 4] {
    let some = |name: &str| match values.is_empty() {
        true => Err(CellError::Div0),
        false => of(name, values),
    };
    [
        Ok(values.len() as f64),
        Ok(sum(values)),
        some("AVERAGE"),
        some("VAR.S"),
    ]
}

/// A line of a summary: a group's name and figures.
fn summary_row(page: &mut Page, row: u32, name: Option<Written>, values: &[f64]) {
    page.put_some(row, 0, name);
    for (i, value) in group(values).into_iter().enumerate() {
        page.put(row, 1 + i as u32, value);
    }
}

pub(super) fn single(
    page: &mut Page,
    input: Input,
    by: GroupedBy,
    labels: bool,
    alpha: f64,
) -> Result<(), ToolError> {
    let (count, _) = page.size(input, by, labels);
    page.room(4 + count, 7)?;
    let variables = page.variables(input, by, labels)?;
    check_alpha(alpha)?;
    let groups: Vec<Vec<f64>> = variables.iter().map(Variable::numbers).collect();
    if groups.len() < 2 || groups.iter().all(Vec::is_empty) {
        return refuse(TWO_BLOCKS);
    }
    page.put(0, 0, "Anova: Single Factor");
    page.put(2, 0, "SUMMARY");
    page.put_row(3, 0, &["Groups", "Count", "Sum", "Average", "Variance"]);
    page.head(3, 0, 5);
    for (i, (variable, values)) in variables.iter().zip(&groups).enumerate() {
        page.stage(i, groups.len())?;
        let name = variable.name(labels, || format!("{} {}", by.word(), i + 1));
        summary_row(page, 4 + i as u32, name, values);
    }
    let last = 3 + groups.len() as u32;
    page.foot(last, 0, 5);
    let all = groups.concat();
    let mean = sum(&all) / all.len() as f64;
    let (mut between, mut within) = (0., 0.);
    for values in groups.iter().filter(|v| !v.is_empty()) {
        let own = sum(values) / values.len() as f64;
        between += values.len() as f64 * (own - mean) * (own - mean);
        within += squares(values, own);
    }
    // An empty group is counted among those compared all the same.
    let terms = [
        ("Between Groups", between, groups.len() as f64 - 1.),
        (
            "Within Groups",
            within,
            all.len() as f64 - groups.len() as f64,
        ),
    ];
    analysis(page, last + 3, &terms, alpha);
    Ok(())
}

/// A full table of numbers and the labels at its top and left.
struct Grid {
    top: Vec<Option<Written>>,
    left: Vec<Option<Written>>,
    rows: Vec<Vec<f64>>,
}

impl Grid {
    fn read(page: &Page, input: Input, labels: bool) -> Result<Self, ToolError> {
        let skip = u32::from(labels);
        let (start, end) = (input.range.start, input.range.end);
        if input.range.rows() <= skip || input.range.cols() <= skip {
            return refuse(TWO_BLOCKS);
        }
        let label = |at: CellRef| match page.book.get(input.sheet, at) {
            None => None,
            Some(CellValue::Number(n)) => Some(Written::Number(*n)),
            Some(value) => Some(Written::Text(value.to_string())),
        };
        let body = Input {
            range: CellRange::new(CellRef::new(start.row + skip, start.col + skip), end),
            ..input
        };
        let rows = page
            .variables(body, GroupedBy::Rows, false)?
            .iter()
            .map(Variable::full)
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| ToolError(NOT_NUMBERS.to_owned()))?;
        let named = |cells: &mut dyn Iterator<Item = CellRef>| match labels {
            true => cells.map(label).collect(),
            false => Vec::new(),
        };
        Ok(Self {
            top: named(&mut (body.range.start.col..=end.col).map(|c| CellRef::new(start.row, c))),
            left: named(&mut (body.range.start.row..=end.row).map(|r| CellRef::new(r, start.col))),
            rows,
        })
    }

    fn column(&self, col: usize) -> Vec<f64> {
        self.rows.iter().map(|row| row[col]).collect()
    }
}

pub(super) fn plain(
    page: &mut Page,
    input: Input,
    labels: bool,
    alpha: f64,
) -> Result<(), ToolError> {
    let grid = Grid::read(page, input, labels)?;
    check_alpha(alpha)?;
    let (rows, cols) = (grid.rows.len(), grid.rows[0].len());
    if rows < 2 || cols < 2 {
        return refuse(TWO_BLOCKS);
    }
    page.put(0, 0, "Anova: Two-Factor Without Replication");
    page.put_row(2, 0, &["SUMMARY", "Count", "Sum", "Average", "Variance"]);
    page.head(2, 0, 5);
    let name = |given: &[Option<Written>], word: &str, i: usize| match labels {
        true => given[i].clone(),
        false => Some(Written::Text(format!("{word} {}", i + 1))),
    };
    let all = grid.rows.concat();
    let mean = sum(&all) / all.len() as f64;
    let from_mean = |values: &[f64]| {
        let own = sum(values) / values.len() as f64;
        values.len() as f64 * (own - mean) * (own - mean)
    };
    let (mut by_rows, mut by_cols) = (0., 0.);
    page.room(4 + rows as u64 + cols as u64, 7)?;
    let of = rows + cols;
    for (i, values) in grid.rows.iter().enumerate() {
        page.step(i, of)?;
        summary_row(page, 3 + i as u32, name(&grid.left, "Row", i), values);
        by_rows += from_mean(values);
    }
    // A line is left between the rows and the columns.
    let next = 4 + rows as u32;
    for i in 0..cols {
        page.stage(rows + i, of)?;
        let values = grid.column(i);
        summary_row(page, next + i as u32, name(&grid.top, "Column", i), &values);
        by_cols += from_mean(&values);
    }
    let last = next + cols as u32 - 1;
    page.foot(last, 0, 5);
    let (r, c) = (rows as f64, cols as f64);
    let mut error = 0.;
    let columns: Vec<f64> = (0..cols).map(|i| sum(&grid.column(i)) / r).collect();
    for values in &grid.rows {
        let own = sum(values) / c;
        for (value, column) in values.iter().zip(&columns) {
            error += (value - own - column + mean).powi(2);
        }
    }
    // Rows and columns that add up exactly leave no error, where the
    // arithmetic leaves its rounding: Excel shows 0, and no F for it.
    if error <= 1e-28 * all.iter().map(|v| v * v).sum::<f64>() {
        error = 0.;
    }
    let terms = [
        ("Rows", by_rows, r - 1.),
        ("Columns", by_cols, c - 1.),
        ("Error", error, (r - 1.) * (c - 1.)),
    ];
    analysis(page, last + 3, &terms, alpha);
    Ok(())
}

pub(super) fn replicated(
    page: &mut Page,
    input: Input,
    per_sample: u32,
    alpha: f64,
) -> Result<(), ToolError> {
    let grid = Grid::read(page, input, true)?;
    check_alpha(alpha)?;
    let per = per_sample as usize;
    let cols = grid.rows[0].len();
    if per == 0 || !grid.rows.len().is_multiple_of(per) {
        return refuse("Each sample must contain the same number of rows.");
    }
    if cols < 2 {
        return refuse(TWO_BLOCKS);
    }
    let samples: Vec<&[Vec<f64>]> = grid.rows.chunks(per).collect();
    page.put(0, 0, "Anova: Two-Factor With Replication");
    page.put(2, 0, "SUMMARY");
    for (i, label) in grid.top.iter().enumerate() {
        page.put_some(2, 1 + i as u32, label.clone());
    }
    page.room(3 + 6 * samples.len() as u64, 2 + cols as u64)?;
    let total = 1 + cols as u32;
    page.put(2, total, "Total");
    // A block for each sample, then one for all of them.
    let block = |page: &mut Page, at: u32, name: Option<Written>, groups: &[Vec<f64>]| {
        let width = cols as u32 + 2;
        page.put_some(at, 0, name);
        let patch = StylePatch {
            italic: Some(true),
            h_align: Some(HAlign::Right),
            bottom: Some(Some(line(BorderStyle::Medium))),
            ..StylePatch::default()
        };
        page.look(at, 0, width, patch);
        for (i, label) in ["Count", "Sum", "Average", "Variance"].iter().enumerate() {
            page.put(at + 1 + i as u32, 0, *label);
        }
        for (col, values) in groups.iter().enumerate() {
            for (i, value) in group(values).into_iter().enumerate() {
                page.put(at + 1 + i as u32, 1 + col as u32, value);
            }
        }
    };
    let cell = |sample: &[Vec<f64>], col: usize| -> Vec<f64> {
        sample.iter().map(|row| row[col]).collect()
    };
    let all = grid.rows.concat();
    let mean = sum(&all) / all.len() as f64;
    let from_mean = |values: &[f64]| {
        let own = sum(values) / values.len() as f64;
        values.len() as f64 * (own - mean) * (own - mean)
    };
    let (mut by_samples, mut by_cols, mut cells, mut within) = (0., 0., 0., 0.);
    for (i, sample) in samples.iter().enumerate() {
        page.stage(i, samples.len())?;
        let mut groups: Vec<Vec<f64>> = (0..cols).map(|col| cell(sample, col)).collect();
        for values in &groups {
            cells += from_mean(values);
            within += squares(values, sum(values) / values.len() as f64);
        }
        groups.push(sample.concat());
        by_samples += from_mean(&groups[cols]);
        block(page, 3 + 6 * i as u32, grid.left[i * per].clone(), &groups);
    }
    let at = 3 + 6 * samples.len() as u32;
    let columns: Vec<Vec<f64>> = (0..cols).map(|col| grid.column(col)).collect();
    by_cols += columns.iter().map(|values| from_mean(values)).sum::<f64>();
    block(page, at, Some("Total".into()), &columns);
    let (s, c) = (samples.len() as f64, cols as f64);
    let terms = [
        ("Sample", by_samples, s - 1.),
        ("Columns", by_cols, c - 1.),
        (
            "Interaction",
            cells - by_samples - by_cols,
            (s - 1.) * (c - 1.),
        ),
        ("Within", within, s * c * (per as f64 - 1.)),
    ];
    analysis(page, at + 7, &terms, alpha);
    Ok(())
}
