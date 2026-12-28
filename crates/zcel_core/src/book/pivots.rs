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
//! grand total row and column. Several value fields are one more level
//! of the rows or the columns (Excel's "Σ Values"), at any place among
//! the fields there. Filters go above the table. Layouts zcel does not
//! work out (the classic layout, calculated and grouped fields) are
//! refused rather than guessed.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::Book;
use super::drawings::{DrawingId, DrawingKind};
use super::pivot_filters::{PivotLabelFilter, PivotSort, PivotValueFilter, kept_by_value};
use super::pivot_formats::{FormatUndo, PivotFormat};
use super::pivot_groups::FieldGroup;
use super::pivot_items::{self, CalculatedItem, Finest};
use super::pivot_options::{FILTER_STRIDE, PivotOptions, SheetUndo, sort_items};
use crate::{
    CellInput, CellRange, CellRef, CellValue, LineEdit, MAX_COLS, MAX_ROWS, NumberFormat, SheetId,
    formula,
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

    /// The item a file marks a subtotal by this function with (`t="avg"`),
    /// and the start of the flag that asks for it (`avgSubtotal`).
    pub const fn subtotal_name(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Count => "countA",
            Self::Average => "avg",
            Self::Max => "max",
            Self::Min => "min",
            Self::Product => "product",
            Self::CountNumbers => "count",
            Self::StdDev => "stdDev",
            Self::StdDevP => "stdDevP",
            Self::Var => "var",
            Self::VarP => "varP",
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
    /// The source column's heading, which the field reads.
    pub name: String,
    /// What the table calls the field when not its heading (the
    /// `pivotField`'s `name`): "Area" for the column "Region".
    pub caption: Option<String>,
    /// The values it takes, as text, in the order the pivot table lists
    /// them. Refreshing adds ones met since at the end.
    pub items: Vec<String>,
    /// Items left out of the table.
    pub hidden: Vec<String>,
    /// Items whose details are hidden (`sd="0"`): where a field is inside
    /// this one, their line shows their total and nothing under it.
    pub collapsed: Vec<String>,
    /// The order its items are kept in; as they stand without one
    /// (`sortType`, `autoSortScope`).
    pub sort: Option<PivotSort>,
    /// The labels or dates it shows alone, and the items with values it
    /// shows alone (`filters`).
    pub label_filter: Option<PivotLabelFilter>,
    pub value_filter: Option<PivotValueFilter>,
    /// Items the table shows under a name of their own (an item's `n`):
    /// the item, then what it shows.
    pub item_names: Vec<(String, String)>,
    /// Every item is shown, those no record has too, empty ("Show items
    /// with no data", `showAll`).
    pub show_all: bool,
    /// The values the file's cache lists for the field, in its order,
    /// which the file's table names its items by: kept to name them so
    /// in a save.
    pub cache_items: Vec<String>,
    /// Outer levels show a subtotal for each of this field's items.
    pub subtotal: bool,
    /// The functions its subtotals are worked out by, those of
    /// [`Aggregate::ALL`] marked; with none, each value field's own
    /// (Field Settings' Automatic).
    pub functions: SubtotalFunctions,
    /// A page break after each item's group when printed
    /// (`insertPageBreak`).
    pub page_break: bool,
    /// With items hidden by hand, an item the data has anew is shown
    /// (`includeNewItemsInFilter`) rather than hidden with them.
    pub new_items: bool,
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
    /// As a filter, it lets through every item not hidden rather than one
    /// (`multipleItemSelectionAllowed`).
    pub multiple: bool,
    /// Its items are groups of another field's values (or of its own):
    /// dates by month, numbers in ranges, items put together
    /// (`fieldGroup`). Its `cache_items` are then the groups' names.
    pub group: Option<FieldGroup>,
    /// A calculated field: worked out from other fields' sums by this
    /// formula (`cacheField formula`), not read from a column.
    pub formula: Option<String>,
    /// Items worked out from its other items (`calculatedItems`), each
    /// also among its items (and the cache's, in a file Excel made).
    pub calculated_items: Vec<CalculatedItem>,
    /// It is a column of the source (`databaseField`), not a group of
    /// another field's values or a calculated field.
    pub database: bool,
    /// A slicer filters by it, so that the file lists its items though it
    /// is in no area. Only set while a file is written.
    pub sliced: bool,
}

impl Default for PivotField {
    /// A field as Excel makes one: compact, subtotals shown at the top.
    fn default() -> Self {
        Self {
            name: String::new(),
            caption: None,
            items: Vec::new(),
            hidden: Vec::new(),
            collapsed: Vec::new(),
            sort: None,
            label_filter: None,
            value_filter: None,
            item_names: Vec::new(),
            show_all: false,
            cache_items: Vec::new(),
            subtotal: true,
            functions: [false; Aggregate::ALL.len()],
            page_break: false,
            new_items: false,
            outline: true,
            compact: true,
            subtotal_top: true,
            blank_row: false,
            repeat_labels: false,
            multiple: false,
            group: None,
            formula: None,
            calculated_items: Vec::new(),
            database: true,
            sliced: false,
        }
    }
}

impl PivotField {
    /// What the table calls the field: its caption, or its heading.
    pub fn shown_name(&self) -> &str {
        self.caption.as_deref().unwrap_or(&self.name)
    }

    /// What the table shows for `item`: its own name, or the item.
    pub fn item_caption<'a>(&'a self, item: &'a str) -> &'a str {
        self.item_names
            .iter()
            .find(|(i, _)| i == item)
            .map_or(item, |(_, name)| name)
    }

    /// The functions its subtotals go by, none for the automatic one.
    pub fn subtotal_functions(&self) -> Vec<Aggregate> {
        let marked = Aggregate::ALL.into_iter().zip(self.functions);
        marked.filter(|(_, on)| *on).map(|(f, _)| f).collect()
    }

    /// Whether this field's labels are in the compact form: the next
    /// field's go under them in the same column.
    pub const fn is_compact(&self) -> bool {
        self.outline && self.compact
    }

    /// How this field is laid out, as Excel's Field Settings dialog has it.
    pub const fn field_layout(&self) -> FieldLayout {
        FieldLayout {
            form: match (self.outline, self.compact) {
                (true, true) => PivotLayout::Compact,
                (true, false) => PivotLayout::Outline,
                (false, _) => PivotLayout::Tabular,
            },
            subtotals: if !self.subtotal {
                PivotSubtotals::Hidden
            } else if self.subtotal_top {
                PivotSubtotals::Top
            } else {
                PivotSubtotals::Bottom
            },
            blank_row: self.blank_row,
            repeat_labels: self.repeat_labels,
            show_all: self.show_all,
            functions: self.functions,
            page_break: self.page_break,
            new_items: self.new_items,
        }
    }

    /// Lays this field out as `layout` says, writing what Excel's Field
    /// Settings dialog writes: the tabular form leaves the field's
    /// compact flag as it was (it heads the first column "Row Labels"
    /// still), and subtotals hidden keep where they would go.
    pub const fn set_field_layout(&mut self, layout: FieldLayout) {
        match layout.form {
            PivotLayout::Compact => (self.outline, self.compact) = (true, true),
            PivotLayout::Outline => (self.outline, self.compact) = (true, false),
            PivotLayout::Tabular => self.outline = false,
        }
        match layout.subtotals {
            PivotSubtotals::Hidden => self.subtotal = false,
            PivotSubtotals::Top => (self.subtotal, self.subtotal_top) = (true, true),
            PivotSubtotals::Bottom => (self.subtotal, self.subtotal_top) = (true, false),
        }
        self.blank_row = layout.blank_row;
        self.repeat_labels = layout.repeat_labels;
        self.show_all = layout.show_all;
        self.functions = layout.functions;
        self.page_break = layout.page_break;
        self.new_items = layout.new_items;
    }
}

/// Which of [`Aggregate::ALL`] a field's subtotals are worked out by.
pub type SubtotalFunctions = [bool; Aggregate::ALL.len()];

/// One field's layout, as Excel's Field Settings dialog sets it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldLayout {
    pub form: PivotLayout,
    /// Whether the field's items have subtotals, and where: at the top of
    /// each group (the outline and compact forms only) or under it.
    pub subtotals: PivotSubtotals,
    /// A blank line after each item's group.
    pub blank_row: bool,
    /// Each item's label on every line of its group.
    pub repeat_labels: bool,
    /// Items with no data shown too.
    pub show_all: bool,
    /// The functions of its subtotals; none for the automatic one.
    pub functions: SubtotalFunctions,
    /// A page break after each item's group.
    pub page_break: bool,
    /// New items shown where a manual filter hides others.
    pub new_items: bool,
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
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DataField {
    pub field: usize,
    /// What the table calls it: "Sum of Amount".
    pub name: String,
    pub function: Aggregate,
    /// The number format its summaries show in, as the file named it.
    pub num_fmt: Option<PivotNumFmt>,
    /// How its summaries are shown: as they are, or as a share of a
    /// total, a difference, a running total, a rank (`showDataAs`).
    pub show_as: ShowAs,
    /// The field and item the calculation goes by, where it needs them
    /// (`baseField`, `baseItem`).
    pub base_field: usize,
    pub base_item: BaseItem,
}

impl DataField {
    /// Shows the field's summaries as `show_as` says, by `base_field` and
    /// `base_item` where it needs them, as Excel's Value Field Settings
    /// does: a share takes the percentage format (`numFmtId` 10) where the
    /// field had none, and gives it up for a calculation that is no share.
    pub fn set_show_as(&mut self, show_as: ShowAs, base_field: usize, base_item: BaseItem) {
        const PERCENT: u32 = 10;
        let had_percent = self.num_fmt.as_ref().is_some_and(|f| f.id == PERCENT);
        if show_as.is_percentage() && self.num_fmt.is_none() {
            self.num_fmt = Some(PivotNumFmt {
                id: PERCENT,
                code: Some("0.00%".to_owned()),
            });
        } else if !show_as.is_percentage() && had_percent {
            self.num_fmt = None;
        }
        self.show_as = show_as;
        if show_as.needs_field() {
            self.base_field = base_field;
        }
        if show_as.needs_item() {
            self.base_item = base_item;
        }
    }

    /// Shows the summaries with no calculation, compared with nothing.
    pub(super) fn show_as_they_are(&mut self) {
        self.set_show_as(ShowAs::Normal, 0, BaseItem::default());
        (self.base_field, self.base_item) = (0, BaseItem::default());
    }
}

/// What Excel's "Show Values As" does to a value field's summaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShowAs {
    #[default]
    Normal,
    PercentOfTotal,
    PercentOfCol,
    PercentOfRow,
    Percent,
    PercentOfParentRow,
    PercentOfParentCol,
    PercentOfParent,
    Difference,
    PercentDiff,
    RunningTotal,
    PercentOfRunningTotal,
    RankAscending,
    RankDescending,
    Index,
}

impl ShowAs {
    /// In the order Excel's menu lists them.
    pub const ALL: [Self; 15] = [
        Self::Normal,
        Self::PercentOfTotal,
        Self::PercentOfCol,
        Self::PercentOfRow,
        Self::Percent,
        Self::PercentOfParentRow,
        Self::PercentOfParentCol,
        Self::PercentOfParent,
        Self::Difference,
        Self::PercentDiff,
        Self::RunningTotal,
        Self::PercentOfRunningTotal,
        Self::RankAscending,
        Self::RankDescending,
        Self::Index,
    ];

    /// The name a file gives it (`showDataAs`, or for those Excel 2010
    /// added, its extension's `pivotShowAs`).
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::PercentOfTotal => "percentOfTotal",
            Self::PercentOfCol => "percentOfCol",
            Self::PercentOfRow => "percentOfRow",
            Self::Percent => "percent",
            Self::PercentOfParentRow => "percentOfParentRow",
            Self::PercentOfParentCol => "percentOfParentCol",
            Self::PercentOfParent => "percentOfParent",
            Self::Difference => "difference",
            Self::PercentDiff => "percentDiff",
            Self::RunningTotal => "runTotal",
            Self::PercentOfRunningTotal => "percentOfRunningTotal",
            Self::RankAscending => "rankAscending",
            Self::RankDescending => "rankDescending",
            Self::Index => "index",
        }
    }

    pub fn from_file(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.file_name() == name)
    }

    /// Whether the file keeps it in Excel 2010's extension rather than in
    /// `showDataAs`, which has no name for it.
    pub const fn is_extended(self) -> bool {
        matches!(
            self,
            Self::PercentOfParentRow
                | Self::PercentOfParentCol
                | Self::PercentOfParent
                | Self::PercentOfRunningTotal
                | Self::RankAscending
                | Self::RankDescending
        )
    }

    /// What Excel's menu calls it.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "No Calculation",
            Self::PercentOfTotal => "% of Grand Total",
            Self::PercentOfCol => "% of Column Total",
            Self::PercentOfRow => "% of Row Total",
            Self::Percent => "% Of…",
            Self::PercentOfParentRow => "% of Parent Row Total",
            Self::PercentOfParentCol => "% of Parent Column Total",
            Self::PercentOfParent => "% of Parent Total…",
            Self::Difference => "Difference From…",
            Self::PercentDiff => "% Difference From…",
            Self::RunningTotal => "Running Total In…",
            Self::PercentOfRunningTotal => "% Running Total In…",
            Self::RankAscending => "Rank Smallest to Largest…",
            Self::RankDescending => "Rank Largest to Smallest…",
            Self::Index => "Index",
        }
    }

    /// Whether it goes by a base field.
    pub const fn needs_field(self) -> bool {
        matches!(
            self,
            Self::Percent
                | Self::PercentOfParent
                | Self::Difference
                | Self::PercentDiff
                | Self::RunningTotal
                | Self::PercentOfRunningTotal
                | Self::RankAscending
                | Self::RankDescending
        )
    }

    /// Whether it goes by an item of the base field too.
    pub const fn needs_item(self) -> bool {
        matches!(self, Self::Percent | Self::Difference | Self::PercentDiff)
    }

    /// Whether its results are shares, which Excel shows as percentages.
    pub const fn is_percentage(self) -> bool {
        matches!(
            self,
            Self::PercentOfTotal
                | Self::PercentOfCol
                | Self::PercentOfRow
                | Self::Percent
                | Self::PercentOfParentRow
                | Self::PercentOfParentCol
                | Self::PercentOfParent
                | Self::PercentDiff
                | Self::PercentOfRunningTotal
        )
    }
}

/// The item of the base field a calculation compares with: one of its
/// items (by where it is among them), or the one before or after.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseItem {
    Item(usize),
    Previous,
    Next,
}

impl Default for BaseItem {
    /// What a file says when nothing is compared (`baseItem="0"`).
    fn default() -> Self {
        Self::Item(0)
    }
}

impl BaseItem {
    /// What a file writes for "(previous)" and "(next)".
    pub const PREVIOUS: u32 = 1_048_828;
    pub const NEXT: u32 = 1_048_829;

    pub fn from_file(value: u32) -> Self {
        match value {
            Self::PREVIOUS => Self::Previous,
            Self::NEXT => Self::Next,
            n => Self::Item(n as usize),
        }
    }

    pub const fn file_value(self) -> u32 {
        match self {
            Self::Previous => Self::PREVIOUS,
            Self::Next => Self::NEXT,
            Self::Item(n) => n as u32,
        }
    }
}

/// A value field's number format (`dataField numFmtId`): the file's id
/// for it and its code, which the summaries show in. A save keeps a
/// built-in id (below 164) and finds the file's own formats by their code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PivotNumFmt {
    pub id: u32,
    pub code: Option<String>,
}

/// A level of a pivot table's rows or columns: a field, or the value
/// fields as one, each value field an item of it (Excel's "Σ Values").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PivotDim {
    Field(usize),
    Values,
}

/// What a line of a pivot table's body, or a column of it, is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PivotLine {
    /// An item of the field at `level` (0 the outermost).
    Item {
        level: u8,
    },
    /// The subtotal of an item at `level`, by `function` where the field
    /// asks for functions of its own.
    Subtotal {
        level: u8,
        function: Option<Aggregate>,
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
    /// The workbook they are in when it is another, as links call it. zcel
    /// does not read it: the table shows what was last read of it.
    pub book: Option<String>,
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
    /// With several value fields, they are a level of the rows rather
    /// than of the columns (`dataOnRows`)...
    pub data_on_rows: bool,
    /// ...at this place among the fields there, or after them all
    /// (`dataPosition`).
    pub data_position: Option<usize>,
    /// The lines above the table its filters take, as last laid out
    /// (`rowPageCount`), and how many of them are side by side there
    /// (`colPageCount`).
    pub page_rows: u32,
    pub page_cols: u32,
    pub style: PivotStyleInfo,
    /// A total of every row at the right.
    pub row_grand_totals: bool,
    /// A total of every column at the bottom.
    pub col_grand_totals: bool,
    /// The table's columns are fitted to what they show each time it is
    /// worked out (`useAutoFormatting`).
    pub autofit: bool,
    /// The buttons that expand and collapse items are drawn (`showDrill`).
    pub show_buttons: bool,
    /// "Row Labels", "Column Labels" and the fields' names are shown over
    /// the labels, with their filter buttons (`showHeaders`).
    pub show_headers: bool,
    /// Over several value fields side by side, a row says "Values" (Show
    /// the Values Row; `hideValuesRow` when not). With column fields that
    /// row is always there, saying their names too.
    pub values_row: bool,
    /// The classic layout, with drop zones in the grid
    /// (`gridDropZones`): the value field is named over the row labels,
    /// "Total" heads its values, and areas without a field have room.
    pub classic: bool,
    /// The table is worked out again when the file opens
    /// (`refreshOnLoad`, which is its cache's).
    pub refresh_on_open: bool,
    /// A field may have a label filter, a value filter and items hidden
    /// by hand at once (`multipleFieldFilters`); else setting one takes
    /// the others off.
    pub several_filters: bool,
    /// The other settings of PivotTable Options.
    pub options: PivotOptions,
    /// Its cells have the labels merged that `options` asks to merge.
    pub labels_merged: bool,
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
    /// The items each line and column of the body sums, level by level
    /// (a value field by its index), as zcel last laid them out; empty
    /// when read from a file, which says only what kind each one is.
    pub line_keys: Vec<Vec<String>>,
    pub column_keys: Vec<Vec<String>>,
    /// The part the file keeps it in, with its cache's, for a save.
    pub part: Option<String>,
    pub cache_part: Option<String>,
    /// For a copy, the part the file keeps its original in, which a save
    /// makes its own of.
    pub copied_from: Option<String>,
    /// zcel has worked the table out again (or changed its layout) since
    /// the file was read, so the file's own records of it are behind.
    pub refreshed: bool,
    /// Which fields go where has changed since the file was read.
    pub rearranged: bool,
    /// Its cells are elsewhere than the file has them, as it had them.
    pub moved: bool,
    /// Its style or the style's options are not the file's.
    pub restyled: bool,
    /// The value fields' summaries were last shown in number formats of
    /// their own, which a refresh puts back to General when none has one.
    pub value_formats_shown: bool,
    /// Something about the file's table that zcel does not work out
    /// (values listed down the rows, calculated fields, grouping), which
    /// keeps it from being refreshed here.
    pub unsupported: Option<&'static str>,
    /// What the table calls its grand totals (`grandTotalCaption`), its
    /// rows' labels (`rowHeaderCaption`) and its columns'
    /// (`colHeaderCaption`) in place of "Grand Total", "Row Labels" and
    /// "Column Labels".
    pub grand_total_caption: Option<String>,
    pub row_header_caption: Option<String>,
    pub col_header_caption: Option<String>,
    /// Formatting applied to parts of the table, in the file's order.
    pub formats: Vec<PivotFormat>,
    /// The caches of the slicers connected to it, by name.
    pub slicers: Vec<String>,
    /// The caches of the timelines connected to it, by name.
    pub timelines: Vec<String>,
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
            data_on_rows: false,
            data_position: None,
            page_rows: 0,
            page_cols: 0,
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
            autofit: true,
            show_buttons: true,
            show_headers: true,
            values_row: false,
            classic: false,
            refresh_on_open: false,
            several_filters: false,
            options: PivotOptions::default(),
            labels_merged: false,
            compact: true,
            outline: true,
            compact_data: true,
            outline_data: true,
            header_rows: 1,
            label_cols: 1,
            lines: Vec::new(),
            columns: Vec::new(),
            line_keys: Vec::new(),
            column_keys: Vec::new(),
            part: None,
            cache_part: None,
            copied_from: None,
            refreshed: false,
            rearranged: false,
            moved: false,
            restyled: false,
            value_formats_shown: false,
            unsupported: None,
            grand_total_caption: None,
            row_header_caption: None,
            col_header_caption: None,
            formats: Vec::new(),
            slicers: Vec::new(),
            timelines: Vec::new(),
        }
    }

    /// The fields on the rows, in order.
    /// Whether the table has no field on it at all, as it is made before
    /// the first is added: Excel draws a frame around its room.
    pub fn has_no_fields(&self) -> bool {
        self.rows.is_empty()
            && self.cols.is_empty()
            && self.data.is_empty()
            && self.filters.is_empty()
    }

    fn row_fields(&self) -> impl Iterator<Item = &PivotField> {
        self.rows.iter().filter_map(|f| self.fields.get(*f))
    }

    /// Whether the value fields make a level of their own: there are
    /// several of them.
    pub fn values_shown(&self) -> bool {
        self.data.len() > 1
    }

    fn dims(&self, fields: &[usize], values: bool) -> Vec<PivotDim> {
        let mut dims: Vec<PivotDim> = fields.iter().map(|f| PivotDim::Field(*f)).collect();
        if values && self.values_shown() {
            let at = self.data_position.unwrap_or(dims.len()).min(dims.len());
            dims.insert(at, PivotDim::Values);
        }
        dims
    }

    /// The levels of the rows, outermost first.
    pub fn row_dims(&self) -> Vec<PivotDim> {
        self.dims(&self.rows, self.data_on_rows)
    }

    /// The levels of the columns, outermost first.
    pub fn col_dims(&self) -> Vec<PivotDim> {
        self.dims(&self.cols, !self.data_on_rows)
    }

    /// Whether the labels of `dim` are in the compact form. The values
    /// follow the table's `compactData` and `outlineData`.
    pub(super) fn dim_is_compact(&self, dim: PivotDim) -> bool {
        match dim {
            PivotDim::Field(f) => self.fields.get(f).is_some_and(PivotField::is_compact),
            PivotDim::Values => self.compact_data && self.outline_data,
        }
    }

    /// Whether the labels of `dim` are on lines of their own, as in the
    /// compact and outline forms but not the tabular.
    pub(super) fn dim_is_outline(&self, dim: PivotDim) -> bool {
        match dim {
            PivotDim::Field(f) => self.fields.get(f).is_none_or(|f| f.outline),
            PivotDim::Values => self.outline_data,
        }
    }

    /// What heads the labels of `dim` outside the compact form.
    fn dim_name(&self, dim: PivotDim) -> String {
        match dim {
            PivotDim::Field(f) => self
                .fields
                .get(f)
                .map(|f| f.shown_name().to_owned())
                .unwrap_or_default(),
            PivotDim::Values => "Values".to_owned(),
        }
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

    /// Where the labels of the rows' level `level` go: their column,
    /// counted from the table's left, and how far they are indented in
    /// it (by the levels before them sharing the column, each as far as
    /// the table's options say).
    pub fn label_place(&self, level: usize) -> Option<(u32, u8)> {
        let (mut col, mut indent) = (0u32, 0u8);
        for (l, dim) in self.row_dims().into_iter().enumerate().take(level + 1) {
            if l == level {
                return Some((col, indent));
            }
            if let PivotDim::Field(f) = dim
                && self.fields.get(f).is_none()
            {
                return None;
            }
            if self.dim_is_compact(dim) {
                indent = indent.saturating_add(self.options.indent);
            } else {
                col += 1;
                indent = 0;
            }
        }
        None
    }

    /// The cells above the table that show what each of its filters lets
    /// through, each with its field.
    pub fn filter_cells(&self) -> Vec<(CellRef, usize)> {
        let (start, rows) = (self.range.start, self.page_rows);
        let (down, over, places) = self.options.filter_places(self.filters.len());
        // As last laid out: a filter not yet worked out has no cell.
        if (down, over) != (rows, self.page_cols) || start.row < rows + 1 {
            return Vec::new();
        }
        self.filters
            .iter()
            .zip(places)
            .map(|((field, _), (row, col))| {
                let row = start.row - rows - 1 + row;
                let col = start.col + col * FILTER_STRIDE + 1;
                (CellRef::new(row, col), *field)
            })
            .collect()
    }

    /// The cells where Excel puts a button beside a field's heading: over
    /// the row labels (one for each column of them) and over the first
    /// column labels.
    pub fn heading_cells(&self) -> Vec<CellRef> {
        if !self.show_headers {
            return Vec::new();
        }
        let start = self.range.start;
        let last_header = start.row + self.header_rows.saturating_sub(1);
        let rows = (0..self.label_cols)
            .filter(|_| !self.rows.is_empty())
            .map(|i| CellRef::new(last_header, start.col + i));
        let cols =
            (!self.cols.is_empty()).then(|| CellRef::new(start.row, start.col + self.label_cols));
        rows.chain(cols).collect()
    }

    /// The rows above the headings of the outermost column field: the one
    /// with "Column Labels" and the value field's name, which a table with
    /// its headers hidden and nothing else to show there does not have.
    pub fn caption_rows(&self) -> u32 {
        self.header_rows
            .saturating_sub(self.col_dims().len() as u32)
            .min(1)
    }

    /// Whether the items of the level `level` of `dims` can be collapsed:
    /// it is a field, with a field inside it.
    pub fn can_collapse(dims: &[PivotDim], level: usize) -> bool {
        matches!(dims.get(level), Some(PivotDim::Field(_)))
            && dims[level + 1..]
                .iter()
                .any(|d| matches!(d, PivotDim::Field(_)))
    }

    /// The items collapsed at each level of `dims`.
    fn collapsed_in<'a>(&'a self, dims: &[PivotDim]) -> Vec<&'a [String]> {
        dims.iter()
            .enumerate()
            .map(|(level, dim)| match dim {
                PivotDim::Field(f) if Self::can_collapse(dims, level) => {
                    self.fields[*f].collapsed.as_slice()
                }
                _ => &[],
            })
            .collect()
    }

    /// `keys` of the axis `dims` as the table shows them: under a
    /// collapsed item the fields inside it left out ([`PIVOT_FOLDED`]
    /// where a level of value fields is inside them), each key once.
    fn folded(&self, dims: &[PivotDim], keys: &[Vec<String>]) -> Vec<Vec<String>> {
        let collapsed = self.collapsed_in(dims);
        let mut out: Vec<Vec<String>> = Vec::with_capacity(keys.len());
        let mut met: HashSet<Vec<String>> = HashSet::new();
        for key in keys {
            let mut key = key.clone();
            if let Some(level) = (0..key.len()).find(|l| collapsed[*l].contains(&key[*l])) {
                for (item, dim) in key.iter_mut().zip(dims).skip(level + 1) {
                    if matches!(dim, PivotDim::Field(_)) {
                        PIVOT_FOLDED.clone_into(item);
                    }
                }
                while key.last().is_some_and(|i| i == PIVOT_FOLDED) {
                    key.pop();
                }
                if !met.insert(key.clone()) {
                    continue;
                }
            }
            out.push(key);
        }
        out
    }

    /// Whether the filter on `field` keeps any item out.
    pub fn filters_out(&self, field: usize) -> bool {
        self.filters
            .iter()
            .any(|(f, item)| *f == field && item.is_some())
            || self.fields.get(field).is_some_and(PivotField::is_filtered)
    }

    /// This table with the layout of `other`: its form, subtotals,
    /// repeated labels, blank lines, grand totals and the items its
    /// filters let through.
    fn with_layout_of(&self, other: &Self) -> Self {
        let mut out = self.clone();
        out.compact = other.compact;
        out.outline = other.outline;
        out.compact_data = other.compact_data;
        out.outline_data = other.outline_data;
        out.row_grand_totals = other.row_grand_totals;
        out.col_grand_totals = other.col_grand_totals;
        out.autofit = other.autofit;
        out.show_buttons = other.show_buttons;
        out.show_headers = other.show_headers;
        out.values_row = other.values_row;
        out.classic = other.classic;
        out.refresh_on_open = other.refresh_on_open;
        out.several_filters = other.several_filters;
        out.options.clone_from(&other.options);
        // Which item a filter lets through is the filter's own setting.
        for ((field, item), (other_field, other_item)) in out.filters.iter_mut().zip(&other.filters)
        {
            if field == other_field {
                item.clone_from(other_item);
            }
        }
        for (field, from) in out.fields.iter_mut().zip(&other.fields) {
            field.subtotal = from.subtotal;
            field.outline = from.outline;
            field.compact = from.compact;
            field.subtotal_top = from.subtotal_top;
            field.blank_row = from.blank_row;
            field.repeat_labels = from.repeat_labels;
            field.show_all = from.show_all;
            field.functions = from.functions;
            field.page_break = from.page_break;
            field.new_items = from.new_items;
            field.collapsed.clone_from(&from.collapsed);
            field.sort.clone_from(&from.sort);
            field.label_filter.clone_from(&from.label_filter);
            field.value_filter.clone_from(&from.value_filter);
        }
        out
    }
}

/// How the levels of the rows are laid out, outermost first.
struct RowForm {
    /// The column of each level's labels.
    cols: Vec<u32>,
    /// An item has a line of its own above its group.
    own_line: Vec<bool>,
    /// An item's group has a subtotal...
    subtotal: Vec<bool>,
    /// ...on the item's own line rather than under the group...
    top: Vec<bool>,
    /// ...or one for each value field, the values being a level below.
    split: Vec<bool>,
    /// A blank line after an item's group.
    blank: Vec<bool>,
    /// An item's label is repeated on the lines of its group.
    repeat: Vec<bool>,
    /// The level is the value fields: its items are their indexes.
    values: Vec<bool>,
    /// The items of each level shown without what is under them.
    collapsed: Vec<Vec<String>>,
    /// The functions of each level's subtotals, none for the automatic.
    functions: Vec<Vec<Aggregate>>,
    /// The value fields' names, and those of the fields they sum.
    names: Vec<String>,
    sources: Vec<String>,
    /// The items each level shows under names of their own.
    item_names: Vec<Vec<(String, String)>>,
}

impl RowForm {
    /// The label of `item` at `level`.
    fn label(&self, level: usize, item: &str) -> CellValue {
        if self.values[level] {
            let name = item.parse::<usize>().ok().and_then(|d| self.names.get(d));
            CellValue::Text(name.cloned().unwrap_or_default())
        } else {
            match self.item_names[level].iter().find(|(i, _)| i == item) {
                Some((_, name)) => CellValue::Text(name.clone()),
                None => item_value(item),
            }
        }
    }

    /// What `item` at `level` is called in its totals: "North Total".
    fn total_name<'a>(&'a self, level: usize, item: &'a str) -> &'a str {
        self.item_names[level]
            .iter()
            .find(|(i, _)| i == item)
            .map_or(item, |(_, name)| name)
    }
}

/// A line of a pivot table's body as refreshing lays it out.
struct BodyLine {
    /// The row items it sums, level by level.
    key: Vec<String>,
    kind: PivotLine,
    /// The labels on it, by column.
    labels: BTreeMap<u32, CellValue>,
    /// It shows the summaries of `key`...
    values: bool,
    /// ...of this value field, where its key does not say...
    data: Option<usize>,
    /// ...by this function rather than the value field's own.
    function: Option<Aggregate>,
}

/// The totals of `item`: "North Total", or "North Sum of Amount" for each
/// of the value fields `names` where they are a level inside it (`each`);
/// by functions of their own, "North Average", or "North Average of
/// Amount" for each value field, `sources` the fields those sum.
fn total_lines(
    item: &str,
    functions: &[Aggregate],
    each: Option<(&[String], &[String])>,
) -> Vec<(Option<usize>, Option<Aggregate>, String)> {
    let Some((names, sources)) = each else {
        if functions.is_empty() {
            return vec![(None, None, format!("{item} Total"))];
        }
        let one = |f: &Aggregate| (None, Some(*f), format!("{item} {}", f.label()));
        return functions.iter().map(one).collect();
    };
    if functions.is_empty() {
        let one = |(d, name): (usize, &String)| (Some(d), None, format!("{item} {name}"));
        return names.iter().enumerate().map(one).collect();
    }
    functions
        .iter()
        .flat_map(|f| {
            sources.iter().enumerate().map(move |(d, name)| {
                let text = format!("{item} {} of {name}", f.label());
                (Some(d), Some(*f), text)
            })
        })
        .collect()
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
        if item == PIVOT_FOLDED {
            // A field inside a collapsed item: the values further in.
            lay_lines(group, level + 1, form, carried, repeated, out);
            continue;
        }
        let collapsed = form.collapsed[level].contains(item);
        let key = group[0][..=level].to_vec();
        let col = form.cols[level];
        let level8 = level as u8;
        let own = form.label(level, item);
        // The labels of a line: those waiting, those repeated, its own.
        let labels = |carried: &mut BTreeMap<u32, CellValue>, own: Option<CellValue>| {
            let mut labels = repeated.clone();
            labels.append(carried);
            if let Some(own) = own {
                labels.insert(col, own);
            }
            labels
        };
        let blank = || BodyLine {
            key: Vec::new(),
            kind: PivotLine::Blank { level: level8 },
            labels: BTreeMap::new(),
            values: false,
            data: None,
            function: None,
        };
        if group[0].len() == level + 1 {
            out.push(BodyLine {
                key,
                kind: PivotLine::Item { level: level8 },
                labels: labels(carried, Some(own)),
                values: true,
                data: None,
                function: None,
            });
            if level + 1 < depth && form.blank[level] {
                out.push(blank());
            }
            continue;
        }
        let mut inner = repeated.clone();
        if form.repeat[level] {
            inner.insert(col, own.clone());
        }
        if form.own_line[level] {
            out.push(BodyLine {
                key: key.clone(),
                kind: PivotLine::Item { level: level8 },
                labels: labels(carried, Some(own)),
                values: form.subtotal[level] && form.top[level],
                data: None,
                function: form.functions[level]
                    .first()
                    .copied()
                    .filter(|_| !collapsed),
            });
        } else {
            carried.insert(col, own);
        }
        lay_lines(group, level + 1, form, carried, &inner, out);
        if form.subtotal[level] && !collapsed && !(form.own_line[level] && form.top[level]) {
            // One total, or one for each function and value field.
            let each = form.split[level].then_some((&form.names[..], &form.sources[..]));
            let item = form.total_name(level, item);
            for (data, function, text) in total_lines(item, &form.functions[level], each) {
                out.push(BodyLine {
                    labels: labels(&mut BTreeMap::new(), Some(CellValue::Text(text))),
                    key: key.clone(),
                    kind: PivotLine::Subtotal {
                        level: level8,
                        function,
                    },
                    values: true,
                    data,
                    function,
                });
            }
        }
        if form.blank[level] {
            out.push(blank());
        }
    }
}

/// The summary of a value field over the records whose row and column
/// items start with those given.
type SumOf<'a> = dyn Fn(&[String], &[String]) -> Option<CellValue> + 'a;

/// What "Show Values As" works a cell out from: where it is (its row and
/// column items, fields only), its summary, and how to sum others.
struct ShowContext<'a> {
    rows: &'a [usize],
    cols: &'a [usize],
    r: &'a [String],
    c: &'a [String],
    value: Option<CellValue>,
    /// The summary of the value field over other row and column items.
    sum: &'a SumOf<'a>,
    /// The items of a field the table shows, in order.
    items: &'a dyn Fn(usize) -> Vec<String>,
    /// All the items of a field, which a base item is named by.
    base_items: &'a dyn Fn(usize) -> Vec<String>,
}

fn number_of(value: Option<&CellValue>) -> Option<f64> {
    match value {
        Some(CellValue::Number(n)) => Some(*n),
        _ => None,
    }
}

/// `a / b` as a pivot table shows it: `#DIV/0!` over nothing.
fn share(a: f64, b: Option<f64>) -> CellValue {
    match b {
        Some(b) if b != 0. => CellValue::Number(a / b),
        _ => CellValue::Error(crate::CellError::Div0),
    }
}

/// What a cell of value field `field` shows as its "Show Values As"
/// asks, Excel's way. An error summary stays the error; a cell with no
/// summary stays empty.
fn show_as(field: &DataField, cx: &ShowContext<'_>) -> Option<CellValue> {
    // A cell with no records counts as 0 (Excel shows "0.00%" there),
    // but for the calculations that compare it with an item, where it is
    // `#NULL!`, and for ranks, where it stays empty.
    let empty = cx.value.is_none();
    let value = cx.value.clone().unwrap_or(CellValue::Number(0.));
    let CellValue::Number(v) = value else {
        return Some(value);
    };
    if empty
        && matches!(
            field.show_as,
            ShowAs::RankAscending | ShowAs::RankDescending
        )
    {
        return None;
    }
    let sum = |r: &[String], c: &[String]| number_of((cx.sum)(r, c).as_ref());
    let na = CellValue::Error(crate::CellError::NA);
    // Where the base field is: on the rows or the columns, at a level.
    let base = field.base_field;
    let axis = if let Some(at) = cx.rows.iter().position(|f| *f == base) {
        Some((true, at))
    } else {
        cx.cols
            .iter()
            .position(|f| *f == base)
            .map(|at| (false, at))
    };
    // The cell's items with the base field's set to `item`.
    let moved = |item: &str| -> (Vec<String>, Vec<String>) {
        let (mut r, mut c) = (cx.r.to_vec(), cx.c.to_vec());
        if let Some((rows, at)) = axis {
            let key = if rows { &mut r } else { &mut c };
            key[at] = item.to_owned();
        }
        (r, c)
    };
    // The cell's item of the base field, where it has one.
    let own = axis
        .and_then(|(rows, at)| if rows { cx.r.get(at) } else { cx.c.get(at) })
        .filter(|i| *i != PIVOT_ANY);
    Some(match field.show_as {
        ShowAs::Normal => value,
        ShowAs::PercentOfTotal => share(v, sum(&[], &[])),
        ShowAs::PercentOfRow => share(v, sum(cx.r, &[])),
        ShowAs::PercentOfCol => share(v, sum(&[], cx.c)),
        ShowAs::Index => {
            let total = sum(&[], &[]).unwrap_or(0.);
            let row = sum(cx.r, &[]).unwrap_or(0.);
            let col = sum(&[], cx.c).unwrap_or(0.);
            // In Excel's order, which its last digit follows.
            share(v / col, Some(row / total))
        }
        ShowAs::PercentOfParentRow => {
            let parent = &cx.r[..cx.r.len().saturating_sub(1)];
            share(v, sum(parent, cx.c))
        }
        ShowAs::PercentOfParentCol => {
            let parent = &cx.c[..cx.c.len().saturating_sub(1)];
            share(v, sum(cx.r, parent))
        }
        ShowAs::PercentOfParent => {
            let Some((rows, at)) = axis else {
                return Some(na);
            };
            let key = if rows { cx.r } else { cx.c };
            if key.len() <= at {
                return None;
            }
            let parent = &key[..=at];
            if rows {
                share(v, sum(parent, cx.c))
            } else {
                share(v, sum(cx.r, parent))
            }
        }
        ShowAs::Percent | ShowAs::Difference | ShowAs::PercentDiff => {
            let Some(own) = own else {
                return if axis.is_some() { None } else { Some(na) };
            };
            let shown = (cx.items)(base);
            let at = shown.iter().position(|i| i == own);
            let item = match field.base_item {
                BaseItem::Item(n) => (cx.base_items)(base).get(n).cloned(),
                BaseItem::Previous => match at {
                    Some(0) | None => Some(own.clone()),
                    Some(at) => shown.get(at - 1).cloned(),
                },
                BaseItem::Next => match at {
                    Some(at) if at + 1 < shown.len() => shown.get(at + 1).cloned(),
                    _ => Some(own.clone()),
                },
            };
            let Some(item) = item else {
                return Some(na);
            };
            let same = item == *own;
            let (r, c) = moved(&item);
            let b = sum(&r, &c);
            let null = CellValue::Error(crate::CellError::Null);
            // Compared with an item, a cell with no records is `#NULL!`
            // and one whose item has none is empty, as Excel has them.
            match field.show_as {
                ShowAs::Difference if same => return None,
                ShowAs::Difference => CellValue::Number(v - b.unwrap_or(0.)),
                ShowAs::Percent if same && empty => return None,
                ShowAs::Percent if empty => null,
                ShowAs::Percent => share(v, Some(b?)),
                _ if same => return None,
                _ if empty => null,
                _ => {
                    let b = b?;
                    share(v - b, Some(b))
                }
            }
        }
        ShowAs::RunningTotal | ShowAs::PercentOfRunningTotal => {
            let Some(own) = own else {
                return if axis.is_some() { None } else { Some(na) };
            };
            let shown = (cx.items)(base);
            let upto = shown.iter().position(|i| i == own).map_or(0, |at| at + 1);
            let running: f64 = shown[..upto]
                .iter()
                .filter_map(|item| {
                    let (r, c) = moved(item);
                    sum(&r, &c)
                })
                .sum();
            if field.show_as == ShowAs::RunningTotal {
                CellValue::Number(running)
            } else {
                let all: f64 = shown
                    .iter()
                    .filter_map(|item| {
                        let (r, c) = moved(item);
                        sum(&r, &c)
                    })
                    .sum();
                share(running, Some(all))
            }
        }
        ShowAs::RankAscending | ShowAs::RankDescending => {
            if own.is_none() {
                return if axis.is_some() { None } else { Some(na) };
            }
            let others: Vec<f64> = (cx.items)(base)
                .iter()
                .filter_map(|item| {
                    let (r, c) = moved(item);
                    sum(&r, &c)
                })
                .collect();
            let ahead = others
                .iter()
                .filter(|o| {
                    if field.show_as == ShowAs::RankAscending {
                        **o < v
                    } else {
                        **o > v
                    }
                })
                .count();
            CellValue::Number(ahead as f64 + 1.)
        }
    })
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

/// The room a table with no fields on it keeps, as Excel's does.
const EMPTY_ROWS: u64 = 18;
const EMPTY_COLS: u64 = 3;
/// The room the classic layout keeps for values with no row field, and
/// with no column nor value field.
const ZONE_ROWS: u64 = 13;
const ZONE_COLS: u64 = 6;

/// What a line's key holds for a field inside a collapsed item, where a
/// value field further in follows it: no item's text.
pub const PIVOT_FOLDED: &str = "\u{0}";

/// What the key of a total of an innermost item holds for the fields
/// around it, whose items it sums over whichever they are: no item's text.
pub const PIVOT_ANY: &str = "\u{1}";

/// Whether `text`, of a line's key, is an item.
pub(super) fn is_pivot_item(text: &str) -> bool {
    text != PIVOT_FOLDED && text != PIVOT_ANY
}

/// Whether a record's items `key` are those a line's items `of` sum.
fn sums(of: &[String], key: &[String]) -> bool {
    of.len() <= key.len() && of.iter().zip(key).all(|(o, k)| o == k || o == PIVOT_ANY)
}

/// What refreshing a table puts on the sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct PivotOutput {
    pub range: CellRange,
    pub cells: Vec<(CellRef, CellValue)>,
    pub header_rows: u32,
    pub label_cols: u32,
    /// The lines above the table its filters take, and how many of them
    /// are side by side there.
    pub page_rows: u32,
    pub page_cols: u32,
    /// Each field's items as they are now.
    pub items: Vec<Vec<String>>,
    pub lines: Vec<PivotLine>,
    pub columns: Vec<PivotLine>,
    /// What each line and column sums, as [`PivotTable::line_keys`].
    pub line_keys: Vec<Vec<String>>,
    pub column_keys: Vec<Vec<String>>,
    /// The number format of each run of summaries, where a value field
    /// has one.
    pub value_formats: Vec<(CellRange, NumberFormat)>,
    /// The records the table sums: the items of their row fields and
    /// column fields, and their row in the source.
    pub(super) records: Vec<(Vec<String>, Vec<String>, u32)>,
}

/// The cells above a table at `range` that its filters take in `rows`
/// lines and `cols` columns of them: each its name and its item side by
/// side, a column left blank between two and a line under them all.
pub(super) fn page_area(range: CellRange, rows: u32, cols: u32) -> Option<CellRange> {
    let top = range.start.row.checked_sub(rows + 1)?;
    (rows > 0).then(|| {
        CellRange::new(
            CellRef::new(top, range.start.col),
            CellRef::new(
                top + rows - 1,
                range.start.col + cols.max(1) * FILTER_STRIDE - 2,
            ),
        )
    })
}

/// Every pivot table of a book, kept to undo a change to them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PivotSnapshot(
    Vec<PivotTable>,
    Vec<(SheetId, Vec<(CellRange, NumberFormat)>)>,
    Vec<FormatUndo>,
    /// The charts of the tables, on whichever sheet.
    Vec<(SheetId, DrawingId, DrawingKind)>,
    /// The merged cells and print titles of the tables' sheets.
    Vec<SheetUndo>,
);

impl PivotSnapshot {
    /// The pivot tables as they were.
    pub fn tables(&self) -> &[PivotTable] {
        &self.0
    }
}

/// A record that passed the filters: the items of its row fields, those
/// of its column fields, and its row in the source.
type Record = (Vec<String>, Vec<String>, u32);

/// A value as a pivot item names it.
pub(super) fn item_text(value: Option<&CellValue>) -> String {
    match value {
        None => "(blank)".to_owned(),
        Some(CellValue::Text(t)) if t.is_empty() => "(blank)".to_owned(),
        Some(CellValue::Text(t)) => t.clone(),
        Some(CellValue::Number(n)) => crate::format_general(*n),
        Some(CellValue::Bool(b)) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        Some(CellValue::Error(e)) => e.to_string(),
        Some(CellValue::Picture(p)) => p.label().to_owned(),
    }
}

/// The order Excel first sorts a field's items in: numbers up, then text
/// A to Z (case aside), then FALSE and TRUE, then the blank.
pub(super) fn item_order(a: &str, b: &str) -> std::cmp::Ordering {
    let rank = |text: &str| match item_value(text) {
        _ if text == "(blank)" => (3, 0.0),
        _ if matches!(text, "TRUE" | "FALSE") => (2, 0.0),
        CellValue::Number(n) => (0, n),
        _ => (1, 0.0),
    };
    let ((ra, na), (rb, nb)) = (rank(a), rank(b));
    ra.cmp(&rb)
        .then(na.total_cmp(&nb))
        .then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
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
    pub(super) fn pivot_source(&self, pivot: &PivotTable) -> Option<(SheetId, CellRange)> {
        self.pivot_source_cells(&pivot.source, pivot.sheet)
    }

    /// The sheet and cells `source` names, for a pivot table on `on`: a
    /// table's or a defined name's, or the range it gives.
    pub fn pivot_source_cells(
        &self,
        source: &PivotSource,
        on: SheetId,
    ) -> Option<(SheetId, CellRange)> {
        if source.book.is_some() {
            return None;
        }
        if let Some(name) = &source.name {
            if let Some(table) = self
                .tables
                .iter()
                .find(|t| t.name.eq_ignore_ascii_case(name))
            {
                // Its records end where its totals begin.
                let mut range = table.range;
                range.end.row -= table.totals_rows.min(range.end.row - range.start.row);
                return Some((table.sheet, range));
            }
            return self.name_target(on, name);
        }
        let sheet = match &source.sheet {
            Some(name) => self.sheet_by_name(name)?,
            None => on,
        };
        Some((sheet, source.range?))
    }

    /// The headings of the data at `source` as its fields' names: one met
    /// again, whatever its case, takes the first number from 2 that makes
    /// it another ("Amount2"), as Excel names them.
    pub(super) fn pivot_headings(&self, sheet: SheetId, source: CellRange) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let mut taken: HashSet<String> = HashSet::new();
        for col in source.start.col..=source.end.col {
            let heading = item_text(self.get(sheet, CellRef::new(source.start.row, col)));
            let mut name = heading.clone();
            let mut n = 2;
            while !taken.insert(name.to_lowercase()) {
                name = format!("{heading}{n}");
                n += 1;
            }
            names.push(name);
        }
        names
    }

    /// The column of the data at `source` that field `name` reads.
    pub(super) fn pivot_column(
        &self,
        sheet: SheetId,
        source: CellRange,
        name: &str,
    ) -> Option<u32> {
        self.pivot_headings(sheet, source)
            .iter()
            .position(|h| h.eq_ignore_ascii_case(name))
            .map(|at| source.start.col + at as u32)
    }

    /// What a pivot table shows, worked out from its source as it is now.
    pub fn pivot_output(&self, index: usize) -> Result<PivotOutput, PivotError> {
        let pivot = self.pivots.get(index).ok_or(PivotError::NoSuchTable)?;
        if let Some(why) = pivot.unsupported {
            return Err(PivotError::Unsupported(why));
        }
        let (source_sheet, source) = self.pivot_source(pivot).ok_or(PivotError::NoSource)?;
        // Each field's column in the source, by its header.
        let headers = self.pivot_headings(source_sheet, source);
        // A field grouping another's values reads that one's column.
        let source_of = |field: usize| -> usize {
            match pivot.fields.get(field).and_then(|f| f.group.as_ref()) {
                Some(group) if group.base != field => group.base,
                _ => field,
            }
        };
        let column = |field: usize| -> Result<u32, PivotError> {
            let field = source_of(field);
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
        // A calculated field has no column: it is worked out from the
        // fields its formula names.
        let calculated = |field: usize| pivot.fields.get(field).and_then(|f| f.formula.as_deref());
        let data_cols: Vec<Option<u32>> = pivot
            .data
            .iter()
            .map(|d| match calculated(d.field) {
                Some(_) => Ok(None),
                None => column(d.field).map(Some),
            })
            .collect::<Result<_, _>>()?;
        // The columns of the fields calculated fields name, by name,
        // through the calculated fields they name too.
        let mut named_cols: Vec<(String, u32)> = Vec::new();
        for d in &pivot.data {
            let Some(formula) = calculated(d.field) else {
                continue;
            };
            for name in super::pivot_calc::data_fields_named(pivot, formula) {
                if let Some(f) = pivot
                    .fields
                    .iter()
                    .position(|f| f.name.eq_ignore_ascii_case(&name))
                {
                    named_cols.push((name, column(f)?));
                }
            }
        }
        // Calculated items on the rows or columns: the cells are worked
        // out from the finest ones up, as Excel works them
        // (`pivot_items`), which an average cannot be.
        let itemised = pivot
            .rows
            .iter()
            .chain(&pivot.cols)
            .any(|f| !pivot.fields[*f].calculated_items.is_empty());
        if itemised
            && pivot
                .data
                .iter()
                .any(|d| !pivot_items::takes_calculated_items(d.function))
        {
            return Err(PivotError::Unsupported(
                "a value field with calculated items is an average or a deviation",
            ));
        }
        let filter_cols: Vec<(u32, &Option<String>, usize)> = pivot
            .filters
            .iter()
            .map(|(f, item)| Ok((column(*f)?, item, *f)))
            .collect::<Result<_, PivotError>>()?;
        let timed = pivot.timed_fields(&self.timeline_caches).into_iter();
        let sliced: Vec<(usize, u32)> = pivot
            .sliced_fields(&self.slicer_caches)
            .into_iter()
            .chain(timed)
            .filter(|f| {
                let placed = pivot.rows.contains(f) || pivot.cols.contains(f);
                !placed && !pivot.filters.iter().any(|(at, _)| at == f)
            })
            .map(|f| Ok((f, column(f)?)))
            .collect::<Result<_, PivotError>>()?;

        // The date filters that go by the records' own dates, with the
        // columns those are in.
        let today = self.today_for_pivots(pivot);
        let dated: Vec<(usize, u32)> = (0..pivot.fields.len())
            .filter(|f| self.filters_records(pivot, *f))
            .map(|f| Ok((f, column(f)?)))
            .collect::<Result<_, PivotError>>()?;

        // Each field's items: the ones it had, then new ones as met.
        let mut items: Vec<Vec<String>> = pivot.fields.iter().map(|f| f.items.clone()).collect();
        let last_row = self
            .used_range(source_sheet)
            .map_or(source.start.row, |u| u.end.row)
            .min(source.end.row);
        // An item the data has anew is hidden where a manual filter hides
        // others, unless the field takes new ones in.
        let hides = |field: usize, item: &str| {
            let f = &pivot.fields[field];
            f.hidden.iter().any(|i| i == item)
                || (!f.hidden.is_empty() && !f.new_items && !f.items.iter().any(|i| i == item))
        };
        let mut note = |field: usize, text: &str| {
            if !items[field].iter().any(|i| i == text) {
                items[field].push(text.to_owned());
            }
        };
        // The records that pass the filters, as the items of their row
        // and column fields and their row in the source.
        let mut records: Vec<Record> = Vec::new();
        // With calculated items, every record that passes the filters,
        // hidden items' too, which the items' formulas read.
        let mut every: Vec<Record> = Vec::new();
        for row in source.start.row + 1..=last_row {
            // A field's item for the record: its value, or the group its
            // value goes in.
            let text = |field: usize, col: u32| {
                pivot.item_of(field, self.get(source_sheet, CellRef::new(row, col)))
            };
            let keys = |fields: &[usize], cols: &[u32]| -> Vec<String> {
                fields.iter().zip(cols).map(|(f, c)| text(*f, *c)).collect()
            };
            let (r, c) = (keys(&pivot.rows, &row_cols), keys(&pivot.cols, &col_cols));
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
                let value = text(*field, *col);
                note(*field, &value);
                // Set to an item, a filter lets that one through; else
                // every item it does not hide.
                passes &= match item {
                    Some(i) => *i == value,
                    None => !hides(*field, &value),
                };
            }
            // A slicer's field filters the table from off its areas too.
            for (field, col) in &sliced {
                let value = text(*field, *col);
                note(*field, &value);
                passes &= !hides(*field, &value);
            }
            passes &= dated.iter().all(|(field, col)| {
                let value = self.get(source_sheet, CellRef::new(row, *col));
                pivot.fields[*field].date_passes(value, today, self.date_system())
            });
            let hidden = |fields: &[usize], keys: &[String]| {
                fields.iter().zip(keys).any(|(f, k)| hides(*f, k))
            };
            if passes && itemised {
                every.push((r.clone(), c.clone(), row));
            }
            if passes && !hidden(&pivot.rows, &r) && !hidden(&pivot.cols, &c) {
                records.push((r, c, row));
            }
        }
        for field in pivot.rows.iter().chain(&pivot.cols) {
            for calc in &pivot.fields[*field].calculated_items {
                note(*field, &calc.name);
            }
        }
        // A field first put on an axis, whose values nothing listed yet,
        // takes them in the order Excel gives them then: numbers up, then
        // text A to Z, then the blank.
        let custom = self.lists_of(pivot);
        for (field, list) in items.iter_mut().enumerate() {
            let f = &pivot.fields[field];
            if f.items.is_empty() && f.cache_items.is_empty() {
                sort_items(list, &str::to_owned, custom);
            }
        }
        // Fields kept in the order of their labels.
        for (list, field) in items.iter_mut().zip(&pivot.fields) {
            field.sort_labels(list, custom);
        }
        // The items filters by label leave out: of the fields on the rows
        // and columns, whose filters they are.
        let left_out: Vec<Vec<String>> = items
            .iter()
            .zip(&pivot.fields)
            .enumerate()
            .map(|(at, (list, field))| {
                let on_axis = pivot.rows.contains(&at) || pivot.cols.contains(&at);
                let by_items = on_axis && !dated.iter().any(|(f, _)| *f == at);
                list.iter()
                    .filter(|i| by_items && !field.label_passes(i, today, self.date_system()))
                    .cloned()
                    .collect()
            })
            .collect();
        let is_out =
            |field: usize, item: &String| hides(field, item) || left_out[field].contains(item);
        records.retain(|(r, c, _)| {
            let mut both = pivot.rows.iter().zip(r).chain(pivot.cols.iter().zip(c));
            !both.any(|(f, i)| left_out[*f].contains(i))
        });
        // Where an item comes in its field's order.
        let rank = |field: usize, text: &str| {
            items[field]
                .iter()
                .position(|i| i == text)
                .unwrap_or(usize::MAX)
        };
        let row_dims = pivot.row_dims();
        let col_dims = pivot.col_dims();
        let values_on = |dims: &[PivotDim]| dims.iter().position(|d| *d == PivotDim::Values);
        let (values_row, values_col) = (values_on(&row_dims), values_on(&col_dims));
        // The keys of an axis, level by level, in order: each different
        // set of its fields' items among the records, and with the values
        // a level of it, each of those once for each value field (its
        // index the item).
        // The keys calculated items add to an axis of `fields`: each key
        // of the records' with an item of a field replaced by each of that
        // field's calculated items, but for those with an item hidden.
        let is_calc = |field: usize, item: &str| {
            pivot.fields[field]
                .calculated_items
                .iter()
                .any(|c| c.name == item)
        };
        let calc_keys = |fields: &[usize], pick: &dyn Fn(&Record) -> &Vec<String>| {
            let mut keys: Vec<Vec<String>> = every.iter().map(|r| pick(r).clone()).collect();
            keys.sort();
            keys.dedup();
            for (at, field) in fields.iter().enumerate() {
                let calcs = &pivot.fields[*field].calculated_items;
                if calcs.is_empty() {
                    continue;
                }
                let more: Vec<Vec<String>> = keys
                    .iter()
                    .flat_map(|k| {
                        calcs.iter().map(move |c| {
                            let mut k = k.clone();
                            k[at].clone_from(&c.name);
                            k
                        })
                    })
                    .collect();
                keys.extend(more);
                keys.sort();
                keys.dedup();
            }
            keys.retain(|k| {
                let mut both = fields.iter().zip(k);
                both.clone().any(|(f, i)| is_calc(*f, i)) && !both.any(|(f, i)| is_out(*f, i))
            });
            keys
        };
        let row_calc = calc_keys(&pivot.rows, &|r| &r.0);
        let col_calc = calc_keys(&pivot.cols, &|r| &r.1);
        // The keys of an axis by its fields alone, level by level: each
        // different set of their items among the records.
        let field_keys =
            |fields: &[usize], pick: &dyn Fn(&Record) -> &Vec<String>, extra: &[Vec<String>]| {
                let mut keys: Vec<Vec<String>> = records.iter().map(|r| pick(r).clone()).collect();
                keys.extend(extra.iter().cloned());
                keys.sort();
                keys.dedup();
                // Fields that show their items with no data show every one
                // of them under each item above: from the first of the
                // innermost fields that all do.
                let from = fields.len()
                    - fields
                        .iter()
                        .rev()
                        .take_while(|f| pivot.fields[**f].show_all)
                        .count();
                if from < fields.len() {
                    let mut prefixes: Vec<Vec<String>> =
                        keys.iter().map(|k| k[..from].to_vec()).collect();
                    prefixes.dedup();
                    for field in &fields[from..] {
                        let shown: Vec<&String> = items[*field]
                            .iter()
                            .filter(|i| !is_out(*field, i))
                            .collect();
                        prefixes = prefixes
                            .into_iter()
                            .flat_map(|p| {
                                shown.iter().map(move |i| {
                                    let mut p = p.clone();
                                    p.push((*i).clone());
                                    p
                                })
                            })
                            .collect();
                    }
                    keys.extend(prefixes);
                    keys.sort();
                    keys.dedup();
                }
                keys
            };
        let mut row_fields = field_keys(&pivot.rows, &|r| &r.0, &row_calc);
        let mut col_fields = field_keys(&pivot.cols, &|r| &r.1, &col_calc);
        // The summary of value field `data` over the records in source
        // rows `rows`.
        let of_rows = |rows: &[u32], data: usize, by: Option<Aggregate>| -> Option<CellValue> {
            let Some(col) = data_cols[data] else {
                // Excel leaves a calculated field out of the subtotals
                // worked out by a function chosen for them.
                if by.is_some() {
                    return None;
                }
                // A calculated field: its formula over the sums of the
                // fields it names, 0 where no records are behind the cell
                // (so `Amount/Units` is `#DIV/0!` there, as in Excel).
                let formula = calculated(pivot.data[data].field).unwrap_or_default();
                let sum = |name: &str| -> Option<f64> {
                    let (_, col) = named_cols
                        .iter()
                        .find(|(n, _)| n.eq_ignore_ascii_case(name))?;
                    Some(
                        rows.iter()
                            .filter_map(|row| {
                                match self.get(source_sheet, CellRef::new(*row, *col)) {
                                    Some(CellValue::Number(n)) => Some(*n),
                                    _ => None,
                                }
                            })
                            .sum(),
                    )
                };
                return Some(self.calculated_field_value(source_sheet, pivot, formula, &sum, 0));
            };
            let cells: Vec<&CellValue> = rows
                .iter()
                .filter_map(|row| self.get(source_sheet, CellRef::new(*row, col)))
                .collect();
            by.unwrap_or(pivot.data[data].function).of(&cells)
        };
        // With calculated items: the records behind each finest cell, one
        // item of every row and column field, and each such cell the
        // table shows.
        let mut by_cell: HashMap<(&[String], &[String]), Vec<u32>> = HashMap::new();
        for (r, c, row) in &every {
            by_cell.entry((r, c)).or_default().push(*row);
        }
        let record_value = |r: &[String], c: &[String], data: usize| {
            by_cell
                .get(&(r, c))
                .and_then(|rows| of_rows(rows, data, None))
        };
        let finest = Finest {
            book: self,
            sheet: source_sheet,
            pivot,
            items: &items,
            records: &record_value,
        };
        type CellKey = (Vec<String>, Vec<String>, usize);
        let finest_values: std::cell::RefCell<HashMap<CellKey, Option<CellValue>>> =
            std::cell::RefCell::default();
        // The summary of value field `data` over those of `records` whose
        // row items start with `r` and column items with `c`; with
        // calculated items, over the cells of the axes' finest `leaves`; by
        // the value field's function, or by `by`.
        type Leaves<'a> = (&'a [Vec<String>], &'a [Vec<String>]);
        let summary_of = |records: &[Record],
                          leaves: Leaves,
                          r: &[String],
                          c: &[String],
                          data: usize,
                          by: Option<Aggregate>|
         -> Option<CellValue> {
            if !itemised {
                let rows: Vec<u32> = records
                    .iter()
                    .filter(|rec| sums(r, &rec.0) && sums(c, &rec.1))
                    .map(|rec| rec.2)
                    .collect();
                return of_rows(&rows, data, by);
            }
            // Every total over a field with calculated items is the value
            // field's function over the finest cells under it.
            let mut values: Vec<CellValue> = Vec::new();
            // An axis with no fields is one of no items.
            let none: [Vec<String>; 1] = [Vec::new()];
            let rows = if leaves.0.is_empty() { &none } else { leaves.0 };
            let cols = if leaves.1.is_empty() { &none } else { leaves.1 };
            for rl in rows.iter().filter(|l| sums(r, l)) {
                for cl in cols.iter().filter(|l| sums(c, l)) {
                    let key = (rl.clone(), cl.clone(), data);
                    let known = finest_values.borrow().get(&key).cloned();
                    let value = known.unwrap_or_else(|| {
                        let v = finest.value(rl, cl, data, 0);
                        finest_values.borrow_mut().insert(key, v.clone());
                        v
                    });
                    values.extend(value);
                }
            }
            pivot_items::combined(by.unwrap_or(pivot.data[data].function), &values)
        };
        // The value filters, in turn, each over what the ones before it
        // left. The lines of the other axis stay, though empty.
        for (on_rows, level, filter) in pivot.value_filters() {
            let kept = {
                let value = |own: &[String], other: &[String], data: usize| {
                    let (r, c) = if on_rows { (own, other) } else { (other, own) };
                    summary_of(&records, (&row_fields, &col_fields), r, c, data, None)
                };
                let keys = if on_rows { &row_fields } else { &col_fields };
                kept_by_value(filter, level, keys, &value)
            };
            let keeps = |key: &Vec<String>| key.get(..=level).is_some_and(|k| kept.contains(k));
            if on_rows {
                row_fields.retain(keeps);
                records.retain(|r| keeps(&r.0));
            } else {
                col_fields.retain(keeps);
                records.retain(|r| keeps(&r.1));
            }
        }
        let summed = |r: &[String], c: &[String], data: usize| {
            summary_of(&records, (&row_fields, &col_fields), r, c, data, None)
        };
        // The keys of an axis in order, with the values a level of it each
        // of those once for each value field (its index the item).
        let ordered = |dims: &[PivotDim], fields: &[Vec<String>], places: &Places| {
            let mut keys: Vec<Vec<String>> = fields.to_vec();
            if let Some(at) = values_on(dims) {
                keys = keys
                    .into_iter()
                    .flat_map(|k| {
                        (0..pivot.data.len()).map(move |d| {
                            let mut k = k.clone();
                            k.insert(at, d.to_string());
                            k
                        })
                    })
                    .collect();
            }
            keys.sort_by_cached_key(|k| {
                let mut above: Vec<String> = Vec::new();
                k.iter()
                    .zip(dims)
                    .map(|(text, dim)| match dim {
                        PivotDim::Field(f) => {
                            above.push(text.clone());
                            // Sorted by values, by its place among those
                            // under the same items.
                            let place = places.get(&above).copied();
                            place.unwrap_or_else(|| rank(*f, text))
                        }
                        PivotDim::Values => text.parse().unwrap_or(usize::MAX),
                    })
                    .collect::<Vec<_>>()
            });
            keys
        };
        type Places = HashMap<Vec<String>, usize>;
        let row_places = pivot.value_places(
            &pivot.rows,
            &pivot.cols,
            &row_fields,
            &rank,
            &|own, line, d| summed(own, line, d),
        );
        let col_places = pivot.value_places(
            &pivot.cols,
            &pivot.rows,
            &col_fields,
            &rank,
            &|own, line, d| summed(line, own, d),
        );
        let row_keys = ordered(&row_dims, &row_fields, &row_places);
        let col_keys = ordered(&col_dims, &col_fields, &col_places);
        // The lines and columns shown: collapsed items' without the ones
        // under them.
        let row_shown = pivot.folded(&row_dims, &row_keys);
        let col_shown = pivot.folded(&col_dims, &col_keys);

        // A key of an axis as the items of its fields, and the value
        // field it names, if it does.
        let split = |dims: &[PivotDim], key: &[String]| -> (Vec<String>, Option<usize>) {
            let mut fields = Vec::new();
            let mut data = None;
            for (dim, text) in dims.iter().zip(key) {
                match dim {
                    PivotDim::Field(_) if text == PIVOT_FOLDED => {}
                    PivotDim::Field(_) => fields.push(text.clone()),
                    PivotDim::Values => data = text.parse().ok(),
                }
            }
            (fields, data)
        };
        // The items of the base field `field` the table shows, in order.
        let shown_items = |field: usize, r: &[String], c: &[String]| -> Vec<String> {
            let (axis, keys, cell) = if pivot.rows.contains(&field) {
                (&pivot.rows, &row_keys, r)
            } else {
                (&pivot.cols, &col_keys, c)
            };
            let dims = if pivot.rows.contains(&field) {
                &row_dims
            } else {
                &col_dims
            };
            let at = dims.iter().position(|d| *d == PivotDim::Field(field));
            // Sorted by values, the items under the cell's own come first,
            // in their order; others go anywhere after.
            let by_value = pivot.fields[field]
                .sort
                .as_ref()
                .is_some_and(|s| s.by.is_some());
            let above = axis.iter().position(|f| *f == field).unwrap_or(0);
            let own = cell.get(..above).unwrap_or_default();
            let under = |key: &&Vec<String>| by_value && split(dims, key).0.starts_with(own);
            let mut out: Vec<String> = Vec::new();
            for key in keys.iter().filter(under).chain(keys) {
                if let Some(item) = at.and_then(|at| key.get(at))
                    && !out.contains(item)
                {
                    out.push(item.clone());
                }
            }
            if !by_value {
                out.sort_by_key(|i| rank(field, i));
            }
            out
        };
        // What the cell shows of value field `data` for row items `r` and
        // column items `c`: its summary, by a subtotal's function `by`
        // perhaps, or that summary as "Show Values As" has it.
        let summary = |r: &[String],
                       c: &[String],
                       data: Option<usize>,
                       by: Option<Aggregate>|
         -> Option<CellValue> {
            let (r, rd) = split(&row_dims, r);
            let (c, cd) = split(&col_dims, c);
            let data = data.or(rd).or(cd).unwrap_or(0);
            // A table with no value fields has labels and no summaries.
            pivot.data.get(data)?;
            let leaves = (&row_fields[..], &col_fields[..]);
            let value = summary_of(&records, leaves, &r, &c, data, by);
            let field = &pivot.data[data];
            if field.show_as == ShowAs::Normal {
                return value;
            }
            show_as(
                field,
                &ShowContext {
                    rows: &pivot.rows,
                    cols: &pivot.cols,
                    r: &r,
                    c: &c,
                    value,
                    sum: &|r: &[String], c: &[String]| summed(r, c, data),
                    items: &|f: usize| shown_items(f, &r, &c),
                    // A base item is named by its place among the items as
                    // they were when it was, before this refresh sorts them.
                    base_items: &|f: usize| match pivot.fields.get(f) {
                        Some(field) if !field.items.is_empty() => field.items.clone(),
                        _ => items.get(f).cloned().unwrap_or_default(),
                    },
                },
            )
        };
        let names: Vec<String> = pivot.data.iter().map(|d| d.name.clone()).collect();
        // The fields the value fields sum, which a subtotal by a function
        // of its own names.
        let sources: Vec<String> = pivot
            .data
            .iter()
            .map(|d| pivot.fields[d.field].name.clone())
            .collect();
        // One grand total, or one for each value field.
        let grand = |each: bool| -> Vec<(Option<usize>, String)> {
            if each {
                let one = |(d, name): (usize, &String)| (Some(d), format!("Total {name}"));
                names.iter().enumerate().map(one).collect()
            } else {
                let caption = pivot.grand_total_caption.as_deref();
                vec![(None, caption.unwrap_or("Grand Total").to_owned())]
            }
        };
        // The totals of an axis's innermost items over all the items
        // around them, which Excel puts before the grand totals where the
        // innermost field asks for functions: each its key, value field,
        // function and label. None while anything on the axis is
        // collapsed.
        let inner_totals = |dims: &[PivotDim], shown: &[Vec<String>], keys: &[Vec<String>]| {
            let mut out = Vec::new();
            let Some((PivotDim::Field(last), outer)) = dims.split_last() else {
                return out;
            };
            let field = &pivot.fields[*last];
            let functions = field.subtotal_functions();
            let nested = outer.iter().any(|d| matches!(d, PivotDim::Field(_)));
            if !nested || !field.subtotal || functions.is_empty() || shown != keys {
                return out;
            }
            let mut inner: Vec<&String> = keys.iter().filter_map(|k| k.last()).collect();
            inner.sort_by_key(|i| rank(*last, i));
            inner.dedup();
            let each = outer.contains(&PivotDim::Values);
            let each = each.then_some((&names[..], &sources[..]));
            for item in inner {
                let mut key = vec![PIVOT_ANY.to_owned(); outer.len()];
                key.push(item.clone());
                for (data, function, text) in
                    total_lines(field.item_caption(item), &functions, each)
                {
                    out.push((key.clone(), data, function, text));
                }
            }
            out
        };
        // Whether the level `level` of `dims` is a field with one under it,
        // and so a subtotal to show.
        let subtotalled = |dims: &[PivotDim], level: usize| match dims[level] {
            PivotDim::Field(f) => {
                pivot.fields[f].subtotal
                    && dims[level + 1..]
                        .iter()
                        .any(|d| matches!(d, PivotDim::Field(_)))
            }
            PivotDim::Values => false,
        };
        let label = |dim: PivotDim, text: &str| match dim {
            PivotDim::Values => CellValue::Text(
                text.parse::<usize>()
                    .ok()
                    .and_then(|d| names.get(d))
                    .cloned()
                    .unwrap_or_default(),
            ),
            PivotDim::Field(f) => match pivot.fields[f].item_caption(text) {
                shown if shown != text => CellValue::Text(shown.to_owned()),
                _ => item_value(text),
            },
        };
        // What an item of `dim` is called in its totals.
        let total_name = |dim: PivotDim, text: &str| -> String {
            match dim {
                PivotDim::Field(f) => pivot.fields[f].item_caption(text).to_owned(),
                PivotDim::Values => text.to_owned(),
            }
        };

        // The columns of the body: for each, the column items it sums
        // (all of them when empty), which value field where they do not
        // say, and its heading.
        // Over them, the row that names the value field and says "Column
        // Labels": gone when the headers are hidden and it has no value
        // field to name.
        let value_named = values_row.is_none()
            && values_col.is_none()
            && (!row_dims.is_empty() || pivot.classic)
            && !names.is_empty();
        let captioned = pivot.show_headers || value_named || pivot.classic;
        // Over several value fields alone, the row saying "Values"; the
        // classic layout has the row of the captions there always, but
        // where the values, or their lines, are all there is.
        let values_named = pivot.cols.is_empty()
            && values_col.is_some()
            && (pivot.classic || (pivot.show_headers && pivot.values_row));
        // Last, the function of a subtotal that has its own.
        type Column = (
            Vec<String>,
            Option<usize>,
            Vec<Option<CellValue>>,
            Option<Aggregate>,
        );
        let mut columns: Vec<Column> = Vec::new();
        let header_rows: u32;
        if pivot.cols.is_empty() {
            // Nothing across the top but perhaps the value fields, side
            // by side, each headed with its name.
            let zoned = pivot.classic && values_row.is_none() && !row_dims.is_empty();
            header_rows = 1 + u32::from(values_named || zoned);
            let headed = |text: &str| {
                let mut heading = vec![None; header_rows as usize];
                heading[header_rows as usize - 1] = Some(CellValue::Text(text.to_owned()));
                heading
            };
            if pivot.data.is_empty() {
                // No value fields: the labels alone, as Excel shows them.
            } else if col_dims.is_empty() {
                let heading = match values_row {
                    _ if pivot.classic => headed("Total"),
                    None => headed(&names[0]),
                    Some(_) => vec![None],
                };
                columns.push((Vec::new(), None, heading, None));
            } else {
                for (d, name) in names.iter().enumerate() {
                    columns.push((vec![d.to_string()], None, headed(name), None));
                }
            }
        } else {
            let depth = col_dims.len();
            header_rows = depth as u32 + u32::from(captioned);
            let collapsed = pivot.collapsed_in(&col_dims);
            for (i, key) in col_shown.iter().enumerate() {
                // Each level's item heads the columns it starts.
                let mut heading: Vec<Option<CellValue>> = vec![None; depth + 1];
                for level in 0..key.len() {
                    if key[level] != PIVOT_FOLDED
                        && (i == 0 || col_shown[i - 1].get(..=level) != Some(&key[..=level]))
                    {
                        heading[level + 1] = Some(label(col_dims[level], &key[level]));
                    }
                }
                columns.push((key.clone(), None, heading, None));
                // The totals of the groups this column ends, innermost
                // first.
                for level in (0..key.len().min(depth - 1)).rev() {
                    let last = col_shown
                        .get(i + 1)
                        .is_none_or(|next| next.get(..=level) != Some(&key[..=level]));
                    if !last
                        || !subtotalled(&col_dims, level)
                        || key[level] == PIVOT_FOLDED
                        || collapsed[level].contains(&key[level])
                    {
                        continue;
                    }
                    let each = values_col.is_some_and(|v| v > level);
                    let each = each.then_some((&names[..], &sources[..]));
                    let item = total_name(col_dims[level], &key[level]);
                    let functions = match col_dims[level] {
                        PivotDim::Field(f) => pivot.fields[f].subtotal_functions(),
                        PivotDim::Values => Vec::new(),
                    };
                    for (data, function, text) in total_lines(&item, &functions, each) {
                        let mut heading = vec![None; depth + 1];
                        heading[level + 1] = Some(CellValue::Text(text));
                        columns.push((key[..=level].to_vec(), data, heading, function));
                    }
                }
            }
            for (key, data, function, text) in inner_totals(&col_dims, &col_shown, &col_keys) {
                let mut heading = vec![None; depth + 1];
                heading[depth] = Some(CellValue::Text(text));
                columns.push((key, data, heading, function));
            }
            if pivot.row_grand_totals {
                for (data, text) in grand(values_col.is_some()) {
                    let mut heading = vec![None; depth + 1];
                    heading[1] = Some(CellValue::Text(text));
                    columns.push((Vec::new(), data, heading, None));
                }
            }
        }

        // The lines of the body, in the form each level of the rows asks
        // for.
        let depth = row_dims.len();
        let cols: Vec<u32> = (0..depth)
            .map(|level| pivot.label_place(level).map_or(0, |(col, _)| col))
            .collect();
        let field_of = |dim: PivotDim| match dim {
            PivotDim::Field(f) => Some(&pivot.fields[f]),
            PivotDim::Values => None,
        };
        let outer = |level: usize| level + 1 < depth;
        let split_at = |level: usize| values_row.is_some_and(|v| v > level);
        let form = RowForm {
            own_line: row_dims
                .iter()
                .map(|d| field_of(*d).map_or(pivot.outline_data, |f| f.outline))
                .collect(),
            subtotal: (0..depth).map(|l| subtotalled(&row_dims, l)).collect(),
            // The tabular form has nowhere above a group for its total,
            // nor has an item's line room for several.
            top: (0..depth)
                .map(|l| {
                    field_of(row_dims[l]).is_some_and(|f| {
                        f.subtotal_top && f.outline && f.subtotal_functions().len() < 2
                    }) && !split_at(l)
                })
                .collect(),
            split: (0..depth).map(split_at).collect(),
            blank: (0..depth)
                .map(|l| outer(l) && field_of(row_dims[l]).is_some_and(|f| f.blank_row))
                .collect(),
            // A label repeats only in a column of its own.
            collapsed: pivot
                .collapsed_in(&row_dims)
                .into_iter()
                .map(<[String]>::to_vec)
                .collect(),
            repeat: (0..depth)
                .map(|l| {
                    outer(l)
                        && field_of(row_dims[l]).is_some_and(|f| f.repeat_labels)
                        && cols[l + 1] != cols[l]
                })
                .collect(),
            values: row_dims.iter().map(|d| *d == PivotDim::Values).collect(),
            functions: row_dims
                .iter()
                .map(|d| field_of(*d).map_or_else(Vec::new, PivotField::subtotal_functions))
                .collect(),
            names: names.clone(),
            sources: sources.clone(),
            item_names: row_dims
                .iter()
                .map(|d| field_of(*d).map_or_else(Vec::new, |f| f.item_names.clone()))
                .collect(),
            cols,
        };
        // With nothing down the side Excel shows one line of summaries
        // (none without value fields) and no grand total under it. The
        // line is labelled with the value field's name where there are
        // columns and the one value field heads none of them; in the
        // classic layout it is always labelled, "Total".
        let lone = row_dims.is_empty();
        let lone_label =
            lone && (pivot.classic || (!pivot.cols.is_empty() && pivot.data.len() == 1));
        let label_cols = if lone {
            u32::from(lone_label)
        } else {
            form.cols.last().map_or(1, |c| c + 1)
        };
        let mut lines: Vec<BodyLine> = Vec::new();
        if !lone {
            lay_lines(
                &row_shown,
                0,
                &form,
                &mut BTreeMap::new(),
                &BTreeMap::new(),
                &mut lines,
            );
        } else if !pivot.data.is_empty() {
            let mut labels = BTreeMap::new();
            if lone_label {
                let label = if pivot.classic { "Total" } else { &names[0] };
                labels.insert(0, CellValue::Text(label.to_owned()));
            }
            lines.push(BodyLine {
                key: Vec::new(),
                kind: PivotLine::Item { level: 0 },
                labels,
                values: true,
                data: None,
                function: None,
            });
        }
        for (key, data, function, text) in inner_totals(&row_dims, &row_shown, &row_keys) {
            let level = key.len() - 1;
            lines.push(BodyLine {
                key,
                kind: PivotLine::Subtotal {
                    level: level as u8,
                    function,
                },
                labels: BTreeMap::from([(form.cols[level], CellValue::Text(text))]),
                values: true,
                data,
                function,
            });
        }
        if pivot.col_grand_totals && !pivot.rows.is_empty() {
            for (data, text) in grand(values_row.is_some()) {
                lines.push(BodyLine {
                    key: Vec::new(),
                    kind: PivotLine::Grand,
                    labels: BTreeMap::from([(0, CellValue::Text(text))]),
                    values: true,
                    data,
                    function: None,
                });
            }
        }

        // Filters go above the table, a line each and one left blank
        // under them, the table moving down to make room.
        let (page_rows, page_cols, places) = pivot.options.filter_places(pivot.filters.len());
        let filter_cell = |k: usize, origin: CellRef| {
            let (row, col) = places[k];
            CellRef::new(
                origin.row - page_rows - 1 + row,
                origin.col + col * FILTER_STRIDE,
            )
        };
        let page_width = page_cols * FILTER_STRIDE;
        let mut origin = pivot.range.start;
        if page_rows > 0 {
            origin.row = origin.row.max(page_rows + 1);
        }
        // A table with no fields on it yet keeps the room Excel keeps for
        // one, three columns by eighteen rows; with filters alone, the
        // one cell under them.
        // The classic layout keeps its zones' room wherever one is empty.
        let bare = lone && columns.is_empty() && lines.is_empty();
        let header_rows = if bare && page_rows > 0 && !pivot.classic {
            0
        } else {
            header_rows
        };
        let (height, width) = match (bare, page_rows) {
            _ if pivot.classic => {
                let cols = match columns.len() as u64 {
                    0 => ZONE_COLS,
                    n => n,
                };
                let rows = match lines.len() as u64 {
                    0 => ZONE_ROWS,
                    n => n,
                };
                (header_rows as u64 + rows, u64::from(label_cols) + cols)
            }
            (true, 0) => (EMPTY_ROWS, EMPTY_COLS),
            (true, _) => (1, 1),
            _ => (
                header_rows as u64 + lines.len() as u64,
                u64::from(label_cols) + columns.len() as u64,
            ),
        };
        if u64::from(origin.row) + height > u64::from(MAX_ROWS)
            || u64::from(origin.col) + width.max(2).max(u64::from(page_width.saturating_sub(1)))
                > u64::from(MAX_COLS)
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
        let text = |t: &str| CellValue::Text(t.to_owned());
        for (k, (f, item)) in pivot.filters.iter().enumerate() {
            let name = filter_cell(k, origin);
            let field = &pivot.fields[*f];
            cells.push((name, text(field.shown_name())));
            // Letting several items through, it shows "(Multiple Items)";
            // the one it lets through, when only one is left.
            let only = match item {
                Some(item) => Some(item.as_str()),
                None => {
                    let mut left = items[*f].iter().filter(|i| !hides(*f, i));
                    match (field.hidden.is_empty(), left.next(), left.next()) {
                        (false, Some(one), None) => Some(one.as_str()),
                        _ => None,
                    }
                }
            };
            let shown = match only {
                Some(item) => match field.item_caption(item) {
                    shown if shown != item => text(shown),
                    _ => item_value(item),
                },
                None if field.hidden.is_empty() => text("(All)"),
                None => text("(Multiple Items)"),
            };
            cells.push((CellRef::new(name.row, name.col + 1), shown));
        }
        // The corner and the headings. The compact form heads its label
        // column "Row Labels" and its column items "Column Labels"; the
        // others name each level over its labels.
        let mut label_heads: BTreeMap<u32, CellValue> = BTreeMap::new();
        for (level, dim) in row_dims.iter().enumerate().rev() {
            if !pivot.show_headers {
                break;
            }
            // "Row Labels" heads the first column of a table whose form
            // is the compact one (`compact`), whatever the form of the
            // fields in it; other columns go by their first level's name.
            let head = if form.cols[level] == 0 && pivot.compact && !pivot.rows.is_empty() {
                text(pivot.row_header_caption.as_deref().unwrap_or("Row Labels"))
            } else {
                text(&pivot.dim_name(*dim))
            };
            // A column shared by several levels goes by the first.
            label_heads.insert(form.cols[level], head);
        }
        if pivot.classic && pivot.cols.is_empty() && value_named {
            cells.push((at(0, 0), text(&names[0])));
        }
        if values_named && pivot.show_headers {
            cells.push((at(0, label_cols), text(&pivot.dim_name(PivotDim::Values))));
        }
        if !pivot.cols.is_empty() {
            if value_named {
                cells.push((at(0, 0), text(&names[0])));
            }
            if !pivot.show_headers {
                // Neither "Column Labels" nor the fields' names.
            } else if pivot.compact {
                let caption = pivot.col_header_caption.as_deref();
                cells.push((at(0, label_cols), text(caption.unwrap_or("Column Labels"))));
            } else {
                for (k, dim) in col_dims.iter().enumerate() {
                    cells.push((at(0, label_cols + k as u32), text(&pivot.dim_name(*dim))));
                }
            }
        }
        // The rows a heading counts from above where the headings start.
        let uncaptioned = u32::from(!pivot.cols.is_empty() && !captioned);
        for (col, head) in label_heads {
            cells.push((at(header_rows - 1, col), head));
        }
        for (c, (_, _, heading, _)) in columns.iter().enumerate() {
            for (r, value) in heading.iter().enumerate() {
                if let Some(value) = value {
                    let r = r as u32 - uncaptioned;
                    cells.push((at(r, label_cols + c as u32), value.clone()));
                }
            }
        }
        // The body: each line's labels, and its summaries where it has
        // them. Where a value field has a number format, the summaries
        // show in their own field's, column by column.
        let formatted = !pivot.data.is_empty()
            && (pivot.value_formats_shown
                || pivot
                    .data
                    .iter()
                    .any(|d| d.num_fmt.as_ref().is_some_and(|f| f.code.is_some())));
        let mut value_fields: BTreeMap<(u32, u32), usize> = BTreeMap::new();
        // What stands where no records are behind a value, if anything:
        // nothing where it is shown against another item's.
        let empty = |data: Option<usize>| {
            let show_as = pivot.data.get(data.unwrap_or(0))?.show_as;
            let against = matches!(
                show_as,
                ShowAs::Percent | ShowAs::Difference | ShowAs::PercentDiff
            );
            (!against).then(|| pivot.options.for_empty()).flatten()
        };
        for (l, line) in lines.iter().enumerate() {
            let row = header_rows + l as u32;
            for (col, label) in &line.labels {
                cells.push((at(row, *col), label.clone()));
            }
            if !line.values {
                continue;
            }
            for (c, (col_key, data, _, function)) in columns.iter().enumerate() {
                let col = label_cols + c as u32;
                // Two subtotals by different functions cross in nothing.
                let crossed = matches!((line.function, function), (Some(a), Some(b)) if a != *b);
                let by = line.function.or(*function);
                let (_, rd) = split(&row_dims, &line.key);
                let (_, cd) = split(&col_dims, col_key);
                let of = line.data.or(*data).or(rd).or(cd);
                let value =
                    (!crossed).then(|| summary(&line.key, col_key, line.data.or(*data), by));
                let value = match value {
                    Some(Some(value)) => pivot.options.shown(value),
                    Some(None) => empty(of),
                    None => None,
                };
                if let Some(value) = value {
                    cells.push((at(row, col), value));
                }
                if formatted {
                    value_fields.insert((col, row), of.unwrap_or(0));
                }
            }
        }
        // Each run down a column of summaries of one value field.
        let mut value_formats: Vec<(CellRange, NumberFormat)> = Vec::new();
        let mut run: Option<(u32, u32, u32, usize)> = None;
        let format_of = |d: usize| {
            pivot.data[d]
                .num_fmt
                .as_ref()
                .and_then(|f| f.code.as_deref())
                .map_or_else(NumberFormat::general, NumberFormat::new)
        };
        let mut close = |run: Option<(u32, u32, u32, usize)>| {
            if let Some((col, top, bottom, d)) = run {
                value_formats.push((CellRange::new(at(top, col), at(bottom, col)), format_of(d)));
            }
        };
        for (&(col, row), &d) in &value_fields {
            run = match run {
                Some((c, top, bottom, field)) if c == col && bottom + 1 == row && field == d => {
                    Some((c, top, row, field))
                }
                other => {
                    close(other);
                    Some((col, row, row, d))
                }
            };
        }
        close(run);
        // A date field left ungrouped shows its items as its column does
        // (Excel gives the field the cache's `numFmtId`); other numbers
        // among the labels lose a date format an earlier refresh gave.
        let dated: HashMap<usize, NumberFormat> = pivot
            .rows
            .iter()
            .chain(&pivot.cols)
            .chain(pivot.filters.iter().map(|(f, _)| f))
            .filter(|f| pivot.fields[**f].group.is_none() && pivot.fields[**f].database)
            .filter_map(|f| Some((*f, self.pivot_field_date_format(index, *f)?)))
            .collect();
        let mut label_cells: Vec<(CellRef, Option<usize>)> = Vec::new();
        for (k, (f, _)) in pivot.filters.iter().enumerate() {
            let name = filter_cell(k, origin);
            label_cells.push((CellRef::new(name.row, name.col + 1), Some(*f)));
        }
        let field_at = |dim: PivotDim| match dim {
            PivotDim::Field(f) => Some(f),
            PivotDim::Values => None,
        };
        for (c, (_, _, heading, _)) in columns.iter().enumerate() {
            for (r, value) in heading.iter().enumerate().skip(1) {
                if value.is_some() {
                    let dim = col_dims.get(r - 1).copied().and_then(field_at);
                    label_cells.push((at(r as u32 - uncaptioned, label_cols + c as u32), dim));
                }
            }
        }
        for (l, line) in lines.iter().enumerate() {
            let PivotLine::Item { level } = line.kind else {
                continue;
            };
            for col in line.labels.keys() {
                // The innermost level up to the line's own with its labels
                // in this column.
                let dim = (0..=usize::from(level))
                    .rev()
                    .find(|lv| form.cols.get(*lv) == Some(col))
                    .and_then(|lv| field_at(row_dims[lv]));
                label_cells.push((at(header_rows + l as u32, *col), dim));
            }
        }
        let numbers: Vec<CellRef> = cells
            .iter()
            .filter(|(_, v)| matches!(v, CellValue::Number(_)))
            .map(|(at, _)| *at)
            .collect();
        for (cell, field) in label_cells {
            if let Some(format) = field.and_then(|f| dated.get(&f))
                && numbers.contains(&cell)
            {
                value_formats.push((CellRange::single(cell), format.clone()));
            }
        }
        let stale: Vec<CellRef> = numbers
            .into_iter()
            .filter(|cell| !value_formats.iter().any(|(r, _)| r.contains(*cell)))
            .filter(|cell| {
                self.format_at(pivot.sheet, *cell)
                    .is_some_and(NumberFormat::is_date)
            })
            .collect();
        for cell in stale {
            value_formats.push((CellRange::single(cell), NumberFormat::general()));
        }
        let mut line_kinds: Vec<PivotLine> = lines.iter().map(|l| l.kind).collect();
        let mut line_keys: Vec<Vec<String>> = lines.iter().map(|l| l.key.clone()).collect();
        let mut column_keys: Vec<Vec<String>> = columns.iter().map(|c| c.0.clone()).collect();
        // A column is an item's, an outer item's total, or the grand
        // total, going by which column items it sums.
        let col_depth = col_dims.len();
        let collapsed_cols = pivot.collapsed_in(&col_dims);
        let mut column_kinds: Vec<PivotLine> = columns
            .iter()
            .map(|(key, _, _, function)| {
                if function.is_some() {
                    return PivotLine::Subtotal {
                        level: key.len().saturating_sub(1) as u8,
                        function: *function,
                    };
                }
                // One that ends before the last level is an item where that
                // is collapsed, or a value field of one that is.
                let ends = key.len().saturating_sub(1);
                let short = !key.is_empty()
                    && key.len() < col_depth
                    && (col_dims[ends] == PivotDim::Values
                        || collapsed_cols[ends].contains(&key[ends]));
                if col_depth == 0 || key.len() == col_depth {
                    PivotLine::Item {
                        level: col_depth.saturating_sub(1) as u8,
                    }
                } else if short {
                    PivotLine::Item { level: ends as u8 }
                } else if key.is_empty() {
                    PivotLine::Grand
                } else {
                    PivotLine::Subtotal {
                        level: key.len() as u8 - 1,
                        function: None,
                    }
                }
            })
            .collect();
        // The classic layout's zone for values, empty beside the labels of
        // an axis, counts as the one line or column it would have.
        if pivot.classic && line_kinds.is_empty() != column_kinds.is_empty() {
            let (kinds, keys): (&mut Vec<PivotLine>, _) = if line_kinds.is_empty() {
                (&mut line_kinds, &mut line_keys)
            } else {
                (&mut column_kinds, &mut column_keys)
            };
            kinds.push(PivotLine::Item { level: 0 });
            keys.push(Vec::new());
        }
        Ok(PivotOutput {
            range,
            cells,
            header_rows,
            label_cols,
            page_rows,
            page_cols,
            items,
            lines: line_kinds,
            columns: column_kinds,
            line_keys,
            column_keys,
            value_formats,
            records,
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
        let before = self.pivots.get(index).ok_or(PivotError::NoSuchTable)?;
        let (before, looks) = (before.clone(), self.follow_source_columns(index));
        // Groups of dates and numbers follow the data's first and last.
        let ungrouped = self.pivots[index].clone();
        self.renew_pivot_groups(index);
        self.drop_missing_items(index);
        self.pivots[index].follow_base_items(&ungrouped);
        let refuse = |book: &mut Self, e: PivotError| {
            match looks.clone() {
                Some(looks) => drop(book.restore_pivots(looks)),
                None => book.pivots[index] = before.clone(),
            }
            Err(e)
        };
        let output = match self.pivot_output(index) {
            Ok(output) => output,
            Err(e) => return refuse(self, e),
        };
        let (sheet, old, old_page, old_titles) = {
            let pivot = &self.pivots[index];
            (
                pivot.sheet,
                pivot.range,
                pivot.filter_area(),
                pivot.title_lines(),
            )
        };
        let new_page = page_area(output.range, output.page_rows, output.page_cols);
        let owned = |at: CellRef| old.contains(at) || old_page.is_some_and(|p| p.contains(at));
        // Growing must not cover what is there, another pivot table's
        // cells least of all.
        let blocked = [Some(output.range), new_page]
            .into_iter()
            .flatten()
            .find_map(|area| {
                self.inputs_in(sheet, area)
                    .into_iter()
                    .map(|(at, _)| at)
                    .find(|at| !owned(*at))
                    .map(CellRange::single)
                    .or_else(|| {
                        self.pivots
                            .iter()
                            .enumerate()
                            .filter(|(i, p)| *i != index && p.sheet == sheet)
                            .find_map(|(_, p)| p.range.intersection(&area))
                            .or_else(|| {
                                // Nor a list's blank cells.
                                let mut lists = self.tables_on(sheet);
                                lists.find_map(|t| t.range.intersection(&area))
                            })
                    })
            });
        let merging = self.pivots[index].options.merge_labels;
        let blocked = blocked.or_else(|| {
            merging
                .then(|| self.merges_in_the_way_of_pivot(sheet, output.range, old))
                .flatten()
        });
        if let Some(range) = blocked {
            return refuse(self, PivotError::WouldOverwrite(range));
        }
        let mut written: BTreeMap<CellRef, String> = BTreeMap::new();
        for area in [Some(old), old_page].into_iter().flatten() {
            for at in self.inputs_in(sheet, area).into_iter().map(|(at, _)| at) {
                written.insert(at, String::new());
            }
        }
        for (at, value) in &output.cells {
            let text = match value {
                // Every digit, so that a share or an average keeps the
                // value Excel works out, not the one General shows.
                CellValue::Number(n) => n.to_string(),
                CellValue::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
                CellValue::Error(e) => e.to_string(),
                CellValue::Picture(p) => super::rich::text_input(p.label()),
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
            .map(|(at, text)| (sheet, at, CellInput::made(text)))
            .collect();
        self.part_pivot_labels(index, old);
        self.reset_pivot_looks(index, [Some(old), old_page, Some(output.range), new_page]);
        let before = self.apply_inputs(&edits);
        for (range, format) in output.value_formats {
            self.set_format(sheet, range, format);
        }
        let pivot = &mut self.pivots[index];
        let unsorted = pivot.clone();
        pivot.range = output.range;
        pivot.header_rows = output.header_rows;
        pivot.label_cols = output.label_cols;
        pivot.page_rows = output.page_rows;
        pivot.page_cols = output.page_cols;
        pivot.lines = output.lines;
        pivot.columns = output.columns;
        pivot.line_keys = output.line_keys;
        pivot.column_keys = output.column_keys;
        pivot.value_formats_shown = pivot
            .data
            .iter()
            .any(|d| d.num_fmt.as_ref().is_some_and(|f| f.code.is_some()));
        for (field, items) in pivot.fields.iter_mut().zip(output.items) {
            // Sorted, the file's list of them is to be written anew.
            let kept = items.iter().filter(|i| field.items.contains(i));
            if !kept.eq(&field.items) {
                pivot.rearranged = true;
            }
            // New items a manual filter hides with the ones it does.
            if !field.hidden.is_empty() && !field.new_items {
                let new = items.iter().filter(|i| !field.items.contains(i));
                let new: Vec<String> = new.cloned().collect();
                field.hidden.extend(new);
            }
            field.items = items;
        }
        pivot.follow_base_items(&unsorted);
        pivot.refreshed = true;
        self.lay_pivot_formats(index, old);
        self.frame_empty_pivot(index);
        self.merge_pivot_labels(index);
        self.put_pivot_titles(index, old_titles);
        // The cells were written before the table had its new lines, which
        // GETPIVOTDATA goes by.
        self.recalculate(&[]);
        self.sync_pivot_charts(index);
        Ok(before)
    }

    /// Changes a pivot table's layout: `change` is given the table to
    /// rearrange. The cells are not worked out again until a refresh.
    /// Another table reading the same cache is given the cache's fields
    /// as `change` left them, as Excel gives every table of the cache
    /// (see `share_pivot_cache` in `pivot_shared.rs`).
    pub fn arrange_pivot(&mut self, index: usize, change: impl FnOnce(&mut PivotTable)) {
        let Some(pivot) = self.pivots.get_mut(index) else {
            return;
        };
        let before = pivot.clone();
        change(pivot);
        self.settle_pivot(index, &before);
        self.share_pivot_cache(index, &before);
    }

    /// Follows a change of pivot table `index` from `before`: its formats
    /// follow its fields, it is marked to be written again, and what
    /// formats taken off gave its cells goes.
    pub(super) fn settle_pivot(&mut self, index: usize, before: &PivotTable) {
        if let Some(pivot) = self.pivots.get_mut(index) {
            pivot.follow_values(&before.data, &before.fields);
            pivot.follow_base_items(before);
            pivot.follow_formats(before);
            if *pivot != *before {
                // A change of layout alone (the form, subtotals, grand
                // totals) is written into the file's own definition; one
                // of which fields go where makes a new one.
                if pivot.with_layout_of(before) != *before {
                    pivot.rearranged = true;
                }
                pivot.refreshed = true;
            }
            // What formats taken off with their fields gave the cells
            // goes with them.
            let (sheet, range, after) = (pivot.sheet, pivot.range, pivot.formats.clone());
            self.clear_dropped_formats(sheet, range, &before.formats, &after);
            if before.has_no_fields() && !self.pivots[index].has_no_fields() {
                self.unframe(before.sheet, before.range);
            }
            let name = self.pivots[index].name.clone();
            if name != before.name {
                self.rename_pivot_in_charts(sheet, &before.name, &name);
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
        self.keep_items_of_slicers(&[index]);
        if let Some(p) = self.pivots.get(index) {
            let (sheet, name) = (p.sheet, p.name.clone());
            let range = p.range;
            self.unlink_pivot_charts(&|p| p.sheet == sheet && p.name == name);
            self.part_pivot_labels(index, range);
        }
        let pivot = (index < self.pivots.len()).then(|| self.pivots.remove(index))?;
        if pivot.has_no_fields() {
            self.unframe(pivot.sheet, pivot.range);
        }
        Some(pivot)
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
        let goes = |p: &PivotTable| p.sheet == sheet && edit.map_range(p.range).is_none();
        let going: Vec<usize> = (0..self.pivots.len())
            .filter(|i| goes(&self.pivots[*i]))
            .collect();
        self.keep_items_of_slicers(&going);
        self.pivots.retain_mut(|pivot| {
            let source_sheet = match &pivot.source.sheet {
                _ if pivot.source.book.is_some() => None,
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
                    pivot.moved |= range != pivot.range;
                    pivot.range = range;
                    true
                }
                None => false,
            }
        });
    }

    /// Follows a sheet's new name in the sources of pivot tables.
    pub(super) fn rename_sheet_in_pivots(&mut self, old: &str, new: &str) {
        let own = self.pivots.iter_mut();
        for pivot in own.filter(|p| p.source.book.is_none()) {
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
        let mut sheets: Vec<SheetId> = self.pivots.iter().map(|p| p.sheet).collect();
        sheets.sort_unstable();
        sheets.dedup();
        PivotSnapshot(
            self.pivots.clone(),
            self.pivot_sheet_formats(),
            self.pivot_format_state(),
            self.pivot_chart_state(),
            sheets
                .into_iter()
                .map(|s| self.pivot_sheet_undo(s))
                .collect(),
        )
    }

    /// [`Self::pivot_snapshot`] with how the cells of `sheet` look too, to
    /// which a table is to be moved.
    pub fn pivot_snapshot_with(&self, sheet: SheetId) -> PivotSnapshot {
        let mut out = self.pivot_snapshot();
        if !out.1.iter().any(|(s, _)| *s == sheet) {
            out.1.push((sheet, self.format_layers(sheet).to_vec()));
            out.2.push((
                sheet,
                self.style_layers(sheet).to_vec(),
                self.conditional_rules(sheet).to_vec(),
            ));
            out.4.push(self.pivot_sheet_undo(sheet));
        }
        out
    }

    /// The number format layers of each sheet with a pivot table, which
    /// a refresh adds to.
    fn pivot_sheet_formats(&self) -> Vec<(SheetId, Vec<(CellRange, NumberFormat)>)> {
        let mut sheets: Vec<SheetId> = self.pivots.iter().map(|p| p.sheet).collect();
        sheets.sort_unstable();
        sheets.dedup();
        sheets
            .into_iter()
            .map(|s| (s, self.format_layers(s).to_vec()))
            .collect()
    }

    /// Puts back pivot tables from a snapshot, with the number formats of
    /// their sheets, returning the ones they replaced.
    pub fn restore_pivots(&mut self, snapshot: PivotSnapshot) -> PivotSnapshot {
        let mut formats = self.pivot_sheet_formats();
        for (sheet, _) in &snapshot.1 {
            if !formats.iter().any(|(s, _)| s == sheet) {
                formats.push((*sheet, self.format_layers(*sheet).to_vec()));
            }
        }
        let mut state = self.pivot_format_state();
        for (sheet, _, _) in &snapshot.2 {
            if !state.iter().any(|(s, _, _)| s == sheet) {
                state.push((
                    *sheet,
                    self.style_layers(*sheet).to_vec(),
                    self.conditional_rules(*sheet).to_vec(),
                ));
            }
        }
        for (sheet, layers) in snapshot.1 {
            self.set_format_layers(sheet, layers);
        }
        self.restore_pivot_format_state(snapshot.2);
        let charts = self.restore_pivot_chart_state(snapshot.3);
        let kept = snapshot.4.into_iter();
        let sheets = kept.map(|s| self.restore_pivot_sheet(s)).collect();
        let tables = std::mem::replace(&mut self.pivots, snapshot.0);
        self.recalculate(&[]);
        PivotSnapshot(tables, formats, state, charts, sheets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Axis;
    use crate::book::pivot_groups::{DateUnit, Grouping};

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
        let mut fields = ["Region", "Product", "Quarter", "Amount", "Units"]
            .map(field)
            .to_vec();
        // In the order of the data, as a hand has put them, rather than
        // the A to Z they would first be listed in.
        for (field, items) in fields.iter_mut().zip([
            ["North", "South", "East"].as_slice(),
            &["Apples", "Pears", "Figs"],
            &["Q1", "Q2"],
        ]) {
            field.items = items.iter().map(|i| (*i).to_owned()).collect();
        }
        let index = book.add_pivot_table(PivotTable {
            source: PivotSource {
                book: None,
                sheet: Some("Data".to_owned()),
                range: Some(range("A1:E13")),
                name: None,
            },
            fields,
            rows: vec![0, 1],
            cols: vec![2],
            data: vec![DataField {
                field: 3,
                name: "Sum of Amount".to_owned(),
                function: Aggregate::Sum,
                num_fmt: None,
                ..Default::default()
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
                num_fmt: None,
                ..Default::default()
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
            PivotLine::Subtotal {
                level: 0,
                function: None
            }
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
        // the outer one's first item on its first line. The table's form
        // is still the compact one, so "Row Labels" heads the first column
        // and the field's name the next, as Excel heads them in
        // pivot-field-mixed.xlsx.
        let (book, index) = laid_out(|p| {
            p.fields[0].outline = false;
            p.fields[0].compact = false;
        });
        let pivot = &book.pivot_tables()[index];
        assert_eq!(pivot.layout(), None);
        assert_eq!(
            grid(&book, index)[1..3],
            lines(&[
                &["Row Labels", "Product", "Q1", "Q2", "Grand Total"],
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
                num_fmt: None,
                ..Default::default()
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

    fn units() -> DataField {
        DataField {
            field: 4,
            name: "Sum of Units".to_owned(),
            function: Aggregate::Sum,
            num_fmt: None,
            ..Default::default()
        }
    }

    // The grids below are Excel's for the same layouts (pivot-values-*.xlsx
    // and pivot-cols3.xlsx in the oracle fixtures, which the oracle test
    // compares whole).

    #[test]
    fn values_down_the_rows_are_a_level_with_totals_for_each() {
        let (book, index) = laid_out(|p| {
            p.rows = vec![0];
            p.data.push(units());
            p.data_on_rows = true;
        });
        let pivot = &book.pivot_tables()[index];
        assert_eq!(pivot.row_dims(), [PivotDim::Field(0), PivotDim::Values]);
        assert_eq!(
            grid(&book, index),
            lines(&[
                &["", "Column Labels", "", ""],
                &["Row Labels", "Q1", "Q2", "Grand Total"],
                &["North", "", "", ""],
                &["Sum of Amount", "200", "270", "470"],
                &["Sum of Units", "17", "22", "39"],
                &["South", "", "", ""],
                &["Sum of Amount", "95", "255", "350"],
                &["Sum of Units", "9", "20", "29"],
                &["East", "", "", ""],
                &["Sum of Amount", "95", "60", "155"],
                &["Sum of Units", "8", "5", "13"],
                &["Total Sum of Amount", "390", "585", "975"],
                &["Total Sum of Units", "34", "47", "81"],
            ])
        );
        assert_eq!(
            pivot.lines[..3],
            [
                PivotLine::Item { level: 0 },
                PivotLine::Item { level: 1 },
                PivotLine::Item { level: 1 }
            ]
        );
        assert_eq!(pivot.lines[9..], [PivotLine::Grand, PivotLine::Grand]);
        assert_eq!(
            book.pivot_look(pivot.sheet, at("A6")).unwrap().indent,
            Some(1)
        );

        // Above a field, the values split its subtotals, which go under
        // the group.
        let (book, index) = laid_out(|p| {
            p.data.push(units());
            p.data_on_rows = true;
            p.data_position = Some(1);
        });
        let g = grid(&book, index);
        assert_eq!(
            g[2..9],
            lines(&[
                &["North", "", "", ""],
                &["Sum of Amount", "", "", ""],
                &["Apples", "120", "150", "270"],
                &["Pears", "80", "90", "170"],
                &["Figs", "", "30", "30"],
                &["Sum of Units", "", "", ""],
                &["Apples", "10", "12", "22"],
            ])
        );
        assert_eq!(g[11], ["North Sum of Amount", "200", "270", "470"]);
        assert_eq!(g[12], ["North Sum of Units", "17", "22", "39"]);
    }

    #[test]
    fn values_across_the_top_go_under_or_over_the_column_fields() {
        let (book, index) = laid_out(|p| {
            p.rows = vec![0];
            p.data.push(units());
        });
        assert_eq!(
            grid(&book, index)[..4],
            lines(&[
                &["", "Column Labels", "", "", "", "", ""],
                &[
                    "",
                    "Q1",
                    "",
                    "Q2",
                    "",
                    "Total Sum of Amount",
                    "Total Sum of Units"
                ],
                &[
                    "Row Labels",
                    "Sum of Amount",
                    "Sum of Units",
                    "Sum of Amount",
                    "Sum of Units",
                    "",
                    ""
                ],
                &["North", "200", "17", "270", "22", "470", "39"],
            ])
        );
        let (book, index) = laid_out(|p| {
            p.rows = vec![0];
            p.data.push(units());
            p.data_position = Some(0);
        });
        assert_eq!(
            grid(&book, index)[1..4],
            lines(&[
                &[
                    "",
                    "Sum of Amount",
                    "",
                    "Sum of Units",
                    "",
                    "Total Sum of Amount",
                    "Total Sum of Units"
                ],
                &["Row Labels", "Q1", "Q2", "Q1", "Q2", "", ""],
                &["North", "200", "270", "17", "22", "470", "39"],
            ])
        );
        // Under two column fields, the outer one's totals are one for each
        // value field.
        let (book, index) = laid_out(|p| {
            p.rows = vec![1];
            p.cols = vec![2, 0];
            p.data.push(units());
        });
        let g = grid(&book, index);
        assert_eq!(g[1][7..9], ["Q1 Sum of Amount", "Q1 Sum of Units"]);
        assert_eq!(g[4][7..9], ["285", "25"]);
        let pivot = &book.pivot_tables()[index];
        assert_eq!(
            pivot.columns[6..8],
            [PivotLine::Subtotal {
                level: 0,
                function: None
            }; 2]
        );
    }

    #[test]
    fn three_column_fields_nest_with_a_total_for_each_group() {
        let (book, index) = laid_out(|p| {
            p.rows = vec![4];
            p.cols = vec![2, 0, 1];
        });
        let g = grid(&book, index);
        assert_eq!(book.pivot_tables()[index].range, range("A3:V16"));
        assert_eq!(g[1][9], "Q1 Total");
        assert_eq!(g[2][..4], ["", "North", "", "North Total"]);
        assert_eq!(g[3][..4], ["Row Labels", "Apples", "Pears", ""]);
        assert_eq!(g[13][21], "975");
    }

    #[test]
    fn filters_go_above_the_table_with_the_item_they_let_through() {
        let (mut book, sheet, index) = book();
        book.arrange_pivot(index, |p| {
            p.rows = vec![0];
            p.filters = vec![(1, None)];
            p.range = CellRange::single(at("A1"));
        });
        book.refresh_pivot(index).unwrap();
        // The table moves down to leave a line for the filter and one
        // blank under it.
        let pivot = &book.pivot_tables()[index];
        assert_eq!(pivot.range, range("A3:D8"));
        assert_eq!(pivot.page_rows, 1);
        assert_eq!(row(&book, sheet, 1, 2), ["Product", "(All)"]);
        // As if the file had it so.
        book.pivots[index].rearranged = false;
        book.arrange_pivot(index, |p| p.filters[0].1 = Some("Pears".to_owned()));
        assert!(!book.pivot_tables()[index].rearranged, "the item is layout");
        book.refresh_pivot(index).unwrap();
        assert_eq!(row(&book, sheet, 1, 2), ["Product", "Pears"]);
        assert_eq!(row(&book, sheet, 8, 4), ["Grand Total", "80", "260", "340"]);
        // Another filter does not fit above: the table moves again; with
        // none, the lines they took are cleared.
        book.arrange_pivot(index, |p| p.filters.push((2, Some("Q2".to_owned()))));
        book.refresh_pivot(index).unwrap();
        assert_eq!(book.pivot_tables()[index].range.start, at("A4"));
        assert_eq!(row(&book, sheet, 2, 2), ["Quarter", "Q2"]);
        book.arrange_pivot(index, |p| p.filters.clear());
        book.refresh_pivot(index).unwrap();
        assert_eq!(row(&book, sheet, 1, 2), ["", ""]);
        assert_eq!(row(&book, sheet, 2, 2), ["", ""]);
        // Something where a filter would go keeps it from being added.
        book.set_input(sheet, at("B2"), "mine").unwrap();
        book.arrange_pivot(index, |p| p.filters = vec![(1, None)]);
        assert_eq!(
            book.refresh_pivot(index),
            Err(PivotError::WouldOverwrite(CellRange::single(at("B2"))))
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
        // Nor one field's, from Field Settings.
        book.arrange_pivot(index, |p| {
            p.fields[0].set_field_layout(FieldLayout {
                form: PivotLayout::Outline,
                subtotals: PivotSubtotals::Hidden,
                blank_row: true,
                repeat_labels: true,
                show_all: true,
                functions: Default::default(),
                page_break: false,
                new_items: false,
            });
        });
        let field = &book.pivot_tables()[index].fields[0];
        assert!(!book.pivot_tables()[index].rearranged);
        assert!(field.outline && !field.compact && !field.subtotal && field.show_all);
        // Tabular leaves the compact flag, as Excel's dialog does.
        book.arrange_pivot(index, |p| {
            p.fields[0].compact = true;
            let layout = FieldLayout {
                form: PivotLayout::Tabular,
                ..p.fields[0].field_layout()
            };
            p.fields[0].set_field_layout(layout);
        });
        let field = &book.pivot_tables()[index].fields[0];
        assert!(!field.outline && field.compact);
        assert_eq!(field.field_layout().form, PivotLayout::Tabular);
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
        // A heading that went takes its field off the table, as in Excel.
        book.refresh_pivot(index).unwrap();
        assert!(book.pivot_tables()[index].data.is_empty());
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

    // The grids below are Excel's (pivot-filter-multi*.xlsx,
    // pivot-show-*.xlsx, pivot-group-*.xlsx and pivot-calc-*.xlsx in the
    // oracle fixtures, which the oracle test compares whole).

    #[test]
    fn a_filter_on_several_items_lets_through_those_it_does_not_hide() {
        let (mut book, sheet, index) = book();
        book.arrange_pivot(index, |p| {
            p.rows = vec![0];
            p.filters = vec![(1, None)];
            p.fields[1].multiple = true;
            p.fields[1].hidden = vec!["Figs".to_owned()];
            p.range = CellRange::single(at("A1"));
        });
        book.refresh_pivot(index).unwrap();
        assert_eq!(row(&book, sheet, 1, 2), ["Product", "(Multiple Items)"]);
        assert_eq!(row(&book, sheet, 5, 4), ["North", "200", "240", "440"]);
        assert_eq!(
            row(&book, sheet, 8, 4),
            ["Grand Total", "365", "515", "880"]
        );
        // With one item left, the filter shows it.
        book.arrange_pivot(index, |p| p.fields[1].hidden.push("Apples".to_owned()));
        book.refresh_pivot(index).unwrap();
        assert_eq!(row(&book, sheet, 1, 2), ["Product", "Pears"]);
        assert_eq!(row(&book, sheet, 8, 4), ["Grand Total", "80", "260", "340"]);
    }

    #[test]
    fn values_are_shown_as_shares_differences_running_totals_and_ranks() {
        let shown_as = |show_as: ShowAs, base_field: usize, base_item: BaseItem| {
            let (book, index) = laid_out(|p| {
                p.data[0].show_as = show_as;
                p.data[0].base_field = base_field;
                p.data[0].base_item = base_item;
                p.data[0].num_fmt = show_as.is_percentage().then(|| PivotNumFmt {
                    id: 10,
                    code: Some("0.00%".to_owned()),
                });
            });
            grid(&book, index)
        };
        let g = shown_as(ShowAs::PercentOfCol, 0, BaseItem::default());
        // A cell with no records is a share of nothing.
        assert_eq!(g[2], ["North", "51.28%", "46.15%", "48.21%"]);
        assert_eq!(g[5], ["Figs", "0.00%", "5.13%", "3.08%"]);
        assert_eq!(g[14], ["Grand Total", "100.00%", "100.00%", "100.00%"]);
        // % of Q1: no Q1 sale is #NULL!, a total over quarters is empty.
        let g = shown_as(ShowAs::Percent, 2, BaseItem::Item(0));
        assert_eq!(g[2], ["North", "100.00%", "135.00%", ""]);
        assert_eq!(g[11], ["Apples", "100.00%", "#NULL!", ""]);
        assert_eq!(g[5], ["Figs", "", "", ""]);
        // Difference from the next product; the last has none.
        let g = shown_as(ShowAs::Difference, 1, BaseItem::Next);
        assert_eq!(g[3], ["Apples", "40", "60", "100"]);
        assert_eq!(g[11], ["Apples", "70", "-60", "10"]);
        assert_eq!(g[5], ["Figs", "", "", ""]);
        assert_eq!(g[2], ["North", "", "", ""]);
        // Running total down the products of each region.
        let g = shown_as(ShowAs::RunningTotal, 1, BaseItem::default());
        assert_eq!(g[5], ["Figs", "200", "270", "470"]);
        assert_eq!(g[11], ["Apples", "70", "0", "70"]);
        // Ranks among the regions, largest first.
        let g = shown_as(ShowAs::RankDescending, 0, BaseItem::default());
        assert_eq!(g[2], ["North", "1", "1", "1"]);
        // A share of each region's own total.
        let g = shown_as(ShowAs::PercentOfParent, 0, BaseItem::default());
        assert_eq!(g[3], ["Apples", "60.00%", "55.56%", "57.45%"]);
        assert_eq!(g[14], ["Grand Total", "", "", ""]);
        let g = shown_as(ShowAs::Index, 0, BaseItem::default());
        assert_eq!(g[3][2], "0.925925926");
        assert_eq!(
            ShowAs::from_file("percentOfParentRow"),
            Some(ShowAs::PercentOfParentRow)
        );
        assert!(ShowAs::PercentOfParentRow.is_extended() && !ShowAs::Percent.is_extended());
        assert_eq!(BaseItem::from_file(1_048_828), BaseItem::Previous);
    }

    /// The fixture with a Date column, as Excel's grouping fixtures have.
    fn dated() -> (Book, SheetId, usize) {
        let (mut book, sheet, index) = book();
        let data = book.first_sheet();
        book.set_input(data, at("F1"), "Date").unwrap();
        let dates = [
            (2024, 1, 15),
            (2024, 2, 20),
            (2024, 4, 3),
            (2024, 5, 28),
            (2024, 7, 4),
            (2024, 8, 19),
            (2024, 10, 1),
            (2024, 12, 24),
            (2025, 1, 9),
            (2025, 3, 14),
            (2025, 6, 30),
            (2025, 11, 11),
        ];
        for (i, (y, m, d)) in dates.iter().enumerate() {
            book.set_input(data, CellRef::new(i as u32 + 1, 5), &format!("{m}/{d}/{y}"))
                .unwrap();
        }
        book.arrange_pivot(index, |p| {
            p.source.range = Some(range("A1:F13"));
            p.fields.push(PivotField {
                name: "Date".to_owned(),
                ..PivotField::default()
            });
        });
        (book, sheet, index)
    }

    #[test]
    fn a_format_names_its_field_where_fields_taken_away_moved_it() {
        use crate::book::pivot_formats::{PivotArea, PivotFormatKind, PivotReference};
        let (mut book, _, index) = dated();
        book.arrange_pivot(index, |p| (p.rows, p.cols) = (vec![0, 5], vec![]));
        let by = Grouping::Dates {
            units: vec![DateUnit::Months, DateUnit::Years],
            start: None,
            end: None,
            days: 1.,
        };
        book.group_pivot_field(index, 5, &by).unwrap();
        book.refresh_pivot(index).unwrap();
        let picks = ["North", "South"].map(|r| (0, r.to_owned()));
        book.group_pivot_items(index, &picks).unwrap();
        book.refresh_pivot(index).unwrap();
        assert_eq!(book.pivot_tables()[index].fields[8].name, "Region2");
        let format = PivotFormat {
            kind: PivotFormatKind::Chart {
                chart: 0,
                format: 0,
                series: true,
            },
            areas: vec![PivotArea {
                field: Some(8),
                label_only: true,
                references: vec![PivotReference {
                    dim: PivotDim::Field(8),
                    items: vec!["Group1".to_owned()],
                    subtotal: false,
                }],
                ..PivotArea::default()
            }],
            place: None,
        };
        book.arrange_pivot(index, |p| p.formats = vec![format]);
        // The dates ungrouped take the two fields before Region2 away:
        // the format names it where it is now.
        book.ungroup_pivot_field(index, 6).unwrap();
        let pivot = &book.pivot_tables()[index];
        assert_eq!(pivot.fields[6].name, "Region2");
        let area = &pivot.formats[0].areas[0];
        assert_eq!(
            (area.field, area.references[0].dim),
            (Some(6), PivotDim::Field(6))
        );
        // Region2 taken apart takes the format with it.
        book.ungroup_pivot_field(index, 6).unwrap();
        assert!(book.pivot_tables()[index].formats.is_empty());
    }

    #[test]
    fn a_label_of_grouped_dates_is_grouped_as_the_dates_are() {
        let (mut book, _, index) = dated();
        book.arrange_pivot(index, |p| (p.rows, p.cols) = (vec![5], vec![]));
        let by = Grouping::Dates {
            units: vec![DateUnit::Months, DateUnit::Years],
            start: Some(crate::format::date_serial(2024, 3, 1)),
            end: None,
            days: 1.,
        };
        book.group_pivot_field(index, 5, &by).unwrap();
        // "Jan" is a label of "Months (Date)": Excel's Grouping dialog
        // opens on Date, showing how it is grouped.
        assert_eq!(book.pivot_tables()[index].fields[6].name, "Months (Date)");
        assert_eq!(book.pivot_grouped_field(index, 6), 5);
        assert_eq!(book.pivot_grouped_field(index, 7), 5);
        assert_eq!(book.pivot_grouped_field(index, 0), 0);
        assert_eq!(book.pivot_field_grouping(index, 5), Some(by));
        assert_eq!(book.pivot_field_grouping(index, 0), None);
        // Grouped again, by quarters: the months and years make way.
        let quarters = Grouping::Dates {
            units: vec![DateUnit::Quarters],
            start: None,
            end: None,
            days: 1.,
        };
        book.group_pivot_field(index, 5, &quarters).unwrap();
        let pivot = &book.pivot_tables()[index];
        assert_eq!(pivot.fields.len(), 7);
        assert_eq!(pivot.fields[6].name, "Quarters (Date)");
        assert_eq!(pivot.rows, [6]);
        assert_eq!(book.pivot_field_grouping(index, 5), Some(quarters));
        // Numbers grouped in place are their own field's, and grouped
        // again in place.
        book.arrange_pivot(index, |p| p.rows = vec![4]);
        let tens = Grouping::Numbers {
            start: Some(0.),
            end: None,
            by: 10.,
        };
        book.group_pivot_field(index, 4, &tens).unwrap();
        assert_eq!(book.pivot_grouped_field(index, 4), 4);
        let fives = Grouping::Numbers {
            start: None,
            end: Some(50.),
            by: 5.,
        };
        book.group_pivot_field(index, 4, &fives).unwrap();
        assert_eq!(book.pivot_field_grouping(index, 4), Some(fives));
        book.refresh_pivot(index).unwrap();
    }

    #[test]
    fn a_date_field_left_ungrouped_shows_its_items_as_dates() {
        let (mut book, _, index) = dated();
        book.arrange_pivot(index, |p| (p.rows, p.cols) = (vec![5], vec![]));
        book.refresh_pivot(index).unwrap();
        let g = grid(&book, index);
        assert_eq!(g[1], ["1/15/2024", "120"]);
        assert_eq!(g[12], ["11/11/2025", "90"]);
        // Across the top, under Quarter in the compact form, and as the
        // item a filter lets through.
        book.arrange_pivot(index, |p| (p.rows, p.cols) = (vec![2], vec![5]));
        book.refresh_pivot(index).unwrap();
        let g = grid(&book, index);
        assert_eq!(g[1][1..3], ["1/15/2024", "2/20/2024"]);
        assert_eq!(g[2][..2], ["Q1", "120"]);
        // Other numbers in those cells lose the date format.
        book.arrange_pivot(index, |p| (p.rows, p.cols) = (vec![4], vec![]));
        book.refresh_pivot(index).unwrap();
        assert_eq!(grid(&book, index)[1], ["2", "55"]);
        book.arrange_pivot(index, |p| {
            (p.rows, p.filters) = (vec![2], vec![(5, Some("45306".to_owned()))]);
        });
        book.refresh_pivot(index).unwrap();
        let pivot = &book.pivot_tables()[index];
        let filter = CellRef::new(pivot.range.start.row - 2, 1);
        assert_eq!(book.display(pivot.sheet, filter).unwrap(), "1/15/2024");
    }

    #[test]
    fn dates_numbers_and_items_are_grouped_and_ungrouped_as_excel_groups_them() {
        // Dates by quarter and year, the years outermost.
        let (mut book, _, index) = dated();
        book.arrange_pivot(index, |p| p.rows = vec![5]);
        book.group_pivot_field(
            index,
            5,
            &Grouping::Dates {
                units: vec![DateUnit::Quarters, DateUnit::Years],
                start: None,
                end: None,
                days: 1.,
            },
        )
        .unwrap();
        let pivot = &book.pivot_tables()[index];
        assert_eq!(pivot.rows, [7, 6]);
        assert_eq!(pivot.fields[6].name, "Quarters (Date)");
        assert_eq!(
            pivot.fields[7].cache_items,
            ["<1/15/2024", "2024", "2025", ">11/12/2025"]
        );
        book.refresh_pivot(index).unwrap();
        assert_eq!(
            grid(&book, index)[2..6],
            lines(&[
                &["2024", "365", "360", "725"],
                &["Qtr1", "200", "", "200"],
                &["Qtr2", "95", "40", "135"],
                &["Qtr3", "", "210", "210"],
            ])
        );
        assert_eq!(grid(&book, index)[10], ["Qtr4", "", "90", "90"]);
        // Ungrouping brings the dates back in their place.
        book.ungroup_pivot_field(index, 6).unwrap();
        let pivot = &book.pivot_tables()[index];
        assert_eq!((pivot.rows.clone(), pivot.fields.len()), (vec![5], 6));

        // Units in ranges of four from 1 to 12.
        let (mut book, _, index) = dated();
        book.arrange_pivot(index, |p| p.rows = vec![4]);
        let grouping = Grouping::Numbers {
            start: Some(1.),
            end: Some(12.),
            by: 4.,
        };
        book.group_pivot_field(index, 4, &grouping).unwrap();
        book.refresh_pivot(index).unwrap();
        assert_eq!(
            grid(&book, index)[2..6],
            lines(&[
                &["1-4", "25", "70", "95"],
                &["5-8", "150", "260", "410"],
                &["9-12", "215", "255", "470"],
                &["Grand Total", "390", "585", "975"],
            ])
        );
        book.ungroup_pivot_field(index, 4).unwrap();
        assert!(book.pivot_tables()[index].fields[4].group.is_none());

        // Apples and Pears into Group1, outside the products.
        let (mut book, _, index) = dated();
        book.arrange_pivot(index, |p| p.rows = vec![1]);
        let picked = vec!["Apples".to_owned(), "Pears".to_owned()];
        book.group_pivot_field(index, 1, &Grouping::Items(picked))
            .unwrap();
        let pivot = &book.pivot_tables()[index];
        assert_eq!(pivot.rows, [6, 1]);
        assert_eq!(pivot.fields[6].name, "Product2");
        assert_eq!(pivot.fields[6].cache_items, ["Figs", "Group1"]);
        book.refresh_pivot(index).unwrap();
        assert_eq!(
            grid(&book, index)[2..8],
            lines(&[
                &["Group1", "365", "515", "880"],
                &["Apples", "285", "255", "540"],
                &["Pears", "80", "260", "340"],
                &["Figs", "25", "70", "95"],
                &["Figs", "25", "70", "95"],
                &["Grand Total", "390", "585", "975"],
            ])
        );
        // Text is not grouped in ranges.
        assert!(book.group_pivot_field(index, 0, &grouping).is_err());
    }

    #[test]
    fn a_calculated_field_works_on_the_sums_of_the_fields_it_names() {
        let (mut book, _, index) = book();
        book.arrange_pivot(index, |p| p.data.clear());
        let field = book
            .add_calculated_field(index, "Price", "=Amount/Units")
            .unwrap();
        assert_eq!(field, 5);
        assert_eq!(book.pivot_tables()[index].data[0].name, "Sum of Price");
        book.refresh_pivot(index).unwrap();
        let g = grid(&book, index);
        // The sum of the amounts over the sum of the units, not the sum of
        // each record's price; nothing over nothing where there are none.
        assert_eq!(g[2], ["North", "11.76470588", "12.27272727", "12.05128205"]);
        assert_eq!(g[5], ["Figs", "#DIV/0!", "15", "15"]);
        assert_eq!(g[14][3], "12.03703704");
        assert!(book.add_calculated_field(index, "price", "=1").is_err());
        assert!(
            book.add_calculated_field(index, "Odd", "=Amount+(")
                .is_err()
        );
        assert!(book.add_calculated_field(index, "None", "=2*3").is_err());
    }

    #[test]
    fn a_calculated_field_can_name_another_and_be_changed_or_taken_away() {
        let (mut book, _, index) = book();
        let profit = book
            .add_calculated_field(index, "Profit", "=Amount-Units*5")
            .unwrap();
        let margin = book
            .add_calculated_field(index, "Margin", "=Profit/Amount")
            .unwrap();
        book.refresh_pivot(index).unwrap();
        // From the sums, as Excel works it: (200 - 17*5) / 200 for North
        // in Q1, and #DIV/0! where there is no amount.
        let g = grid(&book, index);
        assert_eq!(g[3][..3], ["North", "200", "115"]);
        assert_eq!(g[3][3], "0.575");
        assert_eq!(g[6][3], "#DIV/0!");
        // Changed, and naming itself refused.
        book.change_calculated_field(index, margin, "=Profit*2")
            .unwrap();
        assert!(
            book.change_calculated_field(index, margin, "=Margin+1")
                .is_err()
        );
        assert!(book.change_calculated_field(index, 3, "=1").is_err());
        book.refresh_pivot(index).unwrap();
        assert_eq!(grid(&book, index)[3][3], "230");
        // Taken away with its value field, the later one moving down.
        book.remove_calculated_field(index, profit).unwrap();
        let pivot = &book.pivot_tables()[index];
        assert_eq!(pivot.fields.len(), 6);
        assert_eq!(pivot.fields[5].name, "Margin");
        assert_eq!(
            pivot.data.iter().map(|d| d.field).collect::<Vec<_>>(),
            [3, 5]
        );
        book.refresh_pivot(index).unwrap();
        assert_eq!(grid(&book, index)[3][2], "#NAME?");
        assert!(book.remove_calculated_field(index, 0).is_err());
    }

    #[test]
    fn a_calculated_item_is_worked_out_cell_by_cell_and_totalled_as_excel_does() {
        let (mut book, _, index) = book();
        book.arrange_pivot(index, |p| p.rows = vec![1]);
        book.add_calculated_item(index, 1, "Orchard", "=Apples+Pears")
            .unwrap();
        let item = &book.pivot_tables()[index].fields[1].calculated_items[0];
        assert_eq!(item.formula, "Product[Apples]+Product[Pears]");
        book.refresh_pivot(index).unwrap();
        // The grand totals take the item in, as Excel's do.
        assert_eq!(
            grid(&book, index),
            lines(&[
                &["Sum of Amount", "Column Labels", "", ""],
                &["Row Labels", "Q1", "Q2", "Grand Total"],
                &["Apples", "285", "255", "540"],
                &["Pears", "80", "260", "340"],
                &["Figs", "25", "70", "95"],
                &["Orchard", "365", "515", "880"],
                &["Grand Total", "755", "1100", "1855"],
            ])
        );
        // Dividing by nothing in one cell runs into its totals; the items
        // it names hidden, it still reads them.
        book.change_calculated_item(index, 1, "Orchard", "=Apples/(Pears-80)")
            .unwrap();
        book.refresh_pivot(index).unwrap();
        let g = grid(&book, index);
        assert_eq!(g[5], ["Orchard", "#DIV/0!", "1.416666667", "#DIV/0!"]);
        assert_eq!(g[6], ["Grand Total", "#DIV/0!", "586.4166667", "#DIV/0!"]);
        book.change_calculated_item(index, 1, "Orchard", "=Apples+Pears")
            .unwrap();
        book.arrange_pivot(index, |p| {
            p.fields[1].hidden = vec!["Apples".to_owned(), "Pears".to_owned()];
        });
        book.refresh_pivot(index).unwrap();
        assert_eq!(
            grid(&book, index)[2..],
            lines(&[
                &["Figs", "25", "70", "95"],
                &["Orchard", "365", "515", "880"],
                &["Grand Total", "390", "585", "975"],
            ])
        );
        // Under each region, where the items it names have no records, a
        // calculated item is 0; and a subtotal takes it in.
        book.arrange_pivot(index, |p| {
            p.fields[1].hidden.clear();
            p.rows = vec![0, 1];
        });
        book.add_calculated_item(index, 1, "Plus", "=Figs+10")
            .unwrap();
        book.refresh_pivot(index).unwrap();
        let g = grid(&book, index);
        assert_eq!(g[2], ["North", "410", "550", "960"]);
        assert_eq!(g[6], ["Orchard", "200", "240", "440"]);
        assert_eq!(g[7], ["Plus", "10", "40", "50"]);
        // Counted, the counts are put together; averaged, Excel would not.
        book.arrange_pivot(index, |p| p.data[0].function = Aggregate::Count);
        book.refresh_pivot(index).unwrap();
        assert_eq!(grid(&book, index)[6], ["Orchard", "2", "2", "4"]);
        book.arrange_pivot(index, |p| p.data[0].function = Aggregate::Average);
        assert!(matches!(
            book.refresh_pivot(index),
            Err(PivotError::Unsupported(_))
        ));
        assert!(book.add_calculated_item(index, 1, "More", "=1").is_err());
        book.arrange_pivot(index, |p| p.data[0].function = Aggregate::Sum);
        // Refused: a name taken, a formula that does not read, an item
        // there is not, another field's item, a field of numbers grouped.
        assert!(book.add_calculated_item(index, 1, "apples", "=1").is_err());
        assert!(
            book.add_calculated_item(index, 1, "Odd", "=Apples+(")
                .is_err()
        );
        assert!(book.add_calculated_item(index, 1, "Odd", "=Kiwis").is_err());
        assert!(
            book.add_calculated_item(index, 1, "Odd", "=Region[North]")
                .is_err()
        );
        // Taken away, it leaves the table.
        book.remove_calculated_item(index, 1, "Plus").unwrap();
        book.remove_calculated_item(index, 1, "Orchard").unwrap();
        assert!(book.remove_calculated_item(index, 1, "Orchard").is_err());
        book.refresh_pivot(index).unwrap();
        let g = grid(&book, index);
        assert_eq!(g[2], ["North", "200", "270", "470"]);
        assert_eq!(g.last().unwrap(), &["Grand Total", "390", "585", "975"]);
    }

    /// Where Excel 365 broke the pages it printed of tables laid out so.
    #[test]
    fn a_page_break_goes_under_each_items_group_but_the_last() {
        type Arrange = fn(&mut PivotTable);
        let cases: [(&str, Arrange, &[u32]); 9] = [
            ("compact", |_| {}, &[9, 13]),
            ("bottom", |p| p.fields[0].subtotal_top = false, &[10, 15]),
            ("tabular", |p| p.set_layout(PivotLayout::Tabular), &[9, 13]),
            (
                "repeated",
                |p| {
                    p.set_layout(PivotLayout::Tabular);
                    p.fields[0].repeat_labels = true;
                },
                &[9, 13],
            ),
            ("innermost", |p| p.rows = vec![0], &[]),
            // The first collapsed item ends the breaks.
            (
                "first collapsed",
                |p| p.fields[0].collapsed = vec!["North".to_owned()],
                &[],
            ),
            (
                "second collapsed",
                |p| {
                    p.set_layout(PivotLayout::Tabular);
                    p.fields[0].collapsed = vec!["South".to_owned()];
                },
                &[9],
            ),
            (
                "last collapsed",
                |p| p.fields[0].collapsed = vec!["East".to_owned()],
                &[9, 13],
            ),
            // A field between two others: under its last item too, where
            // the next region starts.
            (
                "middle",
                |p| {
                    (p.rows, p.cols) = (vec![0, 1, 2], vec![]);
                    (p.fields[0].page_break, p.fields[1].page_break) = (false, true);
                },
                &[8, 11, 13, 17, 19, 21, 24, 26],
            ),
        ];
        for (name, arrange, expected) in cases {
            let (mut book, sheet, index) = book();
            book.arrange_pivot(index, |p| {
                (p.rows, p.cols) = (vec![0, 1], vec![2]);
                p.fields[0].page_break = true;
                arrange(p);
            });
            book.refresh_pivot(index).unwrap();
            // Rows as Excel numbers them.
            let breaks: Vec<u32> = book
                .pivot_page_breaks(sheet)
                .iter()
                .map(|r| r + 1)
                .collect();
            assert_eq!(breaks, expected, "{name}");
            let pages = crate::print::paginate(&book, sheet, book.page_setup(sheet));
            assert_eq!(pages.pages.len(), expected.len() + 1, "{name}");
        }
    }

    #[test]
    fn a_new_item_is_hidden_with_the_others_of_a_manual_filter() {
        for taken_in in [false, true] {
            let (mut book, sheet, index) = book();
            book.arrange_pivot(index, |p| {
                p.fields[0].hidden = vec!["South".to_owned()];
                p.fields[0].new_items = taken_in;
            });
            book.refresh_pivot(index).unwrap();
            let data = book.first_sheet();
            book.set_input(data, at("A2"), "West").unwrap();
            book.refresh_pivot(index).unwrap();
            let shown =
                (0..40).any(|r| book.display(sheet, CellRef::new(r, 0)).as_deref() == Some("West"));
            assert_eq!(shown, taken_in);
            let hidden = &book.pivot_tables()[index].fields[0].hidden;
            assert_eq!(hidden.contains(&"West".to_owned()), !taken_in);
        }
    }

    #[test]
    fn several_subtotals_have_no_one_value_for_getpivotdata() {
        let (mut book, sheet, index) = book();
        book.arrange_pivot(index, |p| {
            p.fields[0].functions[Aggregate::Average as usize] = true;
        });
        book.refresh_pivot(index).unwrap();
        let ask = "=GETPIVOTDATA(\"Amount\",A3,\"Region\",\"North\")";
        book.set_input(sheet, at("Z1"), ask).unwrap();
        assert_eq!(book.get(sheet, at("Z1")), Some(&CellValue::Number(94.)));
        book.arrange_pivot(index, |p| {
            p.fields[0].functions[Aggregate::Max as usize] = true;
        });
        book.refresh_pivot(index).unwrap();
        book.set_input(sheet, at("Z1"), ask).unwrap();
        let refused = CellValue::Error(crate::CellError::Ref);
        assert_eq!(book.get(sheet, at("Z1")), Some(&refused));
    }
}
