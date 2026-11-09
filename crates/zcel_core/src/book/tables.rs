//! Tables (Excel's ListObjects) as structured references see them, and
//! the cached cells of other workbooks that external references read.
//! The table model is read from files and moved by row and column edits;
//! editing tables themselves, and drawing them, come later.

use std::collections::HashMap;

use super::Book;
use crate::formula::{StructuredRef, TableItems};
use crate::{CellError, CellRange, CellRef, CellValue, LineEdit, SheetId};

/// A table: a range with a header row, data rows and maybe a totals row.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub sheet: SheetId,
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
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TableColumn {
    pub name: String,
    /// The text in the totals row, `Total`.
    pub totals_label: Option<String>,
    /// The function the totals row applies, as the file names it (`sum`,
    /// `count`, `average`, `custom`, ...).
    pub totals_function: Option<String>,
    /// The formula every data cell of the column has, without `=`.
    pub calculated_formula: Option<String>,
}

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
}

impl Table {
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

/// Another workbook as a file cached it: its sheets and the values of
/// the cells formulas here read from them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExternalBook {
    /// The file's name, `Budget.xlsx`.
    pub name: String,
    pub sheets: Vec<ExternalSheet>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExternalSheet {
    pub name: String,
    pub cells: HashMap<CellRef, CellValue>,
    /// The file could not read the sheet when it last refreshed; its
    /// cells are `#REF!`.
    pub missing: bool,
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
        self.tables.push(table);
        self.tables_changed();
        Ok(())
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
    /// rows or columns are all deleted goes.
    pub(super) fn edit_lines_in_tables(&mut self, sheet: SheetId, edit: &LineEdit) {
        let mut changed = false;
        self.tables.retain_mut(|t| {
            if t.sheet != sheet {
                return true;
            }
            changed = true;
            match edit.map_range(t.range) {
                Some(range) => {
                    t.range = range;
                    true
                }
                None => false,
            }
        });
        if changed {
            // Formulas reading the tables are relinked by the edit's own
            // recalculation, which reads them through the structured
            // references again.
        }
    }

    /// Relinks and recalculates every formula with a structured reference,
    /// after tables were added, removed or moved.
    fn tables_changed(&mut self) {
        let users: Vec<super::Addr> = self
            .sheets
            .iter()
            .flat_map(|data| {
                data.grid.cells.iter().filter_map(move |(at, cell)| {
                    let mut any = false;
                    cell.formula()?
                        .expr
                        .for_each_structured(&mut |_| any = true);
                    any.then_some(super::Addr {
                        sheet: data.id,
                        at: *at,
                    })
                })
            })
            .collect();
        for &addr in &users {
            let Some(f) = self.cell(addr).and_then(|c| c.formula()) else {
                continue;
            };
            let old = f.deps.clone();
            let new = self.dependencies(addr.sheet, Some(addr.at), &f.expr);
            self.unlink(addr, &old);
            self.link(addr, &new);
            if let Some(super::Content::Formula(f)) = self.cell_mut(addr).map(|c| &mut c.content) {
                f.deps = new;
            }
        }
        self.recalculate(&users);
    }

    /// Replaces what the book knows of other workbooks' cells.
    pub fn set_external_books(&mut self, books: Vec<ExternalBook>) {
        self.externals = books;
        self.recalculate(&[]);
    }

    pub fn external_books(&self) -> &[ExternalBook] {
        &self.externals
    }

    /// A cell of another workbook: `None` when the book or sheet is not
    /// known, `Some(None)` for an empty cell.
    pub(crate) fn external_cell(
        &self,
        book: &str,
        sheet: &str,
        at: CellRef,
    ) -> Option<Option<&CellValue>> {
        let book = match book.parse::<usize>() {
            Ok(n) => self.externals.get(n.checked_sub(1)?)?,
            Err(_) => self
                .externals
                .iter()
                .find(|b| b.name.eq_ignore_ascii_case(book))?,
        };
        let sheet = book
            .sheets
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(sheet))?;
        if sheet.missing {
            return None;
        }
        Some(sheet.cells.get(&at))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::{Axis, Book, LineEdit};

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
        book.add_table(Table {
            sheet: s,
            name: "Sales".to_owned(),
            display_name: "Sales".to_owned(),
            range: range("A3", "D7"),
            header_rows: 1,
            totals_rows: 1,
            columns: vec![column("Item"), column("Q1"), column("Q2"), column("Both")],
            style: None,
        })
        .unwrap();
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
                name: "nf.xlsx".into(),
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
            },
            ExternalBook {
                name: "missing.xlsx".into(),
                sheets: vec![ExternalSheet {
                    name: "Sheet1".into(),
                    cells: HashMap::new(),
                    missing: true,
                }],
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
