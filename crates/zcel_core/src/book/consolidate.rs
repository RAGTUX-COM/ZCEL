//! Consolidate (Excel's Data > Consolidate): several ranges worked into
//! one, cell on cell by position, or by the labels of their top rows and
//! left columns.
//!
//! What Excel does was read from `Range.Consolidate` over the cases of
//! `tests/fixtures/consolidate.txt` (`tools/oracle/windows/data-tools.ps1`
//! with `consolidate-cases.txt`), which the tests here run again:
//!
//! - The sources are taken in the order of their sheets' names and then
//!   their places, not as listed. The first one's labels come first; a
//!   label another adds goes before the next label of its own that is
//!   there already, or at the end.
//! - Labels are alike when their values are, letter case aside. One with
//!   wildcards also gathers the rows it matches. An error is like no other
//!   label: it is written each time it is met, and gathers nothing.
//! - Labels already in the range to consolidate to, when more than a cell
//!   is given, are kept, and as many are added after them as it has room for. A
//!   single row or column of cells bounds the results one way only.
//! - A result has the number format of the first cell that went into it.
//!   Cells that nothing goes into are emptied, but for the corner between
//!   the labels.
//! - With links, the cells each result comes from are put in rows above
//!   it as references, grouped and hidden, and the result is a formula
//!   over them. With labels at the left a column goes in for the name of
//!   the workbook each source is in.
//!
//! The functions here plan the change as [`SheetEdit`]s for
//! [`Book::apply_batch`].

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::ops::RangeInclusive;

use super::data_table_calc::value_as_input;
use super::filter::wildcard_match;
use super::{Book, SheetEdit, SubtotalFunction};
use crate::{
    Axis, CellError, CellRange, CellRef, CellStyle, CellValue, LineEdit, MAX_COLS, MAX_ROWS,
    NumberFormat, SheetId, StylePatch, column_name, formula,
};

/// The choices of the Consolidate dialog, which a sheet remembers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Consolidation {
    pub function: SubtotalFunction,
    /// Use labels in the top row.
    pub top: bool,
    /// Use labels in the left column.
    pub left: bool,
    /// Create links to source data.
    pub links: bool,
    /// The references as they are listed: `Sheet1!$A$1:$B$5`, or a name.
    pub sources: Vec<String>,
}

impl Default for Consolidation {
    fn default() -> Self {
        Self {
            function: SubtotalFunction::Sum,
            top: false,
            left: false,
            links: false,
            sources: Vec::new(),
        }
    }
}

/// Why ranges cannot be consolidated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsolidateError {
    /// A source is where the results go.
    Overlap,
    /// Links to the sheet the results are on.
    OwnSheet,
    /// The sources have nothing to work out.
    Nothing,
    /// The results would run off the sheet.
    NoRoom,
    /// The results would write over a data table's.
    DataTable,
}

impl fmt::Display for ConsolidateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Overlap => "Source reference overlaps destination area.",
            Self::OwnSheet => "Cannot create links to consolidation sheet.",
            Self::Nothing => "No data was consolidated.",
            Self::NoRoom => "There is no room for the results on the sheet.",
            Self::DataTable => "Can't change part of a data table.",
        })
    }
}

impl std::error::Error for ConsolidateError {}

/// A label as others are compared with it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Number(u64),
    Text(String),
    Bool(bool),
    Error(CellError),
}

impl Key {
    fn of(value: &CellValue) -> Self {
        match value {
            CellValue::Number(n) => Self::Number((n + 0.).to_bits()),
            CellValue::Text(t) => Self::Text(t.to_lowercase()),
            CellValue::Bool(b) => Self::Bool(*b),
            CellValue::Error(e) => Self::Error(*e),
            CellValue::Picture(p) => Self::Text(p.label().to_lowercase()),
        }
    }
}

/// The labels of the results along one axis.
#[derive(Debug, Default)]
struct Labels {
    /// In order; `None` is a place left empty in the range given.
    list: Vec<Option<CellValue>>,
    known: HashSet<Key>,
    /// Some were in the range given: others only go after them.
    kept: bool,
}

impl Labels {
    fn given(values: Vec<Option<CellValue>>) -> Self {
        let last = values.iter().rposition(Option::is_some);
        let list: Vec<_> = values.into_iter().take(last.map_or(0, |i| i + 1)).collect();
        let known = list.iter().flatten().map(Key::of).collect();
        let kept = !list.is_empty();
        Self { list, known, kept }
    }

    /// Adds the labels of a source that are new, up to `room` in all.
    fn add(&mut self, source: &[Option<CellValue>], room: usize) {
        let before = self.known.clone();
        let mut ahead: HashMap<Key, Vec<CellValue>> = HashMap::new();
        let mut waiting = Vec::new();
        let mut count = self.list.len();
        for label in source.iter().flatten() {
            let key = Key::of(label);
            // An error is a label of its own each time.
            let error = matches!(key, Key::Error(_));
            if before.contains(&key) && !error {
                if self.kept {
                    continue;
                }
                ahead.entry(key).or_default().append(&mut waiting);
            } else if count < room && (self.known.insert(key) || error) {
                waiting.push(label.clone());
                count += 1;
            }
        }
        let mut list = Vec::with_capacity(count);
        for label in std::mem::take(&mut self.list) {
            let first = label.as_ref().and_then(|l| ahead.remove(&Key::of(l)));
            list.extend(first.into_iter().flatten().map(Some));
            list.push(label);
        }
        list.extend(waiting.into_iter().map(Some));
        self.list = list;
    }

    /// Which results each line of a source with these labels goes into.
    fn places(&self, source: &[Option<CellValue>]) -> Vec<Vec<usize>> {
        let mut exact: HashMap<Key, Vec<usize>> = HashMap::new();
        let mut patterns = Vec::new();
        for (i, label) in self.list.iter().enumerate() {
            match label {
                None | Some(CellValue::Error(_)) => {}
                Some(CellValue::Text(t)) if t.contains(['*', '?', '~']) => {
                    patterns.push((i, t.to_lowercase()));
                }
                Some(label) => exact.entry(Key::of(label)).or_default().push(i),
            }
        }
        source
            .iter()
            .map(|label| {
                let Some(label) = label else {
                    return Vec::new();
                };
                let key = Key::of(label);
                let mut places = exact.get(&key).cloned().unwrap_or_default();
                if let Key::Text(text) = &key {
                    let hit = |(_, p): &&(usize, String)| p == text || wildcard_match(p, text);
                    places.extend(patterns.iter().filter(hit).map(|(i, _)| *i));
                }
                places
            })
            .collect()
    }
}

/// Where the results go and how much of it they may take.
#[derive(Debug, Clone, Copy)]
struct Target {
    to: CellRange,
    /// Rows and columns of labels before the results.
    head: (u32, u32),
    /// The most rows and columns of results.
    room: (u32, u32),
}

impl Target {
    fn new(to: CellRange, options: &Consolidation) -> Self {
        let head = (u32::from(options.top), u32::from(options.left));
        let room = |given: u32, start: u32, size: u32, head: u32| {
            let all = if given > 1 { given } else { size - start };
            all.saturating_sub(head)
        };
        Self {
            to,
            head,
            room: (
                room(to.rows(), to.start.row, MAX_ROWS, head.0),
                room(to.cols(), to.start.col, MAX_COLS, head.1),
            ),
        }
    }
}

/// The cells that go into each result, by its row and column, in order.
type Gathered = HashMap<(usize, usize), Vec<Taken>>;

/// A cell that goes into a result, and which of the sources it is of.
#[derive(Debug, Clone, Copy)]
struct Taken {
    source: usize,
    sheet: SheetId,
    at: CellRef,
}

impl SubtotalFunction {
    /// The function of the formula over linked cells.
    const fn consolidating(self) -> &'static str {
        match self {
            Self::Sum => "SUM",
            Self::Count => "COUNTA",
            Self::Average => "AVERAGE",
            Self::Max => "MAX",
            Self::Min => "MIN",
            Self::Product => "PRODUCT",
            Self::CountNumbers => "COUNT",
            Self::StdDev => "STDEV",
            Self::StdDevP => "STDEVP",
            Self::Var => "VAR",
            Self::VarP => "VARP",
        }
    }

    /// Whether a cell goes into a result at all.
    fn takes(self, value: &CellValue) -> bool {
        self == Self::Count || matches!(value, CellValue::Number(_) | CellValue::Error(_))
    }

    /// The result over the cells that go into it.
    fn over(self, values: &[&CellValue]) -> CellValue {
        let numbers: Vec<f64> = values
            .iter()
            .filter_map(|v| match v {
                CellValue::Number(n) => Some(*n),
                _ => None,
            })
            .collect();
        match self {
            Self::Count => return CellValue::number(values.len() as f64),
            Self::CountNumbers => return CellValue::number(numbers.len() as f64),
            _ => {}
        }
        if let Some(error) = values.iter().find(|v| matches!(v, CellValue::Error(_))) {
            return (*error).clone();
        }
        let n = numbers.len() as f64;
        let sum: f64 = numbers.iter().sum();
        let variance = |less: f64| {
            let mean = sum / n;
            let squares: f64 = numbers.iter().map(|x| (x - mean).powi(2)).sum();
            (n > less).then_some(squares / (n - less))
        };
        let result = match self {
            Self::Sum => Some(sum),
            Self::Average => Some(sum / n),
            Self::Max => numbers.iter().copied().reduce(f64::max),
            Self::Min => numbers.iter().copied().reduce(f64::min),
            Self::Product => Some(numbers.iter().product()),
            Self::StdDev => variance(1.).map(f64::sqrt),
            Self::StdDevP => variance(0.).map(f64::sqrt),
            Self::Var => variance(1.),
            Self::VarP => variance(0.),
            Self::Count | Self::CountNumbers => None,
        };
        result
            .filter(|n| !n.is_nan())
            .map_or(CellValue::Error(CellError::Div0), CellValue::number)
    }
}

impl Book {
    /// What the Consolidate dialog was last confirmed with on `sheet`.
    pub fn consolidation(&self, sheet: SheetId) -> Option<&Consolidation> {
        self.grid(sheet)?.consolidation.as_deref()
    }

    /// Replaces what `sheet` remembers of Consolidate, returning what it
    /// did.
    pub fn set_consolidation(
        &mut self,
        sheet: SheetId,
        consolidation: Option<Consolidation>,
    ) -> Option<Consolidation> {
        let grid = self.grid_mut(sheet)?;
        std::mem::replace(&mut grid.consolidation, consolidation.map(Box::new)).map(|c| *c)
    }

    /// The references the sheets remember follow a sheet's new name.
    pub(super) fn rename_sheet_in_consolidations(&mut self, old: &str, new: &str) {
        for data in &mut self.sheets {
            for source in data
                .grid
                .consolidation
                .iter_mut()
                .flat_map(|c| &mut c.sources)
            {
                *source = formula::rename_sheet_references(source, old, Some(new));
            }
        }
    }

    /// The values of a line of cells.
    fn line_values(&self, sheet: SheetId, cells: CellRange) -> Vec<Option<CellValue>> {
        (cells.start.row..=cells.end.row)
            .flat_map(|row| (cells.start.col..=cells.end.col).map(move |c| CellRef::new(row, c)))
            .map(|at| self.get(sheet, at).cloned())
            .collect()
    }

    /// `sources` in the order Excel takes them, whole columns cut to their
    /// filled part.
    fn sources_in_order(&self, sources: &[(SheetId, CellRange)]) -> Vec<(SheetId, CellRange)> {
        let mut sources: Vec<_> = sources
            .iter()
            .map(|&(sheet, mut range)| {
                let used = self.used_range(sheet).map_or(range.start, |u| u.end);
                range.end.row = range.end.row.min(used.row.max(range.start.row));
                range.end.col = range.end.col.min(used.col.max(range.start.col));
                (sheet, range)
            })
            .collect();
        sources.sort_by_cached_key(|(sheet, range)| {
            let (a, b) = (range.start, range.end);
            let name = self.sheet_name(*sheet).to_lowercase();
            (name, a.row, a.col, b.row, b.col)
        });
        sources
    }

    /// Plans Consolidate of `sources` into `to` on `sheet`. `workbook` is
    /// what the book is called where results are linked.
    pub fn consolidate_edits(
        &self,
        sheet: SheetId,
        to: CellRange,
        sources: &[(SheetId, CellRange)],
        options: &Consolidation,
        workbook: &str,
    ) -> Result<Vec<SheetEdit>, ConsolidateError> {
        if options.links && sources.iter().any(|(s, _)| *s == sheet) {
            return Err(ConsolidateError::OwnSheet);
        }
        let sources = self.sources_in_order(sources);
        let target = Target::new(to, options);
        let (head_rows, head_cols) = target.head;

        // The labels of each source, and of the results.
        let data = |range: CellRange| -> Option<CellRange> {
            (range.rows() > head_rows && range.cols() > head_cols).then(|| {
                let start = CellRef::new(range.start.row + head_rows, range.start.col + head_cols);
                CellRange::new(start, range.end)
            })
        };
        let sources: Vec<(SheetId, CellRange, CellRange)> = sources
            .into_iter()
            .filter_map(|(s, range)| Some((s, range, data(range)?)))
            .collect();
        let side = |range: CellRange, data: CellRange| {
            CellRange::new(
                CellRef::new(data.start.row, range.start.col),
                CellRef::new(data.end.row, range.start.col),
            )
        };
        let top = |range: CellRange, data: CellRange| {
            CellRange::new(
                CellRef::new(range.start.row, data.start.col),
                CellRef::new(range.start.row, data.end.col),
            )
        };
        let (mut rows, mut cols) = (Labels::default(), Labels::default());
        // Labels in the range given, when it is more than a cell that way.
        if options.left && to.rows() > 1 {
            let first = CellRef::new(to.start.row + head_rows, to.start.col);
            let last = CellRef::new(to.end.row, to.start.col);
            rows = Labels::given(self.line_values(sheet, CellRange::new(first, last)));
        }
        if options.top && to.cols() > 1 {
            let first = CellRef::new(to.start.row, to.start.col + head_cols);
            let last = CellRef::new(to.start.row, to.end.col);
            cols = Labels::given(self.line_values(sheet, CellRange::new(first, last)));
        }
        let room = (target.room.0 as usize, target.room.1 as usize);
        let mut size = (0usize, 0usize);
        for (s, range, data) in &sources {
            if options.left {
                rows.add(&self.line_values(*s, side(*range, *data)), room.0);
            }
            if options.top {
                cols.add(&self.line_values(*s, top(*range, *data)), room.1);
            }
            size.0 = size.0.max(data.rows() as usize);
            size.1 = size.1.max(data.cols() as usize);
        }
        if options.left {
            size.0 = rows.list.len();
        }
        if options.top {
            size.1 = cols.list.len();
        }
        let size = (size.0.min(room.0), size.1.min(room.1));
        if size.0 == 0 || size.1 == 0 {
            return Err(ConsolidateError::Nothing);
        }

        // What goes into each result.
        let mut gathered = Gathered::new();
        for (source, (s, range, data)) in sources.iter().enumerate() {
            let by_place = |count: u32, most: usize| -> Vec<Vec<usize>> {
                (0..count as usize)
                    .map(|i| if i < most { vec![i] } else { vec![] })
                    .collect()
            };
            let row_places = if options.left {
                rows.places(&self.line_values(*s, side(*range, *data)))
            } else {
                by_place(data.rows(), size.0)
            };
            let col_places = if options.top {
                cols.places(&self.line_values(*s, top(*range, *data)))
            } else {
                by_place(data.cols(), size.1)
            };
            for (row, into_rows) in (data.start.row..).zip(&row_places) {
                for (col, into_cols) in (data.start.col..).zip(&col_places) {
                    let at = CellRef::new(row, col);
                    if into_rows.is_empty()
                        || into_cols.is_empty()
                        || !self.get(*s, at).is_some_and(|v| options.function.takes(v))
                    {
                        continue;
                    }
                    for r in into_rows {
                        for c in into_cols {
                            gathered.entry((*r, *c)).or_default().push(Taken {
                                source,
                                sheet: *s,
                                at,
                            });
                        }
                    }
                }
            }
        }

        // Labels alone are not written.
        if gathered.is_empty() {
            return Err(ConsolidateError::Nothing);
        }

        // The cells the results take, wherever the range given ends.
        let area = CellRange::new(
            to.start,
            CellRef::new(
                to.end.row.max(to.start.row + head_rows + size.0 as u32 - 1),
                to.end.col.max(to.start.col + head_cols + size.1 as u32 - 1),
            ),
        );
        if sources
            .iter()
            .any(|(s, range, _)| *s == sheet && range.intersection(&area).is_some())
        {
            return Err(ConsolidateError::Overlap);
        }
        let tables = self.data_tables(sheet);
        if tables.iter().any(|t| t.range.intersection(&area).is_some()) {
            return Err(ConsolidateError::DataTable);
        }
        let place = Placing {
            sheet,
            target,
            area,
            size,
            rows: &rows.list,
            cols: &cols.list,
            gathered: &gathered,
        };
        let mut edits = if options.links {
            self.linked_results(&place, options, workbook)?
        } else {
            self.results(&place, options.function)
        };
        edits.push(SheetEdit::Consolidation(Some(Box::new(options.clone()))));
        Ok(edits)
    }

    /// The number format of a cell, General when it has none.
    fn format_or_general(&self, sheet: SheetId, at: CellRef) -> NumberFormat {
        self.format_at(sheet, at)
            .cloned()
            .unwrap_or_else(NumberFormat::general)
    }

    /// The results as values.
    fn results(&self, p: &Placing<'_>, function: SubtotalFunction) -> Vec<SheetEdit> {
        let mut inputs = self.cleared(p, 0);
        for (at, label) in p.labels(0, |row| row) {
            // One in the range given stays as it is typed.
            if self.get(p.sheet, at) == Some(label) {
                inputs.remove(&at);
            } else {
                inputs.insert(at, value_as_input(label));
            }
        }
        let mut numbers = Vec::new();
        let mut formats = Vec::new();
        for (r, c) in p.places() {
            let Some(cells) = p.gathered.get(&(r, c)) else {
                continue;
            };
            let values: Vec<&CellValue> = cells
                .iter()
                .filter_map(|c| self.get(c.sheet, c.at))
                .collect();
            let at = p.at(r, c);
            match function.over(&values) {
                CellValue::Number(n) => {
                    inputs.remove(&at);
                    numbers.push((at, n));
                }
                other => drop(inputs.insert(at, value_as_input(&other))),
            }
            formats.push((at, self.format_or_general(cells[0].sheet, cells[0].at)));
        }
        let mut edits = self.formats_laid(p.sheet, formats);
        edits.push(SheetEdit::Inputs(in_order(inputs)));
        edits.push(SheetEdit::Numbers(numbers));
        edits
    }

    /// The results as formulas over the cells they come from.
    fn linked_results(
        &self,
        p: &Placing<'_>,
        options: &Consolidation,
        workbook: &str,
    ) -> Result<Vec<SheetEdit>, ConsolidateError> {
        let shift = u32::from(options.left);
        let start = p.target.to.start;
        // The rows of cells above each result: one for each row of a
        // source, or more where a label is twice in its top row.
        let lines: Vec<Vec<Vec<(usize, Taken)>>> = (0..p.size.0)
            .map(|r| {
                let mut cells: Vec<(usize, Taken)> = (0..p.size.1)
                    .filter_map(|c| Some((c, p.gathered.get(&(r, c))?)))
                    .flat_map(|(c, cells)| cells.iter().map(move |cell| (c, *cell)))
                    .collect();
                cells.sort_by_key(|(c, cell)| (cell.source, cell.at.row, *c, cell.at.col));
                let mut lines: Vec<Vec<(usize, Taken)>> = Vec::new();
                // Where the lines of the source's row at hand begin.
                let mut open = 0;
                for (c, cell) in cells {
                    let place = |(_, cell): &(usize, Taken)| (cell.source, cell.at.row);
                    if lines
                        .last()
                        .is_none_or(|l| place(&l[0]) != place(&(c, cell)))
                    {
                        open = lines.len();
                    }
                    let free = |l: &&mut Vec<(usize, Taken)>| l.iter().all(|(used, _)| *used != c);
                    match lines[open..].iter_mut().find(free) {
                        Some(line) => line.push((c, cell)),
                        None => lines.push(vec![(c, cell)]),
                    }
                }
                lines
            })
            .collect();
        let added: usize = lines.iter().map(Vec::len).sum();
        // Whole rows or columns given have room past the results.
        let last = p.at(p.size.0 - 1, 0).row;
        if u64::from(last) + added as u64 >= u64::from(MAX_ROWS)
            || p.results_end() + shift >= MAX_COLS
        {
            return Err(ConsolidateError::NoRoom);
        }

        let mut edits = Vec::new();
        if shift > 0 {
            let beside = LineEdit::insert(Axis::Cols, start.col + 1, 1);
            edits.push(SheetEdit::Lines(beside));
            // It looks as the column before it does.
            let line = (start.col, self.looks_end(p.sheet, Axis::Rows));
            self.line_looks(p.sheet, Axis::Cols, line, |rows, look| {
                let cells = |row| CellRef::new(row, start.col + 1);
                look.lay(
                    CellRange::new(cells(*rows.start()), cells(*rows.end())),
                    &mut edits,
                );
            });
        }
        let cleared = self.cleared(p, shift);
        if !cleared.is_empty() {
            edits.push(SheetEdit::Inputs(in_order(cleared)));
        }
        let first = start.row + p.target.head.0;
        let mut inputs = HashMap::new();
        let mut formats = Vec::new();
        let mut levels = Vec::new();
        let mut hidden = Vec::new();
        let mut looks = Vec::new();
        let looks_end = self.looks_end(p.sheet, Axis::Cols);
        // The row each result ends up on.
        let mut places = Vec::with_capacity(lines.len());
        let mut row = first;
        for (r, lines) in lines.iter().enumerate() {
            let result = row + lines.len() as u32;
            places.push(result);
            if lines.is_empty() {
                row = result + 1;
                continue;
            }
            edits.push(SheetEdit::Lines(LineEdit::insert(
                Axis::Rows,
                row,
                lines.len() as u32,
            )));
            // Between rows in a group, or beside one, they are one deeper.
            let base = first + r as u32;
            // They look as the row before them does, where the column put in
            // looks as the one before it.
            if base > 0 {
                self.line_looks(p.sheet, Axis::Rows, (base - 1, looks_end), |cols, look| {
                    let (from, to) = (*cols.start(), *cols.end());
                    let from = if from > start.col { from + shift } else { from };
                    let to = if to >= start.col { to + shift } else { to };
                    let cells = CellRange::new(
                        CellRef::new(row, from),
                        CellRef::new(result - 1, to.min(MAX_COLS - 1)),
                    );
                    look.lay(cells, &mut looks);
                });
            }
            let level = [base.saturating_sub(1), base]
                .map(|row| self.outline_level(p.sheet, Axis::Rows, row))
                .into_iter()
                .fold(1, |deep, level| deep.max(level + 1));
            levels.extend((row..result).map(|row| (row, level)));
            hidden.push(row..=result - 1);
            let col_at = |c: usize| start.col + p.target.head.1 + shift + c as u32;
            let mut last_source = None;
            for (row, cells) in (row..).zip(lines) {
                let source = cells[0].1.source;
                if shift > 0 && last_source != Some(source) {
                    let at = CellRef::new(row, start.col + 1);
                    inputs.insert(at, value_as_input(&CellValue::Text(workbook.into())));
                    last_source = Some(source);
                }
                for (c, cell) in cells {
                    let name = formula::quote_sheet_name(self.sheet_name(cell.sheet));
                    let (col, line) = (column_name(cell.at.col), cell.at.row + 1);
                    let at = CellRef::new(row, col_at(*c));
                    inputs.insert(at, format!("={name}!${col}${line}"));
                    let first = p.gathered[&(r, *c)][0];
                    formats.push((at, self.format_or_general(first.sheet, first.at)));
                }
            }
            for c in 0..p.size.1 {
                let Some(cells) = p.gathered.get(&(r, c)) else {
                    continue;
                };
                let at = CellRef::new(result, col_at(c));
                let name = column_name(at.col);
                let over = if lines.len() == 1 {
                    format!("{name}{}", row + 1)
                } else {
                    format!("{name}{}:{name}{}", row + 1, result)
                };
                let function = options.function.consolidating();
                inputs.insert(at, format!("={function}({over})"));
                formats.push((at, self.format_or_general(cells[0].sheet, cells[0].at)));
            }
            row = result + 1;
        }
        for (at, label) in p.labels(shift, |r| places[r as usize] - first) {
            inputs.insert(at, value_as_input(label));
        }
        edits.append(&mut looks);
        // The cells are where the lines put in left them, so every format
        // is laid.
        edits.extend(runs_of(formats).map(|(range, f)| SheetEdit::Format(range, f)));
        edits.push(SheetEdit::Inputs(in_order(inputs)));
        if !levels.is_empty() {
            edits.push(SheetEdit::Outline {
                axis: Axis::Rows,
                clear: None,
                levels,
                summary_before: None,
            });
        }
        edits.extend(
            hidden
                .into_iter()
                .map(|rows| SheetEdit::HideRows(rows, true)),
        );
        Ok(edits)
    }

    /// How far along `axis` cells have looks of their own: those past it
    /// look like the one there.
    fn looks_end(&self, sheet: SheetId, axis: Axis) -> u32 {
        let last = axis.size() - 1;
        let styles = self.style_layers(sheet).iter().map(|(range, _)| *range);
        let formats = self.format_layers(sheet).iter().map(|(range, _)| *range);
        let layers = styles.chain(formats).map(|range| axis.of(range.end));
        let used = self.used_range(sheet).map(|u| u.end);
        let formatted = self.grid(sheet).into_iter();
        let formatted = formatted.flat_map(|g| g.cell_formats.keys().copied());
        let cells = self.styled_cells(sheet).into_iter();
        let cells = cells.chain(formatted).chain(used).map(|at| axis.of(at));
        let cells = cells.chain(self.formatted_lines(sheet, axis));
        let end = layers.filter(|end| *end < last).chain(cells).max();
        end.map_or(0, |end| (end + 1).min(last))
    }

    /// Gives the looks of the cells of a row or column (a line of `axis`)
    /// to `take`, each with the run of cells along it that has it. `end` is
    /// what [`Book::looks_end`] says of the other axis.
    fn line_looks(
        &self,
        sheet: SheetId,
        axis: Axis,
        (line, end): (u32, u32),
        mut take: impl FnMut(RangeInclusive<u32>, &Look),
    ) {
        let last = axis.other().size() - 1;
        let look = |other: u32| {
            let at = match axis {
                Axis::Rows => CellRef::new(line, other),
                Axis::Cols => CellRef::new(other, line),
            };
            Look {
                style: Some(self.style_at(sheet, at)).filter(|s| *s != CellStyle::default()),
                format: self.applied_format(sheet, at).cloned(),
            }
        };
        let mut run = (0, look(0));
        for other in 1..=end {
            let next = look(other);
            if next != run.1 {
                take(run.0..=other - 1, &run.1);
                run = (other, next);
            }
        }
        // The cells past the end look like the one there.
        take(run.0..=last, &run.1);
    }

    /// The filled cells of the area the results take, emptied: where they
    /// are once `shift` columns are put in after the first. The corner
    /// between the labels stays.
    fn cleared(&self, p: &Placing<'_>, shift: u32) -> HashMap<CellRef, String> {
        let start = p.target.to.start;
        let corner = p.target.head == (1, 1);
        // The area given does not grow with the column put in.
        let mut area = p.area;
        area.end.col = p.target.to.end.col.max(p.results_end() + shift);
        self.inputs_in(p.sheet, area)
            .into_iter()
            .map(|(at, _)| at)
            .filter(|at| !(corner && *at == start))
            .map(|at| {
                let moved = if at.col > start.col { shift } else { 0 };
                CellRef::new(at.row, at.col + moved)
            })
            .filter(|at| area.contains(*at))
            .map(|at| (at, String::new()))
            .collect()
    }

    /// Lays number formats, where cells have others.
    fn formats_laid(
        &self,
        sheet: SheetId,
        formats: Vec<(CellRef, NumberFormat)>,
    ) -> Vec<SheetEdit> {
        // A format the cell's input implies goes with the input.
        let general = NumberFormat::general();
        let other = |(at, format): &(CellRef, NumberFormat)| {
            self.applied_format(sheet, *at).unwrap_or(&general) != format
        };
        runs_of(formats.into_iter().filter(other).collect())
            .map(|(range, format)| SheetEdit::Format(range, format))
            .collect()
    }
}

/// The style and number format a cell has been given.
#[derive(Debug, PartialEq)]
struct Look {
    style: Option<CellStyle>,
    format: Option<NumberFormat>,
}

impl Look {
    fn lay(&self, cells: CellRange, edits: &mut Vec<SheetEdit>) {
        if let Some(style) = self.style {
            edits.push(SheetEdit::Style(cells, StylePatch::from_style(style)));
        }
        if let Some(format) = &self.format {
            edits.push(SheetEdit::Format(cells, format.clone()));
        }
    }
}

/// Cells of one format one below another as ranges.
fn runs_of(
    mut formats: Vec<(CellRef, NumberFormat)>,
) -> impl Iterator<Item = (CellRange, NumberFormat)> {
    formats.sort_by_key(|(at, _)| (at.col, at.row));
    let mut runs: Vec<(CellRange, NumberFormat)> = Vec::new();
    for (at, format) in formats {
        match runs.last_mut() {
            Some((range, same))
                if range.end.col == at.col && range.end.row + 1 == at.row && *same == format =>
            {
                range.end = at;
            }
            _ => runs.push((CellRange::single(at), format)),
        }
    }
    runs.into_iter()
}

fn in_order(inputs: HashMap<CellRef, String>) -> Vec<(CellRef, String)> {
    let mut inputs: Vec<_> = inputs.into_iter().collect();
    inputs.sort_by_key(|(at, _)| (at.row, at.col));
    inputs
}

/// The results worked out, to be written.
struct Placing<'a> {
    sheet: SheetId,
    target: Target,
    area: CellRange,
    size: (usize, usize),
    rows: &'a [Option<CellValue>],
    cols: &'a [Option<CellValue>],
    gathered: &'a Gathered,
}

impl Placing<'_> {
    /// The rows and columns of the results.
    fn places(&self) -> impl Iterator<Item = (usize, usize)> + use<> {
        let (rows, cols) = self.size;
        (0..rows).flat_map(move |r| (0..cols).map(move |c| (r, c)))
    }

    /// The cell of a result.
    fn at(&self, r: usize, c: usize) -> CellRef {
        let (start, head) = (self.target.to.start, self.target.head);
        CellRef::new(start.row + head.0 + r as u32, start.col + head.1 + c as u32)
    }

    /// The last column of the results.
    fn results_end(&self) -> u32 {
        self.at(0, self.size.1 - 1).col
    }

    /// The cells the labels go in, `shift` columns further for those at
    /// the top, and the rows where `row` says.
    fn labels(&self, shift: u32, row: impl Fn(u32) -> u32) -> Vec<(CellRef, &CellValue)> {
        let start = self.target.to.start;
        let first = self.at(0, 0);
        let rows = (0..)
            .zip(self.rows.iter().take(self.size.0))
            .filter_map(|(r, l)| Some((CellRef::new(first.row + row(r), start.col), l.as_ref()?)));
        let cols = (0..)
            .zip(self.cols.iter().take(self.size.1))
            .filter_map(|(c, l)| {
                Some((CellRef::new(start.row, first.col + shift + c), l.as_ref()?))
            });
        rows.chain(cols).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tool_cases::{S, check, range};
    use super::*;

    fn function(number: &str) -> SubtotalFunction {
        match number {
            "-4157" => SubtotalFunction::Sum,
            "-4112" => SubtotalFunction::Count,
            "-4106" => SubtotalFunction::Average,
            "-4136" => SubtotalFunction::Max,
            "-4139" => SubtotalFunction::Min,
            "-4149" => SubtotalFunction::Product,
            "-4113" => SubtotalFunction::CountNumbers,
            "-4155" => SubtotalFunction::StdDev,
            "-4156" => SubtotalFunction::StdDevP,
            "-4164" => SubtotalFunction::Var,
            "-4165" => SubtotalFunction::VarP,
            other => panic!("{other}"),
        }
    }

    fn run(book: &mut Book, on: &str, words: &[&str]) -> Result<crate::BatchUndo, String> {
        let options = Consolidation {
            function: function(words[1]),
            top: words[2] == "true",
            left: words[3] == "true",
            links: words[4] == "true",
            sources: words[5].split(',').map(str::to_owned).collect(),
        };
        let sources: Vec<(SheetId, CellRange)> = options
            .sources
            .iter()
            .map(|text| match text.strip_prefix("Other!") {
                Some(cells) => (book.sheet_by_name("Other").unwrap(), range(cells)),
                None => (S, range(text)),
            })
            .collect();
        match book.consolidate_edits(S, range(on), &sources, &options, "Book1") {
            Ok(edits) => Ok(book.apply_batch(S, edits).unwrap()),
            // The method says nothing where the dialog does.
            Err(ConsolidateError::Nothing) => Ok(book.apply_batch(S, vec![]).unwrap()),
            Err(e) => Err(e.to_string()),
        }
    }

    fn typed(cells: &[(&str, &str)]) -> Book {
        let mut book = Book::new();
        for (at, input) in cells {
            book.set_input(S, at.parse().unwrap(), input).unwrap();
        }
        book
    }

    fn sum(links: bool) -> Consolidation {
        Consolidation {
            links,
            ..Consolidation::default()
        }
    }

    #[test]
    fn results_keep_every_digit_and_the_sources_format() {
        // The destination has the same format, but only by what is typed.
        let mut book = typed(&[("A1", "0.1"), ("A2", "0.2"), ("B1", "5%"), ("D1", "x")]);
        book.set_input(S, "E1".parse().unwrap(), "7%").unwrap();
        let sources = [(S, range("A1:B1")), (S, range("A2:B2"))];
        let edits = book.consolidate_edits(S, range("D1"), &sources, &sum(false), "");
        let undo = book.apply_batch(S, edits.unwrap()).unwrap();
        let at = |s: &str| s.parse::<CellRef>().unwrap();
        // The bits Excel's `Value2` has.
        let result = CellValue::Number(0.300_000_000_000_000_04);
        assert_eq!(book.get(S, at("D1")), Some(&result));
        assert_eq!(book.display(S, at("E1")).as_deref(), Some("5%"));
        let redo = book.undo_batch(undo);
        assert_eq!(book.input(S, at("D1")).as_deref(), Some("x"));
        assert_eq!(book.display(S, at("E1")).as_deref(), Some("7%"));
        book.undo_batch(redo);
        assert_eq!(book.get(S, at("D1")), Some(&result));
    }

    #[test]
    fn links_go_into_a_whole_column() {
        let mut book = Book::new();
        let other = book.add_sheet(Some("Other"), None).unwrap();
        for (at, input) in [("A1", "1"), ("A2", "2")] {
            book.set_input(other, at.parse().unwrap(), input).unwrap();
        }
        let sources = [(other, range("A1:A2"))];
        let edits = book.consolidate_edits(S, CellRange::columns(1, 1), &sources, &sum(true), "");
        book.apply_batch(S, edits.unwrap()).unwrap();
        let inputs = book.inputs_in(S, range("B1:B5"));
        let inputs: Vec<&str> = inputs.iter().map(|(_, i)| i.as_ref()).collect();
        // What Excel writes.
        let excel = ["=Other!$A$1", "=SUM(B1)", "=Other!$A$2", "=SUM(B3)"];
        assert_eq!(inputs, excel);
    }

    #[test]
    fn remembered_sources_follow_a_renamed_sheet() {
        let mut book = Book::new();
        let other = book.add_sheet(Some("Src"), None).unwrap();
        let sources = vec!["Src!$A$2:$B$4".into(), "Zone".into()];
        let remembered = Consolidation {
            sources,
            ..Consolidation::default()
        };
        book.set_consolidation(S, Some(remembered));
        book.rename_sheet(other, "New one").unwrap();
        let sources = &book.consolidation(S).unwrap().sources;
        assert_eq!(sources, &["'New one'!$A$2:$B$4", "Zone"]);
    }

    #[test]
    fn consolidates_as_excel_does() {
        let fixture = include_str!("../../tests/fixtures/consolidate.txt");
        assert_eq!(check(fixture, run), 125);
    }

    #[test]
    fn lines_put_in_for_links_look_as_those_before_them() {
        let mut book = Book::new();
        let other = book.add_sheet(Some("Other"), None).unwrap();
        for (at, input) in [("A1", "a"), ("B1", "1"), ("A2", "b"), ("B2", "2")] {
            book.set_input(other, at.parse().unwrap(), input).unwrap();
        }
        let bold = StylePatch {
            bold: Some(true),
            ..Default::default()
        };
        // The row above, and part of the column before.
        book.set_style(S, range("A1:F1"), bold);
        book.set_style(S, range("A2:A9"), bold);
        let words = "Consolidate -4157 false true true Other!A1:B2";
        run(&mut book, "A2", &words.split(' ').collect::<Vec<_>>()).unwrap();
        let bold = |cell: &str| book.style_at(S, cell.parse().unwrap()).bold;
        // Rows 2 and 4 are of links, 3 and 5 of results; B is put in.
        for (cell, want) in [
            ("A2", true),
            ("B2", true),
            ("G2", true),
            ("H2", false),
            ("B3", true),
            ("C3", false),
            ("B4", true),
            ("C4", false),
            ("B11", true),
            ("B12", false),
        ] {
            assert_eq!(bold(cell), want, "{cell}");
        }
    }
}
