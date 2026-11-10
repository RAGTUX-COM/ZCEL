//! Pivot tables: what a pivot table part describes, and refreshing one,
//! which works its cells out again from the data it summarises.
//!
//! A file's pivot table comes with its cells already filled in, so
//! showing it needs only the cells. Refreshing lays it out as Excel's
//! compact form does: row fields down one column, each level indented
//! under the one before with its subtotal on its own line, column fields
//! across the top, a grand total row and column. Layouts zcel does not
//! work out (the tabular and outline forms, several value fields under
//! column fields) are refused rather than guessed.

use std::collections::BTreeMap;

use super::Book;
use crate::{
    CellInput, CellRange, CellRef, CellValue, LineEdit, MAX_COLS, MAX_ROWS, SheetId, formula,
};

/// How a value field sums up the records behind a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Aggregate {
    #[default]
    Sum,
    Count,
    Average,
    Max,
    Min,
    Product,
    CountNumbers,
    StdDev,
    StdDevP,
    Var,
    VarP,
}

impl Aggregate {
    pub const ALL: [Self; 11] = [
        Self::Sum,
        Self::Count,
        Self::Average,
        Self::Max,
        Self::Min,
        Self::Product,
        Self::CountNumbers,
        Self::StdDev,
        Self::StdDevP,
        Self::Var,
        Self::VarP,
    ];

    /// The name a file gives it (`subtotal="average"`).
    pub fn from_file(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.file_name() == name)
    }

    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Count => "count",
            Self::Average => "average",
            Self::Max => "max",
            Self::Min => "min",
            Self::Product => "product",
            Self::CountNumbers => "countNums",
            Self::StdDev => "stdDev",
            Self::StdDevP => "stdDevp",
            Self::Var => "var",
            Self::VarP => "varp",
        }
    }

    /// What Excel calls it in a value field's name: "Sum of Amount".
    pub const fn label(self) -> &'static str {
        match self {
            Self::Sum => "Sum",
            Self::Count | Self::CountNumbers => "Count",
            Self::Average => "Average",
            Self::Max => "Max",
            Self::Min => "Min",
            Self::Product => "Product",
            Self::StdDev => "StdDev",
            Self::StdDevP => "StdDevp",
            Self::Var => "Var",
            Self::VarP => "Varp",
        }
    }

    /// The summary of `values`, the cells of the field in the records
    /// behind one cell of the pivot table. `None` leaves the cell empty.
    fn of(self, values: &[&CellValue]) -> Option<CellValue> {
        if values.is_empty() {
            return None;
        }
        let numbers: Vec<f64> = values
            .iter()
            .filter_map(|v| match v {
                CellValue::Number(n) => Some(*n),
                _ => None,
            })
            .collect();
        // An error among the values is the result, as in Excel.
        if let Some(error) = values.iter().find(|v| matches!(v, CellValue::Error(_)))
            && self != Self::Count
        {
            return Some((*error).clone());
        }
        let n = numbers.len() as f64;
        let mean = || numbers.iter().sum::<f64>() / n;
        let squares = || {
            let m = mean();
            numbers.iter().map(|v| (v - m) * (v - m)).sum::<f64>()
        };
        let div0 = CellValue::Error(crate::CellError::Div0);
        Some(match self {
            Self::Sum => CellValue::Number(numbers.iter().sum()),
            Self::Count => CellValue::Number(values.len() as f64),
            Self::CountNumbers => CellValue::Number(n),
            Self::Product => CellValue::Number(numbers.iter().product()),
            Self::Average if numbers.is_empty() => div0,
            Self::Average => CellValue::Number(mean()),
            Self::Max => {
                CellValue::Number(numbers.iter().copied().fold(f64::NAN, f64::max)).number_or(0.)
            }
            Self::Min => {
                CellValue::Number(numbers.iter().copied().fold(f64::NAN, f64::min)).number_or(0.)
            }
            Self::StdDev | Self::Var if numbers.len() < 2 => div0,
            Self::StdDevP | Self::VarP if numbers.is_empty() => div0,
            Self::StdDev => CellValue::Number((squares() / (n - 1.)).sqrt()),
            Self::Var => CellValue::Number(squares() / (n - 1.)),
            Self::StdDevP => CellValue::Number((squares() / n).sqrt()),
            Self::VarP => CellValue::Number(squares() / n),
        })
    }
}

trait NumberOr {
    fn number_or(self, default: f64) -> CellValue;
}

impl NumberOr for CellValue {
    /// A number that is not one (the maximum of nothing) as `default`.
    fn number_or(self, default: f64) -> CellValue {
        match self {
            CellValue::Number(n) if n.is_nan() => CellValue::Number(default),
            other => other,
        }
    }
}

/// One column of the source data.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PivotField {
    pub name: String,
    /// The values it takes, as text, in the order the pivot table lists
    /// them. Refreshing adds ones met since at the end.
    pub items: Vec<String>,
    /// Items left out of the table.
    pub hidden: Vec<String>,
    /// Outer levels show a subtotal for each of this field's items.
    pub subtotal: bool,
}

/// A field summed up in the table's body.
#[derive(Debug, Clone, PartialEq)]
pub struct DataField {
    pub field: usize,
    /// What the table calls it: "Sum of Amount".
    pub name: String,
    pub function: Aggregate,
}

/// What a line of a pivot table's body, or a column of it, is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PivotLine {
    /// An item of the field at `level` (0 the outermost).
    Item {
        level: u8,
    },
    /// The subtotal of an item at `level`.
    Subtotal {
        level: u8,
    },
    Grand,
}

/// What a pivot table's style does (`pivotTableStyleInfo`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PivotStyleInfo {
    pub name: Option<String>,
    pub row_headers: bool,
    pub col_headers: bool,
    pub row_stripes: bool,
    pub col_stripes: bool,
    pub last_column: bool,
}

/// Where a pivot table's records come from.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PivotSource {
    /// The sheet's name, when the range is on another sheet (or always,
    /// as files write it).
    pub sheet: Option<String>,
    pub range: Option<CellRange>,
    /// A defined name or a table's name, in place of a range.
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PivotTable {
    pub name: String,
    pub sheet: SheetId,
    /// The cells it fills, filters above it not counted.
    pub range: CellRange,
    pub source: PivotSource,
    pub fields: Vec<PivotField>,
    /// The fields down the side, outermost first.
    pub rows: Vec<usize>,
    /// The fields across the top.
    pub cols: Vec<usize>,
    /// The fields filtering the whole table, each with the one item it
    /// lets through, if it is set to one.
    pub filters: Vec<(usize, Option<String>)>,
    pub data: Vec<DataField>,
    pub style: PivotStyleInfo,
    /// A total of every row at the right.
    pub row_grand_totals: bool,
    /// A total of every column at the bottom.
    pub col_grand_totals: bool,
    /// The compact form, which is the one zcel lays out.
    pub compact: bool,
    /// The rows of headers above the body and the columns of labels left
    /// of it, as the file last laid it out.
    pub header_rows: u32,
    pub label_cols: u32,
    /// What each line of the body is, top to bottom, and each column of
    /// it, left to right: which its style goes by.
    pub lines: Vec<PivotLine>,
    pub columns: Vec<PivotLine>,
    /// The part the file keeps it in, with its cache's, for a save.
    pub part: Option<String>,
    pub cache_part: Option<String>,
    /// zcel has worked the table out again (or changed its layout) since
    /// the file was read, so the file's own records of it are behind.
    pub refreshed: bool,
    /// Which fields go where has changed since the file was read.
    pub rearranged: bool,
    /// Something about the file's table that zcel does not work out
    /// (values listed down the rows, calculated fields, grouping), which
    /// keeps it from being refreshed here.
    pub unsupported: Option<&'static str>,
}

impl PivotTable {
    /// A pivot table with nothing in it yet, laid out and styled as
    /// Excel makes a new one, whose top-left cell is `at`.
    pub fn new(name: impl Into<String>, sheet: SheetId, at: CellRef) -> Self {
        Self {
            name: name.into(),
            sheet,
            range: CellRange::single(at),
            source: PivotSource::default(),
            fields: Vec::new(),
            rows: Vec::new(),
            cols: Vec::new(),
            filters: Vec::new(),
            data: Vec::new(),
            style: PivotStyleInfo {
                name: Some("PivotStyleLight16".to_owned()),
                row_headers: true,
                col_headers: true,
                row_stripes: false,
                col_stripes: false,
                last_column: true,
            },
            row_grand_totals: true,
            col_grand_totals: true,
            compact: true,
            header_rows: 1,
            label_cols: 1,
            lines: Vec::new(),
            columns: Vec::new(),
            part: None,
            cache_part: None,
            refreshed: false,
            rearranged: false,
            unsupported: None,
        }
    }
}

/// Why a pivot table could not be refreshed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PivotError {
    NoSuchTable,
    /// The source is not cells zcel can read.
    NoSource,
    /// A field the table uses is no longer a column of the source.
    MissingField(String),
    /// The layout is one zcel does not work out; the reason is for the
    /// user.
    Unsupported(&'static str),
    /// The table would grow over cells that hold something.
    WouldOverwrite(CellRange),
    /// The table would run off the sheet.
    TooLarge,
}

impl std::fmt::Display for PivotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSuchTable => write!(f, "There is no PivotTable here"),
            Self::NoSource => write!(
                f,
                "The PivotTable\u{2019}s source data can\u{2019}t be read, so it can\u{2019}t be refreshed"
            ),
            Self::MissingField(name) => write!(
                f,
                "The source data no longer has a column named \u{201c}{name}\u{201d}"
            ),
            Self::Unsupported(why) => {
                write!(f, "zcel can\u{2019}t refresh this PivotTable yet: {why}")
            }
            Self::WouldOverwrite(range) => write!(
                f,
                "The refreshed PivotTable would overwrite the cells in {range}"
            ),
            Self::TooLarge => write!(f, "The refreshed PivotTable would not fit on the sheet"),
        }
    }
}

/// What refreshing a table puts on the sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct PivotOutput {
    pub range: CellRange,
    pub cells: Vec<(CellRef, CellValue)>,
    pub header_rows: u32,
    pub label_cols: u32,
    /// Each field's items as they are now.
    pub items: Vec<Vec<String>>,
    pub lines: Vec<PivotLine>,
    pub columns: Vec<PivotLine>,
}

/// Every pivot table of a book, kept to undo a change to them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PivotSnapshot(Vec<PivotTable>);

/// A record that passed the filters: the items of its row fields, those
/// of its column fields, and its row in the source.
type Record = (Vec<String>, Vec<String>, u32);

/// A value as a pivot item names it.
fn item_text(value: Option<&CellValue>) -> String {
    match value {
        None => "(blank)".to_owned(),
        Some(CellValue::Text(t)) if t.is_empty() => "(blank)".to_owned(),
        Some(CellValue::Text(t)) => t.clone(),
        Some(CellValue::Number(n)) => crate::format_general(*n),
        Some(CellValue::Bool(b)) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        Some(CellValue::Error(e)) => e.to_string(),
    }
}

/// An item's text as the cell value it came from: a number where it
/// reads as one.
fn item_value(text: &str) -> CellValue {
    match text.parse::<f64>() {
        Ok(n) if n.is_finite() => CellValue::Number(n),
        _ => CellValue::Text(text.to_owned()),
    }
}

impl Book {
    /// The book's pivot tables.
    pub fn pivot_tables(&self) -> &[PivotTable] {
        &self.pivots
    }

    /// Sets the pivot tables a file has.
    pub fn set_pivot_tables(&mut self, pivots: Vec<PivotTable>) {
        self.pivots = pivots;
    }

    /// The pivot table whose cells take in `at`, by index.
    pub fn pivot_at(&self, sheet: SheetId, at: CellRef) -> Option<usize> {
        self.pivots
            .iter()
            .position(|p| p.sheet == sheet && p.range.contains(at))
    }

    /// The first pivot table with a cell in `range`, by index.
    pub fn pivot_in(&self, sheet: SheetId, range: CellRange) -> Option<usize> {
        self.pivots
            .iter()
            .position(|p| p.sheet == sheet && p.range.intersection(&range).is_some())
    }

    /// The sheet and cells a pivot table's records are read from, the
    /// header row first.
    fn pivot_source(&self, pivot: &PivotTable) -> Option<(SheetId, CellRange)> {
        if let Some(name) = &pivot.source.name {
            if let Some(table) = self
                .tables
                .iter()
                .find(|t| t.name.eq_ignore_ascii_case(name))
            {
                return Some((table.sheet, table.range));
            }
            return self.name_target(pivot.sheet, name);
        }
        let sheet = match &pivot.source.sheet {
            Some(name) => self.sheet_by_name(name)?,
            None => pivot.sheet,
        };
        Some((sheet, pivot.source.range?))
    }

    /// What a pivot table shows, worked out from its source as it is now.
    pub fn pivot_output(&self, index: usize) -> Result<PivotOutput, PivotError> {
        let pivot = self.pivots.get(index).ok_or(PivotError::NoSuchTable)?;
        if let Some(why) = pivot.unsupported {
            return Err(PivotError::Unsupported(why));
        }
        if !pivot.compact {
            return Err(PivotError::Unsupported(
                "it is laid out in the outline or tabular form",
            ));
        }
        if pivot.data.is_empty() {
            return Err(PivotError::Unsupported("it has no value fields"));
        }
        if pivot.rows.is_empty() {
            return Err(PivotError::Unsupported("it has no row fields"));
        }
        if pivot.data.len() > 1 && !pivot.cols.is_empty() {
            return Err(PivotError::Unsupported(
                "it has several value fields under column fields",
            ));
        }
        if pivot.cols.len() > 2 {
            return Err(PivotError::Unsupported(
                "it has more than two column fields",
            ));
        }
        let (source_sheet, source) = self.pivot_source(pivot).ok_or(PivotError::NoSource)?;
        // Each field's column in the source, by its header.
        let headers: Vec<String> = (source.start.col..=source.end.col)
            .map(|col| item_text(self.get(source_sheet, CellRef::new(source.start.row, col))))
            .collect();
        let column = |field: usize| -> Result<u32, PivotError> {
            let name = &pivot.fields.get(field).ok_or(PivotError::NoSuchTable)?.name;
            headers
                .iter()
                .position(|h| h.eq_ignore_ascii_case(name))
                .map(|i| source.start.col + i as u32)
                .ok_or_else(|| PivotError::MissingField(name.clone()))
        };
        let row_cols: Vec<u32> = pivot
            .rows
            .iter()
            .map(|f| column(*f))
            .collect::<Result<_, _>>()?;
        let col_cols: Vec<u32> = pivot
            .cols
            .iter()
            .map(|f| column(*f))
            .collect::<Result<_, _>>()?;
        let data_cols: Vec<u32> = pivot
            .data
            .iter()
            .map(|d| column(d.field))
            .collect::<Result<_, _>>()?;
        let filter_cols: Vec<(u32, &Option<String>, usize)> = pivot
            .filters
            .iter()
            .map(|(f, item)| Ok((column(*f)?, item, *f)))
            .collect::<Result<_, PivotError>>()?;

        // Each field's items: the ones it had, then new ones as met.
        let mut items: Vec<Vec<String>> = pivot.fields.iter().map(|f| f.items.clone()).collect();
        let last_row = self
            .used_range(source_sheet)
            .map_or(source.start.row, |u| u.end.row)
            .min(source.end.row);
        let mut note = |field: usize, text: &str| {
            if !items[field].iter().any(|i| i == text) {
                items[field].push(text.to_owned());
            }
        };
        // The records that pass the filters, as the items of their row
        // and column fields and their row in the source.
        let mut records: Vec<Record> = Vec::new();
        for row in source.start.row + 1..=last_row {
            let text = |col: u32| item_text(self.get(source_sheet, CellRef::new(row, col)));
            let keys = |cols: &[u32]| -> Vec<String> { cols.iter().map(|c| text(*c)).collect() };
            let (r, c) = (keys(&row_cols), keys(&col_cols));
            // A row with nothing in it at all is not a record.
            if (source.start.col..=source.end.col)
                .all(|col| self.get(source_sheet, CellRef::new(row, col)).is_none())
            {
                continue;
            }
            for (field, text) in pivot.rows.iter().zip(&r).chain(pivot.cols.iter().zip(&c)) {
                note(*field, text);
            }
            let mut passes = true;
            for (col, item, field) in &filter_cols {
                let value = text(*col);
                note(*field, &value);
                passes &= item.as_ref().is_none_or(|i| *i == value);
            }
            let hidden = |fields: &[usize], keys: &[String]| {
                fields
                    .iter()
                    .zip(keys)
                    .any(|(f, k)| pivot.fields[*f].hidden.contains(k))
            };
            if passes && !hidden(&pivot.rows, &r) && !hidden(&pivot.cols, &c) {
                records.push((r, c, row));
            }
        }
        // Where an item comes in its field's order.
        let rank = |field: usize, text: &str| {
            items[field]
                .iter()
                .position(|i| i == text)
                .unwrap_or(usize::MAX)
        };
        let ordered = |fields: &[usize], pick: &dyn Fn(&Record) -> &Vec<String>| {
            let mut keys: Vec<Vec<String>> = records.iter().map(|r| pick(r).clone()).collect();
            keys.sort_by_key(|k| {
                k.iter()
                    .zip(fields)
                    .map(|(text, f)| rank(*f, text))
                    .collect::<Vec<_>>()
            });
            keys.dedup();
            keys
        };
        let row_keys = ordered(&pivot.rows, &|r| &r.0);
        let col_keys = ordered(&pivot.cols, &|r| &r.1);

        // The summary of the records whose row items start with `r` and
        // whose column items start with `c`.
        let summary = |r: &[String], c: &[String], data: usize| -> Option<CellValue> {
            let cells: Vec<&CellValue> = records
                .iter()
                .filter(|rec| rec.0.starts_with(r) && rec.1.starts_with(c))
                .filter_map(|rec| self.get(source_sheet, CellRef::new(rec.2, data_cols[data])))
                .collect();
            pivot.data[data].function.of(&cells)
        };

        // The columns of the body: for each, the column items it sums
        // (all of them when empty), which value field, and its heading.
        let mut columns: Vec<(Vec<String>, usize, Vec<Option<CellValue>>)> = Vec::new();
        let header_rows: u32;
        if pivot.cols.is_empty() {
            header_rows = 1;
            for (d, data) in pivot.data.iter().enumerate() {
                columns.push((
                    Vec::new(),
                    d,
                    vec![Some(CellValue::Text(data.name.clone()))],
                ));
            }
        } else {
            let depth = pivot.cols.len();
            header_rows = depth as u32 + 1;
            let outer_subtotals = depth == 2 && pivot.fields[pivot.cols[0]].subtotal;
            for (i, key) in col_keys.iter().enumerate() {
                let first_of_outer = i == 0 || col_keys[i - 1][0] != key[0];
                let mut heading: Vec<Option<CellValue>> = vec![None];
                if depth == 2 {
                    heading.push(first_of_outer.then(|| item_value(&key[0])));
                }
                heading.push(Some(item_value(&key[depth - 1])));
                columns.push((key.clone(), 0, heading));
                let last_of_outer = i + 1 == col_keys.len() || col_keys[i + 1][0] != key[0];
                if outer_subtotals && last_of_outer {
                    columns.push((
                        vec![key[0].clone()],
                        0,
                        vec![
                            None,
                            Some(CellValue::Text(format!("{} Total", key[0]))),
                            None,
                        ],
                    ));
                }
            }
            if pivot.row_grand_totals {
                let mut heading = vec![None; depth + 1];
                heading[1] = Some(CellValue::Text("Grand Total".to_owned()));
                columns.push((Vec::new(), 0, heading));
            }
        }

        // The lines of the body: the row items each sums, and how deep.
        let depth = pivot.rows.len();
        let mut lines: Vec<(Vec<String>, u8)> = Vec::new();
        for (i, key) in row_keys.iter().enumerate() {
            // A line for each outer level this key is the first under.
            let shared = if i == 0 {
                0
            } else {
                key.iter()
                    .zip(&row_keys[i - 1])
                    .take_while(|(a, b)| a == b)
                    .count()
            };
            for level in shared..depth {
                lines.push((key[..=level].to_vec(), level as u8));
            }
        }

        let origin = pivot.range.start;
        let height = header_rows as u64 + lines.len() as u64 + u64::from(pivot.col_grand_totals);
        let width = 1 + columns.len() as u64;
        if u64::from(origin.row) + height > u64::from(MAX_ROWS)
            || u64::from(origin.col) + width > u64::from(MAX_COLS)
        {
            return Err(PivotError::TooLarge);
        }
        let range = CellRange::new(
            origin,
            CellRef::new(
                origin.row + height as u32 - 1,
                origin.col + width as u32 - 1,
            ),
        );
        let at = |row: u32, col: u32| CellRef::new(origin.row + row, origin.col + col);
        let mut cells: Vec<(CellRef, CellValue)> = Vec::new();
        // The corner and the headings.
        if pivot.cols.is_empty() {
            cells.push((at(0, 0), CellValue::Text("Row Labels".to_owned())));
        } else {
            cells.push((at(0, 0), CellValue::Text(pivot.data[0].name.clone())));
            cells.push((at(0, 1), CellValue::Text("Column Labels".to_owned())));
            cells.push((
                at(header_rows - 1, 0),
                CellValue::Text("Row Labels".to_owned()),
            ));
        }
        for (c, (_, _, heading)) in columns.iter().enumerate() {
            for (r, value) in heading.iter().enumerate() {
                if let Some(value) = value {
                    cells.push((at(r as u32, 1 + c as u32), value.clone()));
                }
            }
        }
        // The body. An outer level's line carries its subtotals only when
        // its field shows them.
        for (l, (key, level)) in lines.iter().enumerate() {
            let row = header_rows + l as u32;
            let label = at(row, 0);
            cells.push((label, item_value(&key[key.len() - 1])));
            let innermost = usize::from(*level) + 1 == depth;
            if !innermost && !pivot.fields[pivot.rows[usize::from(*level)]].subtotal {
                continue;
            }
            for (c, (col_key, data, _)) in columns.iter().enumerate() {
                if let Some(value) = summary(key, col_key, *data) {
                    cells.push((at(row, 1 + c as u32), value));
                }
            }
        }
        if pivot.col_grand_totals {
            let row = header_rows + lines.len() as u32;
            cells.push((at(row, 0), CellValue::Text("Grand Total".to_owned())));
            for (c, (col_key, data, _)) in columns.iter().enumerate() {
                if let Some(value) = summary(&[], col_key, *data) {
                    cells.push((at(row, 1 + c as u32), value));
                }
            }
        }
        let mut line_kinds: Vec<PivotLine> = lines
            .iter()
            .map(|(_, level)| PivotLine::Item { level: *level })
            .collect();
        if pivot.col_grand_totals {
            line_kinds.push(PivotLine::Grand);
        }
        // A column is an item's, an outer item's total, or the grand
        // total, going by which column items it sums.
        let col_depth = pivot.cols.len();
        let column_kinds = columns
            .iter()
            .map(|(key, _, _)| {
                if col_depth == 0 || key.len() == col_depth {
                    PivotLine::Item {
                        level: col_depth.saturating_sub(1) as u8,
                    }
                } else if key.is_empty() {
                    PivotLine::Grand
                } else {
                    PivotLine::Subtotal {
                        level: key.len() as u8 - 1,
                    }
                }
            })
            .collect();
        Ok(PivotOutput {
            range,
            cells,
            header_rows,
            label_cols: 1,
            items,
            lines: line_kinds,
            columns: column_kinds,
        })
    }

    /// Works a pivot table out again and puts the result on its sheet.
    /// Refuses, changing nothing, when the table would grow over cells
    /// that hold something. Returns the cells as they were, to undo with
    /// [`Book::apply_inputs`] beside a [`PivotSnapshot`].
    pub fn refresh_pivot(
        &mut self,
        index: usize,
    ) -> Result<Vec<(SheetId, CellRef, CellInput)>, PivotError> {
        let output = self.pivot_output(index)?;
        let (sheet, old) = {
            let pivot = &self.pivots[index];
            (pivot.sheet, pivot.range)
        };
        // Growing must not cover what is there, another pivot table's
        // cells least of all.
        let blocked = self
            .inputs_in(sheet, output.range)
            .into_iter()
            .map(|(at, _)| at)
            .find(|at| !old.contains(*at))
            .map(CellRange::single)
            .or_else(|| {
                self.pivots
                    .iter()
                    .enumerate()
                    .filter(|(i, p)| *i != index && p.sheet == sheet)
                    .find_map(|(_, p)| p.range.intersection(&output.range))
            });
        if let Some(range) = blocked {
            return Err(PivotError::WouldOverwrite(range));
        }
        let mut written: BTreeMap<CellRef, String> = BTreeMap::new();
        for at in self.inputs_in(sheet, old).into_iter().map(|(at, _)| at) {
            written.insert(at, String::new());
        }
        for (at, value) in &output.cells {
            let text = match value {
                CellValue::Number(n) => crate::format_general(*n),
                CellValue::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
                CellValue::Error(e) => e.to_string(),
                // Text that would read as something else is marked as text.
                CellValue::Text(t) => match CellValue::parse_input(t) {
                    Some(CellValue::Text(same)) if same == *t && !t.starts_with('=') => t.clone(),
                    _ => format!("'{t}"),
                },
            };
            written.insert(*at, text);
        }
        let edits: Vec<(SheetId, CellRef, CellInput)> = written
            .into_iter()
            .map(|(at, text)| (sheet, at, CellInput::Typed(text)))
            .collect();
        let before = self.apply_inputs(&edits);
        let pivot = &mut self.pivots[index];
        pivot.range = output.range;
        pivot.header_rows = output.header_rows;
        pivot.label_cols = output.label_cols;
        pivot.lines = output.lines;
        pivot.columns = output.columns;
        for (field, items) in pivot.fields.iter_mut().zip(output.items) {
            field.items = items;
        }
        pivot.refreshed = true;
        Ok(before)
    }

    /// Changes a pivot table's layout: `change` is given the table to
    /// rearrange. The cells are not worked out again until a refresh.
    pub fn arrange_pivot(&mut self, index: usize, change: impl FnOnce(&mut PivotTable)) {
        if let Some(pivot) = self.pivots.get_mut(index) {
            let before = pivot.clone();
            change(pivot);
            if *pivot != before {
                pivot.rearranged = true;
                pivot.refreshed = true;
            }
        }
    }

    /// Adds a pivot table. Says which one it is.
    pub fn add_pivot_table(&mut self, pivot: PivotTable) -> usize {
        self.pivots.push(pivot);
        self.pivots.len() - 1
    }

    /// Takes a pivot table out of the book, leaving its cells as plain
    /// cells.
    pub fn remove_pivot_table(&mut self, index: usize) -> Option<PivotTable> {
        (index < self.pivots.len()).then(|| self.pivots.remove(index))
    }

    /// A name no pivot table has: "PivotTable1", "PivotTable2"...
    pub fn fresh_pivot_name(&self) -> String {
        (1..)
            .map(|n| format!("PivotTable{n}"))
            .find(|name| {
                !self
                    .pivots
                    .iter()
                    .any(|p| p.name.eq_ignore_ascii_case(name))
            })
            .expect("some number is free")
    }

    /// Moves pivot tables, and the ranges they read, with the rows and
    /// columns of `sheet`. A table whose every cell is deleted goes.
    pub(super) fn edit_lines_in_pivots(&mut self, sheet: SheetId, edit: &LineEdit) {
        let names: Vec<(SheetId, String)> =
            self.sheets.iter().map(|s| (s.id, s.name.clone())).collect();
        self.pivots.retain_mut(|pivot| {
            let source_sheet = match &pivot.source.sheet {
                Some(name) => names
                    .iter()
                    .find(|(_, n)| n.eq_ignore_ascii_case(name))
                    .map(|(id, _)| *id),
                None => Some(pivot.sheet),
            };
            if source_sheet == Some(sheet)
                && let Some(range) = pivot.source.range
            {
                let moved = edit.map_range(range);
                if moved != Some(range) {
                    pivot.source.range = moved;
                    pivot.refreshed = true;
                }
            }
            if pivot.sheet != sheet {
                return true;
            }
            match edit.map_range(pivot.range) {
                Some(range) => {
                    pivot.range = range;
                    true
                }
                None => false,
            }
        });
    }

    /// Follows a sheet's new name in the sources of pivot tables.
    pub(super) fn rename_sheet_in_pivots(&mut self, old: &str, new: &str) {
        for pivot in &mut self.pivots {
            if pivot
                .source
                .sheet
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case(old))
            {
                pivot.source.sheet = Some(new.to_owned());
                pivot.refreshed = true;
            }
            if let Some(name) = &pivot.source.name {
                let renamed = formula::rename_sheet_references(name, old, Some(new));
                if renamed != *name {
                    pivot.source.name = Some(renamed);
                    pivot.refreshed = true;
                }
            }
        }
    }

    /// Every pivot table, to put back with [`Book::restore_pivots`].
    pub fn pivot_snapshot(&self) -> PivotSnapshot {
        PivotSnapshot(self.pivots.clone())
    }

    /// Puts back pivot tables from a snapshot, returning the ones they
    /// replaced.
    pub fn restore_pivots(&mut self, snapshot: PivotSnapshot) -> PivotSnapshot {
        PivotSnapshot(std::mem::replace(&mut self.pivots, snapshot.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Axis;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap();
        CellRange::new(at(a), at(b))
    }

    const ROWS: [(&str, &str, &str, f64, f64); 12] = [
        ("North", "Apples", "Q1", 120., 10.),
        ("North", "Pears", "Q1", 80., 7.),
        ("South", "Apples", "Q1", 95., 9.),
        ("South", "Figs", "Q2", 40., 3.),
        ("North", "Apples", "Q2", 150., 12.),
        ("East", "Pears", "Q2", 60., 5.),
        ("East", "Apples", "Q1", 70., 6.),
        ("South", "Pears", "Q2", 110., 8.),
        ("North", "Figs", "Q2", 30., 2.),
        ("East", "Figs", "Q1", 25., 2.),
        ("South", "Apples", "Q2", 105., 9.),
        ("North", "Pears", "Q2", 90., 8.),
    ];

    /// Sales by region, product and quarter on "Data", and a pivot table
    /// of them at A3 of "Pivot".
    fn book() -> (Book, SheetId, usize) {
        let mut book = Book::new();
        let data = book.first_sheet();
        book.rename_sheet(data, "Data").unwrap();
        let sheet = book.add_sheet(Some("Pivot"), None).unwrap();
        for (col, name) in ["Region", "Product", "Quarter", "Amount", "Units"]
            .iter()
            .enumerate()
        {
            book.set_input(data, CellRef::new(0, col as u32), name)
                .unwrap();
        }
        for (i, (region, product, quarter, amount, units)) in ROWS.iter().enumerate() {
            let row = i as u32 + 1;
            for (col, text) in [
                (*region).to_owned(),
                (*product).to_owned(),
                (*quarter).to_owned(),
                amount.to_string(),
                units.to_string(),
            ]
            .iter()
            .enumerate()
            {
                book.set_input(data, CellRef::new(row, col as u32), text)
                    .unwrap();
            }
        }
        let field = |name: &str| PivotField {
            name: name.to_owned(),
            subtotal: true,
            ..PivotField::default()
        };
        let index = book.add_pivot_table(PivotTable {
            source: PivotSource {
                sheet: Some("Data".to_owned()),
                range: Some(range("A1:E13")),
                name: None,
            },
            fields: ["Region", "Product", "Quarter", "Amount", "Units"]
                .map(field)
                .to_vec(),
            rows: vec![0, 1],
            cols: vec![2],
            data: vec![DataField {
                field: 3,
                name: "Sum of Amount".to_owned(),
                function: Aggregate::Sum,
            }],
            ..PivotTable::new("Sales", sheet, at("A3"))
        });
        (book, sheet, index)
    }

    fn shown(book: &Book, sheet: SheetId, cell: &str) -> String {
        book.display(sheet, at(cell)).unwrap_or_default()
    }

    fn row(book: &Book, sheet: SheetId, row: u32, cols: u32) -> Vec<String> {
        (0..cols)
            .map(|c| {
                book.display(sheet, CellRef::new(row - 1, c))
                    .unwrap_or_default()
            })
            .collect()
    }

    #[test]
    fn a_refresh_lays_the_table_out_as_excel_does() {
        let (mut book, sheet, index) = book();
        book.refresh_pivot(index).unwrap();
        let pivot = &book.pivot_tables()[index];
        // What Excel wrote for the same data and layout (pivot.xlsx).
        assert_eq!(pivot.range, range("A3:D17"));
        assert_eq!(
            row(&book, sheet, 3, 4),
            ["Sum of Amount", "Column Labels", "", ""]
        );
        assert_eq!(
            row(&book, sheet, 4, 4),
            ["Row Labels", "Q1", "Q2", "Grand Total"]
        );
        assert_eq!(row(&book, sheet, 5, 4), ["North", "200", "270", "470"]);
        assert_eq!(row(&book, sheet, 6, 4), ["Apples", "120", "150", "270"]);
        assert_eq!(row(&book, sheet, 7, 4), ["Pears", "80", "90", "170"]);
        assert_eq!(row(&book, sheet, 8, 4), ["Figs", "", "30", "30"]);
        assert_eq!(row(&book, sheet, 9, 4), ["South", "95", "255", "350"]);
        assert_eq!(row(&book, sheet, 13, 4), ["East", "95", "60", "155"]);
        assert_eq!(
            row(&book, sheet, 17, 4),
            ["Grand Total", "390", "585", "975"]
        );
        // Inner labels sit indented under the outer ones, by the look.
        assert_eq!(book.pivot_look(sheet, at("A6")).unwrap().indent, Some(1));
        assert_eq!(book.pivot_look(sheet, at("A5")).unwrap().indent, Some(0));
        assert_eq!(book.pivot_look(sheet, at("B6")).unwrap().indent, None);
        assert_eq!(pivot.fields[0].items, ["North", "South", "East"]);
        assert_eq!((pivot.header_rows, pivot.label_cols), (2, 1));
        assert!(pivot.refreshed);
        assert_eq!(book.pivot_at(sheet, at("C10")), Some(index));
        assert_eq!(book.pivot_at(sheet, at("E10")), None);
    }

    #[test]
    fn a_refresh_follows_the_data_and_can_be_undone() {
        let (mut book, sheet, index) = book();
        let data = book.first_sheet();
        book.refresh_pivot(index).unwrap();
        let snapshot = book.pivot_snapshot();
        // A sale in a new region and quarter; one changed; one removed.
        for (col, text) in ["West", "Apples", "Q3", "500", "40"].iter().enumerate() {
            book.set_input(data, CellRef::new(13, col as u32), text)
                .unwrap();
        }
        book.set_input(data, at("D2"), "20").unwrap();
        // The source still ends at row 13: the new row is outside it.
        let before = book.refresh_pivot(index).unwrap();
        assert_eq!(row(&book, sheet, 5, 4), ["North", "100", "270", "370"]);
        assert_eq!(book.pivot_tables()[index].range, range("A3:D17"));
        book.apply_inputs(&before);
        book.restore_pivots(snapshot);
        assert_eq!(row(&book, sheet, 5, 4), ["North", "200", "270", "470"]);

        // With the source taking the new row in, the table grows: a new
        // column for Q3 and lines for West, after the items it had.
        book.arrange_pivot(index, |p| p.source.range = Some(range("A1:E14")));
        book.refresh_pivot(index).unwrap();
        let pivot = &book.pivot_tables()[index];
        assert_eq!(pivot.range, range("A3:E19"));
        assert_eq!(
            row(&book, sheet, 4, 5),
            ["Row Labels", "Q1", "Q2", "Q3", "Grand Total"]
        );
        assert_eq!(row(&book, sheet, 17, 5), ["West", "", "", "500", "500"]);
        assert_eq!(row(&book, sheet, 18, 5), ["Apples", "", "", "500", "500"]);
        assert_eq!(
            row(&book, sheet, 19, 5),
            ["Grand Total", "290", "585", "500", "1375"]
        );
        // Shrinking clears what the larger table left.
        book.arrange_pivot(index, |p| p.source.range = Some(range("A1:E4")));
        book.refresh_pivot(index).unwrap();
        assert_eq!(book.pivot_tables()[index].range, range("A3:C10"));
        assert_eq!(shown(&book, sheet, "E19"), "");
        assert_eq!(shown(&book, sheet, "A10"), "Grand Total");
        assert_eq!(shown(&book, sheet, "A11"), "");
        assert!(book.pivot_look(sheet, at("A18")).is_none());
    }

    #[test]
    fn layouts_and_functions_change_what_is_shown() {
        let (mut book, sheet, index) = book();
        // No column fields, two value fields side by side.
        book.arrange_pivot(index, |p| {
            p.rows = vec![0];
            p.cols.clear();
            p.data.push(DataField {
                field: 4,
                name: "Average of Units".to_owned(),
                function: Aggregate::Average,
            });
        });
        book.refresh_pivot(index).unwrap();
        assert_eq!(
            row(&book, sheet, 3, 3),
            ["Row Labels", "Sum of Amount", "Average of Units"]
        );
        assert_eq!(row(&book, sheet, 4, 3), ["North", "470", "7.8"]);
        assert_eq!(row(&book, sheet, 7, 3), ["Grand Total", "975", "6.75"]);
        assert_eq!(book.pivot_tables()[index].range, range("A3:C7"));

        // A filter, a hidden item, no grand totals, a count.
        book.arrange_pivot(index, |p| {
            p.data.truncate(1);
            p.data[0].function = Aggregate::Count;
            p.cols = vec![2];
            p.filters = vec![(1, Some("Apples".to_owned()))];
            p.fields[0].hidden = vec!["East".to_owned()];
            p.row_grand_totals = false;
            p.col_grand_totals = false;
        });
        book.refresh_pivot(index).unwrap();
        assert_eq!(book.pivot_tables()[index].range, range("A3:C6"));
        assert_eq!(row(&book, sheet, 5, 3), ["North", "1", "1"]);
        assert_eq!(row(&book, sheet, 6, 3), ["South", "1", "1"]);
        assert_eq!(shown(&book, sheet, "A7"), "");

        // Two column fields: the outer one's items span the inner one's,
        // each with its total.
        book.arrange_pivot(index, |p| {
            p.data[0].function = Aggregate::Sum;
            p.rows = vec![0];
            p.cols = vec![2, 1];
            p.filters.clear();
            p.fields[0].hidden.clear();
            p.row_grand_totals = true;
        });
        book.refresh_pivot(index).unwrap();
        assert_eq!(row(&book, sheet, 4, 5), ["", "Q1", "", "", "Q1 Total"]);
        assert_eq!(
            row(&book, sheet, 5, 5),
            ["Row Labels", "Apples", "Pears", "Figs", ""]
        );
        assert_eq!(row(&book, sheet, 6, 5), ["North", "120", "80", "", "200"]);
        assert_eq!(shown(&book, sheet, "J4"), "Grand Total");
        assert_eq!(shown(&book, sheet, "J6"), "470");
    }

    #[test]
    fn what_cannot_be_refreshed_says_why_and_changes_nothing() {
        let (mut book, sheet, index) = book();
        book.refresh_pivot(index).unwrap();
        // Something in the way of a table that would grow.
        book.set_input(sheet, at("E5"), "mine").unwrap();
        book.arrange_pivot(index, |p| p.source.range = Some(range("A1:E14")));
        let data = book.first_sheet();
        for (col, text) in ["West", "Apples", "Q3", "500", "40"].iter().enumerate() {
            book.set_input(data, CellRef::new(13, col as u32), text)
                .unwrap();
        }
        assert_eq!(
            book.refresh_pivot(index),
            Err(PivotError::WouldOverwrite(CellRange::single(at("E5"))))
        );
        assert_eq!(
            row(&book, sheet, 4, 4),
            ["Row Labels", "Q1", "Q2", "Grand Total"]
        );
        book.set_input(sheet, at("E5"), "").unwrap();

        book.set_input(data, at("D1"), "Sales").unwrap();
        assert_eq!(
            book.refresh_pivot(index),
            Err(PivotError::MissingField("Amount".to_owned()))
        );
        book.set_input(data, at("D1"), "Amount").unwrap();
        book.arrange_pivot(index, |p| p.compact = false);
        assert!(matches!(
            book.refresh_pivot(index),
            Err(PivotError::Unsupported(_))
        ));
        book.arrange_pivot(index, |p| {
            p.compact = true;
            p.source.sheet = Some("Gone".to_owned());
        });
        assert_eq!(book.refresh_pivot(index), Err(PivotError::NoSource));
        assert_eq!(book.refresh_pivot(9), Err(PivotError::NoSuchTable));
        assert!(PivotError::NoSource.to_string().contains("source data"));
    }

    #[test]
    fn tables_and_their_sources_follow_rows_columns_and_sheet_names() {
        let (mut book, sheet, index) = book();
        let data = book.first_sheet();
        book.refresh_pivot(index).unwrap();
        let undo = book
            .edit_lines(data, LineEdit::insert(Axis::Rows, 0, 2))
            .unwrap();
        assert_eq!(
            book.pivot_tables()[index].source.range,
            Some(range("A3:E15"))
        );
        assert_eq!(book.pivot_tables()[index].range, range("A3:D17"));
        book.undo_lines(undo);
        assert_eq!(
            book.pivot_tables()[index].source.range,
            Some(range("A1:E13"))
        );
        book.edit_lines(sheet, LineEdit::insert(Axis::Cols, 0, 1))
            .unwrap();
        assert_eq!(book.pivot_tables()[index].range, range("B3:E17"));
        book.rename_sheet(data, "Sales data").unwrap();
        assert_eq!(
            book.pivot_tables()[index].source.sheet.as_deref(),
            Some("Sales data")
        );
        book.refresh_pivot(index).unwrap();
        assert_eq!(shown(&book, sheet, "E17"), "975");
        // Deleting every row of it takes the table away.
        book.edit_lines(sheet, LineEdit::delete(Axis::Rows, 0, 40))
            .unwrap();
        assert!(book.pivot_tables().is_empty());
    }

    #[test]
    fn functions_sum_up_as_excel_does() {
        let n = |v: f64| CellValue::Number(v);
        let values = [n(2.), n(4.), CellValue::Text("x".into()), n(9.)];
        let refs: Vec<&CellValue> = values.iter().collect();
        let of = |a: Aggregate| a.of(&refs);
        assert_eq!(of(Aggregate::Sum), Some(n(15.)));
        assert_eq!(of(Aggregate::Count), Some(n(4.)));
        assert_eq!(of(Aggregate::CountNumbers), Some(n(3.)));
        assert_eq!(of(Aggregate::Average), Some(n(5.)));
        assert_eq!(of(Aggregate::Max), Some(n(9.)));
        assert_eq!(of(Aggregate::Min), Some(n(2.)));
        assert_eq!(of(Aggregate::Product), Some(n(72.)));
        assert_eq!(of(Aggregate::Var), Some(n(13.)));
        assert_eq!(of(Aggregate::VarP), Some(n(26. / 3.)));
        assert_eq!(Aggregate::Sum.of(&[]), None);
        assert_eq!(
            Aggregate::StdDev.of(&[&n(1.)]),
            Some(CellValue::Error(crate::CellError::Div0))
        );
        assert_eq!(
            Aggregate::from_file("countNums"),
            Some(Aggregate::CountNumbers)
        );
        assert_eq!(Aggregate::from_file("nope"), None);
    }
}
