//! Pivot tables: what a pivot table part describes, and refreshing one,
//! which works its cells out again from the data it summarises.
//!
//! A file's pivot table comes with its cells already filled in, so
//! showing it needs only the cells. Refreshing lays it out in the form
//! each row field asks for, as Excel does: compact (the next field's
//! labels in the same column, indented), outline (a column for each
//! field, each item on a line of its own above the items under it) or
//! tabular (a column for each field, an item on the line of the first
//! item under it). Subtotals go on an item's own line or on a line of
//! their own under its group; labels can be repeated down a group and a
//! blank line left after it. Column fields go across the top, with a
//! grand total row and column. Layouts zcel does not work out (several
//! value fields under column fields, the classic layout) are refused
//! rather than guessed.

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
#[derive(Debug, Clone, PartialEq)]
pub struct PivotField {
    pub name: String,
    /// The values it takes, as text, in the order the pivot table lists
    /// them. Refreshing adds ones met since at the end.
    pub items: Vec<String>,
    /// Items left out of the table.
    pub hidden: Vec<String>,
    /// Outer levels show a subtotal for each of this field's items.
    pub subtotal: bool,
    /// Each item's label has a line of its own above the items under it
    /// (the outline and compact forms); when not, the label goes on the
    /// line of the first item under it (the tabular form).
    pub outline: bool,
    /// The next field's labels go in this field's column, indented under
    /// its own (the compact form). Only with `outline`.
    pub compact: bool,
    /// A subtotal goes on the item's own line rather than on a line of
    /// its own under the item's group. Only with `outline`.
    pub subtotal_top: bool,
    /// A blank line after each item's group (`insertBlankRow`).
    pub blank_row: bool,
    /// The item's label is repeated on every line of its group, where it
    /// has a column of its own (`fillDownLabels`).
    pub repeat_labels: bool,
}

impl Default for PivotField {
    /// A field as Excel makes one: compact, subtotals shown at the top.
    fn default() -> Self {
        Self {
            name: String::new(),
            items: Vec::new(),
            hidden: Vec::new(),
            subtotal: true,
            outline: true,
            compact: true,
            subtotal_top: true,
            blank_row: false,
            repeat_labels: false,
        }
    }
}

impl PivotField {
    /// Whether this field's labels are in the compact form: the next
    /// field's go under them in the same column.
    pub const fn is_compact(&self) -> bool {
        self.outline && self.compact
    }
}

/// The forms Excel's Report Layout command offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PivotLayout {
    Compact,
    Outline,
    Tabular,
}

/// Where Excel's Subtotals command puts the subtotals of row fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PivotSubtotals {
    Hidden,
    Top,
    Bottom,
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
    /// The blank line after the group of an item at `level`.
    Blank {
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
    /// The form new fields get (`compact`, `outline`), and whether the
    /// value fields' labels follow the compact and outline forms
    /// (`compactData`, `outlineData`): kept to write back. The layout
    /// itself is each field's.
    pub compact: bool,
    pub outline: bool,
    pub compact_data: bool,
    pub outline_data: bool,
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
            outline: true,
            compact_data: true,
            outline_data: true,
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

    /// The fields on the rows, in order.
    fn row_fields(&self) -> impl Iterator<Item = &PivotField> {
        self.rows.iter().filter_map(|f| self.fields.get(*f))
    }

    /// The form every row field is in, if they agree. With no row fields,
    /// the form new fields would get.
    pub fn layout(&self) -> Option<PivotLayout> {
        let form = |compact: bool, outline: bool| match (outline, compact) {
            (true, true) => PivotLayout::Compact,
            (true, false) => PivotLayout::Outline,
            (false, _) => PivotLayout::Tabular,
        };
        let mut forms = self.row_fields().map(|f| form(f.compact, f.outline));
        match forms.next() {
            None => Some(form(self.compact, self.outline)),
            Some(first) => forms.all(|f| f == first).then_some(first),
        }
    }

    /// Puts every field, and the table's defaults for new ones, in
    /// `layout`, as Excel's Report Layout command does.
    pub fn set_layout(&mut self, layout: PivotLayout) {
        let (compact, outline) = match layout {
            PivotLayout::Compact => (true, true),
            PivotLayout::Outline => (false, true),
            PivotLayout::Tabular => (false, false),
        };
        for field in &mut self.fields {
            field.compact = compact;
            field.outline = outline;
        }
        self.compact = compact;
        self.compact_data = compact;
        self.outline = outline;
        self.outline_data = outline;
    }

    /// Where the row fields' subtotals go, if they agree. Only the outer
    /// fields have subtotals to show, and in the tabular form they go at
    /// the bottom whatever a field says.
    pub fn subtotals(&self) -> Option<PivotSubtotals> {
        let outer = self.rows.len().saturating_sub(1);
        let mut each = self.row_fields().take(outer).map(|f| {
            if !f.subtotal {
                PivotSubtotals::Hidden
            } else if f.subtotal_top && f.outline {
                PivotSubtotals::Top
            } else {
                PivotSubtotals::Bottom
            }
        });
        let first = each.next()?;
        each.all(|s| s == first).then_some(first)
    }

    /// Shows every field's subtotals where `subtotals` says, or none, as
    /// Excel's Subtotals command does.
    pub fn set_subtotals(&mut self, subtotals: PivotSubtotals) {
        for field in &mut self.fields {
            field.subtotal = subtotals != PivotSubtotals::Hidden;
            if field.subtotal {
                field.subtotal_top = subtotals == PivotSubtotals::Top;
            }
        }
    }

    /// Whether every row field repeats its labels down its groups.
    pub fn repeats_labels(&self) -> bool {
        !self.rows.is_empty() && self.row_fields().all(|f| f.repeat_labels)
    }

    pub fn set_repeat_labels(&mut self, on: bool) {
        for field in &mut self.fields {
            field.repeat_labels = on;
        }
    }

    /// Whether every row field leaves a blank line after each item.
    pub fn blank_rows(&self) -> bool {
        !self.rows.is_empty() && self.row_fields().all(|f| f.blank_row)
    }

    pub fn set_blank_rows(&mut self, on: bool) {
        for field in &mut self.fields {
            field.blank_row = on;
        }
    }

    /// Where the labels of the row field at `level` go: their column,
    /// counted from the table's left, and how far they are indented in
    /// it (by the fields before them sharing the column).
    pub fn label_place(&self, level: usize) -> Option<(u32, u8)> {
        let (mut col, mut indent) = (0u32, 0u8);
        for (l, field) in self.rows.iter().enumerate().take(level + 1) {
            if l == level {
                return Some((col, indent));
            }
            if self.fields.get(*field)?.is_compact() {
                indent = indent.saturating_add(1);
            } else {
                col += 1;
                indent = 0;
            }
        }
        None
    }

    /// This table with the layout of `other`: its form, subtotals,
    /// repeated labels, blank lines and grand totals.
    fn with_layout_of(&self, other: &Self) -> Self {
        let mut out = self.clone();
        out.compact = other.compact;
        out.outline = other.outline;
        out.compact_data = other.compact_data;
        out.outline_data = other.outline_data;
        out.row_grand_totals = other.row_grand_totals;
        out.col_grand_totals = other.col_grand_totals;
        for (field, from) in out.fields.iter_mut().zip(&other.fields) {
            field.subtotal = from.subtotal;
            field.outline = from.outline;
            field.compact = from.compact;
            field.subtotal_top = from.subtotal_top;
            field.blank_row = from.blank_row;
            field.repeat_labels = from.repeat_labels;
        }
        out
    }
}

/// How the row fields are laid out, level by level, outermost first.
struct RowForm {
    /// The column of each level's labels.
    cols: Vec<u32>,
    /// An item has a line of its own above its group.
    own_line: Vec<bool>,
    /// An item's group has a subtotal...
    subtotal: Vec<bool>,
    /// ...on the item's own line rather than under the group.
    top: Vec<bool>,
    /// A blank line after an item's group.
    blank: Vec<bool>,
    /// An item's label is repeated on the lines of its group.
    repeat: Vec<bool>,
}

/// A line of a pivot table's body as refreshing lays it out.
struct BodyLine {
    /// The row items it sums.
    key: Vec<String>,
    kind: PivotLine,
    /// The labels on it, by column.
    labels: BTreeMap<u32, CellValue>,
    /// It shows the summaries of `key`.
    values: bool,
}

/// The lines for `keys`, the row items of the records in order, all
/// sharing their items above `level`. `carried` are labels of outer
/// items still waiting for a line (the tabular form puts them on the
/// first line under them), `repeated` the labels repeated down the
/// group.
fn lay_lines(
    keys: &[Vec<String>],
    level: usize,
    form: &RowForm,
    carried: &mut BTreeMap<u32, CellValue>,
    repeated: &BTreeMap<u32, CellValue>,
    out: &mut Vec<BodyLine>,
) {
    let depth = form.cols.len();
    let mut i = 0;
    while i < keys.len() {
        let item = &keys[i][level];
        let end = i + keys[i..].iter().take_while(|k| k[level] == *item).count();
        let group = &keys[i..end];
        i = end;
        let key = group[0][..=level].to_vec();
        let col = form.cols[level];
        let level8 = level as u8;
        // The labels of a line: those waiting, those repeated, its own.
        let labels = |carried: &mut BTreeMap<u32, CellValue>, own: Option<CellValue>| {
            let mut labels = repeated.clone();
            labels.append(carried);
            if let Some(own) = own {
                labels.insert(col, own);
            }
            labels
        };
        if level + 1 == depth {
            out.push(BodyLine {
                key,
                kind: PivotLine::Item { level: level8 },
                labels: labels(carried, Some(item_value(item))),
                values: true,
            });
            continue;
        }
        let mut inner = repeated.clone();
        if form.repeat[level] {
            inner.insert(col, item_value(item));
        }
        if form.own_line[level] {
            out.push(BodyLine {
                key: key.clone(),
                kind: PivotLine::Item { level: level8 },
                labels: labels(carried, Some(item_value(item))),
                values: form.subtotal[level] && form.top[level],
            });
        } else {
            carried.insert(col, item_value(item));
        }
        lay_lines(group, level + 1, form, carried, &inner, out);
        if form.subtotal[level] && !(form.own_line[level] && form.top[level]) {
            out.push(BodyLine {
                labels: labels(
                    &mut BTreeMap::new(),
                    Some(CellValue::Text(format!("{item} Total"))),
                ),
                key,
                kind: PivotLine::Subtotal { level: level8 },
                values: true,
            });
        }
        if form.blank[level] {
            out.push(BodyLine {
                key: Vec::new(),
                kind: PivotLine::Blank { level: level8 },
                labels: BTreeMap::new(),
                values: false,
            });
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

        // The lines of the body, in the form each row field asks for.
        let depth = pivot.rows.len();
        let row_fields: Vec<&PivotField> = pivot.rows.iter().map(|f| &pivot.fields[*f]).collect();
        let cols: Vec<u32> = (0..depth)
            .map(|level| pivot.label_place(level).map_or(0, |(col, _)| col))
            .collect();
        let outer = |level: usize| level + 1 < depth;
        let form = RowForm {
            own_line: row_fields.iter().map(|f| f.outline).collect(),
            subtotal: (0..depth)
                .map(|l| outer(l) && row_fields[l].subtotal)
                .collect(),
            // The tabular form has nowhere above a group for its total.
            top: row_fields
                .iter()
                .map(|f| f.subtotal_top && f.outline)
                .collect(),
            blank: (0..depth)
                .map(|l| outer(l) && row_fields[l].blank_row)
                .collect(),
            // A label repeats only in a column of its own.
            repeat: (0..depth)
                .map(|l| outer(l) && row_fields[l].repeat_labels && cols[l + 1] != cols[l])
                .collect(),
            cols,
        };
        let label_cols = form.cols.last().map_or(1, |c| c + 1);
        let mut lines: Vec<BodyLine> = Vec::new();
        lay_lines(
            &row_keys,
            0,
            &form,
            &mut BTreeMap::new(),
            &BTreeMap::new(),
            &mut lines,
        );

        let origin = pivot.range.start;
        let height = header_rows as u64 + lines.len() as u64 + u64::from(pivot.col_grand_totals);
        let width = u64::from(label_cols) + columns.len() as u64;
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
        // The corner and the headings. The compact form heads its label
        // column "Row Labels" and its column items "Column Labels"; the
        // others name each field over its labels.
        let text = |t: &str| CellValue::Text(t.to_owned());
        let mut label_heads: BTreeMap<u32, CellValue> = BTreeMap::new();
        for (level, field) in row_fields.iter().enumerate().rev() {
            let head = if field.is_compact() {
                text("Row Labels")
            } else {
                text(&field.name)
            };
            // A column shared by several fields goes by the first.
            label_heads.insert(form.cols[level], head);
        }
        if !pivot.cols.is_empty() {
            cells.push((at(0, 0), CellValue::Text(pivot.data[0].name.clone())));
            if pivot.fields[pivot.cols[0]].is_compact() {
                cells.push((at(0, label_cols), text("Column Labels")));
            } else {
                for (k, field) in pivot.cols.iter().enumerate() {
                    cells.push((
                        at(0, label_cols + k as u32),
                        text(&pivot.fields[*field].name),
                    ));
                }
            }
        }
        for (col, head) in label_heads {
            cells.push((at(header_rows - 1, col), head));
        }
        for (c, (_, _, heading)) in columns.iter().enumerate() {
            for (r, value) in heading.iter().enumerate() {
                if let Some(value) = value {
                    cells.push((at(r as u32, label_cols + c as u32), value.clone()));
                }
            }
        }
        // The body: each line's labels, and its summaries where it has
        // them.
        for (l, line) in lines.iter().enumerate() {
            let row = header_rows + l as u32;
            for (col, label) in &line.labels {
                cells.push((at(row, *col), label.clone()));
            }
            if !line.values {
                continue;
            }
            for (c, (col_key, data, _)) in columns.iter().enumerate() {
                if let Some(value) = summary(&line.key, col_key, *data) {
                    cells.push((at(row, label_cols + c as u32), value));
                }
            }
        }
        if pivot.col_grand_totals {
            let row = header_rows + lines.len() as u32;
            cells.push((at(row, 0), text("Grand Total")));
            for (c, (col_key, data, _)) in columns.iter().enumerate() {
                if let Some(value) = summary(&[], col_key, *data) {
                    cells.push((at(row, label_cols + c as u32), value));
                }
            }
        }
        let mut line_kinds: Vec<PivotLine> = lines.iter().map(|l| l.kind).collect();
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
            label_cols,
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
                // A change of layout alone (the form, subtotals, grand
                // totals) is written into the file's own definition; one
                // of which fields go where makes a new one.
                if pivot.with_layout_of(&before) != before {
                    pivot.rearranged = true;
                }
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

    /// Every cell of the table, line by line, as shown.
    fn grid(book: &Book, index: usize) -> Vec<Vec<String>> {
        let pivot = &book.pivot_tables()[index];
        let r = pivot.range;
        (r.start.row..=r.end.row)
            .map(|row| {
                (r.start.col..=r.end.col)
                    .map(|col| {
                        book.display(pivot.sheet, CellRef::new(row, col))
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .collect()
    }

    fn lines(expected: &[&[&str]]) -> Vec<Vec<String>> {
        expected
            .iter()
            .map(|l| l.iter().map(|c| (*c).to_owned()).collect())
            .collect()
    }

    /// Lays the fixture's table out with `change` and refreshes it.
    fn laid_out(change: impl FnOnce(&mut PivotTable)) -> (Book, usize) {
        let (mut book, _, index) = book();
        book.arrange_pivot(index, change);
        book.refresh_pivot(index).unwrap();
        (book, index)
    }

    // The grids below are what Excel's documentation describes for each
    // form ("Design the layout and format of a PivotTable"), worked
    // through for the fixture's data; the compact one is Excel's own
    // (pivot.xlsx). The labels and totals of each line follow Excel's
    // conventions as zcel's compact form, checked against Excel, has
    // them.

    #[test]
    fn the_outline_form_gives_each_field_a_column() {
        let (book, index) = laid_out(|p| p.set_layout(PivotLayout::Outline));
        let pivot = &book.pivot_tables()[index];
        assert_eq!(pivot.range, range("A3:E17"));
        assert_eq!((pivot.header_rows, pivot.label_cols), (2, 2));
        assert_eq!(pivot.layout(), Some(PivotLayout::Outline));
        assert_eq!(
            grid(&book, index)[..6],
            lines(&[
                &["Sum of Amount", "", "Quarter", "", ""],
                &["Region", "Product", "Q1", "Q2", "Grand Total"],
                &["North", "", "200", "270", "470"],
                &["", "Apples", "120", "150", "270"],
                &["", "Pears", "80", "90", "170"],
                &["", "Figs", "", "30", "30"],
            ])
        );
        assert_eq!(
            grid(&book, index)[14],
            ["Grand Total", "", "390", "585", "975"]
        );
        // Each label in its own column, so none is indented.
        let sheet = pivot.sheet;
        assert_eq!(book.pivot_look(sheet, at("B6")).unwrap().indent, Some(0));
        assert_eq!(book.pivot_look(sheet, at("C6")).unwrap().indent, None);
        assert_eq!(
            pivot.lines[..2],
            [PivotLine::Item { level: 0 }, PivotLine::Item { level: 1 }]
        );

        // Subtotals at the bottom: the item's line is bare and its total
        // has a line of its own, labelled in the item's column.
        let (book, index) = laid_out(|p| {
            p.set_layout(PivotLayout::Outline);
            p.set_subtotals(PivotSubtotals::Bottom);
        });
        assert_eq!(book.pivot_tables()[index].range, range("A3:E20"));
        assert_eq!(
            grid(&book, index)[2..8],
            lines(&[
                &["North", "", "", "", ""],
                &["", "Apples", "120", "150", "270"],
                &["", "Pears", "80", "90", "170"],
                &["", "Figs", "", "30", "30"],
                &["North Total", "", "200", "270", "470"],
                &["South", "", "", "", ""],
            ])
        );
        assert_eq!(
            book.pivot_tables()[index].lines[4],
            PivotLine::Subtotal { level: 0 }
        );
    }

    #[test]
    fn the_tabular_form_starts_a_group_on_its_first_line() {
        let (book, index) = laid_out(|p| p.set_layout(PivotLayout::Tabular));
        let pivot = &book.pivot_tables()[index];
        assert_eq!(pivot.range, range("A3:E17"));
        assert_eq!(
            grid(&book, index),
            lines(&[
                &["Sum of Amount", "", "Quarter", "", ""],
                &["Region", "Product", "Q1", "Q2", "Grand Total"],
                &["North", "Apples", "120", "150", "270"],
                &["", "Pears", "80", "90", "170"],
                &["", "Figs", "", "30", "30"],
                &["North Total", "", "200", "270", "470"],
                &["South", "Apples", "95", "105", "200"],
                &["", "Pears", "", "110", "110"],
                &["", "Figs", "", "40", "40"],
                &["South Total", "", "95", "255", "350"],
                &["East", "Apples", "70", "", "70"],
                &["", "Pears", "", "60", "60"],
                &["", "Figs", "25", "", "25"],
                &["East Total", "", "95", "60", "155"],
                &["Grand Total", "", "390", "585", "975"],
            ])
        );
        // Subtotals at the top have nowhere to go in this form.
        assert_eq!(pivot.subtotals(), Some(PivotSubtotals::Bottom));

        // Labels repeated, a blank line after each region.
        let (book, index) = laid_out(|p| {
            p.set_layout(PivotLayout::Tabular);
            p.set_repeat_labels(true);
            p.set_blank_rows(true);
        });
        let pivot = &book.pivot_tables()[index];
        assert_eq!(pivot.range, range("A3:E20"));
        assert!(pivot.repeats_labels() && pivot.blank_rows());
        let g = grid(&book, index);
        assert_eq!(
            g[2..8],
            lines(&[
                &["North", "Apples", "120", "150", "270"],
                &["North", "Pears", "80", "90", "170"],
                &["North", "Figs", "", "30", "30"],
                &["North Total", "", "200", "270", "470"],
                &["", "", "", "", ""],
                &["South", "Apples", "95", "105", "200"],
            ])
        );
        assert_eq!(g[17], ["Grand Total", "", "390", "585", "975"]);
        assert_eq!(pivot.lines[4], PivotLine::Blank { level: 0 });

        // No subtotals and no grand totals: just the items.
        let (book, index) = laid_out(|p| {
            p.set_layout(PivotLayout::Tabular);
            p.set_subtotals(PivotSubtotals::Hidden);
            p.row_grand_totals = false;
            p.col_grand_totals = false;
        });
        assert_eq!(book.pivot_tables()[index].range, range("A3:D13"));
        assert_eq!(
            grid(&book, index)[..4],
            lines(&[
                &["Sum of Amount", "", "Quarter", ""],
                &["Region", "Product", "Q1", "Q2"],
                &["North", "Apples", "120", "150"],
                &["", "Pears", "80", "90"],
            ])
        );
        assert_eq!(grid(&book, index)[5], ["South", "Apples", "95", "105"]);
    }

    #[test]
    fn the_compact_form_takes_subtotals_below_and_blank_lines() {
        let (book, index) = laid_out(|p| {
            p.set_subtotals(PivotSubtotals::Bottom);
            p.set_blank_rows(true);
            p.set_repeat_labels(true);
        });
        let pivot = &book.pivot_tables()[index];
        // Repeating labels does nothing where fields share a column.
        assert_eq!(pivot.range, range("A3:D23"));
        assert_eq!(
            grid(&book, index)[1..9],
            lines(&[
                &["Row Labels", "Q1", "Q2", "Grand Total"],
                &["North", "", "", ""],
                &["Apples", "120", "150", "270"],
                &["Pears", "80", "90", "170"],
                &["Figs", "", "30", "30"],
                &["North Total", "200", "270", "470"],
                &["", "", "", ""],
                &["South", "", "", ""],
            ])
        );
        let sheet = pivot.sheet;
        assert_eq!(book.pivot_look(sheet, at("A6")).unwrap().indent, Some(1));
        assert_eq!(book.pivot_look(sheet, at("A9")).unwrap().indent, Some(0));
        assert_eq!(pivot.layout(), Some(PivotLayout::Compact));
        assert_eq!(pivot.subtotals(), Some(PivotSubtotals::Bottom));
    }

    #[test]
    fn mixed_forms_and_more_column_fields_lay_out_per_field() {
        // Region tabular, Product compact under... nothing: two columns,
        // the outer one's first item on its first line.
        let (book, index) = laid_out(|p| {
            p.fields[0].outline = false;
            p.fields[0].compact = false;
        });
        let pivot = &book.pivot_tables()[index];
        assert_eq!(pivot.layout(), None);
        assert_eq!(
            grid(&book, index)[1..3],
            lines(&[
                &["Region", "Row Labels", "Q1", "Q2", "Grand Total"],
                &["North", "Apples", "120", "150", "270"],
            ])
        );

        // Outline form with no column fields and two values.
        let (book, index) = laid_out(|p| {
            p.set_layout(PivotLayout::Outline);
            p.cols.clear();
            p.data.push(DataField {
                field: 4,
                name: "Sum of Units".to_owned(),
                function: Aggregate::Sum,
            });
        });
        assert_eq!(book.pivot_tables()[index].range, range("A3:D16"));
        assert_eq!(
            grid(&book, index)[..3],
            lines(&[
                &["Region", "Product", "Sum of Amount", "Sum of Units"],
                &["North", "", "470", "39"],
                &["", "Apples", "270", "22"],
            ])
        );

        // Tabular with two column fields: each named over its items.
        let (book, index) = laid_out(|p| {
            p.set_layout(PivotLayout::Tabular);
            p.rows = vec![0];
            p.cols = vec![2, 1];
        });
        assert_eq!(
            grid(&book, index)[..4],
            lines(&[
                &[
                    "Sum of Amount",
                    "Quarter",
                    "Product",
                    "",
                    "",
                    "",
                    "",
                    "",
                    "",
                    ""
                ],
                &[
                    "",
                    "Q1",
                    "",
                    "",
                    "Q1 Total",
                    "Q2",
                    "",
                    "",
                    "Q2 Total",
                    "Grand Total"
                ],
                &[
                    "Region", "Apples", "Pears", "Figs", "", "Apples", "Pears", "Figs", "", ""
                ],
                &[
                    "North", "120", "80", "", "200", "150", "90", "30", "270", "470"
                ],
            ])
        );
    }

    #[test]
    fn a_change_of_layout_alone_is_not_a_rearrangement() {
        let (mut book, _, index) = book();
        book.arrange_pivot(index, |p| {
            p.set_layout(PivotLayout::Tabular);
            p.row_grand_totals = false;
        });
        let pivot = &book.pivot_tables()[index];
        assert!(pivot.refreshed && !pivot.rearranged);
        assert!(!pivot.compact && !pivot.outline && !pivot.fields[1].outline);
        book.arrange_pivot(index, |p| p.rows = vec![1]);
        assert!(book.pivot_tables()[index].rearranged);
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
        book.arrange_pivot(index, |p| p.unsupported = Some("it is classic"));
        assert!(matches!(
            book.refresh_pivot(index),
            Err(PivotError::Unsupported(_))
        ));
        book.arrange_pivot(index, |p| {
            p.unsupported = None;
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
