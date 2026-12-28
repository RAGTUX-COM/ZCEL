//! Tables (Excel's ListObjects) as structured references see them.
//! The table model is read from files and moved by row and column edits;
//! editing tables is in `table_edit.rs`, how they look in
//! `table_styles.rs`.

use super::Book;
use crate::formula::{
    StructuredRef, TableItems, adjust_references, map_structured, map_table_names,
    rename_sheet_references,
};
use crate::{AutoFilter, Axis, CellError, CellRange, CellRef, LineEdit, SheetId};

/// A table: a range with a header row, data rows and maybe a totals row.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub sheet: SheetId,
    /// The id the file gives the table (unique in the workbook), by which
    /// a save finds its part; given when the table is added if 0.
    pub id: u32,
    /// The name formulas use, `Sales`.
    pub name: String,
    /// The name shown to people; usually the same.
    pub display_name: String,
    /// Header, data and totals rows together.
    pub range: CellRange,
    /// 1 when the first row holds the column names.
    pub header_rows: u32,
    /// 1 when the last row holds totals.
    pub totals_rows: u32,
    pub columns: Vec<TableColumn>,
    pub style: Option<TableStyleInfo>,
    /// The filter on the header row and data, when the header shows its
    /// buttons; its range follows the table's.
    pub filter: Option<AutoFilter>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TableColumn {
    /// The id the file gives the column within its table; 0 for new.
    pub id: u32,
    pub name: String,
    /// The text in the totals row, `Total`.
    pub totals_label: Option<String>,
    /// The function the totals row applies, as the file names it (`sum`,
    /// `count`, `average`, `custom`, ...).
    pub totals_function: Option<String>,
    /// The formula of a calculated column, without `=`, as it is for the
    /// first data row: what rows added get. A cell may have been given
    /// something else since.
    pub calculated_formula: Option<String>,
    /// Whether the file has that formula as one that computes arrays,
    /// which says it is to be read without implicit intersection.
    pub calculated_array: bool,
    /// The totals row's formula when its function is `custom`, without `=`.
    pub totals_formula: Option<String>,
}

/// `src` with the tables of `renames` called by their new names.
fn renamed_all(src: &str, renames: &[(String, String)]) -> String {
    renames.iter().fold(src.to_owned(), |src, (old, new)| {
        super::table_edit::renamed(&src, old, new)
    })
}

/// What puts `cell` on a sheet's copy, when its formula names one of the
/// tables of `renames`: the formula with the new name.
pub(super) fn renamed_input(
    cell: &super::Cell,
    renames: &[(String, String)],
) -> Option<super::CellInput> {
    use super::CellInput;
    if renames.is_empty() || (cell.formula().is_none() && cell.kept().is_none()) {
        return None;
    }
    let with = |formula: &str| {
        let now = format!("={}", renamed_all(formula.strip_prefix('=')?, renames));
        (now != formula).then_some(now)
    };
    match cell.unformatted_input() {
        CellInput::Typed(formula) => with(&formula).map(CellInput::Typed),
        CellInput::Array {
            formula,
            rows,
            cols,
        } => with(&formula).map(|formula| CellInput::Array {
            formula,
            rows,
            cols,
        }),
        // One zcel cannot read keeps its value.
        CellInput::Kept(kept) => {
            let formula = renamed_all(&kept.formula, renames);
            (formula != kept.formula)
                .then_some(CellInput::Kept(super::KeptFormula { formula, ..kept }))
        }
        _ => None,
    }
}

/// By a table's id, the calculated and totals formula of each column.
pub(super) type TableFormulas = Vec<(u32, Vec<(Option<String>, Option<String>)>)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableStyleInfo {
    /// `TableStyleMedium9` and the like.
    pub name: String,
    pub first_column: bool,
    pub last_column: bool,
    pub row_stripes: bool,
    pub column_stripes: bool,
}

/// Why a table cannot be added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableError {
    /// A table with that name exists already.
    NameTaken,
    /// The sheet does not exist.
    NoSuchSheet,
    /// The range overlaps another table.
    Overlaps,
    /// Fewer columns than the range has, or more.
    Columns,
    /// No such table.
    NoSuchTable,
    /// Not a name a table can have.
    BadName,
    /// Merged cells are in the way.
    Merged,
    /// The cells a header or totals row would take are not empty.
    NotEmpty,
    /// The header row has to stay where it is and the new range overlap
    /// the old one.
    BadResize,
    /// The sheet's edge is in the way.
    NoRoom,
}

impl TableError {
    pub fn message(&self) -> &'static str {
        match self {
            Self::NameTaken => "A table or name with that name already exists",
            Self::NoSuchSheet => "That sheet doesn't exist",
            Self::Overlaps => "A table can't overlap another table",
            Self::Columns => "The table's columns don't match its range",
            Self::NoSuchTable => "There's no table there",
            Self::BadName => "A table's name starts with a letter or underscore and has no spaces",
            Self::Merged => "A table can't hold merged cells",
            Self::NotEmpty => "The cells it needs aren't empty",
            Self::BadResize => {
                "The header row must stay in the same row, and the new range must overlap the table"
            }
            Self::NoRoom => "There's no room for that at the sheet's edge",
        }
    }
}

impl std::fmt::Display for TableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl Table {
    /// A table over `range` with a header row, no totals row, no style and
    /// no filter buttons.
    pub fn new(sheet: SheetId, name: &str, range: CellRange, columns: Vec<TableColumn>) -> Self {
        Self {
            sheet,
            id: 0,
            name: name.to_owned(),
            display_name: name.to_owned(),
            range,
            header_rows: 1,
            totals_rows: 0,
            columns,
            style: None,
            filter: None,
        }
    }

    /// The header row and data, which the filter covers.
    pub fn filter_range(&self) -> CellRange {
        let mut r = self.range;
        r.end.row = r.end.row.saturating_sub(self.totals_rows).max(r.start.row);
        r
    }

    /// Keeps the filter on the header and data rows, and drops it when
    /// there is no header row to put its buttons on.
    pub(super) fn sync_filter(&mut self) {
        if self.header_rows == 0 {
            self.filter = None;
        }
        let range = self.filter_range();
        if let Some(f) = &mut self.filter {
            f.range = range;
            f.columns.retain(|col, _| range.contains_col(*col));
        }
    }
    /// The data rows, header and totals excluded.
    pub fn data_range(&self) -> Option<CellRange> {
        let first = self.range.start.row + self.header_rows;
        let last = self.range.end.row.checked_sub(self.totals_rows)?;
        (first <= last).then(|| {
            CellRange::new(
                CellRef::new(first, self.range.start.col),
                CellRef::new(last, self.range.end.col),
            )
        })
    }

    /// The header row, when there is one.
    pub fn header_range(&self) -> Option<CellRange> {
        (self.header_rows > 0).then(|| {
            CellRange::new(
                self.range.start,
                CellRef::new(self.range.start.row, self.range.end.col),
            )
        })
    }

    /// The totals row, when there is one.
    pub fn totals_range(&self) -> Option<CellRange> {
        (self.totals_rows > 0).then(|| {
            CellRange::new(
                CellRef::new(self.range.end.row, self.range.start.col),
                self.range.end,
            )
        })
    }

    /// The index of the column called `name`, ignoring case.
    pub fn column_index(&self, name: &str) -> Option<u32> {
        self.columns
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(name))
            .map(|i| i as u32)
    }

    /// The rows a structured reference's items select, as a row span, and
    /// `#REF!` for parts the table lacks or that do not join up.
    fn rows_for(
        &self,
        items: TableItems,
        origin: Option<CellRef>,
    ) -> Result<(u32, u32), CellError> {
        if items.this_row {
            let at = origin.ok_or(CellError::Value)?;
            let data = self.data_range().ok_or(CellError::Ref)?;
            if at.row < data.start.row || at.row > data.end.row {
                return Err(CellError::Value);
            }
            return Ok((at.row, at.row));
        }
        if items.all {
            return Ok((self.range.start.row, self.range.end.row));
        }
        let headers = items
            .headers
            .then(|| self.header_range().ok_or(CellError::Ref))
            .transpose()?;
        let totals = items
            .totals
            .then(|| self.totals_range().ok_or(CellError::Ref))
            .transpose()?;
        let data = (items.data || (!items.headers && !items.totals))
            .then(|| self.data_range().ok_or(CellError::Ref))
            .transpose()?;
        let parts: Vec<CellRange> = [headers, data, totals].into_iter().flatten().collect();
        let first = parts
            .iter()
            .map(|r| r.start.row)
            .min()
            .ok_or(CellError::Ref)?;
        let last = parts
            .iter()
            .map(|r| r.end.row)
            .max()
            .ok_or(CellError::Ref)?;
        // Headers and totals without the data between them do not join up.
        let span = last - first + 1;
        let covered: u32 = parts.iter().map(|r| r.rows()).sum();
        if covered != span {
            return Err(CellError::Ref);
        }
        Ok((first, last))
    }

    /// The cells a structured reference into this table covers.
    pub fn resolve(
        &self,
        sref: &StructuredRef,
        origin: Option<CellRef>,
    ) -> Result<CellRange, CellError> {
        let (first_row, last_row) = self.rows_for(sref.items, origin)?;
        let (first_col, last_col) = match &sref.columns {
            None => (self.range.start.col, self.range.end.col),
            Some((from, to)) => {
                let a = self.column_index(from).ok_or(CellError::Ref)?;
                let b = match to {
                    Some(to) => self.column_index(to).ok_or(CellError::Ref)?,
                    None => a,
                };
                (
                    self.range.start.col + a.min(b),
                    self.range.start.col + a.max(b),
                )
            }
        };
        Ok(CellRange::new(
            CellRef::new(first_row, first_col),
            CellRef::new(last_row, last_col),
        ))
    }
}

impl Book {
    /// Every table in the book.
    pub fn tables(&self) -> &[Table] {
        &self.tables
    }

    /// The tables on one sheet.
    pub fn tables_on(&self, sheet: SheetId) -> impl Iterator<Item = &Table> + '_ {
        self.tables.iter().filter(move |t| t.sheet == sheet)
    }

    /// The table called `name`, ignoring case.
    pub fn table_named(&self, name: &str) -> Option<&Table> {
        self.tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(name))
    }

    /// The table whose range holds `at`.
    pub fn table_at(&self, sheet: SheetId, at: CellRef) -> Option<&Table> {
        self.tables
            .iter()
            .find(|t| t.sheet == sheet && t.range.contains(at))
    }

    /// Adds a table. Formulas with structured references into it are
    /// relinked and recalculated.
    pub fn add_table(&mut self, table: Table) -> Result<(), TableError> {
        if !self.contains_sheet(table.sheet) {
            return Err(TableError::NoSuchSheet);
        }
        if self.table_named(&table.name).is_some() {
            return Err(TableError::NameTaken);
        }
        if self
            .tables_on(table.sheet)
            .any(|t| t.range.intersection(&table.range).is_some())
        {
            return Err(TableError::Overlaps);
        }
        if table.columns.len() as u32 != table.range.cols() {
            return Err(TableError::Columns);
        }
        let mut table = table;
        if table.id == 0 || self.tables.iter().any(|t| t.id == table.id) {
            table.id = crate::free_number(self.tables.iter().map(|t| t.id));
        }
        table.sync_filter();
        self.tables.push(table);
        self.tables_changed();
        Ok(())
    }

    /// Copies the tables of `from` to its copy `to`, under new names, which
    /// their own formulas follow. Returns the old names with the new.
    pub(super) fn copy_tables(&mut self, from: SheetId, to: SheetId) -> Vec<(String, String)> {
        let mut copies: Vec<Table> = self.tables_on(from).cloned().collect();
        let mut renames = Vec::with_capacity(copies.len());
        for table in &mut copies {
            table.sheet = to;
            table.id = crate::free_number(self.tables.iter().map(|t| t.id));
            // As Excel names it: with a number after the name it had.
            let name = (table.id..)
                // `Tax5` would be a cell.
                .flat_map(|n| ["", "_"].map(|sep| format!("{}{sep}{n}", table.name)))
                .find(|n| super::valid_table_name(n) && self.table_name_free(n, None))
                .expect("some number is free");
            renames.push((std::mem::replace(&mut table.name, name.clone()), name));
            table.display_name.clone_from(&table.name);
            self.tables.push(table.clone());
        }
        for table in self.tables.iter_mut().filter(|t| t.sheet == to) {
            for f in table
                .columns
                .iter_mut()
                .flat_map(|c| [&mut c.calculated_formula, &mut c.totals_formula])
                .flatten()
            {
                *f = renamed_all(f, &renames);
            }
        }
        renames
    }

    /// Puts `table` in place of the table called `name` (which it may
    /// rename, move or resize), relinking what reads them.
    pub fn replace_table(&mut self, name: &str, mut table: Table) -> Result<(), TableError> {
        let i = self
            .tables
            .iter()
            .position(|t| t.name.eq_ignore_ascii_case(name))
            .ok_or(TableError::NoSuchTable)?;
        if self
            .tables
            .iter()
            .enumerate()
            .any(|(j, t)| j != i && t.name.eq_ignore_ascii_case(&table.name))
        {
            return Err(TableError::NameTaken);
        }
        if self.tables.iter().enumerate().any(|(j, t)| {
            j != i && t.sheet == table.sheet && t.range.intersection(&table.range).is_some()
        }) {
            return Err(TableError::Overlaps);
        }
        if table.columns.len() as u32 != table.range.cols() {
            return Err(TableError::Columns);
        }
        table.id = self.tables[i].id;
        table.sync_filter();
        let (old, new) = (self.tables[i].name.clone(), table.name.clone());
        self.tables[i] = table;
        if old != new {
            let columns = self.tables.iter_mut().flat_map(|t| &mut t.columns);
            for c in columns {
                for f in [&mut c.calculated_formula, &mut c.totals_formula]
                    .into_iter()
                    .flatten()
                {
                    *f = super::table_edit::renamed(f, &old, &new);
                }
            }
        }
        self.tables_changed();
        Ok(())
    }

    /// Puts back every table as it was (from [`Book::tables`]), for undo.
    pub fn set_tables(&mut self, tables: Vec<Table>) {
        self.tables = tables;
        self.tables_changed();
    }

    /// Removes the table called `name`; its cells stay. Returns it.
    pub fn remove_table(&mut self, name: &str) -> Option<Table> {
        let i = self
            .tables
            .iter()
            .position(|t| t.name.eq_ignore_ascii_case(name))?;
        let table = self.tables.remove(i);
        self.tables_changed();
        Some(table)
    }

    /// The cells a structured reference covers, for a formula on `sheet`
    /// in `origin`: a named table, or else the one around the formula.
    pub(crate) fn resolve_structured(
        &self,
        sref: &StructuredRef,
        sheet: SheetId,
        origin: Option<CellRef>,
    ) -> Result<(SheetId, CellRange), CellError> {
        let table = match &sref.table {
            Some(name) => self.table_named(name),
            None => origin.and_then(|at| self.table_at(sheet, at)),
        }
        .ok_or(CellError::Ref)?;
        let origin = origin.filter(|_| table.sheet == sheet);
        Ok((table.sheet, table.resolve(sref, origin)?))
    }

    /// Moves tables on `sheet` with a row or column edit; a table whose
    /// rows or columns are all deleted goes. Columns inserted inside a
    /// table join it, named `Column1` and so on; columns deleted leave it,
    /// and so does a header or totals row deleted. Returns the header
    /// cells to name (where they are once the cells have moved).
    pub(super) fn edit_lines_in_tables(
        &mut self,
        sheet: SheetId,
        edit: &LineEdit,
    ) -> Vec<(CellRef, String)> {
        let mut headers = Vec::new();
        let mut kept = Vec::with_capacity(self.tables.len());
        for mut t in std::mem::take(&mut self.tables) {
            let own = t.sheet;
            let follow = |formula: &str| {
                adjust_references(formula, edit, &|name| match name {
                    None => own == sheet,
                    Some(name) => self.sheet_by_name(name) == Some(sheet),
                })
            };
            let data = t.data_range();
            if t.sheet != sheet {
                t.follow_formulas(data, Some, follow);
                kept.push(t);
                continue;
            }
            let Some(range) = edit.map_range(t.range) else {
                continue;
            };
            match edit.axis {
                Axis::Rows => {
                    let gone = |row: u32| !edit.insert && edit.map_line(row).is_none();
                    if t.header_rows > 0 && gone(t.range.start.row) {
                        t.header_rows = 0;
                    }
                    if t.totals_rows > 0 && gone(t.range.end.row) {
                        t.totals_rows = 0;
                    }
                }
                Axis::Cols => {
                    let old = t.range;
                    let mut columns: Vec<Option<TableColumn>> = vec![None; range.cols() as usize];
                    for (i, c) in t.columns.drain(..).enumerate() {
                        if let Some(col) = edit.map_line(old.start.col + i as u32)
                            && col >= range.start.col
                            && col <= range.end.col
                        {
                            columns[(col - range.start.col) as usize] = Some(c);
                        }
                    }
                    let mut taken: Vec<String> =
                        columns.iter().flatten().map(|c| c.name.clone()).collect();
                    let filled: Vec<TableColumn> = columns
                        .into_iter()
                        .enumerate()
                        .map(|(i, c)| {
                            c.unwrap_or_else(|| {
                                let name = fresh_column_name(&taken, 1);
                                taken.push(name.clone());
                                if t.header_rows > 0 {
                                    headers.push((
                                        CellRef::new(range.start.row, range.start.col + i as u32),
                                        name.clone(),
                                    ));
                                }
                                TableColumn {
                                    name,
                                    ..TableColumn::default()
                                }
                            })
                        })
                        .collect();
                    t.columns = filled;
                    if let Some(f) = &mut t.filter {
                        f.columns = std::mem::take(&mut f.columns)
                            .into_iter()
                            .filter_map(|(col, c)| Some((edit.map_line(col)?, c)))
                            .collect();
                    }
                }
            }
            t.range = range;
            if t.range.rows() <= t.header_rows + t.totals_rows {
                // A table keeps a data row.
                t.totals_rows = 0;
            }
            t.sync_filter();
            let row_to = |row| match edit.axis {
                Axis::Rows => edit.map_line(row),
                Axis::Cols => Some(row),
            };
            t.follow_formulas(data, row_to, follow);
            kept.push(t);
        }
        self.tables = kept;
        headers
    }

    /// Rewrites the formulas tables remember for their columns and totals
    /// for a sheet renamed (`Some(new)`) or deleted (`None`).
    pub(super) fn rename_sheet_in_tables(&mut self, old: &str, new: Option<&str>) {
        let columns = self.tables.iter_mut().flat_map(|t| &mut t.columns);
        for f in columns
            .flat_map(|c| [&mut c.calculated_formula, &mut c.totals_formula])
            .flatten()
        {
            *f = rename_sheet_references(f, old, new);
        }
    }

    /// The formulas tables have for their columns and totals, by the
    /// tables' ids, for [`Book::restore_table_formulas`].
    pub(super) fn table_formulas(&self) -> TableFormulas {
        let of = |c: &TableColumn| (c.calculated_formula.clone(), c.totals_formula.clone());
        self.tables
            .iter()
            .map(|t| (t.id, t.columns.iter().map(of).collect()))
            .collect()
    }

    /// Puts back the formulas [`Book::table_formulas`] gave, in the tables
    /// that are still there with as many columns.
    pub(super) fn restore_table_formulas(&mut self, formulas: TableFormulas) {
        for (id, columns) in formulas {
            let table = self.tables.iter_mut().find(|t| t.id == id);
            let Some(table) = table.filter(|t| t.columns.len() == columns.len()) else {
                continue;
            };
            for (c, (calculated, totals)) in table.columns.iter_mut().zip(columns) {
                c.calculated_formula = calculated;
                c.totals_formula = totals;
            }
        }
    }

    /// Whether `src` reads a table by its name or by structured references.
    pub(super) fn names_tables(&self, src: &str) -> bool {
        let mut any = false;
        map_structured(src, &mut |_| {
            any = true;
            None
        });
        map_table_names(src, &mut |name| {
            any |= self.is_table_alone(name);
            None
        });
        any
    }

    /// Whether `name` in a formula is a table's and nothing else's.
    fn is_table_alone(&self, name: &str) -> bool {
        self.table_named(name).is_some()
            && !self
                .names()
                .iter()
                .any(|n| n.name().eq_ignore_ascii_case(name))
    }

    /// Formula text with tables named alone as files store them: `Sales[]`
    /// for `Sales`.
    pub fn tables_to_file(&self, src: &str) -> String {
        if self.tables.is_empty() {
            return src.to_owned();
        }
        map_table_names(src, &mut |name| {
            let table = self
                .table_named(name)
                .filter(|_| self.is_table_alone(name))?;
            Some(format!("{}[]", table.name))
        })
    }

    /// Relinks and recalculates every formula that reads a table, after
    /// tables were added, removed or moved.
    pub(super) fn tables_changed(&mut self) {
        let mut users = self.relink_structured();
        // Names may stand for tables, and tables' names for their data.
        users.extend(self.relink_name_users());
        self.recalculate(&users);
    }

    /// Relinks every formula with a structured reference to the tables as
    /// they are now, returning them for recalculation.
    pub(super) fn relink_structured(&mut self) -> Vec<super::Addr> {
        let users: Vec<super::Addr> = self
            .sheets
            .iter()
            .flat_map(|data| {
                data.grid.cells.iter().filter_map(move |(at, cell)| {
                    let mut any = false;
                    cell.formula()?
                        .shape()
                        .for_each_structured(&mut |_| any = true);
                    any.then_some(super::Addr { sheet: data.id, at })
                })
            })
            .collect();
        for &addr in &users {
            self.relink_formula(addr);
        }
        users
    }
}

/// `Column{n}`, counting up from `n` past names already `taken`.
pub(super) fn fresh_column_name(taken: &[String], n: usize) -> String {
    (n..)
        .map(|i| format!("Column{i}"))
        .find(|name| !taken.iter().any(|t| t.eq_ignore_ascii_case(name)))
        .expect("some number is free")
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::{Axis, Book, CellValue, ExternalBook, ExternalSheet, LineEdit};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(a: &str, b: &str) -> CellRange {
        CellRange::new(at(a), at(b))
    }

    fn show(book: &Book, sheet: SheetId, cell: &str) -> String {
        book.display(sheet, at(cell)).unwrap_or_default()
    }

    /// The Sales table of the tables fixture: a header row, three data
    /// rows and a totals row over A3:D7.
    fn sales(book: &mut Book) -> SheetId {
        let s = book.first_sheet();
        for (cell, v) in [
            ("A3", "Item"),
            ("B3", "Q1"),
            ("C3", "Q2"),
            ("D3", "Both"),
            ("A4", "apples"),
            ("B4", "10"),
            ("C4", "12"),
            ("A5", "pears"),
            ("B5", "7"),
            ("C5", "9"),
            ("A6", "figs"),
            ("B6", "3"),
            ("C6", "4"),
            ("A7", "Total"),
        ] {
            book.set_input(s, at(cell), v).unwrap();
        }
        let column = |name: &str| TableColumn {
            name: name.to_owned(),
            ..TableColumn::default()
        };
        let mut table = Table::new(
            s,
            "Sales",
            range("A3", "D7"),
            vec![column("Item"), column("Q1"), column("Q2"), column("Both")],
        );
        table.totals_rows = 1;
        book.add_table(table).unwrap();
        for cell in ["D4", "D5", "D6"] {
            book.set_input(s, at(cell), "=[@Q1]+[@Q2]").unwrap();
        }
        for (cell, f) in [
            ("B7", "=SUBTOTAL(109,Sales[Q1])"),
            ("C7", "=SUBTOTAL(109,Sales[Q2])"),
            ("D7", "=SUBTOTAL(109,Sales[Both])"),
        ] {
            book.set_input(s, at(cell), f).unwrap();
        }
        s
    }

    /// Excel 16.114's results for structured references into the table.
    #[test]
    fn structured_references_resolve_against_the_table() {
        let mut book = Book::new();
        let s = sales(&mut book);
        for (cell, formula, shown) in [
            ("F1", "=SUM(Sales[Q1])", "20"),
            ("F2", "=SUM(Sales[[Q1]:[Q2]])", "45"),
            ("F3", "=ROWS(Sales[#All])", "5"),
            ("F4", "=ROWS(Sales[#Data])", "3"),
            ("F5", "=ROWS(Sales[])", "3"),
            ("F6", "=Sales[[#Headers],[Q1]]", "Q1"),
            ("F7", "=Sales[[#Totals],[Q1]]", "20"),
            ("F8", "=COUNTA(Sales[#Headers])", "4"),
            ("F9", "=SUM(Sales[[#Data],[#Totals],[Q1]])", "40"),
            ("F10", "=COLUMNS(Sales[[Item]:[Both]])", "4"),
            ("F11", "=SUM(Sales[[#All],[Q2]])", "50"),
            ("F12", "=INDEX(Sales[Item],2)", "pears"),
            ("F13", "=Sales[@Q1]", "#VALUE!"),
            ("F14", "=Sales[Nope]", "#REF!"),
            ("F16", "=SUM(Sales[Q1]:Sales[Q2])", "45"),
            ("F18", "=SUMPRODUCT(Sales[Q1],Sales[Q2])", "195"),
            ("F21", "=Sales[[#This Row],[Q1]]", "#VALUE!"),
            ("F22", "=SUM(Sales[[#Headers],[#Totals],[Q1]])", "#REF!"),
            ("D8", "=D7", "45"),
        ] {
            book.set_input(s, at(cell), formula).unwrap();
            assert_eq!(show(&book, s, cell), shown, "{formula}");
        }
        assert_eq!(show(&book, s, "D4"), "22");
        assert_eq!(show(&book, s, "D6"), "7");
        // A table that does not exist is refused on entry, as in Excel.
        assert!(book.set_input(s, at("F15"), "=Nope[Q1]").is_err());
        // Spills: a header row spills sideways.
        book.set_input(s, at("F17"), "=Sales[[#Headers],[Item]:[Q2]]")
            .unwrap();
        assert_eq!(show(&book, s, "H17"), "Q2");
        // Editing a data cell recalculates what reads the table.
        book.set_input(s, at("B4"), "20").unwrap();
        assert_eq!(show(&book, s, "F1"), "30");
        assert_eq!(show(&book, s, "D4"), "32");
        // Inserting a row above moves the table with its cells.
        book.edit_lines(s, LineEdit::insert(Axis::Rows, 0, 2))
            .unwrap();
        assert_eq!(book.table_named("Sales").unwrap().range, range("A5", "D9"));
        assert_eq!(show(&book, s, "F3"), "30");
        assert_eq!(show(&book, s, "D6"), "32");
    }

    #[test]
    fn external_references_read_the_cached_cells() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let mut cells = HashMap::new();
        cells.insert(at("B1"), CellValue::Number(0.5));
        cells.insert(at("B3"), CellValue::Number(-0.333));
        cells.insert(at("A1"), CellValue::Text("# ?/?".into()));
        book.set_external_books(vec![
            ExternalBook {
                path: "nf.xlsx".into(),
                sheets: vec![
                    ExternalSheet {
                        name: "F".into(),
                        cells,
                        missing: false,
                    },
                    ExternalSheet {
                        name: "Nope".into(),
                        cells: HashMap::new(),
                        missing: true,
                    },
                ],
                ..ExternalBook::default()
            },
            ExternalBook {
                path: "missing.xlsx".into(),
                sheets: vec![ExternalSheet {
                    name: "Sheet1".into(),
                    cells: HashMap::new(),
                    missing: true,
                }],
                ..ExternalBook::default()
            },
        ]);
        for (cell, formula, shown) in [
            ("E1", "=[nf.xlsx]F!B1", "0.5"),
            ("E2", "=SUM([1]F!B1:B3)", "0.167"),
            ("E3", "='[nf.xlsx]F'!A1", "# ?/?"),
            ("E4", "=[1]F!B1+1", "1.5"),
            ("E5", "=[1]Nope!A1", "#REF!"),
            ("E6", "=[2]Sheet1!A1", "#REF!"),
            ("E7", "=[3]Sheet1!A1", "#REF!"),
            ("E8", "=[nf.xlsx]F!B2", "0"),
        ] {
            book.set_input(s, at(cell), formula).unwrap();
            assert_eq!(show(&book, s, cell), shown, "{formula}");
        }
    }
}
