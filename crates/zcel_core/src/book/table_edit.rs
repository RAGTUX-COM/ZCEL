//! Editing tables: making one from a range, its header and totals rows,
//! totals functions, resizing, growing as rows are typed under it,
//! renaming, and turning it back into plain cells. Header cells name the
//! columns, so typing in one renames its column and the formulas that
//! read it.
//!
//! Most edits are worked out here as the table they lead to and the cell
//! inputs that go with it; the caller puts the table in and applies the
//! inputs, so both undo as one step.

use std::collections::HashSet;

use super::tables::fresh_column_name;
use super::{Addr, Book};
use crate::CellInput;
use crate::formula::{self, Expr, StructuredRef};
use crate::{
    Axis, CellRange, CellRef, CellValue, LineEdit, MAX_COLS, MAX_ROWS, SheetId, StylePatch, Table,
    TableColumn, TableError, TableStyleInfo, column_name,
};

/// A cell input, where it goes.
pub type TableInput = (CellRef, String);

/// Cell inputs on any sheet.
pub type BookInputs = Vec<(SheetId, CellRef, String)>;

/// What Convert to Range changes, from [`Book::plan_unlist`]: the caller
/// removes the table and its filter, then applies these.
#[derive(Debug, Clone, Default)]
pub struct Unlist {
    /// Formulas that read the table, rewritten.
    pub inputs: BookInputs,
    /// Formats that keep the table's cells looking as they did.
    pub formats: Vec<(CellRange, StylePatch)>,
    /// Names whose definitions read the table, with their new definitions:
    /// name, scope and definition.
    pub names: Vec<(String, Option<SheetId>, String)>,
    /// The formulas other tables have for their columns, for
    /// [`Book::set_column_formulas`] while this table is still there.
    pub columns: Vec<(usize, usize, Option<String>)>,
}

/// What renaming a table changes, from [`Book::plan_rename`].
#[derive(Debug, Clone)]
pub struct TableRename {
    /// The table under its new name.
    pub table: Table,
    /// Formulas that name the table, rewritten.
    pub inputs: BookInputs,
    /// Names whose definitions name the table, with their new definitions:
    /// name, scope and definition.
    pub names: Vec<(String, Option<SheetId>, String)>,
}

/// The functions a totals row offers, as `SUBTOTAL` computes them so that
/// rows hidden by a filter are left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TotalsFunction {
    Average,
    Count,
    CountNums,
    Max,
    Min,
    Sum,
    StdDev,
    Var,
}

/// Each function with the name the menu shows, the name files give it
/// and its `SUBTOTAL` number.
pub const TOTALS_FUNCTIONS: [(TotalsFunction, &str, &str, u32); 8] = [
    (TotalsFunction::Average, "Average", "average", 101),
    (TotalsFunction::Count, "Count", "count", 103),
    (TotalsFunction::CountNums, "Count Numbers", "countNums", 102),
    (TotalsFunction::Max, "Max", "max", 104),
    (TotalsFunction::Min, "Min", "min", 105),
    (TotalsFunction::Sum, "Sum", "sum", 109),
    (TotalsFunction::StdDev, "StdDev", "stdDev", 107),
    (TotalsFunction::Var, "Var", "var", 110),
];

impl TotalsFunction {
    fn entry(self) -> (TotalsFunction, &'static str, &'static str, u32) {
        TOTALS_FUNCTIONS
            .into_iter()
            .find(|(f, ..)| *f == self)
            .expect("every function is listed")
    }

    pub fn label(self) -> &'static str {
        self.entry().1
    }

    /// The name a file's `totalsRowFunction` gives it.
    pub fn file_name(self) -> &'static str {
        self.entry().2
    }

    pub fn from_file(name: &str) -> Option<Self> {
        TOTALS_FUNCTIONS
            .into_iter()
            .find(|(_, _, n, _)| *n == name)
            .map(|(f, ..)| f)
    }

    /// The totals cell's input for a column called `column`.
    pub fn input(self, column: &str) -> String {
        let sref = StructuredRef {
            columns: Some((column.to_owned(), None)),
            ..StructuredRef::default()
        };
        format!("=SUBTOTAL({},{})", self.entry().3, sref.to_formula())
    }
}

/// What a totals row cell holds, as files describe it.
#[derive(Debug, Clone, PartialEq)]
pub enum TotalsCell {
    Empty,
    Label(String),
    Function(TotalsFunction),
    /// Any other formula, without `=`.
    Custom(String),
}

/// Text input that stays text: `'` in front of what would read as a
/// number, a date, a boolean, an error or a formula.
fn text_input(text: &str) -> String {
    match CellValue::parse_input(text) {
        Some(CellValue::Text(t)) if t == text && !text.starts_with('=') => text.to_owned(),
        _ => format!("'{text}"),
    }
}

/// `name`, or with a number after it when another column has it.
fn unique_column_name(name: &str, others: &[String]) -> String {
    let taken = |n: &str| others.iter().any(|o| o.eq_ignore_ascii_case(n));
    if !taken(name) {
        return name.to_owned();
    }
    (2..)
        .map(|i| format!("{name}{i}"))
        .find(|n| !taken(n))
        .expect("some number is free")
}

/// Whether `name` can name a table: a letter, `_` or `\` first, then
/// letters, digits, `_` and `.`, and not something that reads as a cell.
pub fn valid_table_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_alphabetic() || first == '_' || first == '\\') || name.chars().count() > 255 {
        return false;
    }
    if !chars.all(|c| c.is_alphanumeric() || c == '_' || c == '.') {
        return false;
    }
    // Neither `A1`, `R1C1` or `R` nor `TRUE`, as for a defined name.
    let boolean = name.eq_ignore_ascii_case("TRUE") || name.eq_ignore_ascii_case("FALSE");
    !(boolean || formula::looks_like_reference(name))
}

/// A cell reference as text, with `$` before the column and row asked.
fn absolute(at: CellRef, col: bool, row: bool) -> String {
    format!(
        "{}{}{}{}",
        if col { "$" } else { "" },
        column_name(at.col),
        if row { "$" } else { "" },
        at.row + 1
    )
}

impl Book {
    /// `Table1`, `Table2`, ...: the first not taken by a table or a name.
    pub fn fresh_table_name(&self) -> String {
        (1..)
            .map(|i| format!("Table{i}"))
            .find(|n| self.table_name_free(n, None))
            .expect("some number is free")
    }

    /// Whether `name` is free for a table (other than `except`).
    pub(super) fn table_name_free(&self, name: &str, except: Option<&str>) -> bool {
        let is_except = |n: &str| except.is_some_and(|e| e.eq_ignore_ascii_case(n));
        !self
            .tables
            .iter()
            .any(|t| t.name.eq_ignore_ascii_case(name) && !is_except(&t.name))
            && !self
                .names()
                .iter()
                .any(|n| n.name().eq_ignore_ascii_case(name))
            && !self.is_filter_cache(name)
    }

    /// The table a range of `sheet` would become, as Insert Table makes
    /// it: headers from its first row (named `Column1` and so on where
    /// blank or repeated) when `has_headers`, else the first row is taken
    /// to be one the caller made room for. A range of just a header row
    /// gets an empty data row. Returns the table and the header cells to
    /// write.
    pub fn plan_table(
        &self,
        sheet: SheetId,
        range: CellRange,
        has_headers: bool,
    ) -> Result<(Table, Vec<TableInput>), TableError> {
        if !self.contains_sheet(sheet) {
            return Err(TableError::NoSuchSheet);
        }
        let mut range = range;
        if range.rows() == 1 {
            if range.end.row + 1 >= MAX_ROWS {
                return Err(TableError::NoRoom);
            }
            range.end.row += 1;
        }
        if self
            .tables_on(sheet)
            .any(|t| t.range.intersection(&range).is_some())
        {
            return Err(TableError::Overlaps);
        }
        if self.merges_in(sheet, range).next().is_some() {
            return Err(TableError::Merged);
        }
        let mut names: Vec<String> = Vec::new();
        let mut inputs = Vec::new();
        for (i, col) in (range.start.col..=range.end.col).enumerate() {
            let at = CellRef::new(range.start.row, col);
            let shown = if has_headers {
                self.display(sheet, at).unwrap_or_default()
            } else {
                String::new()
            };
            let name = if shown.trim().is_empty() {
                fresh_column_name(&names, i + 1)
            } else {
                unique_column_name(&shown, &names)
            };
            let is_text = matches!(self.get(sheet, at), Some(CellValue::Text(t)) if *t == name);
            if !is_text || self.is_formula(sheet, at) {
                inputs.push((at, text_input(&name)));
            }
            names.push(name);
        }
        let columns = names
            .into_iter()
            .map(|name| TableColumn {
                name,
                ..TableColumn::default()
            })
            .collect();
        let mut table = Table::new(sheet, &self.fresh_table_name(), range, columns);
        if let Some(data) = table.data_range() {
            for (col, c) in (range.start.col..).zip(&mut table.columns) {
                c.calculated_formula = self.joining_formula(sheet, col, data);
            }
        }
        table.style = Some(TableStyleInfo {
            name: self.default_table_style().to_owned(),
            first_column: false,
            last_column: false,
            row_stripes: true,
            column_stripes: false,
        });
        table.filter = Some(crate::AutoFilter::new(table.filter_range()));
        Ok((table, inputs))
    }

    /// The table called `name`, cloned to be edited.
    fn table_copy(&self, name: &str) -> Result<Table, TableError> {
        self.table_named(name)
            .cloned()
            .ok_or(TableError::NoSuchTable)
    }

    /// Whether the cells of `range` are free for a header or totals row:
    /// empty, unmerged and in no other table.
    fn row_free(&self, sheet: SheetId, range: CellRange, except: &str) -> bool {
        self.inputs_in(sheet, range).is_empty()
            && self.merges_in(sheet, range).next().is_none()
            && !self.tables_on(sheet).any(|t| {
                !t.name.eq_ignore_ascii_case(except) && t.range.intersection(&range).is_some()
            })
    }

    /// The table's columns over `row`.
    fn row_of(t: &Table, row: u32) -> CellRange {
        CellRange::new(
            CellRef::new(row, t.range.start.col),
            CellRef::new(row, t.range.end.col),
        )
    }

    /// Where the header row of the table called `name` goes when it is
    /// shown: `None` when the row above is free to take, else the cells to
    /// insert (see [`Book::plan_insert_cells`]) at the table's first row,
    /// which moves the table down a row with the cells below it, as Excel
    /// does.
    pub fn plan_header_room(&self, name: &str) -> Result<Option<CellRange>, TableError> {
        let t = self.table_copy(name)?;
        if t.header_rows > 0 {
            return Ok(None);
        }
        if let Some(row) = t.range.start.row.checked_sub(1)
            && self.row_free(t.sheet, Self::row_of(&t, row), name)
        {
            return Ok(None);
        }
        let band = Self::row_of(&t, t.range.start.row);
        self.plan_insert_cells(t.sheet, band)?;
        Ok(Some(band))
    }

    /// Where the totals row of the table called `name` goes when it is
    /// shown. As in Excel, the cells under the table move down a row to
    /// make room, even when that row is empty: this returns the cells to
    /// insert. When they cannot move (a merged cell or a table across the
    /// table's columns below, or no room at the sheet's end), an empty row
    /// under the table is taken as it is (`None`).
    pub fn plan_totals_room(&self, name: &str) -> Result<Option<CellRange>, TableError> {
        let t = self.table_copy(name)?;
        if t.totals_rows > 0 {
            return Ok(None);
        }
        self.room_under(&t, t.range.end.row + 1)
    }

    /// Where a data row added to the end of the table called `name` goes,
    /// as Tab from its last cell adds one: the cells from the totals row
    /// (or the row under the table) down move a row, or without a totals
    /// row an empty row under it is taken as it is. See
    /// [`Book::plan_totals_room`].
    pub fn plan_new_row_room(&self, name: &str) -> Result<Option<CellRange>, TableError> {
        let t = self.table_copy(name)?;
        self.room_under(&t, t.range.end.row + 1 - t.totals_rows)
    }

    /// The formulas of the totals row of the table called `name`, to which a
    /// row was just added after row `last`, that have to take it in: as
    /// Excel has it, cells named by their place are followed by the new row
    /// where they were all the rows of columns of the table, with its
    /// header or without.
    pub fn plan_totals_over_new_row(&self, name: &str, last: u32) -> Vec<TableInput> {
        let Some((t, totals)) = self
            .table_named(name)
            .and_then(|t| Some((t, t.totals_range()?)))
        else {
            return Vec::new();
        };
        let top = t.range.start.row;
        let (first, columns) = (top + t.header_rows, t.range.start.col..=t.range.end.col);
        let own = self.sheet_name(t.sheet);
        let edit = LineEdit::insert(Axis::Rows, last, 1);
        let longer = |src: &str| {
            let mut out = src.to_owned();
            for part in formula::reference_spans(src).into_iter().rev() {
                let (from, to) = (part.range.start, part.range.end);
                let here = (part.sheet.as_deref()).is_none_or(|s| s.eq_ignore_ascii_case(own));
                let whole = (top..=first).contains(&from.row) && to.row == last;
                if !here || !whole || !columns.contains(&from.col) || !columns.contains(&to.col) {
                    continue;
                }
                // The end moves, and the start stays.
                if let Some(colon) = src[part.span.clone()].rfind(':') {
                    let end = part.span.start + colon + 1..part.span.end;
                    let moved = formula::adjust_references(&src[end.clone()], &edit, &|_| true);
                    out.replace_range(end, &moved);
                }
            }
            (out != src).then_some(out)
        };
        let cells = totals.start.col..=totals.end.col;
        cells
            .filter_map(|col| {
                let at = CellRef::new(totals.start.row, col);
                let input = self.input(t.sheet, at)?;
                let src = input.strip_prefix('=')?;
                Some((at, format!("={}", longer(src)?)))
            })
            .collect()
    }

    fn room_under(&self, t: &Table, row: u32) -> Result<Option<CellRange>, TableError> {
        if row >= MAX_ROWS {
            return Err(TableError::NoRoom);
        }
        let band = Self::row_of(t, row);
        match self.plan_insert_cells(t.sheet, band) {
            Ok(_) => Ok(Some(band)),
            Err(_) if row > t.range.end.row && self.row_free(t.sheet, band, &t.name) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The table on `sheet` that a paste into `dest` grows, as Excel's
    /// tables grow: a paste within a table's columns reaching past its last
    /// row (one without a totals row) adds the rows it reaches, with the
    /// calculated columns' formulas filled in, and one just right of a
    /// table and within its rows adds the columns. `None` when the paste
    /// is not next to a table, brought nothing to the new cells, or would
    /// take in another table or merged cells.
    pub fn plan_paste_growth(
        &self,
        sheet: SheetId,
        dest: CellRange,
    ) -> Option<(Table, Vec<TableInput>)> {
        let free = |name: &str, range: CellRange| {
            !self.inputs_in(sheet, range).is_empty()
                && self.merges_in(sheet, range).next().is_none()
                && !self
                    .tables_on(sheet)
                    .any(|o| o.name != name && o.range.intersection(&range).is_some())
        };
        for table in self.tables_on(sheet) {
            let r = table.range;
            let under = table.totals_rows == 0
                && r.start.row <= dest.start.row
                && dest.start.row <= r.end.row + 1
                && dest.end.row > r.end.row
                && r.start.col <= dest.start.col
                && dest.end.col <= r.end.col;
            let beside = dest.start.col == r.end.col + 1
                && r.start.row <= dest.start.row
                && dest.end.row <= r.end.row;
            if under {
                let added = CellRange::new(
                    CellRef::new(r.end.row + 1, r.start.col),
                    CellRef::new(dest.end.row, r.end.col),
                );
                if !free(&table.name, added) {
                    return None;
                }
                let mut t = table.clone();
                t.range.end.row = dest.end.row;
                let inputs = self.plan_new_cells(&t, added);
                return Some((t, inputs));
            }
            if beside {
                let added = CellRange::new(
                    CellRef::new(r.start.row, dest.start.col),
                    CellRef::new(r.end.row, dest.end.col),
                );
                if dest.end.col >= MAX_COLS || !free(&table.name, added) {
                    return None;
                }
                let mut t = table.clone();
                let mut inputs = Vec::new();
                for col in dest.start.col..=dest.end.col {
                    let names: Vec<String> = t.columns.iter().map(|c| c.name.clone()).collect();
                    let header = CellRef::new(r.start.row, col);
                    let shown = self.display(sheet, header);
                    let name = self.heading_taken(&t, header, shown, &names, 1, &mut inputs);
                    let data = table.data_range()?;
                    t.columns.push(TableColumn {
                        name,
                        calculated_formula: self.joining_formula(sheet, col, data),
                        ..TableColumn::default()
                    });
                    t.range.end.col = col;
                }
                return Some((t, inputs));
            }
        }
        None
    }

    /// The table with its header row shown or hidden, and the cells that
    /// go with it: shown, the column names go in the row above the data
    /// (which must be free); hidden, the header cells are cleared.
    pub fn plan_header_row(
        &self,
        name: &str,
        on: bool,
    ) -> Result<(Table, Vec<TableInput>), TableError> {
        let mut t = self.table_copy(name)?;
        let mut inputs = Vec::new();
        match (on, t.header_rows > 0) {
            (true, false) => {
                let row = t.range.start.row.checked_sub(1).ok_or(TableError::NoRoom)?;
                let above = CellRange::new(
                    CellRef::new(row, t.range.start.col),
                    CellRef::new(row, t.range.end.col),
                );
                if !self.row_free(t.sheet, above, name) {
                    return Err(TableError::NotEmpty);
                }
                for (i, c) in t.columns.iter().enumerate() {
                    let at = CellRef::new(row, t.range.start.col + i as u32);
                    inputs.push((at, text_input(&c.name)));
                }
                t.range.start.row = row;
                t.header_rows = 1;
            }
            (false, true) => {
                if let Some(h) = t.header_range() {
                    for col in h.start.col..=h.end.col {
                        inputs.push((CellRef::new(h.start.row, col), String::new()));
                    }
                }
                t.range.start.row += 1;
                t.header_rows = 0;
                t.filter = None;
            }
            _ => {}
        }
        Ok((t, inputs))
    }

    /// The table with its totals row shown or hidden. Shown, a row is
    /// added under the data (which must be free) with the functions the
    /// columns had, or else `Total` in the first column and a sum (or a
    /// count, for text) in the last; hidden, the row's cells are cleared
    /// and their functions remembered.
    pub fn plan_totals_row(
        &self,
        name: &str,
        on: bool,
    ) -> Result<(Table, Vec<TableInput>), TableError> {
        let mut t = self.table_copy(name)?;
        let mut inputs = Vec::new();
        match (on, t.totals_rows > 0) {
            (true, false) => {
                let row = t.range.end.row + 1;
                if row >= MAX_ROWS {
                    return Err(TableError::NoRoom);
                }
                let below = CellRange::new(
                    CellRef::new(row, t.range.start.col),
                    CellRef::new(row, t.range.end.col),
                );
                if !self.row_free(t.sheet, below, name) {
                    return Err(TableError::NotEmpty);
                }
                let remembered = t
                    .columns
                    .iter()
                    .any(|c| c.totals_label.is_some() || c.totals_function.is_some());
                let last = t.columns.len() - 1;
                let numeric = t.data_range().is_some_and(|d| {
                    let col = d.end.col;
                    (d.start.row..=d.end.row).any(|r| {
                        matches!(
                            self.get(t.sheet, CellRef::new(r, col)),
                            Some(CellValue::Number(_))
                        )
                    })
                });
                for (i, c) in t.columns.iter_mut().enumerate() {
                    let at = CellRef::new(row, t.range.start.col + i as u32);
                    if !remembered {
                        if i == 0 && last > 0 {
                            c.totals_label = Some("Total".to_owned());
                        } else if i == last {
                            c.totals_function =
                                Some(if numeric { "sum" } else { "count" }.to_owned());
                        }
                    }
                    let input = match c.totals_function.as_deref() {
                        Some("custom") => c.totals_formula.as_ref().map(|f| format!("={f}")),
                        Some(f) => TotalsFunction::from_file(f).map(|f| f.input(&c.name)),
                        None => c.totals_label.as_deref().map(text_input),
                    };
                    if let Some(input) = input {
                        inputs.push((at, input));
                    }
                }
                t.range.end.row = row;
                t.totals_rows = 1;
            }
            (false, true) => {
                for i in 0..t.columns.len() {
                    let remembered = self.totals_cell(&t, i);
                    let c = &mut t.columns[i];
                    c.totals_label = None;
                    c.totals_function = None;
                    c.totals_formula = None;
                    match remembered {
                        TotalsCell::Empty => {}
                        TotalsCell::Label(l) => c.totals_label = Some(l),
                        TotalsCell::Function(f) => c.totals_function = Some(f.file_name().into()),
                        TotalsCell::Custom(f) => {
                            c.totals_function = Some("custom".into());
                            c.totals_formula = Some(f);
                        }
                    }
                }
                if let Some(r) = t.totals_range() {
                    for col in r.start.col..=r.end.col {
                        inputs.push((CellRef::new(r.start.row, col), String::new()));
                    }
                }
                t.range.end.row -= 1;
                t.totals_rows = 0;
            }
            _ => {}
        }
        Ok((t, inputs))
    }

    /// What the totals row holds in column `index` of `table`.
    pub fn totals_cell(&self, table: &Table, index: usize) -> TotalsCell {
        let Some(row) = table.totals_range().map(|r| r.start.row) else {
            return TotalsCell::Empty;
        };
        let at = CellRef::new(row, table.range.start.col + index as u32);
        let Some(input) = self.input(table.sheet, at) else {
            return TotalsCell::Empty;
        };
        let Some(src) = input.strip_prefix('=') else {
            return match self.display(table.sheet, at) {
                Some(text) if !text.is_empty() => TotalsCell::Label(text),
                _ => TotalsCell::Empty,
            };
        };
        let column = table.columns.get(index);
        if let (Ok(Expr::Call(name, args)), Some(column)) = (formula::parse(src), column)
            && name.eq_ignore_ascii_case("SUBTOTAL")
            && let [Expr::Number(code), cells] = &args[..]
            && let Some((f, ..)) = TOTALS_FUNCTIONS
                .into_iter()
                .find(|(_, _, _, n)| f64::from(*n) == *code)
            && is_whole_column(cells, table, at.col, column, f)
        {
            return TotalsCell::Function(f);
        }
        TotalsCell::Custom(src.to_owned())
    }

    /// The input that gives column `index` of the table's totals row
    /// `function` (`None` clears it).
    pub fn totals_input(
        &self,
        name: &str,
        index: usize,
        function: Option<TotalsFunction>,
    ) -> Result<TableInput, TableError> {
        let t = self.table_named(name).ok_or(TableError::NoSuchTable)?;
        let row = t.totals_range().ok_or(TableError::NoSuchTable)?.start.row;
        let column = t.columns.get(index).ok_or(TableError::Columns)?;
        let at = CellRef::new(row, t.range.start.col + index as u32);
        Ok((
            at,
            function.map_or_else(String::new, |f| f.input(&column.name)),
        ))
    }

    /// The formula the cells of `col` in `rows` hold, when they all hold
    /// the same one: the first of the rows, and the formula as it is there,
    /// without `=`. Formulas are the same when they are copies of one
    /// another (`B2*2` in row 2, `B3*2` in row 3).
    fn one_formula(
        &self,
        sheet: SheetId,
        col: u32,
        mut rows: impl Iterator<Item = u32>,
    ) -> Option<(u32, String)> {
        let top = rows.next()?;
        let first = self.input(sheet, CellRef::new(top, col))?;
        let src = first.strip_prefix('=')?;
        self.all_hold(sheet, col, rows, src, top)
            .then(|| (top, src.to_owned()))
    }

    /// Whether every cell of `col` in `rows` holds a copy of `src`, a
    /// formula without `=` as it is in row `from`.
    fn all_hold(
        &self,
        sheet: SheetId,
        col: u32,
        mut rows: impl Iterator<Item = u32>,
        src: &str,
        from: u32,
    ) -> bool {
        let first = format!("={src}");
        let relative = formula::to_r1c1(&first, CellRef::new(from, col));
        // Most columns read by structured references, whose text is the
        // same in every row.
        let next = if from + 1 < MAX_ROWS {
            from + 1
        } else {
            from - 1
        };
        let same_text = formula::to_r1c1(&first, CellRef::new(next, col)) == relative;
        let table = self.table_at(sheet, CellRef::new(from, col));
        let table = table.map(|t| t.name.as_str());
        // `[@Qty]` and `Sales[[#This Row],[Qty]]` are one reference.
        let same = |a: &str, b: &str| {
            a == b
                || (a.contains('[')
                    && b.contains('[')
                    && formula::structured_to_file(a, table)
                        == formula::structured_to_file(b, table))
        };
        rows.all(|row| {
            let at = CellRef::new(row, col);
            self.input(sheet, at).is_some_and(|input| {
                input.starts_with('=')
                    && if same_text {
                        same(&input, &first)
                    } else {
                        same(&formula::to_r1c1(&input, at), &relative)
                    }
            })
        })
    }

    /// The formula a table takes for a column that joins it with cells
    /// already in it, as it is for the first of the `rows`: one that most of
    /// them hold, as Excel was seen to take it. With more than one cell of
    /// another formula there is none.
    fn joining_formula(&self, sheet: SheetId, col: u32, rows: CellRange) -> Option<String> {
        // Each formula met, the first row it is in and in how many.
        let mut met: Vec<(String, u32, u32)> = Vec::new();
        for row in rows.start.row..=rows.end.row {
            let at = CellRef::new(row, col);
            let Some(input) = self.input(sheet, at).filter(|i| i.starts_with('=')) else {
                continue;
            };
            let relative = formula::to_r1c1(&input, at);
            match met.iter_mut().find(|(r, ..)| *r == relative) {
                Some((.., count)) => *count += 1,
                None => met.push((relative, row, 1)),
            }
            if met.len() > 2 || met.iter().filter(|(.., count)| *count > 1).count() > 1 {
                return None;
            }
        }
        let (_, from, count) = met.into_iter().max_by_key(|(.., count)| *count)?;
        if count * 2 <= rows.rows() {
            return None;
        }
        let input = self.input(sheet, CellRef::new(from, col))?;
        let first = column_input(input.strip_prefix('=')?, from, rows.start.row)?;
        first.strip_prefix('=').map(str::to_owned)
    }

    /// The formula rows added to `table` get in column `index`, as it is
    /// for the first data row, without `=`: the one the table remembers,
    /// whatever was typed over its cells since. As in Excel, a column whose
    /// cells merely happen to hold one formula is not calculated.
    pub fn column_formula(&self, table: &Table, index: usize) -> Option<String> {
        let src = table.columns.get(index)?.calculated_formula.clone()?;
        // One of a file that zcel cannot read would be entered as text.
        self.check_formula(&src).is_ok().then_some(src)
    }

    /// What a cell of the calculated column `index` in row `row` is given,
    /// with its `=`: the column's formula with its relative references
    /// moved to the row. `None` when the column is not calculated, or a
    /// reference would leave the sheet.
    pub fn calculated_input(&self, table: &Table, index: usize, row: u32) -> Option<String> {
        let src = self.column_formula(table, index)?;
        column_input(&src, table.data_range()?.start.row, row)
    }

    /// The empty cells of `cells` that calculated columns of `table` have,
    /// with the columns' formulas for them: what rows just added get.
    pub fn plan_new_cells(&self, table: &Table, cells: CellRange) -> Vec<TableInput> {
        let Some(data) = table.data_range() else {
            return Vec::new();
        };
        let Some(new) = data.intersection(&cells) else {
            return Vec::new();
        };
        let mut inputs = Vec::new();
        for col in new.start.col..=new.end.col {
            let index = (col - table.range.start.col) as usize;
            let Some(src) = self.column_formula(table, index) else {
                continue;
            };
            for row in new.start.row..=new.end.row {
                let at = CellRef::new(row, col);
                if !self.is_occupied(table.sheet, at)
                    && let Some(input) = column_input(&src, data.start.row, row)
                {
                    inputs.push((at, input));
                }
            }
        }
        inputs
    }

    /// The table over `range` instead, as Resize Table makes it: the header
    /// row stays in its row and the range must overlap the old one.
    /// Columns that stay keep their names and functions; new ones are named
    /// from their header cells (or `Column1` and so on, written in).
    pub fn plan_resize(
        &self,
        name: &str,
        range: CellRange,
    ) -> Result<(Table, Vec<TableInput>), TableError> {
        let old = self.table_copy(name)?;
        if old.range.intersection(&range).is_none()
            || (old.header_rows > 0 && range.start.row != old.range.start.row)
            || range.rows() <= old.header_rows + old.totals_rows
        {
            return Err(TableError::BadResize);
        }
        if self
            .tables_on(old.sheet)
            .any(|t| !t.name.eq_ignore_ascii_case(name) && t.range.intersection(&range).is_some())
        {
            return Err(TableError::Overlaps);
        }
        if self.merges_in(old.sheet, range).next().is_some() {
            return Err(TableError::Merged);
        }
        let mut t = old.clone();
        let mut names: Vec<String> = Vec::new();
        let mut columns = Vec::new();
        let mut inputs = Vec::new();
        for (i, col) in (range.start.col..=range.end.col).enumerate() {
            if old.range.contains_col(col) {
                let c = old.columns[(col - old.range.start.col) as usize].clone();
                names.push(c.name.clone());
                columns.push(c);
                continue;
            }
            let at = CellRef::new(range.start.row, col);
            let shown = self.display(old.sheet, at);
            let name = self.heading_taken(&old, at, shown, &names, i + 1, &mut inputs);
            names.push(name.clone());
            columns.push(TableColumn {
                name,
                ..TableColumn::default()
            });
        }
        t.columns = columns;
        t.range = range;
        if let Some(data) = t.data_range() {
            for (i, col) in (range.start.col..=range.end.col).enumerate() {
                if !old.range.contains_col(col) {
                    t.columns[i].calculated_formula = self.joining_formula(old.sheet, col, data);
                }
            }
            // Rows it is made longer by get the columns' formulas.
            if let Some(was) = old.data_range()
                && was.end.row < data.end.row
            {
                let start = CellRef::new(was.end.row + 1, data.start.col);
                inputs.extend(self.plan_new_cells(&t, CellRange::new(start, data.end)));
            }
        }
        Ok((t, inputs))
    }

    /// The table on `sheet` that typing into `at` grows, as Excel's tables
    /// grow: a cell just under the last row of a table without a totals
    /// row adds a row (with the calculated columns' formulas filled in),
    /// and one just right of a table's header or rows adds a column.
    /// `None` when `at` is not next to a table or holds nothing.
    pub fn plan_growth(&self, sheet: SheetId, at: CellRef) -> Option<(Table, Vec<TableInput>)> {
        if !self.is_occupied(sheet, at) {
            return None;
        }
        let table = self.tables_on(sheet).find(|t| {
            let r = t.range;
            let below = t.totals_rows == 0 && at.row == r.end.row + 1 && r.contains_col(at.col);
            let right = at.col == r.end.col + 1 && r.contains_row(at.row);
            below || right
        })?;
        let r = table.range;
        let mut t = table.clone();
        let mut inputs = Vec::new();
        if at.row == r.end.row + 1 && r.contains_col(at.col) {
            if self.tables_on(sheet).any(|o| {
                o.name != t.name
                    && o.range
                        .intersection(&CellRange::new(
                            CellRef::new(at.row, r.start.col),
                            CellRef::new(at.row, r.end.col),
                        ))
                        .is_some()
            }) {
                return None;
            }
            t.range.end.row += 1;
            // The cell typed into is taken.
            let row = |col| CellRef::new(at.row, col);
            let added = CellRange::new(row(r.start.col), row(r.end.col));
            inputs = self.plan_new_cells(&t, added);
        } else {
            if at.col + 1 >= MAX_COLS
                || self.tables_on(sheet).any(|o| {
                    o.name != t.name
                        && o.range
                            .intersection(&CellRange::new(
                                CellRef::new(r.start.row, at.col),
                                CellRef::new(r.end.row, at.col),
                            ))
                            .is_some()
                })
            {
                return None;
            }
            let names: Vec<String> = t.columns.iter().map(|c| c.name.clone()).collect();
            let header = CellRef::new(r.start.row, at.col);
            let shown = self.heading_entered(sheet, header);
            let name = self.heading_taken(&t, header, shown, &names, 1, &mut inputs);
            t.columns.push(TableColumn {
                name,
                calculated_formula: table
                    .data_range()
                    .and_then(|data| self.joining_formula(sheet, at.col, data)),
                ..TableColumn::default()
            });
            t.range.end.col += 1;
        }
        Some((t, inputs))
    }

    /// The columns that follow the formulas just entered in `cells`, data
    /// cells of one table. As in Excel, a column is filled with the formula
    /// entered, its relative references moved to each row, hidden rows too,
    /// when its other cells are all empty, or all hold the formula the
    /// table has for the column: one where a value or another formula was
    /// put over any of the others keeps them all, and so does one whose
    /// cells hold one formula that the table does not know of. Nothing is
    /// filled when a reference would leave the sheet in one of the rows, or
    /// where an array or merged cells lie in the column. Returns the table
    /// with the columns' formulas, and the cells filled with them.
    pub fn plan_calculated_columns(
        &self,
        sheet: SheetId,
        cells: CellRange,
    ) -> Option<(Table, Vec<TableInput>)> {
        let table = self
            .tables_on(sheet)
            .find(|t| t.range.intersection(&cells).is_some())?;
        let data = table.data_range()?;
        let entered = data.intersection(&cells)?;
        let mut t = table.clone();
        let mut inputs = Vec::new();
        for col in entered.start.col..=entered.end.col {
            let Some((from, src)) =
                self.one_formula(sheet, col, entered.start.row..=entered.end.row)
            else {
                continue;
            };
            let index = (col - t.range.start.col) as usize;
            let known = t.columns[index].calculated_formula.as_deref();
            let others =
                (data.start.row..entered.start.row).chain(entered.end.row + 1..=data.end.row);
            let filled = |r| self.is_occupied(sheet, CellRef::new(r, col));
            let follows = match known {
                Some(known) if others.clone().any(filled) => {
                    self.all_hold(sheet, col, others.clone(), known, data.start.row)
                }
                _ => !others.clone().any(filled),
            };
            if !follows || self.array_or_merge_in(sheet, col, data, entered) {
                continue;
            }
            let Some(first) = column_input(&src, from, data.start.row) else {
                continue;
            };
            let filled: Option<Vec<TableInput>> = others
                .map(|r| Some((CellRef::new(r, col), column_input(&src, from, r)?)))
                .collect();
            let Some(mut filled) = filled else {
                continue;
            };
            // The column's own formula put back over an odd cell.
            filled.retain(|(at, input)| self.input(sheet, *at).as_deref() != Some(input.as_str()));
            if filled.is_empty() {
                continue;
            }
            t.columns[index].calculated_formula = first.strip_prefix('=').map(str::to_owned);
            t.columns[index].calculated_array = false;
            inputs.extend(filled);
        }
        (!inputs.is_empty()).then_some((t, inputs))
    }

    /// Whether cells of `col` in `data`, but for those `entered`, are merged
    /// or take the results of an array that is not one of those entered:
    /// they look empty and are not free.
    fn array_or_merge_in(
        &self,
        sheet: SheetId,
        col: u32,
        data: CellRange,
        entered: CellRange,
    ) -> bool {
        let column = CellRange::new(
            CellRef::new(data.start.row, col),
            CellRef::new(data.end.row, col),
        );
        let in_way = |r: &CellRange| r.intersection(&column).is_some();
        self.merges_in(sheet, column).next().is_some()
            || self
                .fixed_arrays_in(sheet, column)
                .iter()
                .any(|r| !r.is_single())
            || self
                .spill_areas(sheet)
                .any(|r| in_way(&r) && !entered.contains(r.start))
    }

    /// The table renamed, and the formulas that name it rewritten to.
    pub fn plan_rename(&self, name: &str, new_name: &str) -> Result<TableRename, TableError> {
        let mut table = self.table_copy(name)?;
        if !valid_table_name(new_name) {
            return Err(TableError::BadName);
        }
        if !self.table_name_free(new_name, Some(name)) {
            return Err(TableError::NameTaken);
        }
        let inputs = self.rewrite_structured(|src, _, _| renamed(src, name, new_name));
        let names = self.rewrite_names(|src| renamed(src, name, new_name));
        table.name = new_name.to_owned();
        table.display_name = new_name.to_owned();
        Ok(TableRename {
            table,
            inputs,
            names,
        })
    }

    /// What Convert to Range does to the table called `name`: the inputs
    /// and definitions that turn every structured reference into it into
    /// plain cell references, and the formats that keep its cells looking
    /// as they did. As in Excel, the references are absolute (a this-row
    /// reference keeps its row relative) and name the table's sheet, even
    /// in formulas on it.
    pub fn plan_unlist(&self, name: &str) -> Result<Unlist, TableError> {
        let table = self.table_named(name).ok_or(TableError::NoSuchTable)?;
        let sheet_name = formula::quote_sheet_name(self.sheet_name(table.sheet));
        let plain = |sref: &StructuredRef, at: Option<CellRef>| match table.resolve(sref, at) {
            Err(e) => e.to_string(),
            Ok(range) => {
                let row_relative = sref.items.this_row;
                let start = absolute(range.start, true, !row_relative);
                if range.is_single() {
                    format!("{sheet_name}!{start}")
                } else {
                    let end = absolute(range.end, true, !row_relative);
                    format!("{sheet_name}!{start}:{end}")
                }
            }
        };
        let data = StructuredRef::default();
        let alone = |n: &str| n.eq_ignore_ascii_case(name).then(|| plain(&data, None));
        let inputs = self.rewrite_structured(|src, sheet, at| {
            let src = formula::map_table_names(src, &mut |n| alone(n));
            formula::map_structured(&src, &mut |sref| {
                let ours = match &sref.table {
                    Some(t) => t.eq_ignore_ascii_case(name),
                    None => table.sheet == sheet && table.range.contains(at),
                };
                ours.then(|| plain(sref, (table.sheet == sheet).then_some(at)))
            })
        });
        // So do the formulas other tables have for their columns.
        let mut columns = Vec::new();
        for (ti, other) in self.tables.iter().enumerate() {
            let Some(data) = other.data_range().filter(|_| other.id != table.id) else {
                continue;
            };
            for (i, c) in other.columns.iter().enumerate() {
                let Some(src) = &c.calculated_formula else {
                    continue;
                };
                let at = CellRef::new(data.start.row, data.start.col + i as u32);
                let new = formula::map_table_names(src, &mut |n| alone(n));
                let new = formula::map_structured(&new, &mut |sref| {
                    let of = sref.table.as_ref();
                    of.is_some_and(|t| t.eq_ignore_ascii_case(name))
                        .then(|| plain(sref, (table.sheet == other.sheet).then_some(at)))
                });
                if new != *src {
                    columns.push((ti, i, Some(new)));
                }
            }
        }
        // A name has no row of its own, so one reading this row of the
        // table is left as it is.
        let names = self.rewrite_names(|src| {
            let src = formula::map_table_names(src, &mut |n| alone(n));
            formula::map_structured(&src, &mut |sref| {
                let ours = sref
                    .table
                    .as_ref()
                    .is_some_and(|t| t.eq_ignore_ascii_case(name));
                (ours && !sref.items.this_row).then(|| plain(sref, None))
            })
        });
        // The look, cell by cell, as runs along each row.
        let mut formats = Vec::new();
        let r = table.range;
        let mut band = 0;
        for row in r.start.row..=r.end.row {
            let mut run: Option<(u32, StylePatch)> = None;
            let data_row = table.data_range().is_some_and(|d| d.contains_row(row));
            for col in r.start.col..=r.end.col + 1 {
                let patch = (col <= r.end.col)
                    .then(|| {
                        let at = CellRef::new(row, col);
                        let look = self.table_look_in(table, at, band)?;
                        let own = self.style_at(table.sheet, at);
                        let mut shown = own;
                        super::table_styles::under_table_look(&mut shown, &look);
                        let changed = style_difference(&own, &shown);
                        (!changed.is_empty()).then_some(changed)
                    })
                    .flatten();
                match (&mut run, patch) {
                    (Some((_, p)), Some(q)) if *p == q => {}
                    (current, next) => {
                        if let Some((from, p)) = current.take() {
                            formats.push((
                                CellRange::new(CellRef::new(row, from), CellRef::new(row, col - 1)),
                                p,
                            ));
                        }
                        *current = next.map(|p| (col, p));
                    }
                }
            }
            if data_row && !self.is_row_hidden(table.sheet, row) {
                band += 1;
            }
        }
        Ok(Unlist {
            inputs,
            formats,
            names,
            columns,
        })
    }

    /// The defined names whose formulas `f` rewrites, with their scopes and
    /// new formulas.
    fn rewrite_names(&self, f: impl Fn(&str) -> String) -> Vec<(String, Option<SheetId>, String)> {
        self.names
            .iter()
            .filter(|n| !n.is_opaque())
            .filter_map(|n| {
                let new = f(n.formula());
                (new != n.formula()).then(|| (n.name().to_owned(), n.scope(), new))
            })
            .collect()
    }

    /// The inputs of every formula with a structured reference or a name
    /// that `f` rewrites (given its text without `=`, its sheet and cell).
    fn rewrite_structured(
        &self,
        f: impl Fn(&str, SheetId, CellRef) -> String,
    ) -> Vec<(SheetId, CellRef, String)> {
        let mut out = Vec::new();
        for data in &self.sheets {
            for (at, cell) in data.grid.cells.iter() {
                let Some(formula) = cell.formula() else {
                    continue;
                };
                let mut any = formula.shape().uses_names();
                formula.shape().for_each_structured(&mut |_| any = true);
                if !any {
                    continue;
                }
                let input = cell.input();
                let src = input.strip_prefix('=').unwrap_or(&input);
                let new = f(src, data.id, at);
                if new != src {
                    out.push((data.id, at, format!("={new}")));
                }
            }
        }
        out
    }

    /// Writes the text a rewrite gave a formula, which stays the kind it is.
    fn write_rewritten(&mut self, addr: Addr, formula: String) {
        let input = self.rewritten_input(addr.sheet, addr.at, formula);
        self.write_cell_input(addr, &input);
    }

    /// The formulas of the columns whose data cells were all written in one
    /// go, `cells` among others: as in Excel such a column is calculated by
    /// the formula all its cells now hold, or, where none holds the one the
    /// table has for it, no more. Gives what changes of the tables, by the
    /// place of each and of its column.
    pub fn plan_written_columns(
        &self,
        cells: impl Iterator<Item = (SheetId, CellRef)> + Clone,
    ) -> Vec<(usize, usize, Option<String>)> {
        let mut out = Vec::new();
        for (ti, t) in self.tables.iter().enumerate() {
            let Some(data) = t.data_range() else {
                continue;
            };
            // How many times each column was written to; a cell written
            // twice only has the column looked at in vain.
            let mut written = vec![0_u64; t.columns.len()];
            for (sheet, at) in cells.clone() {
                if sheet == t.sheet && data.contains(at) {
                    written[(at.col - data.start.col) as usize] += 1;
                }
            }
            for (i, c) in t.columns.iter().enumerate() {
                if written[i] < u64::from(data.rows()) {
                    continue;
                }
                let col = data.start.col + i as u32;
                let here: HashSet<u32> = cells
                    .clone()
                    .filter(|(sheet, at)| {
                        *sheet == t.sheet && at.col == col && data.contains_row(at.row)
                    })
                    .map(|(_, at)| at.row)
                    .collect();
                if here.len() < data.rows() as usize {
                    continue;
                }
                let known = &c.calculated_formula;
                let rows = data.start.row..=data.end.row;
                let now = match self.one_formula(t.sheet, col, rows.clone()) {
                    Some((_, src)) => Some(src),
                    None => known.clone().filter(|known| {
                        rows.into_iter().any(|row| {
                            let input = self.input(t.sheet, CellRef::new(row, col));
                            input.is_some()
                                && input.as_deref()
                                    == column_input(known, data.start.row, row).as_deref()
                        })
                    }),
                };
                if now != *known {
                    out.push((ti, i, now));
                }
            }
        }
        out
    }

    /// Gives the tables' columns the formulas `plan` has for them, by the
    /// place of each table and column; their cells stay as they are.
    pub fn set_column_formulas(&mut self, plan: Vec<(usize, usize, Option<String>)>) {
        for (ti, i, formula) in plan {
            if let Some(c) = self.tables.get_mut(ti).and_then(|t| t.columns.get_mut(i)) {
                c.calculated_formula = formula;
                c.calculated_array = false;
            }
        }
    }

    /// What moving cells does to the formulas the tables have for their
    /// columns, as [`Book::set_column_formulas`] takes it: `moved` rewrites
    /// a formula on the sheet given. One that would change in some rows of
    /// its column and not in others stays.
    pub fn plan_moved_columns(
        &self,
        moved: impl Fn(&str, SheetId) -> String,
    ) -> Vec<(usize, usize, Option<String>)> {
        let mut out = Vec::new();
        for (ti, t) in self.tables.iter().enumerate() {
            let Some(data) = t.data_range() else {
                continue;
            };
            let (first, last) = (data.start.row, data.end.row);
            for (i, c) in t.columns.iter().enumerate() {
                let Some(src) = &c.calculated_formula else {
                    continue;
                };
                let now = moved(src, t.sheet);
                let at_end = column_input(src, first, last)
                    .map(|end| format!("={}", moved(&end[1..], t.sheet)));
                if now != *src && at_end == column_input(&now, first, last) {
                    out.push((ti, i, Some(now)));
                }
            }
        }
        out
    }

    /// Writes the column names of inserted table columns into their header
    /// cells. Returns the cells written.
    pub(super) fn name_table_headers(
        &mut self,
        sheet: SheetId,
        headers: Vec<(CellRef, String)>,
    ) -> Vec<Addr> {
        let mut out = Vec::new();
        for (at, name) in headers {
            let addr = Addr { sheet, at };
            self.write_cell_input(addr, &CellInput::text(&name));
            out.push(addr);
        }
        out
    }

    /// Whether a cell holds text, and no formula that gives it.
    fn holds_text(&self, sheet: SheetId, at: CellRef) -> bool {
        matches!(self.get(sheet, at), Some(CellValue::Text(_))) && !self.is_formula(sheet, at)
    }

    /// What an entry in a heading shows, as Excel reads it: a formula was
    /// not calculated yet, and shows 0 in its cell's format.
    fn heading_entered(&self, sheet: SheetId, at: CellRef) -> Option<String> {
        if !self.is_formula(sheet, at) {
            return self.display(sheet, at);
        }
        let format = self.format_at(sheet, at);
        Some(format.map_or("0".to_owned(), |f| f.format_in(0., self.date_system)))
    }

    /// The name of a column that joins `t` with `at` for its heading, which
    /// shows `shown`: that, told from the names in `names`, or a fresh one
    /// from `place` on. A heading is text: what was a number, a date or a
    /// formula becomes what it shows, among the `inputs` to write.
    fn heading_taken(
        &self,
        t: &Table,
        at: CellRef,
        shown: Option<String>,
        names: &[String],
        place: usize,
        inputs: &mut Vec<TableInput>,
    ) -> String {
        let shown = shown.filter(|_| t.header_rows > 0).unwrap_or_default();
        let name = if shown.trim().is_empty() {
            fresh_column_name(names, place)
        } else {
            unique_column_name(&shown, names)
        };
        if t.header_rows > 0 && (shown != name || !self.holds_text(t.sheet, at)) {
            inputs.push((at, text_input(&name)));
        }
        name
    }

    /// After the cells in `changed` were written: header cells among them
    /// rename their columns (a blank or repeated name is made unique and
    /// written back, and what is not text becomes the text it shows), and
    /// the formulas reading the old names follow.
    /// Returns the cells this rewrote.
    pub(super) fn follow_table_headers(&mut self, changed: &[Addr]) -> Vec<Addr> {
        if self.tables.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut renamed = false;
        for &addr in changed {
            let Some(ti) = self.tables.iter().position(|t| {
                t.sheet == addr.sheet
                    && t.header_rows > 0
                    && t.range.start.row == addr.at.row
                    && t.range.contains_col(addr.at.col)
            }) else {
                continue;
            };
            let index = (addr.at.col - self.tables[ti].range.start.col) as usize;
            let shown = self
                .heading_entered(addr.sheet, addr.at)
                .unwrap_or_default();
            let table = &self.tables[ti];
            let others: Vec<String> = table
                .columns
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != index)
                .map(|(_, c)| c.name.clone())
                .collect();
            let wanted = if shown.trim().is_empty() {
                fresh_column_name(&others, index + 1)
            } else {
                unique_column_name(&shown, &others)
            };
            if wanted != shown || !self.holds_text(addr.sheet, addr.at) {
                self.write_cell_input(addr, &CellInput::text(&wanted));
                out.push(addr);
            }
            let old = self.tables[ti].columns[index].name.clone();
            if old == wanted {
                continue;
            }
            let table_name = self.tables[ti].name.clone();
            let (sheet, range) = (self.tables[ti].sheet, self.tables[ti].range);
            let rewrites = self.rewrite_structured(|src, s, at| {
                let inside = s == sheet && range.contains(at);
                formula::rename_in_structured(src, &table_name, inside, None, Some((&old, &wanted)))
            });
            self.tables[ti].columns[index].name = wanted.clone();
            for (i, t) in self.tables.iter_mut().enumerate() {
                for f in t
                    .columns
                    .iter_mut()
                    .flat_map(|c| [&mut c.calculated_formula, &mut c.totals_formula])
                    .flatten()
                {
                    let column = Some((old.as_str(), wanted.as_str()));
                    *f = formula::rename_in_structured(f, &table_name, i == ti, None, column);
                }
            }
            self.rewrite_definitions(|src| {
                let column = Some((old.as_str(), wanted.as_str()));
                formula::rename_in_structured(src, &table_name, false, None, column)
            });
            self.rename_table_column_elsewhere(&table_name, (sheet, range), (&old, &wanted));
            for (sheet, at, input) in rewrites {
                let addr = Addr { sheet, at };
                self.write_rewritten(addr, input);
                out.push(addr);
            }
            renamed = true;
        }
        if renamed {
            out.extend(self.relink_structured());
            out.extend(self.relink_name_users());
        }
        out
    }
}

/// `src` reading the table `old` by its name `new`.
pub(super) fn renamed(src: &str, old: &str, new: &str) -> String {
    let src = formula::map_table_names(src, &mut |n| {
        n.eq_ignore_ascii_case(old).then(|| new.to_owned())
    });
    formula::rename_in_structured(&src, old, false, Some(new), None)
}

impl Table {
    /// Moves the formulas the table remembers for its columns, once it has
    /// moved from `data` (its data rows then) to where it is: `row_to` says
    /// where a row went, and `follow` rewrites a formula as a cell's is
    /// rewritten. A formula that leaves the sheet on the way is forgotten.
    pub(super) fn follow_formulas(
        &mut self,
        data: Option<CellRange>,
        row_to: impl Fn(u32) -> Option<u32>,
        follow: impl Fn(&str) -> String,
    ) {
        let now = self.data_range().map(|d| d.start.row);
        for formula in self
            .columns
            .iter_mut()
            .filter_map(|c| c.calculated_formula.as_mut())
        {
            // The first data row may have gone, or another be first now:
            // the formula goes with a row that stays.
            let moved = data.zip(now).and_then(|(data, now)| {
                let mut rows = data.start.row..=data.end.row;
                let (from, to) = rows.find_map(|row| Some((row, row_to(row)?)))?;
                let there = column_input(formula, data.start.row, from)?;
                column_input(&follow(there.strip_prefix('=')?), to, now)
            });
            *formula = moved.map_or_else(String::new, |f| f[1..].to_owned());
        }
        for c in &mut self.columns {
            c.calculated_formula.take_if(|f| f.is_empty());
        }
    }
}

/// The formula `src` (without `=`) of a table column's cell in row `from`
/// as the cell in row `to` has it, with its `=`; `None` when a reference
/// would leave the sheet.
fn column_input(src: &str, from: u32, to: u32) -> Option<String> {
    let rows = i64::from(to) - i64::from(from);
    if rows == 0 {
        return Some(format!("={src}"));
    }
    formula::shift_references_checked(src, rows, 0).map(|moved| format!("={moved}"))
}

/// The attributes in which `shown` differs from `own`, as a patch.
fn style_difference(own: &crate::CellStyle, shown: &crate::CellStyle) -> StylePatch {
    let mut p = StylePatch::default();
    if own.fill != shown.fill {
        p.fill = Some(shown.fill);
        p.fill_pattern = Some(shown.fill_pattern);
        p.fill_background = Some(shown.fill_background);
    }
    if own.font_color != shown.font_color {
        p.font_color = Some(shown.font_color);
    }
    if own.bold != shown.bold {
        p.bold = Some(shown.bold);
    }
    if own.italic != shown.italic {
        p.italic = Some(shown.italic);
    }
    for side in crate::Side::ALL {
        if own.borders.get(side) != shown.borders.get(side) {
            let b = Some(shown.borders.get(side));
            match side {
                crate::Side::Left => p.left = b,
                crate::Side::Right => p.right = b,
                crate::Side::Top => p.top = b,
                crate::Side::Bottom => p.bottom = b,
            }
        }
    }
    p
}

/// Whether `cells` are those of `column` of `table`, in column `col` of its
/// sheet, by its name or, as files of Excel 97 to 2003 have it, by their
/// place. By their place they are a total `function` only where the file
/// said so: typed, such a formula is one of the user's own, as in Excel.
fn is_whole_column(
    cells: &Expr,
    table: &Table,
    col: u32,
    column: &TableColumn,
    function: TotalsFunction,
) -> bool {
    match cells {
        Expr::Structured(sref) => {
            let of = sref.table.as_deref();
            let columns = sref.columns.as_ref();
            sref.items == crate::TableItems::default()
                && of.is_none_or(|n| n.eq_ignore_ascii_case(&table.name))
                && columns
                    .is_some_and(|(c, to)| c.eq_ignore_ascii_case(&column.name) && to.is_none())
        }
        Expr::Range(range) => {
            column.totals_function.as_deref() == Some(function.file_name())
                && table.data_range().is_some_and(|data| {
                    let (start, end) = (data.start.row, data.end.row);
                    *range == CellRange::new(CellRef::new(start, col), CellRef::new(end, col))
                })
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Book;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(a: &str, b: &str) -> CellRange {
        CellRange::new(at(a), at(b))
    }

    fn show(book: &Book, s: SheetId, cell: &str) -> String {
        book.display(s, at(cell)).unwrap_or_default()
    }

    /// Fruit and counts in A1:B4, headed Name and Count, made a table.
    fn fruit() -> (Book, SheetId) {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, v) in [
            ("A1", "Name"),
            ("B1", "Count"),
            ("A2", "apple"),
            ("B2", "3"),
            ("A3", "pear"),
            ("B3", "5"),
            ("A4", "fig"),
            ("B4", "1"),
        ] {
            book.set_input(s, at(cell), v).unwrap();
        }
        let (table, inputs) = book.plan_table(s, range("A1", "B4"), true).unwrap();
        assert!(inputs.is_empty(), "the headers are names already");
        book.add_table(table).unwrap();
        (book, s)
    }

    fn apply(book: &mut Book, s: SheetId, inputs: Vec<TableInput>) {
        let edits: Vec<_> = inputs.into_iter().map(|(at, i)| (s, at, i)).collect();
        book.apply(&edits);
    }

    #[test]
    fn a_range_becomes_a_table_named_after_its_headers() {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, v) in [
            ("B2", "Q"),
            ("C2", ""),
            ("D2", "q"),
            ("E2", "2024"),
            ("B3", "1"),
        ] {
            book.set_input(s, at(cell), v).unwrap();
        }
        let (table, inputs) = book.plan_table(s, range("B2", "E3"), true).unwrap();
        assert_eq!(table.name, "Table1");
        let names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Q", "Column2", "q2", "2024"]);
        assert_eq!(
            inputs,
            [
                (at("C2"), "Column2".to_owned()),
                (at("D2"), "q2".to_owned()),
                (at("E2"), "'2024".to_owned()),
            ]
        );
        assert_eq!(table.style.as_ref().unwrap().name, "TableStyleMedium2");
        assert_eq!(table.filter.as_ref().unwrap().range, range("B2", "E3"));
        // A header row alone gets a data row.
        let (only, _) = book.plan_table(s, range("G2", "H2"), true).unwrap();
        assert_eq!(only.range, range("G2", "H3"));
        // Overlaps and merges are refused.
        book.add_table(table).unwrap();
        assert_eq!(
            book.plan_table(s, range("A1", "B2"), true).unwrap_err(),
            TableError::Overlaps
        );
        assert_eq!(book.fresh_table_name(), "Table2");
    }

    #[test]
    fn a_copied_sheet_has_tables_of_its_own() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let at = |a: &str| a.parse::<CellRef>().unwrap();
        for (a, input) in [("A1", "Q"), ("A2", "2"), ("A3", "4")] {
            book.set_input(s, at(a), input).unwrap();
        }
        let column = TableColumn {
            id: 1,
            name: "Q".into(),
            ..TableColumn::default()
        };
        let range = CellRange::new(at("A1"), at("A3"));
        let table = Table::new(s, "Sales", range, vec![column]);
        book.add_table(table).unwrap();
        book.set_input(s, at("C1"), "=SUM(Sales[Q])").unwrap();
        let copy = book.duplicate_sheet(s).unwrap();
        // Excel names a copy after the table and a number.
        let own: Vec<_> = book.tables_on(copy).map(|t| t.name.clone()).collect();
        assert_eq!(own, ["Sales2"]);
        assert_eq!(
            book.input(copy, at("C1")).as_deref(),
            Some("=SUM(Sales2[Q])")
        );
        book.set_input(copy, at("A2"), "10").unwrap();
        assert_eq!(book.get(copy, at("C1")), Some(&CellValue::Number(14.)));
        assert_eq!(book.get(s, at("C1")), Some(&CellValue::Number(6.)));
    }

    /// Names that are taken, two tables reading one another, formulas of
    /// columns and totals, blocks, and what other sheets read.
    #[test]
    fn a_copied_sheets_tables_get_valid_names_and_its_kept_formulas_follow() {
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_input(s, at("A1"), "Q").unwrap();
        book.set_input(s, at("A2"), "2").unwrap();
        let column = TableColumn {
            id: 1,
            name: "Q".into(),
            ..TableColumn::default()
        };
        // `Tax2` is a cell, so no name.
        let tax = Table::new(s, "Tax", range("A1", "A2"), vec![column]);
        book.add_table(tax).unwrap();
        let kept = crate::KeptFormula {
            formula: "SUM(Tax[Q]) 1".into(),
            value: CellValue::Number(9.),
            array: None,
            dynamic: false,
        };
        book.apply_inputs(&[(s, at("C1"), CellInput::Kept(kept))]);

        let copy = book.duplicate_sheet(s).unwrap();
        let name = book.tables_on(copy).next().unwrap().name.clone();
        assert!(
            valid_table_name(&name) && name.starts_with("Tax_"),
            "{name}"
        );
        let there = book.kept_formula(copy, at("C1")).unwrap();
        assert_eq!(there.formula, format!("SUM({name}[Q]) 1"));
        assert_eq!(there.value, CellValue::Number(9.));
    }

    #[test]
    fn a_copied_sheets_formulas_read_its_own_tables() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let other = book.add_sheet(Some("Other"), None).unwrap();
        for (a, input) in [
            ("A1", "Q"),
            ("B1", "R"),
            ("A2", "2"),
            ("A3", "4"),
            ("E1", "K"),
            ("E2", "7"),
            ("E3", "8"),
        ] {
            book.set_input(s, at(a), input).unwrap();
        }
        let column = |id, name: &str| TableColumn {
            id,
            name: name.into(),
            ..TableColumn::default()
        };
        let mut second = column(2, "R");
        second.calculated_formula = Some("Sales[@Q]+SUM(Sales2[K])".into());
        second.totals_formula = Some("SUM(Sales[R])".into());
        let sales = Table::new(s, "Sales", range("A1", "B3"), vec![column(1, "Q"), second]);
        book.add_table(sales).unwrap();
        // Its name is one a copy of the other could have.
        let more = Table::new(s, "Sales2", range("E1", "E3"), vec![column(1, "K")]);
        book.add_table(more).unwrap();
        book.define_name("Sales3", None, "Sheet1!$A$1").unwrap();
        book.set_input(s, at("B2"), "=Sales[@Q]+SUM(Sales2[K])")
            .unwrap();
        let block = range("G1", "G2");
        book.set_array_formula(s, block, "=Sales[Q]*2").unwrap();
        book.set_input(other, at("A1"), "=SUM(Sales[Q])").unwrap();
        book.set_input(s, at("H1"), "=Other!A1&\"Sales[Q]\"")
            .unwrap();

        let copy = book.duplicate_sheet(s).unwrap();
        let own: Vec<_> = book.tables_on(copy).cloned().collect();
        let (sales, more) = (&own[0].name, &own[1].name);
        let mut names: Vec<_> = book
            .tables()
            .iter()
            .map(|t| t.name.to_lowercase())
            .collect();
        names.extend(["sales3".to_owned()]);
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 5, "{names:?}");
        let input = |a: &str| book.input(copy, at(a)).unwrap();
        assert_eq!(input("B2"), format!("={sales}[@Q]+SUM({more}[K])"));
        assert_eq!(input("H1"), "=Other!A1&\"Sales[Q]\"");
        let r = &own[0].columns[1];
        assert_eq!(
            r.calculated_formula.as_deref(),
            Some(&*format!("{sales}[@Q]+SUM({more}[K])"))
        );
        assert_eq!(
            r.totals_formula.as_deref(),
            Some(&*format!("SUM({sales}[R])"))
        );
        assert_eq!(input("G1"), format!("={sales}[Q]*2"));
        assert_eq!(book.fixed_array(copy, at("G2")), Some(block));
        assert_eq!(show(&book, copy, "G2"), "8");
        assert_eq!(
            book.input(other, at("A1")).as_deref(),
            Some("=SUM(Sales[Q])")
        );
        assert_eq!(book.input(s, at("G1")).as_deref(), Some("=Sales[Q]*2"));
    }

    #[test]
    fn typing_a_header_renames_the_column_and_its_readers() {
        let (mut book, s) = fruit();
        book.set_input(s, at("D1"), "=SUM(Table1[Count])").unwrap();
        book.set_input(s, at("C2"), "=Table1[@Count]*2").unwrap();
        book.apply(&[(s, at("B1"), "Qty".to_owned())]);
        assert_eq!(book.table_named("Table1").unwrap().columns[1].name, "Qty");
        assert_eq!(
            book.input(s, at("D1")).as_deref(),
            Some("=SUM(Table1[Qty])")
        );
        assert_eq!(show(&book, s, "D1"), "9");
        assert_eq!(book.input(s, at("C2")).as_deref(), Some("=Table1[@Qty]*2"));
        // A repeated name is made unique, a blank one named for its place.
        book.apply(&[(s, at("B1"), "name".to_owned())]);
        assert_eq!(show(&book, s, "B1"), "name2");
        let undo = book.apply(&[(s, at("A1"), String::new())]);
        assert_eq!(show(&book, s, "A1"), "Column1");
        book.apply_inputs(&undo);
        assert_eq!(book.table_named("Table1").unwrap().columns[0].name, "Name");
    }

    #[test]
    fn the_totals_row_comes_and_goes_with_its_functions() {
        let (mut book, s) = fruit();
        let (table, inputs) = book.plan_totals_row("Table1", true).unwrap();
        assert_eq!(table.range, range("A1", "B5"));
        assert_eq!(
            inputs,
            [
                (at("A5"), "Total".to_owned()),
                (at("B5"), "=SUBTOTAL(109,[Count])".to_owned())
            ]
        );
        book.replace_table("Table1", table).unwrap();
        apply(&mut book, s, inputs);
        assert_eq!(show(&book, s, "B5"), "9");
        let t = book.table_named("Table1").unwrap().clone();
        assert_eq!(book.totals_cell(&t, 0), TotalsCell::Label("Total".into()));
        assert_eq!(
            book.totals_cell(&t, 1),
            TotalsCell::Function(TotalsFunction::Sum)
        );
        // The column by its place, as the file of an .xls says it is one,
        // and other cells.
        for (cells, expected) in [
            ("B2:B4", TotalsCell::Function(TotalsFunction::Sum)),
            ("B2:B3", TotalsCell::Custom("SUBTOTAL(109,B2:B3)".into())),
            ("A2:A4", TotalsCell::Custom("SUBTOTAL(109,A2:A4)".into())),
        ] {
            let input = format!("=SUBTOTAL(109,{cells})");
            book.set_input(s, at("B5"), &input).unwrap();
            let mut read = t.clone();
            read.columns[1].totals_function = Some("sum".into());
            assert_eq!(book.totals_cell(&read, 1), expected);
        }
        // Typed, it is the user's own formula, which stays as it is.
        book.set_input(s, at("B5"), "=SUBTOTAL(109,B2:B4)").unwrap();
        let mut typed = t.clone();
        typed.columns[1].totals_function = None;
        assert_eq!(
            book.totals_cell(&typed, 1),
            TotalsCell::Custom("SUBTOTAL(109,B2:B4)".into())
        );
        // Another function.
        let (cell, input) = book
            .totals_input("Table1", 1, Some(TotalsFunction::Max))
            .unwrap();
        book.set_input(s, cell, &input).unwrap();
        assert_eq!(show(&book, s, "B5"), "5");
        // Hidden, the row is cleared and its functions remembered.
        let (table, inputs) = book.plan_totals_row("Table1", false).unwrap();
        assert_eq!(table.columns[1].totals_function.as_deref(), Some("max"));
        book.replace_table("Table1", table).unwrap();
        apply(&mut book, s, inputs);
        assert_eq!(book.input(s, at("B5")), None);
        let (_, inputs) = book.plan_totals_row("Table1", true).unwrap();
        assert_eq!(inputs[1], (at("B5"), "=SUBTOTAL(104,[Count])".to_owned()));
        // No room under the table.
        book.set_input(s, at("A5"), "x").unwrap();
        assert_eq!(
            book.plan_totals_row("Table1", true).unwrap_err(),
            TableError::NotEmpty
        );
    }

    #[test]
    fn the_header_row_can_be_hidden_and_shown_again() {
        let (mut book, s) = fruit();
        let (table, inputs) = book.plan_header_row("Table1", false).unwrap();
        assert_eq!(table.range, range("A2", "B4"));
        assert_eq!(table.filter, None);
        book.replace_table("Table1", table).unwrap();
        apply(&mut book, s, inputs);
        assert_eq!(book.input(s, at("A1")), None);
        let (table, inputs) = book.plan_header_row("Table1", true).unwrap();
        assert_eq!(table.range, range("A1", "B4"));
        book.replace_table("Table1", table).unwrap();
        apply(&mut book, s, inputs);
        assert_eq!(show(&book, s, "B1"), "Count");
    }

    #[test]
    fn typing_under_or_beside_a_table_grows_it() {
        let (mut book, s) = fruit();
        book.set_input(s, at("C2"), "=[@Count]*10").unwrap();
        // C is outside: the formula is not a calculated column yet.
        assert!(book.plan_growth(s, at("C2")).is_some(), "C2 is beside it");
        let (t, inputs) = book.plan_growth(s, at("C2")).unwrap();
        assert_eq!(t.range, range("A1", "C4"));
        assert_eq!(t.columns[2].name, "Column1");
        assert_eq!(inputs, [(at("C1"), "Column1".to_owned())]);
        book.replace_table("Table1", t).unwrap();
        apply(&mut book, s, inputs);
        let (t, inputs) = book.plan_calculated_columns(s, range("C2", "C2")).unwrap();
        book.replace_table("Table1", t).unwrap();
        apply(&mut book, s, inputs);
        assert_eq!(show(&book, s, "C3"), "50");
        // A row typed under it joins, with the calculated column filled.
        book.set_input(s, at("A5"), "kiwi").unwrap();
        let (t, inputs) = book.plan_growth(s, at("A5")).unwrap();
        assert_eq!(t.range, range("A1", "C5"));
        assert_eq!(inputs, [(at("C5"), "=[@Count]*10".to_owned())]);
        // Not next to it, or empty: nothing.
        assert!(book.plan_growth(s, at("A7")).is_none());
        assert!(book.plan_growth(s, at("B5")).is_none());
    }

    /// What Excel 365 filled in the rest of the column and in a new row
    /// for the same formulas.
    #[test]
    fn a_calculated_columns_relative_references_move_with_the_row() {
        let (mut book, s) = fruit();
        book.set_input(s, at("C1"), "Dbl").unwrap();
        let (t, _) = book.plan_growth(s, at("C1")).unwrap();
        book.replace_table("Table1", t).unwrap();
        book.set_input(s, at("C3"), "=B3*2+$B$2+B2+H9").unwrap();
        let (t, inputs) = book.plan_calculated_columns(s, range("C3", "C3")).unwrap();
        // The table keeps it as it is for the first row, as files do.
        assert_eq!(
            t.columns[2].calculated_formula.as_deref(),
            Some("B2*2+$B$2+B1+H8")
        );
        assert_eq!(
            inputs,
            [
                (at("C2"), "=B2*2+$B$2+B1+H8".to_owned()),
                (at("C4"), "=B4*2+$B$2+B3+H10".to_owned()),
            ]
        );
        book.replace_table("Table1", t).unwrap();
        apply(&mut book, s, inputs);
        let table = book.table_named("Table1").unwrap();
        assert_eq!(
            book.column_formula(table, 2).as_deref(),
            Some("B2*2+$B$2+B1+H8")
        );
        // A row typed or pasted under it reads its own cells.
        book.set_input(s, at("A5"), "kiwi").unwrap();
        let (_, inputs) = book.plan_growth(s, at("A5")).unwrap();
        assert_eq!(inputs, [(at("C5"), "=B5*2+$B$2+B4+H11".to_owned())]);
        let (_, inputs) = book.plan_paste_growth(s, range("A5", "A6")).unwrap();
        assert_eq!(
            inputs,
            [
                (at("C5"), "=B5*2+$B$2+B4+H11".to_owned()),
                (at("C6"), "=B6*2+$B$2+B5+H12".to_owned()),
            ]
        );
        // The same text in every row is not one formula.
        let same = ["C2", "C3", "C4"].map(|c| (s, at(c), "=B2*2".to_owned()));
        write(&mut book, &same);
        let table = book.table_named("Table1").unwrap();
        assert_eq!(book.column_formula(table, 2), None);
        // Nor is a column filled where a row would read off the sheet.
        for cell in ["C2", "C3", "C4"] {
            book.set_input(s, at(cell), "").unwrap();
        }
        book.set_input(s, at("C4"), "=A1&\"x\"").unwrap();
        assert!(book.plan_calculated_columns(s, range("C4", "C4")).is_none());
        book.set_input(s, at("C4"), "=A3&\"x\"").unwrap();
        assert!(book.plan_calculated_columns(s, range("C4", "C4")).is_some());
    }

    /// `fruit` with the column `Dbl` in C, `=B2*2` down it.
    fn doubled() -> (Book, SheetId) {
        let (mut book, s) = fruit();
        book.set_input(s, at("C1"), "Dbl").unwrap();
        let (t, _) = book.plan_growth(s, at("C1")).unwrap();
        book.replace_table("Table1", t).unwrap();
        enter(&mut book, s, "C2", "=B2*2");
        (book, s)
    }

    /// Enters `input` and does to the table what follows.
    fn enter(book: &mut Book, s: SheetId, cell: &str, input: &str) {
        write(book, &[(s, at(cell), input.to_owned())]);
        if let Some((t, inputs)) = book.plan_calculated_columns(s, range(cell, cell)) {
            book.replace_table("Table1", t).unwrap();
            apply(book, s, inputs);
        }
    }

    /// Writes `edits` in one go.
    fn write(book: &mut Book, edits: &[(SheetId, CellRef, String)]) {
        book.apply(edits);
        let plan = book.plan_written_columns(edits.iter().map(|(s, at, _)| (*s, *at)));
        book.set_column_formulas(plan);
    }

    /// A column whose cells all hold one formula the table does not know
    /// is not calculated: a cell changed changes alone, a row gets none.
    #[test]
    fn a_column_the_table_has_no_formula_for_is_left_alone() {
        let (mut book, s) = doubled();
        book.set_column_formulas(vec![(0, 2, None)]);
        enter(&mut book, s, "C3", "=B3*3");
        assert_eq!(column_c(&book, s), ["=B2*2", "=B3*3", "=B4*2"]);
        enter(&mut book, s, "C3", "=B3*2");
        book.set_input(s, at("A5"), "kiwi").unwrap();
        assert!(book.plan_growth(s, at("A5")).unwrap().1.is_empty());
        // Nor by the formula of others than the one it has.
        let (mut book, s) = doubled();
        write(
            &mut book,
            &[
                (s, at("C2"), "=B2*3".to_owned()),
                (s, at("C3"), "=B3*3".to_owned()),
            ],
        );
        enter(&mut book, s, "C4", "=B4*5");
        assert_eq!(column_c(&book, s), ["=B2*3", "=B3*3", "=B4*5"]);
        // Written whole in one go it is.
        let all = [2, 3, 4].map(|r| (s, at(&format!("C{r}")), format!("=B{r}*7")));
        write(&mut book, &all);
        enter(&mut book, s, "C4", "=B4*5");
        assert_eq!(column_c(&book, s), ["=B2*5", "=B3*5", "=B4*5"]);
    }

    /// Files name the table in what a formula typed leaves out.
    #[test]
    fn a_formula_is_the_same_with_its_tables_name_and_without() {
        let (mut book, s) = fruit();
        book.set_input(s, at("C1"), "Dbl").unwrap();
        let (t, _) = book.plan_growth(s, at("C1")).unwrap();
        book.replace_table("Table1", t).unwrap();
        enter(&mut book, s, "C2", "=Table1[[#This Row],[Count]]*2");
        enter(&mut book, s, "C3", "7");
        write(&mut book, &[(s, at("C3"), "=[@Count]*2".to_owned())]);
        enter(&mut book, s, "C4", "=[@Count]*3");
        assert_eq!(column_c(&book, s), ["=[@Count]*3"; 3]);
    }

    /// As in Excel, whose copy of a sheet has tables of its own.
    #[test]
    fn a_copied_sheet_has_its_own_tables_and_reads_them() {
        let (mut book, s) = doubled();
        enter(
            &mut book,
            s,
            "C2",
            "=[@Count]*2+SUM(Table1[Count])+ROWS(Table1)",
        );
        enter(&mut book, s, "C3", "7");
        book.set_input(s, at("F1"), "=SUM(Table1)").unwrap();
        let on = book.duplicate_sheet(s).unwrap();
        let copy = book.tables_on(on).next().expect("a table").clone();
        assert_ne!(copy.name, "Table1");
        assert_eq!(copy.range, range("A1", "C4"));
        let formula = format!("[@Count]*2+SUM({0}[Count])+ROWS({0})", copy.name);
        assert_eq!(copy.columns[2].calculated_formula.as_ref(), Some(&formula));
        assert_eq!(
            book.input(on, at("C2")).as_deref(),
            Some(format!("={formula}").as_str())
        );
        let total = format!("=SUM({})", copy.name);
        assert_eq!(book.input(on, at("F1")).as_deref(), Some(total.as_str()));
        let was = show(&book, s, "C2");
        assert_eq!(show(&book, on, "C2"), was);
        // Each goes its own way.
        book.set_input(on, at("B2"), "100").unwrap();
        assert_ne!(show(&book, on, "C2"), was);
        assert_eq!(show(&book, s, "C2"), was);
        // Undone and redone.
        let removed = book.take_sheet(on).unwrap();
        assert_eq!(book.tables().len(), 1);
        book.restore_sheet(removed);
        assert_eq!(book.tables_on(on).count(), 1);
        assert_eq!(show(&book, s, "C2"), was);
    }

    /// Cells that look empty and are not free: merged ones, and those an
    /// array's results are in.
    #[test]
    fn a_fill_writes_over_no_array_and_no_merged_cells() {
        let base = || {
            let (mut book, s) = fruit();
            book.set_input(s, at("C1"), "Dbl").unwrap();
            let (t, _) = book.plan_growth(s, at("C1")).unwrap();
            book.replace_table("Table1", t).unwrap();
            (book, s)
        };
        let (mut book, s) = base();
        enter(&mut book, s, "C2", "=B2*2");
        assert_eq!(column_c(&book, s), ["=B2*2", "=B3*2", "=B4*2"]);
        // An array over C3:D4 from beside the table spills into it.
        let (mut book, s) = base();
        book.set_array_formula(s, range("C3", "C4"), "=B3:B4*9")
            .unwrap();
        book.set_input(s, at("C2"), "=B2*2").unwrap();
        assert!(book.plan_calculated_columns(s, range("C2", "C2")).is_none());
        let (mut book, s) = base();
        book.set_merges(s, vec![range("C3", "C4")]);
        book.set_input(s, at("C2"), "=B2*2").unwrap();
        assert!(book.plan_calculated_columns(s, range("C2", "C2")).is_none());
    }

    /// As Excel 365 took them of a range made a table: the formula most of
    /// the cells hold.
    #[test]
    fn a_table_made_over_formulas_has_calculated_columns() {
        for (cells, formula) in [
            (["=B2*2", "=B3*2", "=B4*2", "=B5*2", "=B6*2"], Some("B2*2")),
            (["=B2*2", "=B3*2", "7", "=B5*2", "=B6*2"], Some("B2*2")),
            (["7", "=B3*2", "=B4*2", "=B5*2", "=B6*2"], Some("B2*2")),
            (["", "=B3*2", "=B4*2", "=B5*2", "=B6*2"], Some("B2*2")),
            (["=B2*3", "=B3*2", "=B4*2", "=B5*2", "=B6*2"], Some("B2*2")),
            (["=B2*2", "=B3*2", "=B4*3", "=B5*3", "=B6*3"], None),
            (["=B2*2", "=B3*2", "7", "8", "9"], None),
            (["7", "8", "9", "9", "=B6*2"], None),
            (["=B2*2", "", "", "", ""], None),
        ] {
            let mut book = Book::new();
            let s = book.first_sheet();
            for (row, input) in (2..).zip(cells) {
                book.set_input(s, at(&format!("B{row}")), "1").unwrap();
                book.set_input(s, at(&format!("C{row}")), input).unwrap();
            }
            let (t, _) = book.plan_table(s, range("A1", "C6"), true).unwrap();
            assert_eq!(
                t.columns[2].calculated_formula.as_deref(),
                formula,
                "{cells:?}"
            );
            assert_eq!(t.columns[1].calculated_formula, None);
        }
    }

    /// What reads another table follows that table, in the formula a
    /// column has as in its cells, and a sheet put back is read again.
    #[test]
    fn a_columns_formula_follows_the_other_table_it_reads() {
        let two = || {
            let (mut book, s) = doubled();
            let on = book.add_sheet(Some("Data"), None).unwrap();
            for (cell, input) in [("A1", "Q"), ("A2", "4"), ("A3", "5")] {
                book.set_input(on, at(cell), input).unwrap();
            }
            let (mut t, _) = book.plan_table(on, range("A1", "A3"), true).unwrap();
            t.name = "Other".into();
            t.display_name = "Other".into();
            book.add_table(t).unwrap();
            enter(
                &mut book,
                s,
                "C2",
                "=B2*SUM(Other[Q])+ROWS(Other)+Data!$A$2",
            );
            enter(&mut book, s, "C3", "7");
            (book, s, on)
        };
        let kept = |book: &Book| {
            let t = book.table_named("Table1").unwrap();
            t.columns[2].calculated_formula.clone().unwrap()
        };
        let (mut book, _, on) = two();
        let plan = book.plan_unlist("Other").unwrap();
        book.set_column_formulas(plan.columns);
        book.remove_table("Other");
        assert_eq!(
            kept(&book),
            "B2*SUM(Data!$A$2:$A$3)+ROWS(Data!$A$2:$A$3)+Data!$A$2"
        );
        let removed = book.take_sheet(on).unwrap();
        assert!(!kept(&book).contains("Data"), "{}", kept(&book));
        book.restore_sheet(removed);
        assert_eq!(
            kept(&book),
            "B2*SUM(Data!$A$2:$A$3)+ROWS(Data!$A$2:$A$3)+Data!$A$2"
        );
        // A heading of the other table renamed, which names follow too.
        let (mut book, s, on) = two();
        book.define_name("Part", None, "=SUM(Other[Q])").unwrap();
        book.set_input(s, at("F1"), "=Part").unwrap();
        book.set_input(on, at("A1"), "Quantity").unwrap();
        assert_eq!(show(&book, s, "F1"), "9");
        assert_eq!(book.names()[0].formula(), "SUM(Other[Quantity])");
        assert_eq!(kept(&book), "B2*SUM(Other[Quantity])+ROWS(Other)+Data!$A$2");
    }

    fn column_c(book: &Book, s: SheetId) -> [String; 3] {
        ["C2", "C3", "C4"].map(|c| book.input(s, at(c)).unwrap_or_default().into_owned())
    }

    /// As Excel 365 did it (tools/oracle/windows/calculated-columns.ps1).
    #[test]
    fn a_changed_formula_fills_a_column_without_exceptions() {
        let (mut book, s) = doubled();
        assert_eq!(column_c(&book, s), ["=B2*2", "=B3*2", "=B4*2"]);
        enter(&mut book, s, "C3", "=B3*3");
        assert_eq!(column_c(&book, s), ["=B2*3", "=B3*3", "=B4*3"]);
        // A value, or another formula, over one cell keeps the others; and
        // where one is odd a change of a third fills nothing.
        for odd in ["7", "=B2*9", ""] {
            let (mut book, s) = doubled();
            if odd.starts_with('=') {
                book.set_input(s, at("C2"), odd).unwrap();
            } else {
                enter(&mut book, s, "C2", odd);
                assert_eq!(column_c(&book, s), [odd, "=B3*2", "=B4*2"]);
            }
            enter(&mut book, s, "C3", "=B3*3");
            assert_eq!(column_c(&book, s), [odd, "=B3*3", "=B4*2"], "{odd}");
        }
        // Put right, or changed in the odd cell itself, it is whole again.
        let (mut book, s) = doubled();
        enter(&mut book, s, "C2", "7");
        enter(&mut book, s, "C2", "=B2*5");
        assert_eq!(column_c(&book, s), ["=B2*5", "=B3*5", "=B4*5"]);
    }

    #[test]
    fn new_rows_get_the_formula_of_a_column_with_exceptions() {
        let (mut book, s) = doubled();
        for cell in ["C2", "C3", "C4"] {
            enter(&mut book, s, cell, "7");
        }
        book.set_input(s, at("A5"), "kiwi").unwrap();
        let (_, inputs) = book.plan_growth(s, at("A5")).unwrap();
        assert_eq!(inputs, [(at("C5"), "=B5*2".to_owned())]);
        // Emptied or written over in one go, the column has none.
        for over in ["", "7"] {
            let (mut book, s) = doubled();
            let all = ["C2", "C3", "C4"].map(|c| (s, at(c), over.to_owned()));
            write(&mut book, &all);
            book.set_input(s, at("A5"), "kiwi").unwrap();
            assert!(book.plan_growth(s, at("A5")).unwrap().1.is_empty());
        }
    }

    /// The formula remembered for a column follows its cells wherever they
    /// go, though no cell of the first row holds it.
    #[test]
    fn a_columns_remembered_formula_moves_with_the_table() {
        use crate::{Axis, LineEdit};
        let kept = |book: &Book| {
            let t = book.table_named("Table1").unwrap();
            t.columns[t.columns.len() - 1].calculated_formula.clone()
        };
        let odd = || {
            let (mut book, s) = doubled();
            enter(&mut book, s, "C3", "7");
            assert_eq!(kept(&book).as_deref(), Some("B2*2"));
            (book, s)
        };
        for (edit, formula) in [
            (LineEdit::insert(Axis::Rows, 0, 2), "B4*2"),
            (LineEdit::insert(Axis::Cols, 0, 1), "C2*2"),
            (LineEdit::insert(Axis::Rows, 2, 1), "B2*2"),
            (LineEdit::delete(Axis::Rows, 1, 1), "B2*2"),
            (LineEdit::delete(Axis::Cols, 1, 1), "#REF!*2"),
        ] {
            let (mut book, s) = odd();
            book.edit_lines(s, edit).unwrap();
            assert_eq!(kept(&book).as_deref(), Some(formula), "{edit:?}");
        }
    }

    #[test]
    fn a_tables_name_alone_is_its_data() {
        let (mut book, s) = fruit();
        book.define_name("Whole", None, "=Table1").unwrap();
        book.set_input(s, at("H1"), "=ROWS(Table1)").unwrap();
        assert_eq!(
            book.direct_precedents(s, at("H1")),
            [(s, range("A2", "B4"))]
        );
        for (cell, input, shown) in [
            ("F1", "=ROWS(Table1)", "3"),
            ("F2", "=SUM(table1)", "9"),
            ("F3", "=INDEX(Table1,2,1)", "pear"),
            ("F4", "=ROWS(Whole)", "3"),
            ("F5", "=SUM(INDIRECT(\"Table1\"))", "9"),
            ("F6", "=LET(Table1,2,Table1*3)", "6"),
            ("F7", "=COLUMNS(Sheet1!Table1)", "2"),
        ] {
            book.set_input(s, at(cell), input).unwrap();
            assert_eq!(show(&book, s, cell), shown, "{input}");
        }
        assert_eq!(book.name_target(s, "Whole"), Some((s, range("A2", "B4"))));
        // It follows the table and its cells.
        book.set_input(s, at("B3"), "100").unwrap();
        assert_eq!(show(&book, s, "F2"), "104");
        book.set_input(s, at("A5"), "kiwi").unwrap();
        let (t, _) = book.plan_growth(s, at("A5")).unwrap();
        book.replace_table("Table1", t).unwrap();
        assert_eq!(show(&book, s, "F1"), "4");
        assert_eq!(show(&book, s, "F4"), "4");
        // A new name is followed, by names too, and not by a parameter.
        let plan = book.plan_rename("Table1", "Fruit").unwrap();
        book.replace_table("Table1", plan.table).unwrap();
        book.apply(&plan.inputs);
        for (name, scope, definition) in plan.names {
            book.define_name(&name, scope, &definition).unwrap();
        }
        assert_eq!(book.input(s, at("F1")).as_deref(), Some("=ROWS(Fruit)"));
        assert_eq!(
            book.input(s, at("F6")).as_deref(),
            Some("=LET(Table1,2,Table1*3)")
        );
        assert_eq!(show(&book, s, "F4"), "4");
        // Convert to Range leaves plain references.
        let plan = book.plan_unlist("Fruit").unwrap();
        assert!(
            plan.inputs
                .contains(&(s, at("F1"), "=ROWS(Sheet1!$A$2:$B$5)".to_owned())),
            "{:?}",
            plan.inputs
        );
        assert_eq!(plan.names[0].2, "Sheet1!$A$2:$B$5");
        // Rules take neither a table's name nor its columns.
        assert!(book.check_rule_formula("ROWS(Fruit)>2").is_err());
        assert!(book.check_rule_formula("SUM(Fruit[Count])>2").is_err());
        assert!(book.check_rule_formula("ROWS(Whole)>2").is_ok());
        assert!(book.check_rule_formula("C>5").is_err());
        assert!(book.check_rule_formula("R1C1>5").is_err());
        assert!(book.check_rule_formula("SUM(C:C,R5)>C5").is_ok());
    }

    #[test]
    fn resizing_keeps_the_header_row_and_names_new_columns() {
        let (book, _) = fruit();
        let (t, inputs) = book.plan_resize("Table1", range("A1", "C6")).unwrap();
        assert_eq!(t.columns.len(), 3);
        assert_eq!(inputs, [(at("C1"), "Column3".to_owned())]);
        assert_eq!(
            book.plan_resize("Table1", range("A2", "B6")).unwrap_err(),
            TableError::BadResize
        );
        let (t, _) = book.plan_resize("Table1", range("A1", "A3")).unwrap();
        assert_eq!(t.columns.len(), 1);
    }

    #[test]
    fn renaming_rewrites_the_formulas_that_name_the_table() {
        let (mut book, s) = fruit();
        book.set_input(s, at("D1"), "=SUM(Table1[Count])").unwrap();
        let TableRename {
            table: t, inputs, ..
        } = book.plan_rename("Table1", "Fruit").unwrap();
        assert_eq!(inputs, [(s, at("D1"), "=SUM(Fruit[Count])".to_owned())]);
        book.replace_table("Table1", t).unwrap();
        book.apply(&inputs);
        assert_eq!(show(&book, s, "D1"), "9");
        assert_eq!(
            book.plan_rename("Fruit", "A1").unwrap_err(),
            TableError::BadName
        );
        assert_eq!(
            book.plan_rename("Fruit", "has space").unwrap_err(),
            TableError::BadName
        );
        assert!(valid_table_name("_Sales.2026"));
        for name in ["R1C1", "r2", "RC", "C5", "R", "TRUE", "false"] {
            assert!(!valid_table_name(name), "{name}");
        }
    }

    #[test]
    fn converting_to_a_range_keeps_the_values_and_the_look() {
        let (mut book, s) = fruit();
        book.set_input(s, at("D1"), "=SUM(Table1[Count])").unwrap();
        book.set_input(s, at("D2"), "=Table1[@Count]*2").unwrap();
        let Unlist {
            inputs, formats, ..
        } = book.plan_unlist("Table1").unwrap();
        assert!(inputs.contains(&(s, at("D1"), "=SUM(Sheet1!$B$2:$B$4)".to_owned())));
        assert!(
            inputs.contains(&(s, at("D2"), "=Sheet1!$B2*2".to_owned())),
            "{inputs:?}"
        );
        // The header row and the first stripe are filled.
        let header = formats.iter().find(|(r, _)| r.contains(at("A1"))).unwrap();
        assert!(header.1.fill.is_some());
        assert!(
            formats
                .iter()
                .any(|(r, p)| r.contains(at("A2")) && p.fill.is_some())
        );
        book.remove_table("Table1");
        book.apply(&inputs);
        for (range, patch) in formats {
            book.set_style(s, range, patch);
        }
        assert_eq!(show(&book, s, "D1"), "9");
        assert!(book.style_at(s, at("A1")).bold);
    }

    #[test]
    fn line_edits_move_columns_in_and_out_of_tables() {
        let (mut book, s) = fruit();
        book.edit_lines(s, crate::LineEdit::insert(crate::Axis::Cols, 1, 1))
            .unwrap();
        let t = book.table_named("Table1").unwrap();
        assert_eq!(t.range, range("A1", "C4"));
        let names: Vec<&str> = t.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Name", "Column1", "Count"]);
        assert_eq!(show(&book, s, "B1"), "Column1");
        book.edit_lines(s, crate::LineEdit::delete(crate::Axis::Cols, 0, 1))
            .unwrap();
        let t = book.table_named("Table1").unwrap();
        let names: Vec<&str> = t.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Column1", "Count"]);
        // Deleting the header row leaves the table without one.
        book.edit_lines(s, crate::LineEdit::delete(crate::Axis::Rows, 0, 1))
            .unwrap();
        let t = book.table_named("Table1").unwrap();
        assert_eq!((t.range, t.header_rows), (range("A1", "B3"), 0));
    }
}
