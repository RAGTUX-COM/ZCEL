//! Tables on the current sheet: how their styles draw the cells, and the
//! commands that make, change and remove them, each one undoable step.
//! Typing under or beside a table grows it, and a formula typed into an
//! empty column of one fills the column.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use zcel_core::{
    Axis, Book, CellRange, CellRef, FilterScope, FilterSnapshot, MAX_ROWS, SheetId, StylePatch,
    Table, TableError, TableStyleDef, TableStyleInfo, TotalsCell, TotalsFunction,
};

use super::data::DataStep;
use super::styling::FormatLayers;
use super::{Change, FormatStep, GridState};

/// The book's tables and a sheet's filter and hidden rows before a table
/// edit, which undo puts back.
#[derive(Debug, Clone)]
pub(crate) struct TablesUndo {
    tables: Vec<Table>,
    sheet: SheetId,
    filter: FilterSnapshot,
}

/// What can be switched on and off for a table, as Excel's Table Design
/// tab has them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableOption {
    HeaderRow,
    TotalRow,
    BandedRows,
    BandedColumns,
    FirstColumn,
    LastColumn,
    FilterButtons,
}

/// Worked out while cells are drawn and kept until the sheet changes: each
/// table's style, and how many data rows that show come before a row (for
/// the stripes), by table id and row.
#[derive(Debug, Default)]
pub(super) struct TableLookCache {
    key: Option<(u64, SheetId)>,
    styles: HashMap<u32, Option<Arc<TableStyleDef>>>,
    bands: BTreeMap<(u32, u32), u32>,
}

/// Rows of band counts kept at most; past this the cache starts over.
const MAX_BANDS: usize = 100_000;

impl TablesUndo {
    /// Whether the tables now differ from these only in their filters, as
    /// filtering a table changes them.
    pub(super) fn only_filters_differ(&self, book: &Book) -> bool {
        let strip = |t: &Table| {
            let mut t = t.clone();
            t.filter = None;
            t
        };
        self.tables.len() == book.tables().len()
            && self
                .tables
                .iter()
                .zip(book.tables())
                .all(|(a, b)| strip(a) == strip(b))
    }
}

impl GridState {
    pub(super) fn tables_undo(&self) -> TablesUndo {
        TablesUndo {
            tables: self.book.tables().to_vec(),
            sheet: self.sheet,
            filter: self.book.filter_snapshot(self.sheet),
        }
    }

    /// Puts back the tables and filter of `undo`, returning what was there.
    pub(super) fn restore_tables(&mut self, undo: TablesUndo) -> TablesUndo {
        let now = TablesUndo {
            tables: self.book.tables().to_vec(),
            sheet: undo.sheet,
            filter: self.book.filter_snapshot(undo.sheet),
        };
        self.book.set_tables(undo.tables);
        self.book.restore_filter(undo.sheet, undo.filter);
        now
    }

    /// The table around the active cell, if there is one.
    pub fn active_table(&self) -> Option<&Table> {
        self.book.table_at(self.sheet, self.active)
    }

    /// What the style of the table around `at` does to that cell.
    pub fn table_look(&self, at: CellRef) -> Option<StylePatch> {
        let table = self.book.table_at(self.sheet, at)?;
        let mut cache = self.table_looks.borrow_mut();
        let key = (self.revision, self.sheet);
        if cache.key != Some(key) || cache.bands.len() >= MAX_BANDS {
            *cache = TableLookCache {
                key: Some(key),
                ..TableLookCache::default()
            };
        }
        let style = cache
            .styles
            .entry(table.id)
            .or_insert_with(|| {
                let name = &table.style.as_ref()?.name;
                self.book.table_style(name)
            })
            .clone()?;
        let band = match table.data_range() {
            Some(data) if data.contains_row(at.row) => band_of(
                &self.book,
                self.sheet,
                &mut cache.bands,
                table,
                data,
                at.row,
            ),
            _ => 0,
        };
        Some(zcel_core::table_cell_look(table, &style, at, band))
    }

    /// Changes the book's tables with `f`, which returns the cells to write
    /// with the change, as one undoable step; with `layers`, the sheet's
    /// formats are kept for undo too.
    fn change_tables(
        &mut self,
        layers: bool,
        f: impl FnOnce(&mut Book, SheetId) -> Result<Vec<(SheetId, CellRef, String)>, TableError>,
    ) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        let view = self.view();
        let before = self.tables_undo();
        let previous = layers.then(|| FormatLayers::capture(&self.book, self.sheet));
        let edits = f(&mut self.book, self.sheet).map_err(|e| e.message())?;
        let inverse = self.book.apply(&edits);
        self.revision += 1;
        self.clip = None;
        self.origin = self.clamp_origin(self.origin);
        self.push_change(Change {
            edits: inverse,
            formats: previous.map(FormatStep::Layers),
            data: Some(DataStep::Tables(Box::new(before))),
            ..Change::at(view)
        });
        Ok(())
    }

    /// What Insert Table offers: the selection, or the data around the
    /// active cell, and whether its first row looks like headings.
    pub fn table_insert_scope(&self) -> (CellRange, bool) {
        let selection = self.selection();
        let range = if self.selection_is_cell() {
            let region = self.book.current_region(self.sheet, self.active);
            if region.is_single() && !self.is_occupied(self.active) {
                selection
            } else {
                region
            }
        } else {
            selection
        };
        let headers = self.book.has_header_row(self.sheet, range, range.start.col)
            || (range.rows() > 1
                && (range.start.col..=range.end.col).all(|col| {
                    matches!(
                        self.value(CellRef::new(range.start.row, col)),
                        Some(zcel_core::CellValue::Text(_))
                    )
                }));
        (range, headers)
    }

    /// Makes `range` a table, as one undoable step. Without headers, the
    /// range's cells move down a row to make room for a row of them, as in
    /// Excel.
    pub fn insert_table(
        &mut self,
        range: CellRange,
        has_headers: bool,
    ) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        if range.is_whole_columns() || range.is_whole_rows() {
            return Err("A table needs a range of cells, not whole rows or columns");
        }
        // Checked before anything moves.
        self.book
            .plan_table(self.sheet, range, true)
            .map_err(|e| e.message())?;
        let undo_len = self.undo_len();
        let mut range = range;
        if !has_headers {
            if range.end.row + 1 >= MAX_ROWS {
                return Err(TableError::NoRoom.message());
            }
            let (anchor, extent, active) = (self.anchor, self.extent, self.active);
            self.select(range.start, false);
            self.select(CellRef::new(range.start.row, range.end.col), true);
            let shifted = self.shift_cells(true, Axis::Rows);
            (self.anchor, self.extent, self.active) = (anchor, extent, active);
            shifted.map_err(|_| "The cells can't move down to make room for headers")?;
            range.end.row += 1;
        }
        let result = self.change_tables(false, |book, sheet| {
            let (table, inputs) = book.plan_table(sheet, range, has_headers)?;
            book.add_table(table)?;
            Ok(inputs.into_iter().map(|(at, i)| (sheet, at, i)).collect())
        });
        self.merge_changes_since(undo_len);
        result
    }

    /// Whether `option` is on for the active cell's table, `None` outside
    /// a table.
    pub fn table_option(&self, option: TableOption) -> Option<bool> {
        let t = self.active_table()?;
        let style = |f: fn(&TableStyleInfo) -> bool| t.style.as_ref().is_some_and(f);
        Some(match option {
            TableOption::HeaderRow => t.header_rows > 0,
            TableOption::TotalRow => t.totals_rows > 0,
            TableOption::BandedRows => style(|s| s.row_stripes),
            TableOption::BandedColumns => style(|s| s.column_stripes),
            TableOption::FirstColumn => style(|s| s.first_column),
            TableOption::LastColumn => style(|s| s.last_column),
            TableOption::FilterButtons => t.filter.is_some(),
        })
    }

    /// Switches `option` of the active cell's table, as one undoable step.
    pub fn toggle_table_option(&mut self, option: TableOption) -> Result<(), &'static str> {
        let Some(on) = self.table_option(option) else {
            return Err(TableError::NoSuchTable.message());
        };
        let headers = self.table_option(TableOption::HeaderRow) == Some(true);
        if option == TableOption::FilterButtons && !on && !headers {
            return Err("A table without a header row has no filter buttons");
        }
        let name = self
            .active_table()
            .map(|t| t.name.clone())
            .ok_or(TableError::NoSuchTable.message())?;
        self.change_tables(false, |book, sheet| {
            let scope = FilterScope::Table(name.clone());
            let mut edits = Vec::new();
            let table = match option {
                TableOption::HeaderRow => {
                    let (t, inputs) = book.plan_header_row(&name, !on)?;
                    if on {
                        book.remove_filter_in(sheet, &scope);
                    }
                    edits = inputs;
                    t
                }
                TableOption::TotalRow => {
                    let (t, inputs) = book.plan_totals_row(&name, !on)?;
                    edits = inputs;
                    t
                }
                TableOption::FilterButtons => {
                    if on {
                        book.remove_filter_in(sheet, &scope);
                    }
                    let mut t = book
                        .table_named(&name)
                        .cloned()
                        .ok_or(TableError::NoSuchTable)?;
                    t.filter = (!on).then(|| zcel_core::AutoFilter::new(t.filter_range()));
                    t
                }
                _ => {
                    let mut t = book
                        .table_named(&name)
                        .cloned()
                        .ok_or(TableError::NoSuchTable)?;
                    let info = t.style.get_or_insert_with(|| TableStyleInfo {
                        name: String::new(),
                        first_column: false,
                        last_column: false,
                        row_stripes: false,
                        column_stripes: false,
                    });
                    let flag = match option {
                        TableOption::BandedRows => &mut info.row_stripes,
                        TableOption::BandedColumns => &mut info.column_stripes,
                        TableOption::FirstColumn => &mut info.first_column,
                        _ => &mut info.last_column,
                    };
                    *flag = !on;
                    t
                }
            };
            book.replace_table(&name, table)?;
            Ok(edits.into_iter().map(|(at, i)| (sheet, at, i)).collect())
        })
    }

    /// Gives the active cell's table the style called `name` (empty: no
    /// style), as one undoable step.
    pub fn set_table_style(&mut self, name: &str) -> Result<(), &'static str> {
        let table = self
            .active_table()
            .map(|t| t.name.clone())
            .ok_or(TableError::NoSuchTable.message())?;
        let style = name.to_owned();
        self.change_tables(false, move |book, _| {
            let mut t = book
                .table_named(&table)
                .cloned()
                .ok_or(TableError::NoSuchTable)?;
            match &mut t.style {
                Some(info) => info.name = style,
                None => {
                    t.style = Some(TableStyleInfo {
                        name: style,
                        first_column: false,
                        last_column: false,
                        row_stripes: true,
                        column_stripes: false,
                    });
                }
            }
            book.replace_table(&table, t)?;
            Ok(Vec::new())
        })
    }

    /// Resizes the active cell's table to `range`, as one undoable step.
    pub fn resize_table(&mut self, range: CellRange) -> Result<(), &'static str> {
        let name = self
            .active_table()
            .map(|t| t.name.clone())
            .ok_or(TableError::NoSuchTable.message())?;
        self.change_tables(false, |book, sheet| {
            let (t, inputs) = book.plan_resize(&name, range)?;
            book.replace_table(&name, t)?;
            Ok(inputs.into_iter().map(|(at, i)| (sheet, at, i)).collect())
        })
    }

    /// Renames the active cell's table, and the formulas that name it, as
    /// one undoable step.
    pub fn rename_table(&mut self, new_name: &str) -> Result<(), &'static str> {
        let name = self
            .active_table()
            .map(|t| t.name.clone())
            .ok_or(TableError::NoSuchTable.message())?;
        let new_name = new_name.trim().to_owned();
        self.change_tables(false, |book, _| {
            let (t, inputs) = book.plan_rename(&name, &new_name)?;
            book.replace_table(&name, t)?;
            Ok(inputs)
        })
    }

    /// Turns the active cell's table back into cells that look as they
    /// did, with formulas and names reading it by plain references, as one
    /// undoable step.
    pub fn convert_table_to_range(&mut self) -> Result<(), &'static str> {
        let name = self
            .active_table()
            .map(|t| t.name.clone())
            .ok_or(TableError::NoSuchTable.message())?;
        let undo_len = self.undo.len();
        let mut names = Vec::new();
        self.change_tables(true, |book, sheet| {
            let plan = book.plan_unlist(&name)?;
            book.remove_filter_in(sheet, &FilterScope::Table(name.clone()));
            book.remove_table(&name);
            for (range, patch) in plan.formats {
                book.set_style(sheet, range, patch);
            }
            names = plan.names;
            Ok(plan.inputs)
        })?;
        for (name, scope, definition) in names {
            // Plain references always make a valid definition.
            let _ = self.define_name(&name, scope, &definition);
        }
        self.merge_changes_since(undo_len);
        Ok(())
    }

    /// The active cell's place in a table's totals row: the table, the
    /// column and what the cell holds.
    pub fn active_totals_cell(&self) -> Option<(String, usize, TotalsCell)> {
        let t = self.active_table()?;
        let totals = t.totals_range()?;
        if !totals.contains(self.active) {
            return None;
        }
        let index = (self.active.col - t.range.start.col) as usize;
        Some((t.name.clone(), index, self.book.totals_cell(t, index)))
    }

    /// Gives the active totals cell `function` (`None` clears it), as one
    /// undoable step.
    pub fn set_totals_function(
        &mut self,
        function: Option<TotalsFunction>,
    ) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        let (name, index, _) = self
            .active_totals_cell()
            .ok_or("Select a cell of the table's totals row")?;
        let (at, input) = self
            .book
            .totals_input(&name, index, function)
            .map_err(|e| e.message())?;
        self.apply(vec![(self.sheet, at, input)]);
        Ok(())
    }

    /// After `at` was typed into: a table it is next to grows over it, or
    /// a formula in an empty table column fills the column. Either joins
    /// the typing's undo step.
    pub(super) fn after_table_edit(&mut self, sheet: SheetId, at: CellRef) {
        // Tables on a protected sheet stay as they are.
        if self.book.active_protection(sheet).is_some() {
            return;
        }
        let plan = self
            .book
            .plan_growth(sheet, at)
            .or_else(|| self.book.plan_calculated_column(sheet, at));
        let Some((table, inputs)) = plan else {
            return;
        };
        let before = self.tables_undo();
        let name = table.name.clone();
        if self.book.replace_table(&name, table).is_err() {
            return;
        }
        let edits: Vec<_> = inputs.into_iter().map(|(c, i)| (sheet, c, i)).collect();
        let mut inverse = self.book.apply(&edits);
        self.revision += 1;
        if let Some(change) = self.undo.last_mut() {
            inverse.append(&mut change.edits);
            change.edits = inverse;
            if change.data.is_none() {
                change.data = Some(DataStep::Tables(Box::new(before)));
            }
        }
    }
}

/// How many data rows of `table` that show come before `row`, counted on
/// from the nearest row already counted.
fn band_of(
    book: &Book,
    sheet: SheetId,
    bands: &mut BTreeMap<(u32, u32), u32>,
    table: &Table,
    data: CellRange,
    row: u32,
) -> u32 {
    if let Some(&b) = bands.get(&(table.id, row)) {
        return b;
    }
    let (from, base) = bands
        .range((table.id, data.start.row)..(table.id, row))
        .next_back()
        .map_or((data.start.row, 0), |(&(_, r), &b)| (r, b));
    let band = base + (row - from) - book.hidden_rows_in(sheet, from..row);
    bands.insert((table.id, row), band);
    band
}

#[cfg(test)]
mod tests {
    use super::super::tests::state;
    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(a: &str, b: &str) -> CellRange {
        CellRange::new(at(a), at(b))
    }

    /// Names and scores in B2:C5, the active cell in them.
    fn list() -> GridState {
        let mut s = state();
        for (cell, input) in [
            ("B2", "Name"),
            ("C2", "Score"),
            ("B3", "cat"),
            ("C3", "7"),
            ("B4", "ant"),
            ("C4", "9"),
            ("B5", "bee"),
            ("C5", "8"),
        ] {
            s.set_cell(at(cell), input).unwrap();
        }
        s.select(at("B3"), false);
        s
    }

    #[test]
    fn inserting_a_table_draws_it_and_undoes_in_one_step() {
        let mut s = list();
        let (scope, headers) = s.table_insert_scope();
        assert_eq!((scope, headers), (range("B2", "C5"), true));
        s.insert_table(scope, headers).unwrap();
        let t = s.active_table().unwrap();
        assert_eq!((t.name.as_str(), t.range), ("Table1", range("B2", "C5")));
        // The header is filled and bold, the first stripe tinted.
        let header = s.style_at(at("B2"));
        assert!(header.bold && header.fill.is_some());
        assert!(s.style_at(at("B3")).fill.is_some());
        assert_eq!(s.style_at(at("B4")).fill, None);
        s.undo();
        assert!(s.active_table().is_none());
        assert_eq!(s.style_at(at("B2")).fill, None);
        s.redo();
        assert!(s.active_table().is_some());
    }

    #[test]
    fn a_table_without_headers_moves_its_cells_down_for_them() {
        let mut s = list();
        s.insert_table(range("B3", "C5"), false).unwrap();
        let t = s.active_table().unwrap().clone();
        assert_eq!(t.range, range("B3", "C6"));
        assert_eq!(s.display(at("B3")).as_deref(), Some("Column1"));
        assert_eq!(s.display(at("B4")).as_deref(), Some("cat"));
        assert_eq!(s.display(at("B2")).as_deref(), Some("Name"), "outside");
        s.undo();
        assert_eq!(s.display(at("B3")).as_deref(), Some("cat"));
        assert!(s.book.tables().is_empty());
    }

    #[test]
    fn options_totals_and_styles_are_each_one_step() {
        let mut s = list();
        s.insert_table(range("B2", "C5"), true).unwrap();
        s.toggle_table_option(TableOption::TotalRow).unwrap();
        assert_eq!(s.display(at("C6")).as_deref(), Some("24"));
        assert_eq!(s.display(at("B6")).as_deref(), Some("Total"));
        s.select(at("C6"), false);
        let (_, index, cell) = s.active_totals_cell().unwrap();
        assert_eq!(
            (index, cell),
            (1, TotalsCell::Function(TotalsFunction::Sum))
        );
        s.set_totals_function(Some(TotalsFunction::Max)).unwrap();
        assert_eq!(s.display(at("C6")).as_deref(), Some("9"));
        s.undo();
        assert_eq!(s.display(at("C6")).as_deref(), Some("24"));
        s.toggle_table_option(TableOption::BandedRows).unwrap();
        assert_eq!(s.table_option(TableOption::BandedRows), Some(false));
        assert_eq!(s.style_at(at("B3")).fill, None, "no stripes");
        s.set_table_style("TableStyleLight1").unwrap();
        assert_eq!(
            s.active_table().unwrap().style.as_ref().unwrap().name,
            "TableStyleLight1"
        );
        s.undo();
        s.undo();
        assert_eq!(s.table_option(TableOption::BandedRows), Some(true));
        s.undo();
        assert_eq!(s.table_option(TableOption::TotalRow), Some(false));
        assert_eq!(s.input(at("C6")), None);
    }

    #[test]
    fn the_table_filter_hides_rows_and_its_buttons_go_with_them() {
        let mut s = list();
        s.insert_table(range("B2", "C5"), true).unwrap();
        let scope = FilterScope::Table("Table1".into());
        assert_eq!(s.filters_on_sheet().len(), 1);
        s.set_column_filter_in(
            &scope,
            1,
            Some(zcel_core::ColumnFilter::values(vec!["bee".into()], false)),
        );
        assert!(s.is_row_hidden(2) && s.is_row_hidden(3) && !s.is_row_hidden(4));
        // The first row that shows takes the first stripe.
        assert!(s.style_at(at("B5")).fill.is_some());
        s.select(at("B3"), false);
        s.toggle_filter().unwrap();
        assert_eq!(s.table_option(TableOption::FilterButtons), Some(false));
        assert!(!s.is_row_hidden(2), "the rows show again");
        s.undo();
        assert!(s.is_row_hidden(2));
        s.undo();
        assert!(!s.is_row_hidden(2));
    }

    #[test]
    fn typing_under_a_table_grows_it_and_undo_shrinks_it() {
        let mut s = list();
        s.insert_table(range("B2", "C5"), true).unwrap();
        s.select(at("B6"), false);
        s.type_text("owl");
        s.confirm(true);
        assert_eq!(
            s.book.table_named("Table1").unwrap().range,
            range("B2", "C6")
        );
        // Typing beside it adds a column.
        s.select(at("D3"), false);
        s.type_text("x");
        s.confirm(true);
        assert_eq!(
            s.book.table_named("Table1").unwrap().range,
            range("B2", "D6")
        );
        assert_eq!(s.display(at("D2")).as_deref(), Some("Column3"));
        // A formula in a column with something else in it stays put.
        s.select(at("D4"), false);
        s.type_text("=[@Score]*2");
        s.confirm(true);
        assert_eq!(s.display(at("D4")).as_deref(), Some("18"), "its own row");
        assert_eq!(s.input(at("D5")), None);
        // In an empty column it fills the column.
        s.select(at("D3"), false);
        s.select(at("D4"), true);
        s.delete();
        s.select(at("D4"), false);
        s.type_text("=[@Score]*2");
        s.confirm(true);
        assert_eq!(s.display(at("D3")).as_deref(), Some("14"));
        assert_eq!(s.display(at("D5")).as_deref(), Some("16"));
        s.undo();
        assert_eq!(s.input(at("D3")), None);
        assert_eq!(s.input(at("D5")), None);
        s.undo();
        s.undo();
        assert_eq!(s.input(at("D3")), Some("x"));
        s.undo();
        assert_eq!(
            s.book.table_named("Table1").unwrap().range,
            range("B2", "C6")
        );
        assert_eq!(s.input(at("D2")), None);
        s.undo();
        assert_eq!(
            s.book.table_named("Table1").unwrap().range,
            range("B2", "C5")
        );
        assert_eq!(s.input(at("B6")), None);
    }

    #[test]
    fn converting_to_a_range_keeps_the_look_and_undo_brings_the_table_back() {
        let mut s = list();
        s.insert_table(range("B2", "C5"), true).unwrap();
        s.set_cell(at("E2"), "=SUM(Table1[Score])").unwrap();
        let header = s.style_at(at("B2"));
        s.convert_table_to_range().unwrap();
        assert!(s.book.tables().is_empty());
        assert_eq!(s.input(at("E2")), Some("=SUM(Sheet1!$C$3:$C$5)"));
        assert_eq!(s.style_at(at("B2")).fill, header.fill);
        assert!(s.style_at(at("B2")).bold);
        s.undo();
        assert!(s.active_table().is_some());
        assert_eq!(s.input(at("E2")), Some("=SUM(Table1[Score])"));
        assert_eq!(
            s.book.style_at(s.sheet(), at("B2")).fill,
            None,
            "formats put back"
        );
    }

    #[test]
    fn renaming_and_resizing_a_table() {
        let mut s = list();
        s.insert_table(range("B2", "C5"), true).unwrap();
        s.set_cell(at("E2"), "=ROWS(Table1[Score])").unwrap();
        s.select(at("B3"), false);
        s.rename_table("Scores").unwrap();
        assert_eq!(s.input(at("E2")), Some("=ROWS(Scores[Score])"));
        assert!(s.rename_table("Bad Name").is_err());
        s.resize_table(range("B2", "C4")).unwrap();
        assert_eq!(s.display(at("E2")).as_deref(), Some("2"));
        s.undo();
        assert_eq!(s.display(at("E2")).as_deref(), Some("3"));
        s.undo();
        assert_eq!(s.input(at("E2")), Some("=ROWS(Table1[Score])"));
    }

    /// What Convert to Range writes, against what Excel wrote for the same
    /// table: `table-src.xlsx` reads a table by structured references of
    /// every form, in and beside it, from another sheet and in names, and
    /// Excel converted it to `table-unlisted.xlsx`
    /// (`tools/oracle/windows/make-excel-files.ps1`).
    #[test]
    fn converting_to_a_range_writes_what_excel_writes() {
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zcel_io/tests/fixtures/excel-oracle");
        let book = zcel_io::load(&fixtures.join("table-src.xlsx"))
            .unwrap()
            .book;
        let excel = zcel_io::load(&fixtures.join("table-unlisted.xlsx"))
            .unwrap()
            .book;
        let inputs = |book: &Book| {
            let mut all = Vec::new();
            for sheet in book.sheet_ids() {
                let Some(used) = book.used_range(sheet) else {
                    continue;
                };
                for row in used.start.row..=used.end.row {
                    for col in used.start.col..=used.end.col {
                        let at = CellRef::new(row, col);
                        if let Some(input) = book.input(sheet, at).filter(|i| i.starts_with('=')) {
                            all.push(format!("{}!{at} {input}", book.sheet_name(sheet)));
                        }
                    }
                }
            }
            all
        };
        let names = |book: &Book| {
            let mut all: Vec<String> = book
                .names()
                .iter()
                .map(|n| format!("{} {}", n.name(), n.formula()))
                .collect();
            all.sort();
            all
        };
        let before = (inputs(&book), names(&book));
        let mut s = GridState::new(book);
        s.switch_sheet(s.book.sheet_by_name("Data").unwrap());
        s.select(at("B3"), false);
        s.convert_table_to_range().unwrap();
        assert!(s.book.tables().is_empty());
        assert_eq!(inputs(&s.book), inputs(&excel));
        assert_eq!(names(&s.book), names(&excel));
        let data = s.book.sheet_by_name("Data").unwrap();
        for cell in ["D3", "F2", "H5", "H9", "H16"] {
            assert_eq!(
                s.book.display(data, at(cell)),
                excel.display(data, at(cell)),
                "{cell}"
            );
        }
        s.undo();
        assert!(s.book.table_named("Sales").is_some());
        assert_eq!((inputs(&s.book), names(&s.book)), before);
    }
}
