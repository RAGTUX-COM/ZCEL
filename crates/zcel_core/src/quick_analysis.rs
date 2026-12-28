//! Quick Analysis: what Excel offers for a block of cells, by whether it
//! holds numbers, dates or texts, and the totals it writes under or beside
//! it. The rules are the ones Excel for Windows showed
//! (`tools/oracle/windows/quick-analysis.ps1`).

use crate::autosum::AutoSumFunction;
use crate::formula::{StructuredRef, TableItems};
use crate::{Book, CellRange, CellRef, CellValue, MAX_COLS, MAX_ROWS, SheetId, Table, column_name};

/// A row of the Formatting page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuickFormat {
    DataBars,
    ColorScale,
    IconSet,
    GreaterThan,
    LessThan,
    EqualTo,
    TextContains,
    TopTenPercent,
    Duplicates,
    Unique,
    LastMonth,
    LastWeek,
    Yesterday,
    Clear,
}

impl QuickFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::DataBars => "Data Bars",
            Self::ColorScale => "Color Scale",
            Self::IconSet => "Icon Set",
            Self::GreaterThan => "Greater Than",
            Self::LessThan => "Less Than",
            Self::EqualTo => "Equal To",
            Self::TextContains => "Text Contains",
            Self::TopTenPercent => "Top 10%",
            Self::Duplicates => "Duplicate Values",
            Self::Unique => "Unique Values",
            Self::LastMonth => "Last Month",
            Self::LastWeek => "Last Week",
            Self::Yesterday => "Yesterday",
            Self::Clear => "Clear Format",
        }
    }
}

/// What a total adds up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuickTotal {
    Sum,
    Average,
    Count,
    Percent,
    Running,
}

impl QuickTotal {
    pub const ALL: [Self; 5] = [
        Self::Sum,
        Self::Average,
        Self::Count,
        Self::Percent,
        Self::Running,
    ];

    /// Its name on the Totals page, which is also what is written at the
    /// head of the totals.
    pub fn label(self) -> &'static str {
        match self {
            Self::Sum => "Sum",
            Self::Average => "Average",
            Self::Count => "Count",
            Self::Percent => "% Total",
            Self::Running => "Running Total",
        }
    }

    /// The function, and its number in SUBTOTAL that leaves hidden rows
    /// out. Count counts all that is filled in.
    fn function(self) -> (&'static str, u32) {
        match self {
            Self::Average => (AutoSumFunction::Average.name(), 101),
            Self::Count => ("COUNTA", 103),
            _ => (AutoSumFunction::Sum.name(), 109),
        }
    }
}

/// The block Quick Analysis works on: its headings apart, and what kinds
/// of values the rest, the body, holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuickBlock {
    pub range: CellRange,
    /// Its first row, or its first column, is headings.
    pub heading_row: bool,
    pub heading_col: bool,
    pub numbers: bool,
    pub dates: bool,
    pub texts: bool,
    /// It holds truth values or errors.
    others: bool,
}

/// The totals of a block: the cells that get them, what is written there,
/// and the label at their head with its cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickTotals {
    pub range: CellRange,
    pub formulas: Vec<(CellRef, String)>,
    pub label: Option<CellRef>,
}

impl QuickBlock {
    /// The block `range` is, or `None` where Excel offers no analysis: with
    /// fewer than two cells filled, or whole rows or columns.
    pub fn of(book: &Book, sheet: SheetId, range: CellRange) -> Option<Self> {
        if !Self::is_offered(book, sheet, range) {
            return None;
        }
        let texts = |cells: CellRange| {
            let mut any = false;
            let all = book.values_in(sheet, cells).all(|(_, value)| {
                any = true;
                matches!(value, CellValue::Text(_))
            });
            all && any
        };
        let mut block = Self {
            range,
            heading_row: false,
            heading_col: false,
            numbers: false,
            dates: false,
            texts: false,
            others: false,
        };
        // Texts alone have no headings.
        if !texts(range) {
            block.heading_row = range.rows() > 1
                && texts(CellRange::new(
                    range.start,
                    CellRef::new(range.start.row, range.end.col),
                ));
            let first = range.start.row + u32::from(block.heading_row);
            block.heading_col = range.cols() > 1
                && texts(CellRange::new(
                    CellRef::new(first, range.start.col),
                    CellRef::new(range.end.row, range.start.col),
                ));
        }
        for (at, value) in book.values_in(sheet, block.body()) {
            match value {
                CellValue::Text(_) => block.texts = true,
                CellValue::Number(_) => {
                    let date = book.format_at(sheet, at).is_some_and(|f| f.is_date());
                    block.dates |= date;
                    block.numbers |= !date;
                }
                _ => block.others = true,
            }
            if block.numbers && block.texts {
                break;
            }
        }
        Some(block)
    }

    /// Whether Excel offers to analyse `range`: two of its cells are
    /// filled, and it is not whole rows or columns.
    pub fn is_offered(book: &Book, sheet: SheetId, range: CellRange) -> bool {
        !range.is_whole_rows()
            && !range.is_whole_columns()
            && book.occupied_cells(sheet, range).nth(1).is_some()
    }

    /// The cells without the headings.
    pub fn body(&self) -> CellRange {
        CellRange::new(
            CellRef::new(
                self.range.start.row + u32::from(self.heading_row),
                self.range.start.col + u32::from(self.heading_col),
            ),
            self.range.end,
        )
    }

    /// There is nothing to add up: it can be counted and that is all.
    pub fn only_texts(&self) -> bool {
        self.texts && !(self.numbers || self.dates || self.others)
    }

    /// The choices of the Formatting page.
    pub fn formats(&self) -> Vec<QuickFormat> {
        use QuickFormat::*;
        let or = |texts, none| if self.texts { texts } else { none };
        if self.numbers || !(self.dates || self.texts) {
            let last = or(TextContains, TopTenPercent);
            vec![DataBars, ColorScale, IconSet, GreaterThan, last, Clear]
        } else if self.dates {
            let third = or(Yesterday, GreaterThan);
            let fourth = or(TextContains, LessThan);
            vec![LastMonth, LastWeek, third, fourth, EqualTo, Clear]
        } else {
            vec![TextContains, Duplicates, Unique, EqualTo, Clear]
        }
    }

    /// The totals offered under it and to its right.
    pub fn totals(&self) -> &'static [QuickTotal] {
        match self.only_texts() {
            true => &[QuickTotal::Count],
            false => &QuickTotal::ALL,
        }
    }

    /// `total` of every column in the row under the block, or with `right`
    /// of every row in the column right of it. In a `table` they are
    /// written with its names and leave hidden rows out. `None` at the
    /// sheet's edge.
    pub fn plan_totals(
        &self,
        total: QuickTotal,
        right: bool,
        table: Option<&Table>,
    ) -> Option<QuickTotals> {
        let (range, body) = (self.range, self.body());
        let (row, col) = (range.end.row + 1, range.end.col + 1);
        if (right && col >= MAX_COLS) || (!right && row >= MAX_ROWS) {
            return None;
        }
        // A table's totals are in its totals row, wherever the block ends.
        let row = table.map_or(row, |t| match t.totals_range() {
            Some(totals) => totals.start.row,
            None => t.range.end.row + 1,
        });
        let (range, label) = match right {
            true => (
                CellRange::new(
                    CellRef::new(body.start.row, col),
                    CellRef::new(body.end.row, col),
                ),
                // A table's heading is over its rows, chosen with them or not.
                match table.filter(|t| t.data_range() == Some(self.rows_of(t))) {
                    Some(t) => t.header_range().map(|h| CellRef::new(h.start.row, col)),
                    None => (self.heading_row).then_some(CellRef::new(range.start.row, col)),
                },
            ),
            false => (
                CellRange::new(
                    CellRef::new(row, body.start.col),
                    CellRef::new(row, body.end.col),
                ),
                self.heading_col
                    .then_some(CellRef::new(row, range.start.col)),
            ),
        };
        let writer = Writer {
            body,
            total,
            table: table.map(|t| (t, t.data_range() == Some(self.rows_of(t)))),
        };
        let (rows, cols) = (
            range.start.row..=range.end.row,
            range.start.col..=range.end.col,
        );
        let formulas = rows
            .flat_map(|row| cols.clone().map(move |col| CellRef::new(row, col)))
            .map(|at| {
                let formula = match right {
                    true => writer.beside(at.row),
                    false => writer.under(at.col),
                };
                (at, format!("={formula}"))
            })
            .collect();
        Some(QuickTotals {
            range,
            formulas,
            label,
        })
    }

    /// The rows of the body, over the columns of `table`.
    fn rows_of(&self, table: &Table) -> CellRange {
        let body = self.body();
        CellRange::new(
            CellRef::new(body.start.row, table.range.start.col),
            CellRef::new(body.end.row, table.range.end.col),
        )
    }
}

/// `$B$2`.
fn fixed(at: CellRef) -> String {
    format!("${}${}", column_name(at.col), at.row + 1)
}

/// `$B$2:B4`, and one cell in full too, as Excel writes them here.
fn from_first(first: CellRef, last: CellRef) -> String {
    format!("{}:{last}", fixed(first))
}

/// Writes the formulas of one of the totals.
struct Writer<'a> {
    body: CellRange,
    total: QuickTotal,
    /// The table the block is in, and whether the block has all its rows.
    table: Option<(&'a Table, bool)>,
}

impl Writer<'_> {
    /// A function over `cells`: the total's own, or in a table SUBTOTAL.
    fn call(&self, cells: &str) -> String {
        let (name, code) = self.total.function();
        match self.table {
            Some(_) => format!("SUBTOTAL({code},{cells})"),
            None => format!("{name}({cells})"),
        }
    }

    /// The columns of the block by the table's names for them.
    fn columns(&self, table: &Table, row: bool) -> String {
        let name = |col: u32| {
            let column = &table.columns[(col - table.range.start.col) as usize];
            column.name.clone()
        };
        let (first, last) = (self.body.start.col, self.body.end.col);
        let sref = StructuredRef {
            // Excel names the table only before a run of columns.
            table: (last > first).then(|| table.name.clone()),
            columns: Some((name(first), (last > first).then(|| name(last)))),
            items: TableItems {
                this_row: row,
                ..TableItems::default()
            },
        };
        sref.to_formula()
    }

    /// All of the block.
    fn all(&self) -> String {
        match self.table {
            Some((table, true)) => self.columns(table, false),
            _ => {
                let (first, last) = (self.body.start, self.body.end);
                match first == last {
                    true => fixed(first),
                    false => format!("{}:{}", fixed(first), fixed(last)),
                }
            }
        }
    }

    fn under(&self, col: u32) -> String {
        let (top, bottom) = (self.body.start, self.body.end.row);
        let cells = CellRange::new(CellRef::new(top.row, col), CellRef::new(bottom, col));
        let own = match self.table {
            Some((table, true)) => {
                let column = &table.columns[(col - table.range.start.col) as usize];
                let sref = StructuredRef {
                    columns: Some((column.name.clone(), None)),
                    ..StructuredRef::default()
                };
                sref.to_formula()
            }
            _ => cells.to_string(),
        };
        match (self.total, self.table) {
            (QuickTotal::Percent, _) => format!("{}/{}", self.call(&own), self.call(&self.all())),
            // Up to the column, by name where it is a table's.
            (QuickTotal::Running, Some((table, true))) => {
                let upto = Writer {
                    body: CellRange::new(top, CellRef::new(bottom, col)),
                    ..*self
                };
                match col == top.col {
                    true => self.call(&own),
                    false => self.call(&upto.columns(table, false)),
                }
            }
            (QuickTotal::Running, _) => self.call(&from_first(top, CellRef::new(bottom, col))),
            _ => self.call(&own),
        }
    }

    fn beside(&self, row: u32) -> String {
        let (first, last) = (self.body.start, self.body.end.col);
        let (name, _) = self.total.function();
        // What a row adds up is seen when it is, so no SUBTOTAL there.
        let own = match self.table {
            Some((table, _)) => format!("{name}({})", self.columns(table, true)),
            None => {
                let cells = CellRange::new(CellRef::new(row, first.col), CellRef::new(row, last));
                format!("{name}({cells})")
            }
        };
        match self.total {
            QuickTotal::Percent => format!("{own}/{}", self.call(&self.all())),
            QuickTotal::Running => self.call(&from_first(first, CellRef::new(row, last))),
            _ => own,
        }
    }
}
