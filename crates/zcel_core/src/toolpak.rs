//! The tools of Excel's Analysis ToolPak: what each asks, and the table of
//! results it writes. A tool reads its input from the book and gives a
//! [`Report`]: the cells, their looks and the charts, for whoever called it
//! to put where the user said. The layouts, labels and numbers are
//! Excel's, measured by `tools/oracle/windows/toolpak.ps1` into
//! `toolpak/toolpak-cases.txt`, which the tests replay; where Excel's
//! answer is wrong or it does nothing without a word,
//! `docs/limitations.md` says what zcel does instead.
//!
//! The statistics are the worksheet functions' own, through
//! [`call_function`], so a result agrees with the formula a user would
//! write to check it.

use std::cell::{Cell, RefCell};

mod anova;
mod compare;
mod random;
mod regression;
mod series;
mod summary;
#[cfg(test)]
mod tests;

pub use random::{Distribution, Random};
pub use regression::Regression;
pub use series::SamplingMethod;
pub use summary::{Describe, Histogram};

use crate::book::text_input;
use crate::chart::{AxisOptions, Chart, ChartForm, Datum, LegendPos, Plot, Series, Source};
use crate::formula::{CellSource, Given, call_function, quote_sheet_name};
use crate::style::{Border, BorderStyle, HAlign};
use crate::{
    Book, CellError, CellRange, CellRef, CellValue, NumberFormat, SheetEdit, SheetId, StylePatch,
};

/// Cells a tool reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Input {
    pub sheet: SheetId,
    pub range: CellRange,
}

/// Which way the variables of an input lie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GroupedBy {
    #[default]
    Columns,
    Rows,
}

impl GroupedBy {
    /// How a variable without a label is called, before its number.
    fn word(self) -> &'static str {
        match self {
            Self::Columns => "Column",
            Self::Rows => "Row",
        }
    }
}

/// The three t-tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TTest {
    Paired,
    EqualVariances,
    UnequalVariances,
}

/// The two samples of a test, and what it is asked about them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Samples {
    pub first: Input,
    pub second: Input,
    pub labels: bool,
    pub alpha: f64,
}

/// A tool, with what its dialog asks.
#[derive(Debug, Clone, PartialEq)]
pub enum Tool {
    AnovaSingle {
        input: Input,
        by: GroupedBy,
        labels: bool,
        alpha: f64,
    },
    AnovaReplicated {
        input: Input,
        rows_per_sample: u32,
        alpha: f64,
    },
    AnovaPlain {
        input: Input,
        labels: bool,
        alpha: f64,
    },
    Correlation {
        input: Input,
        by: GroupedBy,
        labels: bool,
    },
    Covariance {
        input: Input,
        by: GroupedBy,
        labels: bool,
    },
    Describe(Describe),
    Smoothing {
        input: Input,
        labels: bool,
        damping: f64,
        chart: bool,
        errors: bool,
    },
    FTest(Samples),
    Fourier {
        input: Input,
        labels: bool,
        inverse: bool,
    },
    Histogram(Histogram),
    MovingAverage {
        input: Input,
        labels: bool,
        interval: f64,
        chart: bool,
        errors: bool,
    },
    Random(Random),
    Rank {
        input: Input,
        by: GroupedBy,
        labels: bool,
    },
    Regression(Regression),
    Sampling {
        input: Input,
        labels: bool,
        method: SamplingMethod,
    },
    TTest {
        kind: TTest,
        samples: Samples,
        difference: f64,
    },
    ZTest {
        samples: Samples,
        difference: f64,
        variances: (f64, f64),
    },
}

/// What a tool puts in a cell.
#[derive(Debug, Clone, PartialEq)]
pub enum Written {
    Text(String),
    Number(f64),
    Error(CellError),
    /// A formula, with its `=`.
    Formula(String),
}

impl From<f64> for Written {
    fn from(n: f64) -> Self {
        match n.is_finite() {
            true => Self::Number(n),
            false => Self::Error(CellError::Num),
        }
    }
}

impl From<usize> for Written {
    fn from(n: usize) -> Self {
        Self::Number(n as f64)
    }
}

impl From<&str> for Written {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for Written {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<Stat> for Written {
    fn from(stat: Stat) -> Self {
        match stat {
            Ok(n) => n.into(),
            Err(e) => Self::Error(e),
        }
    }
}

/// A chart of a report. It goes over the cell `at`, a little to the right
/// of its left edge, six columns wide and ten rows tall.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedChart {
    pub at: CellRef,
    pub chart: Chart,
}

/// What a tool writes, and where.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub cells: Vec<(CellRef, Written)>,
    pub looks: Vec<(CellRange, StylePatch)>,
    /// Cells shown as percentages with two decimals.
    pub percents: Vec<CellRange>,
    /// Cells that take the number format of the input's cell they show.
    pub formats: Vec<(CellRef, NumberFormat)>,
    pub charts: Vec<PlacedChart>,
    /// The block the results take: what is in it goes, if the user agrees.
    pub block: CellRange,
}

impl Report {
    /// Whether anything is written in the block the results take on
    /// `sheet`: what Excel asks about first. Formats alone are not.
    pub fn overwrites(&self, book: &Book, sheet: SheetId) -> bool {
        self.occupied(book, sheet).next().is_some()
    }

    fn occupied<'a>(
        &self,
        book: &'a Book,
        sheet: SheetId,
    ) -> impl Iterator<Item = CellRef> + use<'a> {
        let part = book
            .used_range(sheet)
            .and_then(|used| used.intersection(&self.block));
        let rows = part.map(|p| p.start.row..=p.end.row).into_iter().flatten();
        let cols = part.map(|p| p.start.col..=p.end.col);
        rows.flat_map(move |row| {
            let cols = cols.clone().into_iter().flatten();
            cols.map(move |col| CellRef::new(row, col))
        })
        .filter(move |at| book.get(sheet, *at).is_some())
    }

    /// The edits that write the results on `sheet` of `book`: the block is
    /// cleared, of its looks too, and the results put in it.
    pub fn edits(&self, book: &Book, sheet: SheetId) -> Vec<SheetEdit> {
        let mut edits = Vec::new();
        if book
            .merges(sheet)
            .iter()
            .any(|m| m.intersection(&self.block).is_some())
        {
            edits.push(SheetEdit::Unmerge(self.block));
        }
        let gone: Vec<_> = (self.occupied(book, sheet))
            .map(|at| (at, String::new()))
            .collect();
        if !gone.is_empty() {
            edits.push(SheetEdit::Inputs(gone));
        }
        edits.push(SheetEdit::Style(self.block, StylePatch::clear()));
        edits.push(SheetEdit::Format(self.block, NumberFormat::general()));
        for (range, patch) in &self.looks {
            edits.push(SheetEdit::Style(*range, *patch));
        }
        for range in &self.percents {
            edits.push(SheetEdit::Format(*range, NumberFormat::new("0.00%")));
        }
        for (at, format) in &self.formats {
            edits.push(SheetEdit::Format(CellRange::single(*at), format.clone()));
        }
        let (mut inputs, mut numbers) = (Vec::new(), Vec::new());
        for (at, what) in &self.cells {
            match what {
                Written::Number(n) => numbers.push((*at, *n)),
                Written::Text(text) => inputs.push((*at, text_input(text))),
                Written::Error(e) => inputs.push((*at, e.to_string())),
                Written::Formula(formula) => inputs.push((*at, formula.clone())),
            }
        }
        if !numbers.is_empty() {
            edits.push(SheetEdit::Numbers(numbers));
        }
        if !inputs.is_empty() {
            edits.push(SheetEdit::Inputs(inputs));
        }
        edits
    }
}

/// Where results are to go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place<'a> {
    /// From this cell of the sheet of this name on. The sheet is named,
    /// not given, for it may be one that is made once the tool is known to
    /// run.
    Sheet(&'a str, CellRef),
    /// At the top of a new workbook, whose first sheet has this name. What
    /// would read the input's cells holds their values instead.
    Book(&'a str),
}

/// Why a tool cannot run, in Excel's words where it has some.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolError(pub String);

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ToolError {}

fn refuse<T>(why: &str) -> Result<T, ToolError> {
    Err(ToolError(why.to_owned()))
}

const NOT_NUMBERS: &str = "Input range contains non-numeric data.";
const NOT_ONE_LINE: &str = "Input range must be a single row or column.";
const OFF_THE_SHEET: &str = "Estimated output table will extend beyond the bounds of the \
     worksheet. Please choose a different reference.";

/// The most cells a tool writes, four whole columns: as many as an array
/// has. The results are held in memory several times over, as they are
/// written and to be undone.
const MOST_WRITTEN: u64 = 1 << 22;
const TOO_LARGE: &str = "The results would take more than 4,194,304 cells, the most a tool can \
     write. Please ask for fewer.";

/// The most cells a tool reads of one input, sixteen whole columns; the
/// blank ones after a line's last number are not counted.
const MOST_READ: usize = 1 << 24;
const TOO_MUCH: &str = "The input range has more than 16,777,216 values, the most a tool can \
     read. Please choose a smaller one.";

/// How many steps of a long loop go by between two looks at whether to go
/// on.
const LOOKED_EVERY: u32 = 4096;

impl Tool {
    /// The tool's name, as the Data Analysis list and its messages have it.
    pub fn name(&self) -> &'static str {
        match self {
            Self::AnovaSingle { .. } => "Anova: Single Factor",
            Self::AnovaReplicated { .. } => "Anova: Two-Factor With Replication",
            Self::AnovaPlain { .. } => "Anova: Two-Factor Without Replication",
            Self::Correlation { .. } => "Correlation",
            Self::Covariance { .. } => "Covariance",
            Self::Describe(_) => "Descriptive Statistics",
            Self::Smoothing { .. } => "Exponential Smoothing",
            Self::FTest(_) => "F-Test Two-Sample for Variances",
            Self::Fourier { .. } => "Fourier Analysis",
            Self::Histogram(_) => "Histogram",
            Self::MovingAverage { .. } => "Moving Average",
            Self::Random(_) => "Random Number Generation",
            Self::Rank { .. } => "Rank and Percentile",
            Self::Regression(_) => "Regression",
            Self::Sampling { .. } => "Sampling",
            Self::TTest { kind, .. } => match kind {
                TTest::Paired => "t-Test: Paired Two Sample for Means",
                TTest::EqualVariances => "t-Test: Two-Sample Assuming Equal Variances",
                TTest::UnequalVariances => "t-Test: Two-Sample Assuming Unequal Variances",
            },
            Self::ZTest { .. } => "z-Test: Two Sample for Means",
        }
    }

    /// Runs the tool on `book`, for its results to be written at `place`.
    pub fn run(&self, book: &Book, place: Place) -> Result<Report, ToolError> {
        let report = self.run_watched(book, place, &mut |_| true)?;
        Ok(report.expect("nothing stopped it"))
    }

    /// The same, calling `watch` every so often with the share of the work
    /// that is done, 0 to 1. The run ends, with no report, when it says
    /// `false`.
    pub fn run_watched(
        &self,
        book: &Book,
        place: Place,
        watch: &mut dyn FnMut(f64) -> bool,
    ) -> Result<Option<Report>, ToolError> {
        let mut page = Page::new(book, place, watch);
        let ran = self.write(&mut page);
        if page.stopped.get() {
            return Ok(None);
        }
        ran?;
        page.finish().map(Some)
    }

    fn write(&self, page: &mut Page) -> Result<(), ToolError> {
        match self {
            Self::AnovaSingle {
                input,
                by,
                labels,
                alpha,
            } => anova::single(page, *input, *by, *labels, *alpha)?,
            Self::AnovaReplicated {
                input,
                rows_per_sample,
                alpha,
            } => anova::replicated(page, *input, *rows_per_sample, *alpha)?,
            Self::AnovaPlain {
                input,
                labels,
                alpha,
            } => anova::plain(page, *input, *labels, *alpha)?,
            Self::Correlation { input, by, labels } => {
                compare::matrix(page, *input, *by, *labels, false)?;
            }
            Self::Covariance { input, by, labels } => {
                compare::matrix(page, *input, *by, *labels, true)?;
            }
            Self::Describe(asked) => summary::describe(page, asked)?,
            Self::Smoothing {
                input,
                labels,
                damping,
                chart,
                errors,
            } => series::smoothing(page, *input, *labels, *damping, *chart, *errors)?,
            Self::FTest(samples) => compare::f_test(page, samples)?,
            Self::Fourier {
                input,
                labels,
                inverse,
            } => series::fourier(page, *input, *labels, *inverse)?,
            Self::Histogram(asked) => summary::histogram(page, asked)?,
            Self::MovingAverage {
                input,
                labels,
                interval,
                chart,
                errors,
            } => series::moving_average(page, *input, *labels, *interval, *chart, *errors)?,
            Self::Random(asked) => random::generate(page, asked)?,
            Self::Rank { input, by, labels } => summary::rank(page, *input, *by, *labels)?,
            Self::Regression(asked) => regression::run(page, asked)?,
            Self::Sampling {
                input,
                labels,
                method,
            } => series::sampling(page, *input, *labels, *method)?,
            Self::TTest {
                kind,
                samples,
                difference,
            } => compare::t_test(page, *kind, samples, *difference)?,
            Self::ZTest {
                samples,
                difference,
                variances,
            } => compare::z_test(page, samples, *difference, *variances)?,
        }
        Ok(())
    }
}

/// A statistic, or the error its cell shows.
type Stat = Result<f64, CellError>;

/// What a worksheet function gives, as a number.
fn stat(name: &str, args: &[Given]) -> Stat {
    match call_function(name, args)?
        .first()
        .and_then(|row| row.first())
    {
        Some(CellValue::Number(n)) => Ok(*n),
        Some(CellValue::Error(e)) => Err(*e),
        _ => Err(CellError::Value),
    }
}

/// A worksheet function of one list of numbers.
fn of(name: &str, values: &[f64]) -> Stat {
    stat(name, &[Given::Columns(&[values.to_vec()])])
}

/// A worksheet function of numbers.
fn with(name: &str, args: &[f64]) -> Stat {
    let args: Vec<Given> = args.iter().map(|n| Given::Number(*n)).collect();
    stat(name, &args)
}

/// `a` over `b`, or `#NUM!`: what the tools show for a mean square with no
/// degrees of freedom and all that hangs on it.
fn ratio(a: f64, b: f64) -> Stat {
    match b == 0. {
        true => Err(CellError::Num),
        false => Ok(a / b),
    }
}

/// One variable of an input: its label, if it has one, and its values with
/// `None` for the blank cells.
struct Variable {
    label: Option<Written>,
    /// As far as the last number.
    values: Vec<Option<f64>>,
    /// How many cells there are, the blank ones after those values too.
    count: usize,
    /// The cells of the values, without the label's.
    range: CellRange,
}

impl Variable {
    fn numbers(&self) -> Vec<f64> {
        self.values.iter().flatten().copied().collect()
    }

    /// The values, if no cell is blank.
    fn full(&self) -> Option<Vec<f64>> {
        match self.values.len() == self.count {
            true => self.values.iter().copied().collect(),
            false => None,
        }
    }

    /// The label, or the name a variable without labels is given; a blank
    /// cell among the labels is no label.
    fn name(&self, labels: bool, default: impl FnOnce() -> String) -> Option<Written> {
        match labels {
            true => self.label.clone(),
            false => Some(Written::Text(default())),
        }
    }
}

/// The report as it is written: cells are given by row and column from
/// where the results start.
struct Page<'a> {
    book: &'a Book,
    to: &'a str,
    at: CellRef,
    /// The results go to another workbook than the input's.
    apart: bool,
    cells: Vec<(u32, u32, Written)>,
    looks: Vec<(u32, u32, u32, StylePatch)>,
    percents: Vec<(u32, u32)>,
    formats: Vec<(u32, u32, NumberFormat)>,
    charts: Vec<(u32, u32, Chart)>,
    rows: u32,
    cols: u32,
    /// Told how far the tool is, and says whether it is to go on.
    watch: RefCell<&'a mut dyn FnMut(f64) -> bool>,
    /// The steps since it was last asked.
    steps: Cell<u32>,
    stopped: Cell<bool>,
}

impl<'a> Page<'a> {
    fn new(book: &'a Book, place: Place<'a>, watch: &'a mut dyn FnMut(f64) -> bool) -> Self {
        let (to, at, apart) = match place {
            Place::Sheet(to, at) => (to, at, false),
            Place::Book(to) => (to, CellRef::new(0, 0), true),
        };
        Self {
            book,
            to,
            at,
            apart,
            cells: Vec::new(),
            looks: Vec::new(),
            percents: Vec::new(),
            formats: Vec::new(),
            charts: Vec::new(),
            rows: 1,
            cols: 1,
            watch: RefCell::new(watch),
            steps: Cell::new(0),
            stopped: Cell::new(false),
        }
    }

    /// Step `done` of the `of` of a long loop: an error, for the tool to
    /// end with, when it is to stop.
    fn step(&self, done: usize, of: usize) -> Result<(), ToolError> {
        let steps = self.steps.get() + 1;
        self.steps.set(steps % LOOKED_EVERY);
        match steps < LOOKED_EVERY {
            true => Ok(()),
            false => self.stage(done, of),
        }
    }

    /// The same for a step that takes long by itself.
    fn stage(&self, done: usize, of: usize) -> Result<(), ToolError> {
        let share = done as f64 / of.max(1) as f64;
        match (self.watch.borrow_mut())(share.min(1.)) {
            true => Ok(()),
            false => {
                self.stopped.set(true);
                refuse("")
            }
        }
    }

    /// Refuses results of so many rows and columns that they do not fit
    /// the sheet or are too many, before any is worked out.
    fn room(&self, rows: u64, cols: u64) -> Result<(), ToolError> {
        if u64::from(self.at.row) + rows > u64::from(crate::MAX_ROWS)
            || u64::from(self.at.col) + cols > u64::from(crate::MAX_COLS)
        {
            return refuse(OFF_THE_SHEET);
        }
        match rows * cols > MOST_WRITTEN {
            true => refuse(TOO_LARGE),
            false => Ok(()),
        }
    }

    fn cover(&mut self, row: u32, col: u32) {
        self.rows = self.rows.max(row + 1);
        self.cols = self.cols.max(col + 1);
    }

    fn put(&mut self, row: u32, col: u32, what: impl Into<Written>) {
        self.cover(row, col);
        self.cells.push((row, col, what.into()));
    }

    fn put_some(&mut self, row: u32, col: u32, what: Option<Written>) {
        if let Some(what) = what {
            self.put(row, col, what);
        }
    }

    fn put_row(&mut self, row: u32, col: u32, texts: &[&str]) {
        for (i, text) in texts.iter().enumerate() {
            if !text.is_empty() {
                self.put(row, col + i as u32, *text);
            }
        }
    }

    fn percent(&mut self, row: u32, col: u32) {
        self.cover(row, col);
        self.percents.push((row, col));
    }

    /// Shows a cell of the report in the number format of a cell of the
    /// input, if that has one.
    fn format_of(&mut self, row: u32, col: u32, input: Input, from: CellRef) {
        if let Some(format) = self.book.format_at(input.sheet, from) {
            self.cover(row, col);
            self.formats.push((row, col, format.clone()));
        }
    }

    fn look(&mut self, row: u32, col: u32, count: u32, patch: StylePatch) {
        self.cover(row, col + count - 1);
        self.looks.push((row, col, count, patch));
    }

    /// The headings of a table: italic, between a medium and a thin line.
    fn head(&mut self, row: u32, col: u32, count: u32) {
        self.heading(row, col, count, HAlign::Center);
    }

    /// The same for a title over two columns.
    fn title(&mut self, row: u32, col: u32) {
        self.heading(row, col, 2, HAlign::CenterAcross);
    }

    fn heading(&mut self, row: u32, col: u32, count: u32, align: HAlign) {
        let patch = StylePatch {
            italic: Some(true),
            h_align: Some(align),
            top: Some(Some(line(BorderStyle::Medium))),
            bottom: Some(Some(line(BorderStyle::Thin))),
            ..StylePatch::default()
        };
        self.look(row, col, count, patch);
    }

    /// The medium line under a table's last row.
    fn foot(&mut self, row: u32, col: u32, count: u32) {
        let patch = StylePatch {
            bottom: Some(Some(line(BorderStyle::Medium))),
            ..StylePatch::default()
        };
        self.look(row, col, count, patch);
    }

    /// A cell of the report, on its sheet.
    fn cell(&self, row: u32, col: u32) -> CellRef {
        CellRef::new(self.at.row + row, self.at.col + col)
    }

    /// A column of the report's cells, for a chart to read.
    fn column(&self, col: u32, first: u32, last: u32) -> Source {
        let range = CellRange::new(self.cell(first, col), self.cell(last, col));
        Source::reading(absolute(self.to, range))
    }

    /// A variable of the input, for a chart to read, or its values where
    /// the chart cannot read them.
    fn source(&self, input: Input, variable: &Variable) -> Source {
        match self.apart {
            false => Source::reading(self.absolute(input, variable.range)),
            true => Source {
                cached: (variable.values.iter().copied())
                    .chain(std::iter::repeat(None))
                    .take(variable.count)
                    .map(|v| v.map(Datum::Number))
                    .collect(),
                ..Source::default()
            },
        }
    }

    /// Cells of the input as an absolute formula names them.
    fn absolute(&self, input: Input, range: CellRange) -> String {
        absolute(self.book.sheet_name(input.sheet), range)
    }

    /// The same as a formula beside them would: by position, and with the
    /// sheet only if the results are on another.
    fn relative(&self, input: Input, from: CellRef, to: CellRef) -> String {
        let name = self.book.sheet_name(input.sheet);
        let cells = span(from, to);
        match name == self.to {
            true => cells,
            false => format!("{}!{cells}", quote_sheet_name(name)),
        }
    }

    /// Where the chart of a table goes: past an empty column to its right,
    /// or past two empty rows below a table wider than it is tall.
    fn beside(&mut self, chart: Chart) {
        let place = match self.cols > self.rows {
            true => (self.rows + 2, 0),
            false => (1, self.cols + 1),
        };
        self.charts.push((place.0, place.1, chart));
    }

    /// The cells of an input: whole columns and rows are read as far as
    /// anything is written.
    fn extent(&self, input: Input) -> CellRange {
        let used = self.book.used_range(input.sheet).map(|r| r.end);
        let clip = |end: u32, used: Option<u32>, start: u32, whole: bool| match whole {
            true => used.unwrap_or(start).max(start).min(end),
            false => end,
        };
        let (start, end) = (input.range.start, input.range.end);
        let end = CellRef::new(
            clip(
                end.row,
                used.map(|u| u.row),
                start.row,
                input.range.is_whole_columns(),
            ),
            clip(
                end.col,
                used.map(|u| u.col),
                start.col,
                input.range.is_whole_rows(),
            ),
        );
        CellRange::new(start, end)
    }

    /// How many variables an input has, and how many cells each.
    fn size(&self, input: Input, by: GroupedBy, labels: bool) -> (u64, u64) {
        let range = self.extent(input);
        let (lines, cells) = match by {
            GroupedBy::Columns => (range.cols(), range.rows()),
            GroupedBy::Rows => (range.rows(), range.cols()),
        };
        (lines.into(), u64::from(cells - u32::from(labels)))
    }

    /// The variables of an input, all of its cells numbers but the labels
    /// and the blank ones. Only the cells that hold something are gone
    /// through, however large the input is.
    fn variables(
        &self,
        input: Input,
        by: GroupedBy,
        labels: bool,
    ) -> Result<Vec<Variable>, ToolError> {
        let range = self.extent(input);
        let (start, end) = (range.start, range.end);
        let (lines, along) = match by {
            GroupedBy::Columns => (start.col..=end.col, (start.row, end.row)),
            GroupedBy::Rows => (start.row..=end.row, (start.col, end.col)),
        };
        let cell = |line: u32, i: u32| match by {
            GroupedBy::Columns => CellRef::new(i, line),
            GroupedBy::Rows => CellRef::new(line, i),
        };
        let first = along.0 + u32::from(labels);
        let mut values: Vec<Vec<Option<f64>>> = vec![Vec::new(); lines.clone().count()];
        let (mut held, mut went) = (0, Ok(()));
        self.book
            .for_each_cell(input.sheet, range, &mut |at, value| {
                let (line, i) = match by {
                    GroupedBy::Columns => (at.col - start.col, at.row),
                    GroupedBy::Rows => (at.row - start.row, at.col),
                };
                if went.is_err() || i < first {
                    return;
                }
                let (values, i) = (&mut values[line as usize], (i - first) as usize);
                let CellValue::Number(n) = value else {
                    went = refuse(NOT_NUMBERS);
                    return;
                };
                went = self.step(0, 1);
                if i >= values.len() {
                    held += i + 1 - values.len();
                    if held > MOST_READ {
                        went = refuse(TOO_MUCH);
                        return;
                    }
                    values.resize(i + 1, None);
                }
                values[i] = Some(*n);
            });
        went?;
        (lines.zip(values))
            .map(|(line, values)| {
                self.step(0, 1)?;
                let label = match labels {
                    false => None,
                    true => match self.book.get(input.sheet, cell(line, along.0)) {
                        None => None,
                        Some(CellValue::Number(n)) => Some(Written::Number(*n)),
                        Some(value) => Some(Written::Text(value.to_string())),
                    },
                };
                Ok(Variable {
                    label,
                    values,
                    count: (along.1 + 1 - first) as usize,
                    range: CellRange::new(cell(line, first.min(along.1)), cell(line, along.1)),
                })
            })
            .collect()
    }

    /// The one variable of an input that must be a row or a column.
    fn one_line(&self, input: Input, labels: bool) -> Result<Variable, ToolError> {
        let by = lies(input.range).ok_or_else(|| ToolError(NOT_ONE_LINE.to_owned()))?;
        Ok(self.variables(input, by, labels)?.remove(0))
    }

    fn finish(self) -> Result<Report, ToolError> {
        let at = self.at;
        if at.row.saturating_add(self.rows) > crate::MAX_ROWS
            || at.col.saturating_add(self.cols) > crate::MAX_COLS
        {
            return refuse(OFF_THE_SHEET);
        }
        let cell = |row: u32, col: u32| CellRef::new(at.row + row, at.col + col);
        Ok(Report {
            cells: (self.cells.into_iter())
                .map(|(row, col, what)| (cell(row, col), what))
                .collect(),
            looks: (self.looks.into_iter())
                .map(|(row, col, count, patch)| {
                    let range = CellRange::new(cell(row, col), cell(row, col + count - 1));
                    (range, patch)
                })
                .collect(),
            formats: (self.formats.into_iter())
                .map(|(row, col, format)| (cell(row, col), format))
                .collect(),
            percents: (self.percents.into_iter())
                .map(|(row, col)| CellRange::single(cell(row, col)))
                .collect(),
            charts: (self.charts.into_iter())
                .map(|(row, col, chart)| PlacedChart {
                    at: cell(row, col),
                    chart,
                })
                .collect(),
            block: CellRange::new(at, cell(self.rows - 1, self.cols - 1)),
        })
    }
}

fn line(style: BorderStyle) -> Border {
    Border {
        style,
        ..Border::thin()
    }
}

/// Which way a single row or column lies; one cell is a column.
fn lies(range: CellRange) -> Option<GroupedBy> {
    if range.start.col == range.end.col {
        Some(GroupedBy::Columns)
    } else if range.start.row == range.end.row {
        Some(GroupedBy::Rows)
    } else {
        None
    }
}

/// `A1:A8`, or `A1` of one cell.
fn span(from: CellRef, to: CellRef) -> String {
    match from == to {
        true => from.to_string(),
        false => format!("{from}:{to}"),
    }
}

/// `Sheet1!$A$1:$A$8`.
pub fn absolute(sheet: &str, range: CellRange) -> String {
    let cell = |at: CellRef| format!("${}${}", crate::column_name(at.col), at.row + 1);
    let sheet = quote_sheet_name(sheet);
    match range.start == range.end {
        true => format!("{sheet}!{}", cell(range.start)),
        false => format!("{sheet}!{}:{}", cell(range.start), cell(range.end)),
    }
}

/// A label as text, for the names in a chart.
fn shown(label: Option<&Written>) -> String {
    match label {
        Some(Written::Text(text)) => text.clone(),
        Some(Written::Number(n)) => crate::value::format_general(*n),
        _ => String::new(),
    }
}

/// A series of a report's chart.
fn chart_series(
    index: u32,
    name: Option<&str>,
    categories: Option<Source>,
    values: Source,
) -> Series {
    Series {
        index,
        name: name.map(Source::text),
        categories,
        values: Some(values),
        ..Series::default()
    }
}

/// A chart as the tools draw them: titles on it and on both its axes, and
/// no gridlines.
fn chart(book: &Book, title: &str, axes: (&str, &str), legend: bool, plots: Vec<Plot>) -> Chart {
    let axis = |title: &str| AxisOptions {
        title: Some(Source::text(title)),
        gridlines: false,
        ..AxisOptions::default()
    };
    Chart {
        title: Some(Source::text(title)),
        legend: legend.then_some(LegendPos::Right),
        category_axis: axis(axes.0),
        value_axis: axis(axes.1),
        accents: book.chart_accents(),
        grounds: book.chart_grounds(),
        plots,
        ..Chart::default()
    }
}

/// The plot that draws `series` in a form.
fn plot(form: ChartForm, secondary: bool, series: Vec<Series>) -> Plot {
    let mut plot = form.plots(series).remove(0);
    plot.secondary = secondary;
    plot
}
