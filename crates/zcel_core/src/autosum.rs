//! AutoSum: the formula Excel writes for Sum, Average, Count Numbers, Max
//! or Min from the selection alone.
//!
//! With one cell selected Excel proposes a formula over the run of
//! numbers above it, or else to its left, and leaves the cell being
//! edited with the range selected, so Enter takes it and anything typed
//! replaces it. With several cells selected it writes at once: a total
//! under each column, beside each row, or both, depending on which edge
//! of the selection is empty. Under a table's column it turns on the
//! table's totals row instead. The rules here are the ones Excel for
//! Windows showed for the cases of `tests/oracle/autosum.txt`
//! (`tools/oracle/windows/autosum.ps1`).

use std::ops::Range;

use crate::{Book, CellRange, CellRef, CellValue, MAX_COLS, MAX_ROWS, SheetId, TotalsFunction};

/// The five functions of the AutoSum button's list, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AutoSumFunction {
    Sum,
    Average,
    Count,
    Max,
    Min,
}

impl AutoSumFunction {
    pub const ALL: [Self; 5] = [Self::Sum, Self::Average, Self::Count, Self::Max, Self::Min];

    /// The worksheet function's name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Sum => "SUM",
            Self::Average => "AVERAGE",
            Self::Count => "COUNT",
            Self::Max => "MAX",
            Self::Min => "MIN",
        }
    }

    /// The name in the button's list.
    pub fn label(self) -> &'static str {
        match self {
            Self::Sum => "Sum",
            Self::Average => "Average",
            Self::Count => "Count Numbers",
            Self::Max => "Max",
            Self::Min => "Min",
        }
    }

    /// The same function in a table's totals row.
    pub fn totals(self) -> TotalsFunction {
        match self {
            Self::Sum => TotalsFunction::Sum,
            Self::Average => TotalsFunction::Average,
            Self::Count => TotalsFunction::CountNums,
            Self::Max => TotalsFunction::Max,
            Self::Min => TotalsFunction::Min,
        }
    }
}

/// What AutoSum does for a selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutoSum {
    /// The cell `at` is edited with `formula` proposed; `arguments` is
    /// the part of it between the parentheses, which Excel selects, and
    /// `range` the cells it names when they are one range.
    Propose {
        at: CellRef,
        formula: String,
        arguments: Range<usize>,
        range: Option<CellRange>,
    },
    /// The formulas are written at once and `selection` selected.
    Write {
        cells: Vec<(CellRef, String)>,
        selection: CellRange,
    },
    /// The table gets its totals row, with `function` under the column
    /// at `column` (counted from the table's first).
    Total {
        table: String,
        column: usize,
        function: TotalsFunction,
    },
}

/// How AutoSum reads a cell when it looks for the numbers to add up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Blank,
    Text,
    Number,
    /// A number that is a total of others: a formula that is one call of
    /// SUM or SUBTOTAL.
    Subtotal,
    /// A number shown as a date, which is a heading to AutoSum.
    Date,
    /// A boolean or an error.
    Other,
}

impl Kind {
    /// What a row or column of headings is made of.
    fn heads(self) -> bool {
        matches!(self, Self::Blank | Self::Text | Self::Date)
    }
}

/// What a formula's arguments are: one range, or cells listed one by one.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Arguments {
    None,
    Range(CellRange),
    Cells(Vec<CellRef>),
}

impl Arguments {
    fn text(&self) -> String {
        match self {
            Self::None => String::new(),
            Self::Range(r) => r.to_string(),
            Self::Cells(cells) => cells
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(","),
        }
    }

    /// The formula: `function` of the arguments, or with `listed` (9 or
    /// 109) SUBTOTAL of them, which leaves out the rows a filter hides.
    fn formula(&self, function: AutoSumFunction, listed: Option<u32>) -> String {
        match listed {
            Some(code) => format!("=SUBTOTAL({code},{})", self.text()),
            None => format!("={}({})", function.name(), self.text()),
        }
    }

    /// The same arguments `rows` and `cols` further on, as a copied
    /// formula has them.
    fn shifted(&self, rows: i64, cols: i64) -> Self {
        match self {
            Self::None => Self::None,
            Self::Range(r) => Self::Range(CellRange::new(
                r.start.offset(rows, cols),
                r.end.offset(rows, cols),
            )),
            Self::Cells(cells) => Self::Cells(cells.iter().map(|c| c.offset(rows, cols)).collect()),
        }
    }
}

struct Reader<'a> {
    book: &'a Book,
    sheet: SheetId,
}

impl Reader<'_> {
    fn kind(&self, at: CellRef) -> Kind {
        match self.book.get(self.sheet, at) {
            None => Kind::Blank,
            Some(CellValue::Text(_)) => Kind::Text,
            Some(CellValue::Number(_)) => {
                if self
                    .book
                    .format_at(self.sheet, at)
                    .is_some_and(|f| f.has_calendar_date())
                {
                    Kind::Date
                } else if self.is_subtotal(at) {
                    Kind::Subtotal
                } else {
                    Kind::Number
                }
            }
            Some(CellValue::Bool(_) | CellValue::Error(_) | CellValue::Picture(_)) => Kind::Other,
        }
    }

    /// Whether the cell's formula is one call of SUM or SUBTOTAL and
    /// nothing more.
    fn is_subtotal(&self, at: CellRef) -> bool {
        let Some(input) = self.book.input(self.sheet, at) else {
            return false;
        };
        let Some(src) = input.strip_prefix('=') else {
            return false;
        };
        let upper = src.to_ascii_uppercase();
        let Some(open) = ["SUM(", "SUBTOTAL("]
            .iter()
            .find(|name| upper.starts_with(**name))
            .map(|name| name.len() - 1)
        else {
            return false;
        };
        // The parenthesis the call opens closes at the formula's end.
        let (mut depth, mut quoted) = (0_i32, false);
        for (i, c) in src.char_indices().skip(open) {
            match c {
                '"' => quoted = !quoted,
                '(' if !quoted => depth += 1,
                ')' if !quoted => {
                    depth -= 1;
                    if depth == 0 {
                        return i + 1 == src.len();
                    }
                }
                _ => {}
            }
        }
        false
    }

    fn is_blank(&self, at: CellRef) -> bool {
        self.kind(at) == Kind::Blank
    }

    /// The numbers found looking from `at` (not itself looked at) up, or
    /// with `left` to the left, no further than `reach` cells: how far
    /// away the nearest is (1 for the cell beside `at`) and the cells to
    /// add up. Blank cells and text before the first number are passed
    /// over and are part of the range; a date, a boolean or an error
    /// there ends the search with nothing. The run of numbers ends at
    /// the first cell that is not one, and at a subtotal; when the
    /// nearest number is itself a subtotal, Sum adds up the subtotals of
    /// the run instead, nearest first.
    fn look(
        &self,
        at: CellRef,
        left: bool,
        reach: u32,
        function: AutoSumFunction,
    ) -> Option<(u32, Arguments)> {
        let cell = |d: u32| {
            if left {
                CellRef::new(at.row, at.col - d)
            } else {
                CellRef::new(at.row - d, at.col)
            }
        };
        // Nothing lies past the last row and column in use.
        let mut near = 1;
        loop {
            if near > reach {
                return None;
            }
            match self.kind(cell(near)) {
                Kind::Blank | Kind::Text => near += 1,
                Kind::Number | Kind::Subtotal => break,
                Kind::Date | Kind::Other => return None,
            }
        }
        let sum = function == AutoSumFunction::Sum;
        let subtotals = sum && self.kind(cell(near)) == Kind::Subtotal;
        let mut far = near;
        let mut totals = vec![cell(near)];
        while far < reach {
            match self.kind(cell(far + 1)) {
                Kind::Number => far += 1,
                Kind::Subtotal if subtotals => {
                    far += 1;
                    totals.push(cell(far));
                }
                Kind::Subtotal if !sum => far += 1,
                _ => break,
            }
        }
        let arguments = if subtotals {
            Arguments::Cells(totals)
        } else {
            Arguments::Range(CellRange::new(cell(far), cell(1)))
        };
        Some((near, arguments))
    }

    /// What one cell's formula adds up: the numbers right above it, else
    /// those right beside it on the left, else the nearest above, else
    /// the nearest on the left.
    fn guess(&self, at: CellRef, function: AutoSumFunction) -> Arguments {
        let up = self.look(at, false, at.row, function);
        if let Some((1, arguments)) = up {
            return arguments;
        }
        let left = self.look(at, true, at.col, function);
        if let Some((1, arguments)) = left {
            return arguments;
        }
        up.or(left).map_or(Arguments::None, |(_, a)| a)
    }

    /// What the total of the cells `from` to `to` of one row or column
    /// adds up, written in the cell after `to`: all of them, or when Sum
    /// finds a subtotal among them, what it would add up looking back
    /// from the total's cell.
    fn total_of(&self, from: CellRef, to: CellRef, function: AutoSumFunction) -> Arguments {
        let range = CellRange::new(from, to);
        let left = from.row == to.row && from.col != to.col;
        let subtotal = function == AutoSumFunction::Sum
            && self
                .book
                .values_in(self.sheet, range)
                .any(|(at, _)| self.kind(at) == Kind::Subtotal);
        if subtotal {
            let (after, reach) = if left {
                (CellRef::new(to.row, to.col + 1), range.cols())
            } else {
                (CellRef::new(to.row + 1, to.col), range.rows())
            };
            if let Some((_, arguments)) = self.look(after, left, reach, function) {
                return arguments;
            }
        }
        Arguments::Range(range)
    }

    /// Sum over cells a filter covers is written as SUBTOTAL, so that it
    /// adds up the rows shown: function 9 in a filtered list, and 109 in
    /// a table with filter buttons, which Excel writes only for a formula
    /// it guesses the range of (`guessed`).
    fn listed(
        &self,
        arguments: &Arguments,
        function: AutoSumFunction,
        guessed: bool,
    ) -> Option<u32> {
        let Arguments::Range(range) = arguments else {
            return None;
        };
        if function != AutoSumFunction::Sum {
            return None;
        }
        if self
            .book
            .auto_filter(self.sheet)
            .is_some_and(|f| f.range.intersection(range).is_some())
        {
            return Some(9);
        }
        let in_table = self
            .book
            .tables_on(self.sheet)
            .any(|t| t.filter.is_some() && t.range.intersection(range).is_some());
        (guessed && in_table).then_some(109)
    }

    fn any(&self, range: CellRange, f: impl Fn(Kind) -> bool) -> bool {
        self.book
            .values_in(self.sheet, range)
            .any(|(at, _)| f(self.kind(at)))
    }
}

fn propose(
    reader: &Reader,
    at: CellRef,
    arguments: &Arguments,
    function: AutoSumFunction,
) -> AutoSum {
    let formula = arguments.formula(function, reader.listed(arguments, function, true));
    let end = formula.len() - 1;
    AutoSum::Propose {
        at,
        arguments: end - arguments.text().len()..end,
        formula,
        range: match arguments {
            Arguments::Range(r) => Some(*r),
            _ => None,
        },
    }
}

/// What AutoSum with `function` does when `selection` is selected and
/// `active` is the active cell.
pub fn auto_sum(
    book: &Book,
    sheet: SheetId,
    selection: CellRange,
    active: CellRef,
    function: AutoSumFunction,
) -> AutoSum {
    let reader = Reader { book, sheet };
    // Whole rows and columns are read as far as the sheet holds anything.
    let selection = match book.used_range(sheet) {
        Some(used) if selection.is_whole_rows() || selection.is_whole_columns() => CellRange::new(
            selection.start,
            CellRef::new(
                selection
                    .end
                    .row
                    .min(used.end.row.max(selection.start.row) + 1),
                selection
                    .end
                    .col
                    .min(used.end.col.max(selection.start.col) + 1),
            ),
        ),
        _ => selection,
    };
    if selection.start == selection.end {
        if let Some(total) = table_total(book, sheet, selection.start, function) {
            return total;
        }
        return propose(
            &reader,
            selection.start,
            &reader.guess(selection.start, function),
            function,
        );
    }
    // Nothing to add up in the selection: it is where totals go.
    if !reader.any(selection, |k| !k.heads()) {
        return unfilled_selection(&reader, selection, active, function);
    }
    filled_selection(&reader, selection, function)
}

/// The cell right under a table's column gives the table its totals row.
fn table_total(
    book: &Book,
    sheet: SheetId,
    at: CellRef,
    function: AutoSumFunction,
) -> Option<AutoSum> {
    let above = CellRef::new(at.row.checked_sub(1)?, at.col);
    let table = book.table_at(sheet, above)?;
    if table.range.contains(at) || table.totals_rows > 0 || book.is_occupied(sheet, at) {
        return None;
    }
    Some(AutoSum::Total {
        table: table.name.clone(),
        column: (at.col - table.range.start.col) as usize,
        function: function.totals(),
    })
}

/// Several cells with nothing to add up among them. Empty cells in one
/// row or column each get the formula the first would be proposed,
/// copied along; otherwise, or when the first finds nothing to add up,
/// the active cell is edited as one cell is.
fn unfilled_selection(
    reader: &Reader,
    selection: CellRange,
    active: CellRef,
    function: AutoSumFunction,
) -> AutoSum {
    let first = reader.guess(selection.start, function);
    let line = selection.rows() == 1 || selection.cols() == 1;
    let blank = !reader.any(selection, |k| k != Kind::Blank);
    if !line || !blank || first == Arguments::None {
        let at = if selection.contains(active) {
            active
        } else {
            selection.start
        };
        return propose(reader, at, &reader.guess(at, function), function);
    }
    let mut cells = Vec::new();
    for row in selection.start.row..=selection.end.row {
        for col in selection.start.col..=selection.end.col {
            let (dr, dc) = (row - selection.start.row, col - selection.start.col);
            let arguments = first.shifted(i64::from(dr), i64::from(dc));
            let listed = reader.listed(&arguments, function, true);
            cells.push((CellRef::new(row, col), arguments.formula(function, listed)));
        }
    }
    AutoSum::Write { cells, selection }
}

/// A selection holding numbers. Rows and columns of headings at its top
/// and left are left out. Totals then go in its empty last row, its
/// empty last column or both (with the total of the totals in the
/// corner), and otherwise in the first empty row under it, or for one
/// row in the first empty column beside it, which the selection grows
/// by.
fn filled_selection(reader: &Reader, selection: CellRange, function: AutoSumFunction) -> AutoSum {
    let mut sel = selection;
    // An empty row or column is a heading only in a block: one column
    // keeps the empty cells at its top, one row those at its left.
    let block = sel.rows() > 1 && sel.cols() > 1;
    let heading = |line: CellRange| {
        !reader.any(line, |k| !k.heads()) && (block || reader.any(line, |k| k != Kind::Blank))
    };
    while sel.rows() > 1
        && heading(CellRange::new(
            sel.start,
            CellRef::new(sel.start.row, sel.end.col),
        ))
    {
        sel.start.row += 1;
    }
    while sel.cols() > 1
        && heading(CellRange::new(
            sel.start,
            CellRef::new(sel.end.row, sel.start.col),
        ))
    {
        sel.start.col += 1;
    }
    let blank = |range: CellRange| !reader.any(range, |k| k != Kind::Blank);
    let row_of =
        |row: u32, to: u32| CellRange::new(CellRef::new(row, sel.start.col), CellRef::new(row, to));
    let col_of =
        |col: u32, to: u32| CellRange::new(CellRef::new(sel.start.row, col), CellRef::new(to, col));
    let row_blank = sel.rows() > 1 && blank(row_of(sel.end.row, sel.end.col));
    let col_blank = sel.cols() > 1 && blank(col_of(sel.end.col, sel.end.row));
    let mut cells = Vec::new();
    let mut selection = sel;
    let total = |range: CellRange| {
        let arguments = reader.total_of(range.start, range.end, function);
        arguments.formula(function, reader.listed(&arguments, function, false))
    };
    match (row_blank, col_blank) {
        (false, false) if sel.rows() == 1 => {
            // One row: its total goes in the first empty cell to its
            // right.
            let row = sel.start.row;
            let mut col = (sel.end.col + 1).min(MAX_COLS - 1);
            while col < MAX_COLS - 1 && !reader.is_blank(CellRef::new(row, col)) {
                col += 1;
            }
            cells.push((CellRef::new(row, col), total(sel)));
            selection.end.col = (sel.end.col + 1).min(MAX_COLS - 1);
        }
        (false, false) => {
            // The first row under the selection that is empty beneath
            // all of its columns.
            let mut row = (sel.end.row + 1).min(MAX_ROWS - 1);
            while row < MAX_ROWS - 1 && !blank(row_of(row, sel.end.col)) {
                row += 1;
            }
            for col in sel.start.col..=sel.end.col {
                cells.push((CellRef::new(row, col), total(col_of(col, sel.end.row))));
            }
            selection.end.row = (sel.end.row + 1).min(MAX_ROWS - 1);
        }
        _ => {
            // Totals go beside the rows and under the columns that hold
            // something.
            let data_end = CellRef::new(
                sel.end.row - u32::from(row_blank),
                sel.end.col - u32::from(col_blank),
            );
            if col_blank {
                for row in sel.start.row..=data_end.row {
                    let line = row_of(row, data_end.col);
                    if !blank(line) {
                        cells.push((CellRef::new(row, sel.end.col), total(line)));
                    }
                }
            }
            if row_blank {
                for col in sel.start.col..=data_end.col {
                    let line = col_of(col, data_end.row);
                    if !blank(line) {
                        cells.push((CellRef::new(sel.end.row, col), total(line)));
                    }
                }
            }
            if row_blank && col_blank {
                // The corner adds up the row of totals.
                let totals = Arguments::Range(row_of(sel.end.row, data_end.col));
                cells.push((sel.end, totals.formula(function, None)));
            }
        }
    }
    AutoSum::Write { cells, selection }
}
