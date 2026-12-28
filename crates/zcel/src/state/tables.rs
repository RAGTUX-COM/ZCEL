//! Tables on the current sheet: how their styles draw the cells, and the
//! commands that make, change and remove them, each one undoable step.
//! Typing under or beside a table grows it, and a formula typed into an
//! empty column of one fills the column.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use zcel_core::{
    Axis, Book, CellInput, CellRange, CellRef, FilterScope, FilterSnapshot, MAX_ROWS, SheetId,
    StylePatch, Table, TableError, TableStyleDef, TableStyleInfo, TotalsCell, TotalsFunction,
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
    /// Whether the tables and the sheet's filter are as these still.
    pub(super) fn is_now(&self, book: &Book) -> bool {
        self.tables == book.tables() && self.filter == book.filter_snapshot(self.sheet)
    }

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
        self.tables_undo_of(self.sheet)
    }

    /// The tables, with the filter and hidden rows of `sheet`.
    pub(super) fn tables_undo_of(&self, sheet: SheetId) -> TablesUndo {
        TablesUndo {
            tables: self.book.tables().to_vec(),
            sheet,
            filter: self.book.filter_snapshot(sheet),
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
    pub(super) fn change_tables(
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
        let edits: Vec<(SheetId, CellRef, CellInput)> = edits
            .into_iter()
            .map(|(sheet, at, input)| {
                let input = match input.starts_with('=') {
                    true => self.book.rewritten_input(sheet, at, input),
                    false => CellInput::made(input),
                };
                (sheet, at, input)
            })
            .collect();
        // A formula moved or renamed keeps its format; a new one gives it.
        let new = edits
            .iter()
            .filter(|(s, at, _)| !self.book.is_formula(*s, *at));
        let new: Vec<_> = new.map(|(sheet, at, _)| (*sheet, *at)).collect();
        let inverse = self.book.apply_inputs(&edits);
        self.book.imply_formats(&new);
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
        if self.several_areas() {
            return Err(super::MULTIPLE_SELECTIONS);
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
            self.select_alone(range.start);
            self.select(CellRef::new(range.start.row, range.end.col), true);
            let shifted = self.as_part(|s| s.shift_cells(true, Axis::Rows));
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
        if !self.commit() {
            return Ok(());
        }
        // A header or totals row moves the cells in its way down first, as
        // in Excel; both undo as one step.
        let room = match option {
            TableOption::HeaderRow if !on => self.book.plan_header_room(&name),
            TableOption::TotalRow if !on => self.book.plan_totals_room(&name),
            _ => Ok(None),
        }
        .map_err(|e| e.message())?;
        let undo_len = self.undo_len();
        if let Some(band) = room {
            self.insert_cells_down(band)?;
        }
        let result = self.change_tables(false, |book, sheet| {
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
        });
        self.merge_changes_since(undo_len);
        result
    }

    /// AutoSum under a table's column: the table called `name` gets its
    /// totals row, with `function` in column `index` and `Total` in the
    /// first column when that is another, and the totals cell is
    /// selected. One undoable step.
    pub(super) fn total_table_column(
        &mut self,
        name: &str,
        index: usize,
        function: TotalsFunction,
    ) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        let room = self.book.plan_totals_room(name).map_err(|e| e.message())?;
        let undo_len = self.undo_len();
        if let Some(band) = room {
            self.insert_cells_down(band)?;
        }
        let mut cell = None;
        let result = self.change_tables(false, |book, sheet| {
            let mut t = book
                .table_named(name)
                .cloned()
                .ok_or(TableError::NoSuchTable)?;
            // What the row would remember is replaced by this one total.
            for (i, c) in t.columns.iter_mut().enumerate() {
                c.totals_formula = None;
                c.totals_function = (i == index).then(|| function.file_name().to_owned());
                c.totals_label = (i == 0 && index != 0).then(|| "Total".to_owned());
            }
            book.replace_table(name, t)?;
            let (t, inputs) = book.plan_totals_row(name, true)?;
            cell = t
                .totals_range()
                .map(|r| CellRef::new(r.start.row, r.start.col + index as u32));
            book.replace_table(name, t)?;
            Ok(inputs.into_iter().map(|(at, i)| (sheet, at, i)).collect())
        });
        self.merge_changes_since(undo_len);
        if let (Ok(()), Some(at)) = (&result, cell) {
            self.select_alone(at);
        }
        result
    }

    /// Adds an empty data row at the end of the table called `name`, as
    /// Tab from its last cell does: the cells under it (from its totals
    /// row down) move a row, calculated columns are filled in, and it is
    /// one undoable step.
    pub fn add_table_row(&mut self, name: &str) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        let table = self
            .book
            .table_named(name)
            .cloned()
            .ok_or(TableError::NoSuchTable.message())?;
        let row = table.range.end.row + 1 - table.totals_rows;
        let formulas: Vec<Option<String>> = (0..table.columns.len())
            .map(|i| self.book.calculated_input(&table, i, row))
            .collect();
        let room = self.book.plan_new_row_room(name).map_err(|e| e.message())?;
        let undo_len = self.undo_len();
        if let Some(band) = room {
            self.insert_cells_down(band)?;
        }
        let result = self.change_tables(false, |book, sheet| {
            let mut t = book
                .table_named(name)
                .cloned()
                .ok_or(TableError::NoSuchTable)?;
            if t.data_range().is_none_or(|d| d.end.row < row) {
                t.range.end.row = row + t.totals_rows;
            }
            let start = t.range.start.col;
            book.replace_table(name, t)?;
            let totals = row
                .checked_sub(1)
                .map_or_else(Vec::new, |last| book.plan_totals_over_new_row(name, last));
            Ok(formulas
                .into_iter()
                .enumerate()
                .filter_map(|(i, f)| {
                    let at = CellRef::new(row, start + i as u32);
                    Some((sheet, at, f?))
                })
                .chain(totals.into_iter().map(|(at, input)| (sheet, at, input)))
                .collect())
        });
        self.merge_changes_since(undo_len);
        result
    }

    /// Tab from the last cell of a table's data: adds a row to the table
    /// and goes to its first cell. Says whether it did; on a protected
    /// sheet, or where the row cannot be made, Tab moves on as anywhere.
    pub(super) fn tab_into_new_row(&mut self) -> bool {
        let Some(t) = self.active_table() else {
            return false;
        };
        let Some(data) = t.data_range() else {
            return false;
        };
        if self.active != data.end || self.book.active_protection(self.sheet).is_some() {
            return false;
        }
        let name = t.name.clone();
        let first = CellRef::new(data.end.row + 1, t.range.start.col);
        if self.add_table_row(&name).is_err() {
            return false;
        }
        self.select_alone(first);
        true
    }

    /// The tables of the sheet, by id, with their bottom-right cells,
    /// where their resize handles are.
    pub fn table_corners(&self) -> Vec<(u32, CellRef)> {
        self.book
            .tables_on(self.sheet)
            .map(|t| (t.id, t.range.end))
            .collect()
    }

    /// The table with id `id`.
    fn table_with_id(&self, id: u32) -> Option<&Table> {
        self.book.tables().iter().find(|t| t.id == id)
    }

    /// The range the table with id `id` would take with its resize handle
    /// dragged to `cell`: its top-left corner stays, and it keeps its
    /// header, totals and at least one data row.
    pub fn table_resize_target(&self, id: u32, cell: CellRef) -> Option<CellRange> {
        let t = self.table_with_id(id)?;
        let start = t.range.start;
        let last = (start.row + t.header_rows + t.totals_rows).min(MAX_ROWS - 1);
        Some(CellRange::new(
            start,
            CellRef::new(cell.row.max(last), cell.col.max(start.col)),
        ))
    }

    /// Drops the resize handle of the table with id `id`: resizes it to
    /// `range` (see [`GridState::resize_table_to`]).
    pub fn drop_table_handle(&mut self, id: u32, range: CellRange) -> Result<(), &'static str> {
        let name = self
            .table_with_id(id)
            .map(|t| t.name.clone())
            .ok_or(TableError::NoSuchTable.message())?;
        self.resize_table_to(&name, range)
    }

    /// Resizes the table called `name` to `range`, as dragging its resize
    /// handle does, in one undoable step. A totals row goes to the new last
    /// row, moving the cells under it down as showing it does.
    pub fn resize_table_to(&mut self, name: &str, range: CellRange) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        let t = self
            .book
            .table_named(name)
            .cloned()
            .ok_or(TableError::NoSuchTable.message())?;
        if range == t.range {
            return Ok(());
        }
        if t.totals_rows == 0 {
            return self.change_tables(false, |book, sheet| {
                let (t, inputs) = book.plan_resize(name, range)?;
                book.replace_table(name, t)?;
                Ok(inputs.into_iter().map(|(at, i)| (sheet, at, i)).collect())
            });
        }
        // The totals row goes, and comes back under the resized data.
        let mut data = range;
        data.end.row -= t.totals_rows;
        let old_end = t.range.end.row + 1 - t.totals_rows;
        let undo_len = self.undo_len();
        let result = self
            .change_tables(false, |book, sheet| {
                let (hidden, mut inputs) = book.plan_totals_row(name, false)?;
                let kept = book.tables().to_vec();
                book.replace_table(name, hidden)?;
                match book.plan_resize(name, data) {
                    Ok((t, more)) => {
                        book.replace_table(name, t)?;
                        inputs.extend(more);
                    }
                    Err(e) => {
                        book.set_tables(kept);
                        return Err(e);
                    }
                }
                Ok(inputs.into_iter().map(|(at, i)| (sheet, at, i)).collect())
            })
            .and_then(|()| {
                // The rows gained, the one the totals were in among them.
                self.change_tables(false, |book, sheet| {
                    let t = book.table_named(name).ok_or(TableError::NoSuchTable)?;
                    let start = CellRef::new(old_end, t.range.start.col);
                    if start.row > t.range.end.row {
                        return Ok(Vec::new());
                    }
                    let inputs = book.plan_new_cells(t, CellRange::new(start, t.range.end));
                    Ok(inputs.into_iter().map(|(at, i)| (sheet, at, i)).collect())
                })
            })
            .and_then(|()| {
                let room = self.book.plan_totals_room(name).map_err(|e| e.message())?;
                if let Some(band) = room {
                    self.insert_cells_down(band)?;
                }
                self.change_tables(false, |book, sheet| {
                    let (t, inputs) = book.plan_totals_row(name, true)?;
                    book.replace_table(name, t)?;
                    Ok(inputs.into_iter().map(|(at, i)| (sheet, at, i)).collect())
                })
            });
        self.merge_changes_since(undo_len);
        if result.is_err() && self.undo_len() > undo_len {
            self.undo();
        }
        result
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
        self.rename_table_named(&name, new_name)
    }

    /// Renames the table `name` of any sheet, as [`Self::rename_table`].
    pub fn rename_table_named(&mut self, name: &str, new_name: &str) -> Result<(), &'static str> {
        let new_name = new_name.trim().to_owned();
        let undo_len = self.undo.len();
        let mut names = Vec::new();
        self.change_tables(false, |book, _| {
            let plan = book.plan_rename(name, &new_name)?;
            book.replace_table(name, plan.table)?;
            names = plan.names;
            Ok(plan.inputs)
        })?;
        for (name, scope, definition) in names {
            // It was a valid definition under the table's old name.
            let _ = self.define_name(&name, scope, &definition);
        }
        if self.undo.len() > undo_len {
            self.rename_table_elsewhere(name, &new_name);
        }
        self.merge_changes_since(undo_len);
        Ok(())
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
            book.set_column_formulas(plan.columns);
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
        self.apply_entry(vec![(self.sheet, at, CellInput::Typed(input))], None);
        Ok(())
    }

    /// After `at` was typed into: a table it is next to grows over it, and
    /// a formula in a table's column fills the column where Excel fills it
    /// (see [`Book::plan_calculated_columns`]). Each is a step of its own,
    /// so that Undo takes back the fill first, then the growth, and the
    /// entry last, as in Excel. Says whether a table changed.
    pub(super) fn after_table_edit(&mut self, sheet: SheetId, at: CellRef) -> bool {
        // Tables on a protected sheet stay as they are.
        if self.book.active_protection(sheet).is_some() {
            return false;
        }
        let growth = self.autocorrect.grow_tables;
        let growth = growth.then(|| self.book.plan_growth(sheet, at)).flatten();
        self.tables_follow(sheet, CellRange::single(at), growth)
    }

    /// After a paste landed on `dest`: a table it is under or beside grows
    /// over it, and columns follow the formulas pasted into them, each as
    /// [`GridState::after_table_edit`] has it.
    pub(super) fn after_table_paste(&mut self, dest: CellRange) {
        let sheet = self.sheet;
        if self.book.active_protection(sheet).is_some() {
            return;
        }
        let growth = self.book.plan_paste_growth(sheet, dest);
        self.tables_follow(sheet, dest, growth);
    }

    /// After rows were put in at `cells`: the calculated columns of the
    /// tables they went into fill them, as part of the steps taken since
    /// the undo stack was `undo_len` long.
    pub(super) fn fill_new_rows(&mut self, cells: CellRange, undo_len: usize) {
        let sheet = self.sheet;
        if self.undo.len() == undo_len {
            return;
        }
        let edits: Vec<_> = self
            .book
            .tables_on(sheet)
            .flat_map(|t| self.book.plan_new_cells(t, cells))
            .map(|(at, input)| (sheet, at, CellInput::Typed(input)))
            .collect();
        if edits.is_empty() {
            return;
        }
        let view = self.view();
        self.apply_entry(edits, None);
        // Kept as parts: the cells are emptied before the rows go.
        self.fold_steps(self.undo.len() - undo_len, view);
    }

    /// Has the tables know which of their columns `change`, just made,
    /// wrote from top to bottom (see [`Book::plan_written_columns`]), and
    /// undoing it know them as they were.
    pub(super) fn settle_columns(&mut self, change: &mut Change) {
        if change.edits.is_empty()
            || self.book.tables().is_empty()
            || !matches!(change.data, None | Some(DataStep::Tables(_)))
        {
            return;
        }
        let cells = change.edits.iter().map(|(sheet, at, _)| (*sheet, *at));
        let plan = self.book.plan_written_columns(cells);
        if !plan.is_empty() {
            let before = self.tables_undo_of(change.view.sheet);
            let before = DataStep::Tables(Box::new(before));
            change.data.get_or_insert(before);
            self.book.set_column_formulas(plan);
        }
    }

    /// [`GridState::settle_columns`] for a command that covered `cells`,
    /// some of which it left as they were, with the steps it took since the
    /// undo stack was `undo_len` long.
    pub(super) fn settle_columns_over(&mut self, cells: CellRange, undo_len: usize) {
        let sheet = self.sheet;
        let covered: Vec<CellRange> = self
            .book
            .tables_on(sheet)
            .filter_map(|t| t.data_range()?.intersection(&cells))
            .collect();
        let cells = covered.iter().flat_map(|r| {
            (r.start.row..=r.end.row).flat_map(|row| {
                (r.start.col..=r.end.col).map(move |col| (sheet, CellRef::new(row, col)))
            })
        });
        let plan = self.book.plan_written_columns(cells);
        self.set_columns_in_last_step(plan, undo_len);
    }

    /// Gives the tables' columns the formulas `plan` has for them, as part
    /// of the last step, if there is one since the undo stack was
    /// `undo_len` long.
    pub(super) fn set_columns_in_last_step(
        &mut self,
        plan: Vec<(usize, usize, Option<String>)>,
        undo_len: usize,
    ) {
        if plan.is_empty() || self.undo.len() <= undo_len {
            return;
        }
        let before = DataStep::Tables(Box::new(self.tables_undo()));
        if let Some(change) = self.undo.last_mut()
            && matches!(change.data, None | Some(DataStep::Tables(_)))
        {
            change.data.get_or_insert(before);
            self.book.set_column_formulas(plan);
        }
    }

    /// Takes the steps that follow an entry or a paste in `cells`: the
    /// table grown as `growth` has it, then its columns filled. Says
    /// whether there were any.
    fn tables_follow(
        &mut self,
        sheet: SheetId,
        cells: CellRange,
        growth: Option<(Table, Vec<(CellRef, String)>)>,
    ) -> bool {
        // A formula put under a column stays the one of its row, as in
        // Excel; only one beside the table makes a column.
        let under = growth.as_ref().is_some_and(|(t, _)| {
            let was = self.book.table_named(&t.name);
            was.is_some_and(|was| was.range.end.row < t.range.end.row)
        });
        let grown = growth.is_some();
        if let Some((table, inputs)) = growth {
            self.push_table_step(sheet, table, inputs);
        }
        let fill = self.autocorrect.fill_columns && !under;
        let fill = fill.then(|| self.book.plan_calculated_columns(sheet, cells));
        let Some((table, inputs)) = fill.flatten() else {
            return grown;
        };
        self.push_table_step(sheet, table, inputs);
        true
    }

    /// Puts `table` in place and writes `inputs`, as an undo step.
    fn push_table_step(&mut self, sheet: SheetId, table: Table, inputs: Vec<(CellRef, String)>) {
        let before = self.tables_undo();
        let name = table.name.clone();
        if self.book.replace_table(&name, table).is_err() {
            return;
        }
        // Nobody typed the apostrophe of a heading made text.
        let edits: Vec<_> = inputs
            .into_iter()
            .map(|(c, i)| (sheet, c, CellInput::made(i)))
            .collect();
        let cells: Vec<_> = edits.iter().map(|(sheet, at, _)| (*sheet, *at)).collect();
        let had = self.formats_had(cells.iter().copied());
        let edits = self.book.apply_inputs(&edits);
        let weak = self.book.imply_formats(&cells);
        let formats = self.settle_formats(had, &weak);
        self.revision += 1;
        self.push_change(Change {
            edits,
            formats: formats.map(FormatStep::Layers),
            data: Some(DataStep::Tables(Box::new(before))),
            ..Change::at(self.view())
        });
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

    /// A total that names its cells by their place, as those read from an
    /// .xls do, takes in a row added at the end, as in Excel.
    #[test]
    fn totals_by_place_take_in_a_row_added_at_the_end() {
        let mut s = list();
        s.insert_table(range("B2", "C5"), true).unwrap();
        s.toggle_table_option(TableOption::TotalRow).unwrap();
        for (typed, wanted) in [
            ("=SUBTOTAL(109,C3:C5)", "=SUBTOTAL(109,C3:C6)"),
            (
                "=SUM($C$3:$C$5)+COUNTA(B2:C5)",
                "=SUM($C$3:$C$6)+COUNTA(B2:C6)",
            ),
            ("=SUM(Sheet1!C3:C5)", "=SUM(Sheet1!C3:C6)"),
            // Some of the rows, more than the table, or one cell.
            ("=SUM(C4:C5)+SUM(B3:D5)+C5", "=SUM(C4:C5)+SUM(B3:D5)+C5"),
        ] {
            s.set_cell(at("C6"), typed).unwrap();
            s.select(at("C5"), false);
            assert!(s.tab_into_new_row());
            assert_eq!(s.input(at("C7")).as_deref(), Some(wanted));
            s.undo();
            assert_eq!(s.input(at("C6")).as_deref(), Some(typed), "one step");
        }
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

    /// A heading given a number to tell it from another is text; the
    /// apostrophe that keeps it so is not shown, as nobody typed it.
    #[test]
    fn a_heading_made_text_shows_no_apostrophe() {
        let mut s = table_with(&[]);
        enter(&mut s, "C2", "2024");
        enter(&mut s, "D2", "2024");
        assert_eq!(table_range(&s, "Table1"), range("B2", "D5"));
        let value = s.value(at("D2")).cloned();
        assert_eq!(value, Some(zcel_core::CellValue::Text("20242".into())));
        assert_eq!(s.input(at("D2")).as_deref(), Some("20242"));
        s.undo();
        let value = s.value(at("D2")).cloned();
        assert_eq!(value, Some(zcel_core::CellValue::Number(2024.)));
    }

    /// Each as Excel 365 did it (`tools/oracle/windows/table-headings.ps1`):
    /// the entry, what the heading then holds as text, and what the step
    /// back leaves where the entry added the column.
    #[test]
    fn a_number_typed_as_a_heading_becomes_text_as_it_shows() {
        use zcel_core::CellValue;
        for (typed, shown) in [
            ("2024", "2024"),
            ("1/2/2026", "1/2/2026"),
            ("12%", "12%"),
            ("$5", "$5 "),
            ("1.50", "1.5"),
            ("1e3", "1.00E+03"),
            ("TRUE", "TRUE"),
            ("=1+1", "0"),
            ("9:30", "9:30"),
            ("#N/A", "#N/A"),
            ("1 1/2", "1 1/2"),
            ("0012", "12"),
        ] {
            // Beside the table: the column is a step of its own.
            let mut s = table_with(&[]);
            enter(&mut s, "D2", typed);
            let text = CellValue::Text(shown.into());
            assert_eq!(s.value(at("D2")), Some(&text), "{typed}");
            let table = s.book.table_named("Table1").unwrap();
            assert_eq!(table.range, range("B2", "D5"), "{typed}");
            assert_eq!(table.columns[2].name, shown, "{typed}");
            s.undo();
            assert_ne!(s.value(at("D2")), Some(&text), "{typed}");
            assert_eq!(table_range(&s, "Table1"), range("B2", "C5"), "{typed}");
            s.redo();
            assert_eq!(s.value(at("D2")), Some(&text), "{typed}");
            s.undo();
            s.undo();
            assert_eq!(s.value(at("D2")), None, "{typed}");
            // Over a heading: one step.
            let mut s = table_with(&[]);
            let was = s.value(at("C2")).cloned();
            enter(&mut s, "C2", typed);
            assert_eq!(s.value(at("C2")), Some(&text), "{typed}");
            let table = s.book.table_named("Table1").unwrap();
            assert_eq!(table.columns[1].name, shown, "{typed}");
            s.undo();
            assert_eq!(s.value(at("C2")).cloned(), was, "{typed}");
            s.redo();
            assert_eq!(s.value(at("C2")), Some(&text), "{typed}");
        }
        // In the cell's own format, and in a data row a number stays one.
        let mut s = table_with(&[]);
        s.select(at("D2"), false);
        s.set_number_format(zcel_core::NumberFormat::new("0.00"));
        enter(&mut s, "D2", "2024");
        assert_eq!(s.value(at("D2")), Some(&CellValue::Text("2024.00".into())));
        enter(&mut s, "E3", "2024");
        assert_eq!(s.value(at("E3")), Some(&CellValue::Number(2024.)));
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
        assert_eq!(s.display(at("D2")).as_deref(), Some("Column1"));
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
        assert_eq!(s.input(at("D3")).as_deref(), Some("x"));
        // The formula, then the column that joined; its value stays.
        s.undo();
        s.undo();
        assert_eq!(
            s.book.table_named("Table1").unwrap().range,
            range("B2", "C6")
        );
        assert_eq!(s.input(at("D2")), None);
        assert_eq!(s.input(at("D3")).as_deref(), Some("x"));
        s.undo();
        s.undo();
        assert_eq!(
            s.book.table_named("Table1").unwrap().range,
            range("B2", "C5")
        );
        assert_eq!(s.input(at("B6")).as_deref(), Some("owl"));
        s.undo();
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
        assert_eq!(s.input(at("E2")).as_deref(), Some("=SUM(Sheet1!$C$3:$C$5)"));
        assert_eq!(s.style_at(at("B2")).fill, header.fill);
        assert!(s.style_at(at("B2")).bold);
        s.undo();
        assert!(s.active_table().is_some());
        assert_eq!(s.input(at("E2")).as_deref(), Some("=SUM(Table1[Score])"));
        assert_eq!(
            s.book.style_at(s.sheet(), at("B2")).fill,
            None,
            "formats put back"
        );
    }

    /// Excel 16: a pivot table made of a table is made of it still, and
    /// what zcel keeps as text only follows too; a new heading as well.
    #[test]
    fn what_reads_a_table_outside_plain_cells_follows_its_name() {
        let mut s = list();
        s.insert_table(range("B2", "C5"), true).unwrap();
        let sheet = s.sheet();
        let kept = zcel_core::KeptFormula {
            formula: "SUM(Table1[Score])+Odd(".to_owned(),
            value: zcel_core::CellValue::Number(24.),
            array: None,
            dynamic: false,
        };
        s.book
            .apply_inputs(&[(sheet, at("F1"), CellInput::Kept(kept))]);
        let mut pivot = zcel_core::PivotTable::new("Counts", sheet, at("K9"));
        pivot.source.name = Some("Table1".to_owned());
        s.book.set_pivot_tables(vec![pivot]);
        let source = |s: &GridState| s.book.pivot_tables()[0].source.name.clone().unwrap();
        s.select(at("B3"), false);
        s.rename_table("Scores").unwrap();
        assert_eq!(
            s.input(at("F1")).as_deref(),
            Some("=SUM(Scores[Score])+Odd(")
        );
        assert_eq!(s.display(at("F1")).as_deref(), Some("24"));
        assert_eq!(source(&s), "Scores");
        s.undo();
        assert_eq!(
            s.input(at("F1")).as_deref(),
            Some("=SUM(Table1[Score])+Odd(")
        );
        assert_eq!(source(&s), "Table1");
        assert!(s.book.table_named("Table1").is_some());
        s.redo();
        assert_eq!(source(&s), "Scores");
        assert_eq!(
            s.input(at("F1")).as_deref(),
            Some("=SUM(Scores[Score])+Odd(")
        );
        s.select(at("C2"), false);
        s.type_text("Points");
        assert!(s.commit());
        assert_eq!(
            s.input(at("F1")).as_deref(),
            Some("=SUM(Scores[Points])+Odd(")
        );
        s.undo();
        assert_eq!(
            s.input(at("F1")).as_deref(),
            Some("=SUM(Scores[Score])+Odd(")
        );
    }

    #[test]
    fn renaming_and_resizing_a_table() {
        let mut s = list();
        s.insert_table(range("B2", "C5"), true).unwrap();
        s.set_cell(at("E2"), "=ROWS(Table1[Score])").unwrap();
        s.select(at("B3"), false);
        s.rename_table("Scores").unwrap();
        assert_eq!(s.input(at("E2")).as_deref(), Some("=ROWS(Scores[Score])"));
        assert!(s.rename_table("Bad Name").is_err());
        s.resize_table(range("B2", "C4")).unwrap();
        assert_eq!(s.display(at("E2")).as_deref(), Some("2"));
        s.undo();
        assert_eq!(s.display(at("E2")).as_deref(), Some("3"));
        s.undo();
        assert_eq!(s.input(at("E2")).as_deref(), Some("=ROWS(Table1[Score])"));
    }

    /// A formula entered with Ctrl+Shift+Enter that reads a table stays so
    /// when the table takes another name or becomes a range, and at undo.
    #[test]
    fn array_formulas_reading_a_table_stay_entered_over_their_cells() {
        for rename in [true, false] {
            let mut s = list();
            s.insert_table(range("B2", "C5"), true).unwrap();
            let sheet = s.sheet();
            let block = range("E2", "E4");
            let edits = [(
                sheet,
                at("E2"),
                CellInput::Array {
                    formula: "=Table1[Score]*2".to_owned(),
                    rows: 3,
                    cols: 1,
                },
            )];
            s.book.apply_inputs(&edits);
            assert_eq!(s.book.fixed_array(sheet, at("E3")), Some(block));
            s.select(at("B3"), false);
            if rename {
                s.rename_table("Scores").unwrap();
                assert_eq!(s.input(at("E2")).as_deref(), Some("=Scores[Score]*2"));
            } else {
                s.convert_table_to_range().unwrap();
                let input = s.input(at("E2")).unwrap().into_owned();
                assert!(!input.contains("Table1"), "{input}");
            }
            assert_eq!(s.book.fixed_array(sheet, at("E3")), Some(block), "{rename}");
            assert_eq!(s.display(at("E3")).as_deref(), Some("18"));
            s.undo();
            assert_eq!(s.book.fixed_array(sheet, at("E3")), Some(block), "{rename}");
            assert_eq!(s.input(at("E2")).as_deref(), Some("=Table1[Score]*2"));
            s.redo();
            assert_eq!(s.book.fixed_array(sheet, at("E3")), Some(block), "{rename}");
        }
    }

    /// Names and scores in B2:C5 with `extra` cells written first, made a
    /// table before anything else can grow it.
    fn table_with(extra: &[(&str, &str)]) -> GridState {
        let mut s = list();
        for (cell, input) in extra {
            s.set_cell(at(cell), input).unwrap();
        }
        s.insert_table(range("B2", "C5"), true).unwrap();
        s.select(at("B3"), false);
        s
    }

    fn enter(s: &mut GridState, cell: &str, text: &str) {
        s.select(at(cell), false);
        s.type_text(text);
        s.confirm(true);
    }

    fn cells(s: &GridState, col: &str) -> [String; 3] {
        [3, 4, 5].map(|row| {
            let input = s.input(at(&format!("{col}{row}")));
            input.unwrap_or_default().into_owned()
        })
    }

    /// The steps Excel 365 took back one by one (its Undo button, by
    /// tools/oracle/windows/calculated-columns.ps1): the fill, the growth
    /// of the table, the entry.
    #[test]
    fn undo_takes_back_the_fill_then_the_growth_then_the_entry() {
        let mut s = table_with(&[]);
        let steps = s.undo_len();
        enter(&mut s, "D4", "=C4*2");
        assert_eq!(cells(&s, "D"), ["=C3*2", "=C4*2", "=C5*2"]);
        assert_eq!(s.undo_len(), steps + 3);
        s.undo();
        assert_eq!(cells(&s, "D"), ["", "=C4*2", ""]);
        assert_eq!(table_range(&s, "Table1"), range("B2", "D5"));
        s.undo();
        assert_eq!(cells(&s, "D"), ["", "=C4*2", ""]);
        assert_eq!(table_range(&s, "Table1"), range("B2", "C5"));
        assert_eq!(s.input(at("D2")), None);
        s.undo();
        assert_eq!(cells(&s, "D"), ["", "", ""]);
        for _ in 0..3 {
            s.redo();
        }
        assert_eq!(cells(&s, "D"), ["=C3*2", "=C4*2", "=C5*2"]);
        assert_eq!(table_range(&s, "Table1"), range("B2", "D5"));

        // A changed formula fills the column again.
        enter(&mut s, "D5", "=C5*3");
        assert_eq!(cells(&s, "D"), ["=C3*3", "=C4*3", "=C5*3"]);
        s.undo();
        assert_eq!(cells(&s, "D"), ["=C3*2", "=C4*2", "=C5*3"]);
        // After the fill is taken back the cell is an exception: another
        // changed fills nothing, a row added gets the column's formula.
        enter(&mut s, "D3", "=C3*4");
        assert_eq!(cells(&s, "D"), ["=C3*4", "=C4*2", "=C5*3"]);
        enter(&mut s, "B6", "owl");
        assert_eq!(s.input(at("D6")).as_deref(), Some("=C6*2"));
        // Beside another cell of the new column nothing is filled.
        let mut s = table_with(&[]);
        s.set_cell(at("D5"), "x").unwrap();
        enter(&mut s, "D3", "=C3*2");
        assert_eq!(cells(&s, "D"), ["=C3*2", "", "x"]);
        // A formula of its own under the table stays in its row.
        let mut s = table_with(&[]);
        enter(&mut s, "D3", "=C3*2");
        enter(&mut s, "D6", "=C6*9");
        assert_eq!(cells(&s, "D"), ["=C3*2", "=C4*2", "=C5*2"]);
        assert_eq!(s.input(at("D6")).as_deref(), Some("=C6*9"));
    }

    #[test]
    fn a_pasted_formula_fills_its_column_and_ctrl_enter_over_several_does_not() {
        let mut s = table_with(&[("F3", "=E3*5")]);
        enter(&mut s, "D3", "=C3*2");
        s.select(at("F3"), false);
        s.copy(false);
        s.select(at("D4"), false);
        s.paste(None);
        assert_eq!(cells(&s, "D"), ["=C3*5", "=C4*5", "=C5*5"]);
        s.undo();
        assert_eq!(cells(&s, "D"), ["=C3*2", "=C4*5", "=C5*2"]);
        s.undo();
        assert_eq!(cells(&s, "D"), ["=C3*2", "=C4*2", "=C5*2"]);
        // Ctrl+Enter: over one cell as Enter, over two they alone change.
        s.select(at("D3"), false);
        s.type_text("=C3*3");
        s.confirm_all();
        assert_eq!(cells(&s, "D"), ["=C3*3", "=C4*3", "=C5*3"]);
        s.select(at("D3"), false);
        s.select(at("D4"), true);
        s.type_text("=C3*7");
        s.confirm_all();
        assert_eq!(cells(&s, "D"), ["=C3*7", "=C4*7", "=C5*3"]);
    }

    #[test]
    fn hidden_rows_are_filled_and_with_the_options_off_none_are() {
        let mut s = table_with(&[]);
        enter(&mut s, "D3", "=C3*2");
        s.select(at("D4"), false);
        s.hide_lines(zcel_core::Axis::Rows).unwrap();
        enter(&mut s, "D3", "=C3*4");
        assert_eq!(cells(&s, "D"), ["=C3*4", "=C4*4", "=C5*4"]);
        s.autocorrect.fill_columns = false;
        enter(&mut s, "D3", "=C3*6");
        assert_eq!(cells(&s, "D"), ["=C3*6", "=C4*4", "=C5*4"]);
        s.autocorrect.grow_tables = false;
        enter(&mut s, "E3", "x");
        assert_eq!(table_range(&s, "Table1"), range("B2", "D5"));
    }

    fn kept(s: &GridState, index: usize) -> Option<String> {
        let t = s.book.table_named("Table1").unwrap();
        t.columns[index].calculated_formula.clone()
    }

    /// Excel leaves alone a column of one formula that the file does not
    /// call calculated: the other cells are the user's.
    #[test]
    fn a_column_not_known_as_calculated_is_not_written_over() {
        let mut s = table_with(&[]);
        for (cell, input) in [
            ("D3", "x"),
            ("D3", "=C3*2"),
            ("D4", "=C4*2"),
            ("D5", "=C5*2"),
        ] {
            s.set_cell(at(cell), input).unwrap();
        }
        s.select(at("B2"), false);
        s.select(at("D5"), true);
        s.book.set_column_formulas(vec![(0, 0, None)]);
        s.resize_table_to("Table1", range("B2", "D5")).unwrap();
        s.book.set_column_formulas(vec![(0, 2, None)]);
        let steps = s.undo_len();
        enter(&mut s, "D4", "=C4*3");
        assert_eq!(cells(&s, "D"), ["=C3*2", "=C4*3", "=C5*2"]);
        assert_eq!(s.undo_len(), steps + 1);
    }

    /// Ctrl+Enter or a fill over the whole column makes its formula the
    /// column's, writing values over all of it ends it, and Undo and Redo
    /// take the table's word for it along.
    #[test]
    fn a_column_written_whole_is_calculated_by_what_it_holds() {
        let mut s = table_with(&[]);
        enter(&mut s, "D3", "=C3*2");
        assert_eq!(kept(&s, 2).as_deref(), Some("C3*2"));
        let over = |s: &mut GridState, text: &str| {
            s.select(at("D3"), false);
            s.select(at("D5"), true);
            s.type_text(text);
            s.confirm_all();
        };
        over(&mut s, "=C3*5");
        assert_eq!(kept(&s, 2).as_deref(), Some("C3*5"));
        s.undo();
        assert_eq!(kept(&s, 2).as_deref(), Some("C3*2"));
        s.redo();
        assert_eq!(kept(&s, 2).as_deref(), Some("C3*5"));
        over(&mut s, "7");
        assert_eq!(kept(&s, 2), None);
        s.undo();
        assert_eq!(cells(&s, "D"), ["=C3*5", "=C4*5", "=C5*5"]);
        assert_eq!(kept(&s, 2).as_deref(), Some("C3*5"));
        s.redo();
        assert_eq!(kept(&s, 2), None);
        s.undo();
        // Deleted, then a formula in one cell.
        s.select(at("D3"), false);
        s.select(at("D5"), true);
        s.clear_contents();
        assert_eq!(kept(&s, 2), None);
        enter(&mut s, "D4", "=C4*3");
        assert_eq!(cells(&s, "D"), ["=C3*3", "=C4*3", "=C5*3"]);
        // Filled down from its first cell.
        s.set_cell(at("D3"), "=C3*9").unwrap();
        s.select(at("D3"), false);
        s.select(at("D5"), true);
        s.fill_down();
        assert_eq!(kept(&s, 2).as_deref(), Some("C3*9"));
    }

    /// Rows and cells put in, and the table made longer, get the column's
    /// formula, an odd cell or not, as in Excel, in the one step.
    #[test]
    fn rows_put_into_a_table_get_the_columns_formula() {
        let odd = || {
            let mut s = table_with(&[]);
            enter(&mut s, "D3", "=C3*2");
            enter(&mut s, "D4", "7");
            s
        };
        let column = |s: &GridState| {
            (3..=7)
                .map(|row| {
                    let input = s.input(at(&format!("D{row}")));
                    input.unwrap_or_default().into_owned()
                })
                .collect::<Vec<_>>()
        };
        let before = ["=C3*2", "7", "=C5*2", "", ""];
        for (from, to, whole, after) in [
            ("A4", "A5", true, ["=C3*2", "=C4*2", "=C5*2", "7", "=C7*2"]),
            ("A3", "A3", true, ["=C3*2", "=C4*2", "7", "=C6*2", ""]),
            ("B4", "D4", false, ["=C3*2", "=C4*2", "7", "=C6*2", ""]),
        ] {
            let mut s = odd();
            let steps = s.undo_len();
            s.select(at(from), false);
            s.select(at(to), true);
            if whole {
                s.insert_lines(zcel_core::Axis::Rows).unwrap();
            } else {
                s.shift_cells(true, zcel_core::Axis::Rows).unwrap();
            }
            assert_eq!(column(&s), after, "{from}:{to}");
            assert_eq!(s.undo_len(), steps + 1, "{from}:{to}");
            s.undo();
            assert_eq!(column(&s), before, "{from}:{to}");
            assert_eq!(s.input(at("C5")).as_deref(), Some("8"), "{from}:{to}");
            s.redo();
            assert_eq!(column(&s), after, "{from}:{to}");
        }
        // Longer, over a cell that is taken; and with a totals row.
        let mut s = odd();
        s.set_cell(at("D7"), "9").unwrap();
        s.resize_table_to("Table1", range("B2", "D7")).unwrap();
        assert_eq!(column(&s), ["=C3*2", "7", "=C5*2", "=C6*2", "9"]);
        s.undo();
        assert_eq!(column(&s), ["=C3*2", "7", "=C5*2", "", "9"]);
        let mut s = odd();
        s.select(at("B3"), false);
        s.toggle_table_option(TableOption::TotalRow).unwrap();
        s.resize_table_to("Table1", range("B2", "D8")).unwrap();
        assert_eq!(column(&s), ["=C3*2", "7", "=C5*2", "=C6*2", "=C7*2"]);
        s.undo();
        assert_eq!(column(&s)[..3], before[..3]);
        assert_eq!(table_range(&s, "Table1"), range("B2", "D6"));
    }

    /// A cell the column's formula reads, cut and pasted elsewhere: the
    /// column stays whole, and follows the next change.
    #[test]
    fn a_columns_formula_follows_the_cells_cut() {
        let mut s = table_with(&[("G1", "10")]);
        enter(&mut s, "D3", "=C3*$G$1");
        s.select(at("G1"), false);
        s.copy(true);
        s.select(at("H9"), false);
        s.paste(None);
        assert_eq!(s.input(at("D4")).as_deref(), Some("=C4*$H$9"));
        assert_eq!(kept(&s, 2).as_deref(), Some("C3*$H$9"));
        s.undo();
        assert_eq!(kept(&s, 2).as_deref(), Some("C3*$G$1"));
        s.redo();
        assert_eq!(kept(&s, 2).as_deref(), Some("C3*$H$9"));
        enter(&mut s, "D4", "=C4+$H$9");
        assert_eq!(cells(&s, "D"), ["=C3+$H$9", "=C4+$H$9", "=C5+$H$9"]);
        // One row's cell alone cut is that row's change.
        let mut s = table_with(&[("G3", "1"), ("G4", "2"), ("G5", "3")]);
        enter(&mut s, "D3", "=C3*G3");
        s.select(at("G4"), false);
        s.copy(true);
        s.select(at("H9"), false);
        s.paste(None);
        assert_eq!(cells(&s, "D"), ["=C3*G3", "=C4*H9", "=C5*G5"]);
        assert_eq!(kept(&s, 2).as_deref(), Some("C3*G3"));
    }

    /// A step taken back in another window of the book takes the table's
    /// formula back with it.
    #[test]
    fn a_fill_is_undone_from_another_window() {
        let mut one = table_with(&[]);
        enter(&mut one, "D3", "=C3*2");
        enter(&mut one, "D4", "=C4*3");
        assert_eq!(cells(&one, "D"), ["=C3*3", "=C4*3", "=C5*3"]);
        let mut two = one.new_view();
        two.undo();
        assert_eq!(cells(&two, "D"), ["=C3*2", "=C4*3", "=C5*2"]);
        assert_eq!(kept(&two, 2).as_deref(), Some("C3*2"));
        one.adopt(two.document());
        assert_eq!(kept(&one, 2).as_deref(), Some("C3*2"));
        one.redo();
        assert_eq!(cells(&one, "D"), ["=C3*3", "=C4*3", "=C5*3"]);
        assert_eq!(kept(&one, 2).as_deref(), Some("C3*3"));
    }

    /// A copied sheet's table is its own, and goes and comes with it.
    #[test]
    fn a_copied_sheet_brings_its_table() {
        let mut s = table_with(&[]);
        enter(&mut s, "D3", "=[@Score]*2");
        let from = s.sheet();
        s.duplicate_sheet().unwrap();
        assert_ne!(s.sheet(), from);
        assert_eq!(s.book.tables().len(), 2);
        enter(&mut s, "D4", "=[@Score]*3");
        assert_eq!(cells(&s, "D"), ["=[@Score]*3"; 3]);
        assert_eq!(s.book.input(from, at("D3")).as_deref(), Some("=[@Score]*2"));
        for _ in 0..3 {
            s.undo();
        }
        assert_eq!(s.book.tables().len(), 1);
        for _ in 0..3 {
            s.redo();
        }
        assert_eq!(s.book.tables().len(), 2);
        assert_eq!(cells(&s, "D"), ["=[@Score]*3"; 3]);
    }

    /// Excel says a file with both is damaged.
    #[test]
    fn a_tables_name_is_no_name_to_define() {
        let mut s = table_with(&[]);
        let steps = s.undo_len();
        let refused = s.define_name("table1", None, "=Sheet1!$A$1");
        assert_eq!(
            refused.unwrap_err(),
            "\"Table1\" is already the name of a table"
        );
        assert_eq!(s.undo_len(), steps);
        assert!(s.book.names().is_empty());
        s.define_name("Other", None, "=Table1").unwrap();
    }

    #[test]
    fn renaming_and_converting_follow_a_tables_name_alone() {
        let mut s = table_with(&[]);
        s.define_name("Whole", None, "=Table1").unwrap();
        enter(&mut s, "F3", "=ROWS(Table1)*ROWS(Whole)");
        assert_eq!(s.display(at("F3")).as_deref(), Some("9"));
        let steps = s.undo_len();
        s.select(at("B3"), false);
        s.rename_table("Scores").unwrap();
        assert_eq!(s.undo_len(), steps + 1);
        assert_eq!(
            s.input(at("F3")).as_deref(),
            Some("=ROWS(Scores)*ROWS(Whole)")
        );
        assert_eq!(s.display(at("F3")).as_deref(), Some("9"));
        s.undo();
        assert_eq!(s.display(at("F3")).as_deref(), Some("9"));
        s.convert_table_to_range().unwrap();
        assert_eq!(s.display(at("F3")).as_deref(), Some("9"));
    }

    fn table_range(s: &GridState, name: &str) -> CellRange {
        s.book.table_named(name).unwrap().range
    }

    /// What Excel 365 for Windows did when a table over B2:C5 showed its
    /// totals row (`ListObject.ShowTotals`): the cells under it in its
    /// columns moved down a row, even with the row under it empty, and the
    /// formulas, names, conditional formats and validation reading them
    /// followed; cells beside them stayed.
    #[test]
    fn showing_the_totals_row_moves_the_cells_under_it_down_as_in_excel() {
        let mut s = table_with(&[
            ("B6", "x6"),
            ("C7", "y7"),
            ("D6", "d6"),
            ("A6", "a6"),
            ("F1", "=B6&C7"),
            ("F2", "=SUM(B6:C8)"),
            ("F3", "=SUM(C3:C10)"),
            ("F4", "=D6"),
            ("F5", "=SUM(B6:D6)"),
        ]);
        let sheet = s.sheet();
        s.define_name("Below", None, "Sheet1!$B$6").unwrap();
        s.book
            .add_conditional_rule(
                sheet,
                zcel_core::ConditionalRule::new(
                    vec![range("B6", "C6")],
                    zcel_core::Rule::Expression("B6<>\"\"".into()),
                    StylePatch::default(),
                ),
            )
            .unwrap();
        s.book
            .set_validation(
                sheet,
                &[range("B6", "B6")],
                at("B6"),
                zcel_core::DataValidation::list(&["x6"]),
            )
            .unwrap();
        let undo_len = s.undo_len();
        s.toggle_table_option(TableOption::TotalRow).unwrap();
        assert_eq!(s.undo_len(), undo_len + 1, "one step");
        assert_eq!(table_range(&s, "Table1"), range("B2", "C6"));
        assert_eq!(s.display(at("B6")).as_deref(), Some("Total"));
        assert_eq!(s.input(at("C6")).as_deref(), Some("=SUBTOTAL(109,[Score])"));
        for (cell, input) in [
            ("B7", "x6"),
            ("C8", "y7"),
            ("D6", "d6"),
            ("A6", "a6"),
            ("F1", "=B7&C8"),
            ("F2", "=SUM(B7:C9)"),
            ("F3", "=SUM(C3:C11)"),
            ("F4", "=D6"),
            ("F5", "=SUM(B6:D6)"),
        ] {
            assert_eq!(s.input(at(cell)).as_deref(), Some(input), "{cell}");
        }
        assert_eq!(s.display(at("F1")).as_deref(), Some("x6y7"));
        assert_eq!(s.book.name_formula("Below", None), Some("Sheet1!$B$7"));
        let rules = s.book.conditional_rules(sheet);
        assert_eq!(rules[0].ranges, [range("B7", "C7")]);
        assert_eq!(
            rules[0].rule,
            zcel_core::Rule::Expression("B7<>\"\"".into())
        );
        assert!(s.book.validation_at(sheet, at("B7")).is_some());
        assert!(s.book.validation_at(sheet, at("B6")).is_none());
        s.undo();
        assert_eq!(table_range(&s, "Table1"), range("B2", "C5"));
        for (cell, input) in [("B6", "x6"), ("C7", "y7"), ("F1", "=B6&C7")] {
            assert_eq!(s.input(at(cell)).as_deref(), Some(input), "{cell}");
        }
        assert_eq!(s.input(at("B7")), None);
        assert_eq!(s.book.name_formula("Below", None), Some("Sheet1!$B$6"));
        assert_eq!(
            s.book.conditional_rules(sheet)[0].ranges,
            [range("B6", "C6")]
        );
        assert!(s.book.validation_at(sheet, at("B6")).is_some());
        s.redo();
        assert_eq!(s.input(at("B7")).as_deref(), Some("x6"));
        assert_eq!(table_range(&s, "Table1"), range("B2", "C6"));
    }

    /// Excel moves a table or merged cells in the table's columns down with
    /// the rest; one across their edges keeps the cells from moving, and
    /// Excel then takes an empty row under the table as it is, or refuses.
    #[test]
    fn tables_and_merges_below_move_or_keep_the_cells_from_moving() {
        let mut s = table_with(&[("B6", "H"), ("B7", "1")]);
        s.insert_table(range("B6", "B7"), true).unwrap();
        s.select(at("B3"), false);
        s.toggle_table_option(TableOption::TotalRow).unwrap();
        assert_eq!(table_range(&s, "Table1"), range("B2", "C6"));
        assert_eq!(table_range(&s, "Table2"), range("B7", "B8"));
        assert_eq!(s.display(at("B7")).as_deref(), Some("H"));
        assert_eq!(s.book.table_named("Table2").unwrap().columns[0].name, "H");

        // A merged cell across the columns' edge: the empty row is taken.
        let mut s = table_with(&[]);
        let sheet = s.sheet();
        s.book.merge(sheet, range("C8", "D8")).unwrap();
        s.toggle_table_option(TableOption::TotalRow).unwrap();
        assert_eq!(table_range(&s, "Table1"), range("B2", "C6"));
        assert_eq!(s.book.merge_at(sheet, at("C8")), Some(range("C8", "D8")));
        // With that row taken too, it is refused and nothing changes.
        let mut s = table_with(&[("B6", "x")]);
        let sheet = s.sheet();
        s.book.merge(sheet, range("C8", "D8")).unwrap();
        assert!(s.toggle_table_option(TableOption::TotalRow).is_err());
        assert_eq!(table_range(&s, "Table1"), range("B2", "C5"));
        assert_eq!(s.input(at("B6")).as_deref(), Some("x"));
        // A merge within the columns moves down with the cells.
        let mut s = table_with(&[("B6", "x")]);
        let sheet = s.sheet();
        s.book.merge(sheet, range("B7", "C7")).unwrap();
        s.toggle_table_option(TableOption::TotalRow).unwrap();
        assert_eq!(s.book.merge_at(sheet, at("B8")), Some(range("B8", "C8")));
        assert_eq!(s.input(at("B7")).as_deref(), Some("x"));
    }

    /// Excel's `ShowHeaders` on a table whose row above is taken: the
    /// table and the cells under it move down a row for the header.
    #[test]
    fn showing_the_header_row_moves_the_table_down_when_the_row_above_is_taken() {
        let mut s = table_with(&[("B6", "x6"), ("F1", "=C3"), ("F2", "=B6")]);
        s.toggle_table_option(TableOption::HeaderRow).unwrap();
        assert_eq!(table_range(&s, "Table1"), range("B3", "C5"));
        s.set_cell(at("B2"), "p").unwrap();
        s.set_cell(at("A2"), "q").unwrap();
        let undo_len = s.undo_len();
        s.toggle_table_option(TableOption::HeaderRow).unwrap();
        assert_eq!(s.undo_len(), undo_len + 1);
        assert_eq!(table_range(&s, "Table1"), range("B3", "C6"));
        for (cell, input) in [
            ("B2", "p"),
            ("A2", "q"),
            ("B3", "Name"),
            ("C3", "Score"),
            ("B4", "cat"),
            ("C6", "8"),
            ("B7", "x6"),
            ("F1", "=C4"),
            ("F2", "=B7"),
        ] {
            assert_eq!(s.input(at(cell)).as_deref(), Some(input), "{cell}");
        }
        s.undo();
        assert_eq!(table_range(&s, "Table1"), range("B3", "C5"));
        assert_eq!(s.input(at("B3")).as_deref(), Some("cat"));
        assert_eq!(s.input(at("F1")).as_deref(), Some("=C3"));
        // With the row above free, the header takes it.
        s.set_cell(at("B2"), "").unwrap();
        s.toggle_table_option(TableOption::HeaderRow).unwrap();
        assert_eq!(table_range(&s, "Table1"), range("B2", "C5"));
        assert_eq!(s.input(at("B6")).as_deref(), Some("x6"));
    }

    /// Excel's tables grow over a paste under them (Excel 365 for Windows,
    /// `Worksheet.Paste` with AutoExpansion on): within the table's
    /// columns and reaching past its last row, with calculated columns
    /// filled; not across a gap, wider than the table, under a totals row
    /// or over another table.
    #[test]
    fn pasting_under_a_table_grows_it() {
        let paste = |extra: &[(&str, &str)], from: (&str, &str), to: &str| {
            let mut s = table_with(
                &[
                    &[("E10", "owl"), ("F10", "4"), ("G10", "g"), ("E11", "elk")][..],
                    extra,
                ]
                .concat(),
            );
            s.select(at(from.0), false);
            s.select(at(from.1), true);
            s.copy(false);
            s.select(at(to), false);
            s.paste(None);
            s
        };
        let s = paste(&[], ("E10", "F11"), "B6");
        assert_eq!(table_range(&s, "Table1"), range("B2", "C7"));
        let s = paste(&[], ("E10", "E10"), "C6");
        assert_eq!(table_range(&s, "Table1"), range("B2", "C6"));
        let s = paste(&[], ("E10", "F11"), "B5");
        assert_eq!(
            table_range(&s, "Table1"),
            range("B2", "C6"),
            "over the last row"
        );
        for (from, to) in [
            (("E10", "G10"), "B6"),
            (("E10", "F11"), "B7"),
            (("E10", "F11"), "A6"),
        ] {
            let s = paste(&[], from, to);
            assert_eq!(table_range(&s, "Table1"), range("B2", "C5"), "{to}");
        }
        // Beside it, a column joins.
        let s = paste(&[], ("E10", "E11"), "D3");
        assert_eq!(table_range(&s, "Table1"), range("B2", "D5"));
        assert_eq!(s.display(at("D2")).as_deref(), Some("Column1"));

        // A calculated column fills the new rows; undo takes back the
        // growth with them, then the paste.
        let mut s = list();
        for (cell, input) in [("E10", "owl"), ("F10", "4"), ("D2", "Dbl")] {
            s.set_cell(at(cell), input).unwrap();
        }
        s.insert_table(range("B2", "D5"), true).unwrap();
        s.select(at("D3"), false);
        s.type_text("=[@Score]*2");
        s.confirm(true);
        assert_eq!(s.input(at("D5")).as_deref(), Some("=[@Score]*2"));
        s.select(at("E10"), false);
        s.select(at("F10"), true);
        s.copy(false);
        s.select(at("B6"), false);
        s.paste(None);
        assert_eq!(table_range(&s, "Table1"), range("B2", "D6"));
        assert_eq!(s.input(at("D6")).as_deref(), Some("=[@Score]*2"));
        assert_eq!(s.display(at("D6")).as_deref(), Some("8"));
        s.undo();
        assert_eq!(table_range(&s, "Table1"), range("B2", "D5"));
        assert_eq!(s.display(at("B6")).as_deref(), Some("owl"));
        s.undo();
        assert_eq!(s.input(at("B6")), None);
        assert_eq!(s.input(at("D6")), None);

        // Not under a totals row.
        let mut s = table_with(&[("E10", "owl")]);
        s.toggle_table_option(TableOption::TotalRow).unwrap();
        s.select(at("E10"), false);
        s.copy(false);
        s.select(at("B7"), false);
        s.paste(None);
        assert_eq!(table_range(&s, "Table1"), range("B2", "C6"));
    }

    /// Tab from a table's last cell, as Excel 365 for Windows answered the
    /// key: a row is added (the cells under the table moving down, a totals
    /// row with them), calculated columns are filled, and the active cell
    /// goes to the new row's first cell. Typing then Tab is two steps.
    #[test]
    fn tab_from_the_last_cell_adds_a_row() {
        let mut s = table_with(&[("B6", "x6"), ("F1", "=B6"), ("D2", "Dbl"), ("E6", "e6")]);
        s.resize_table(range("B2", "D5")).unwrap();
        s.select(at("D3"), false);
        s.type_text("=[@Score]*2");
        s.confirm(true);
        s.select(at("D5"), false);
        let undo_len = s.undo_len();
        s.tab(true);
        assert_eq!(s.undo_len(), undo_len + 1);
        assert_eq!(table_range(&s, "Table1"), range("B2", "D6"));
        assert_eq!(s.active(), at("B6"));
        assert_eq!(s.input(at("B7")).as_deref(), Some("x6"));
        assert_eq!(s.input(at("F1")).as_deref(), Some("=B7"));
        assert_eq!(s.input(at("E6")).as_deref(), Some("e6"), "beside the table");
        assert_eq!(s.input(at("D6")).as_deref(), Some("=[@Score]*2"));
        assert_eq!(s.input(at("B6")), None);
        // Typing and Enter there goes back to where the Tabs began.
        s.type_text("owl");
        s.confirm(true);
        assert_eq!(s.active(), at("D7"));
        s.undo();
        s.undo();
        assert_eq!(table_range(&s, "Table1"), range("B2", "D5"));
        assert_eq!(s.input(at("B6")).as_deref(), Some("x6"));

        // Typing into the last cell and pressing Tab: the typing is a step
        // of its own.
        let mut s = table_with(&[]);
        s.select(at("C5"), false);
        s.type_text("9");
        let undo_len = s.undo_len();
        s.tab(true);
        assert_eq!(s.undo_len(), undo_len + 2);
        assert_eq!(table_range(&s, "Table1"), range("B2", "C6"));
        s.undo();
        assert_eq!(table_range(&s, "Table1"), range("B2", "C5"));
        assert_eq!(s.input(at("C5")).as_deref(), Some("9"));

        // With a totals row, the row goes above it; from the totals row's
        // last cell, Tab only moves on.
        let mut s = table_with(&[]);
        s.toggle_table_option(TableOption::TotalRow).unwrap();
        s.select(at("C5"), false);
        s.tab(true);
        assert_eq!(table_range(&s, "Table1"), range("B2", "C7"));
        assert_eq!(s.display(at("B7")).as_deref(), Some("Total"));
        assert_eq!(s.input(at("C7")).as_deref(), Some("=SUBTOTAL(109,[Score])"));
        assert_eq!(s.active(), at("B6"));
        s.select(at("C7"), false);
        s.tab(true);
        assert_eq!(s.active(), at("D7"));
        assert_eq!(table_range(&s, "Table1"), range("B2", "C7"));
        // Elsewhere in the table Tab moves right as ever.
        s.select(at("B3"), false);
        s.tab(true);
        assert_eq!(s.active(), at("C3"));
    }

    #[test]
    fn a_formula_typed_in_a_column_reads_each_rows_own_cells() {
        let mut s = table_with(&[("D2", "Dbl")]);
        s.resize_table(range("B2", "D5")).unwrap();
        s.select(at("D3"), false);
        s.type_text("=C3*2");
        s.confirm(true);
        assert_eq!(s.input(at("D4")).as_deref(), Some("=C4*2"));
        assert_eq!(s.input(at("D5")).as_deref(), Some("=C5*2"));
        s.select(at("D5"), false);
        s.tab(true);
        assert_eq!(s.input(at("D6")).as_deref(), Some("=C6*2"));
        // The new row, the fill, the entry.
        s.undo();
        s.undo();
        s.undo();
        assert_eq!(s.input(at("D3")), None);
        assert_eq!(s.input(at("D4")), None);
    }

    /// The resize handle: dragged to a cell, the table keeps its top-left
    /// corner, its header and a data row; with a totals row, the row goes
    /// to the new end, moving what is under it as Excel's Resize did.
    #[test]
    fn the_resize_handle_resizes_the_table_in_one_step() {
        let mut s = table_with(&[("B8", "x8")]);
        s.select(at("C4"), false);
        let [(id, corner)] = s.table_corners()[..] else {
            panic!("one table")
        };
        assert_eq!(corner, at("C5"));
        assert_eq!(s.table_resize_target(id, at("A1")), Some(range("B2", "B3")));
        let target = s.table_resize_target(id, at("D7")).unwrap();
        assert_eq!(target, range("B2", "D7"));
        s.drop_table_handle(id, target).unwrap();
        assert_eq!(table_range(&s, "Table1"), range("B2", "D7"));
        assert_eq!(s.display(at("D2")).as_deref(), Some("Column3"));
        s.undo();
        assert_eq!(table_range(&s, "Table1"), range("B2", "C5"));
        assert_eq!(s.input(at("D2")), None);

        // With a totals row: Excel's Resize to B2:C8 put the totals in row
        // 8 and moved x8 under it.
        s.toggle_table_option(TableOption::TotalRow).unwrap();
        assert_eq!(s.input(at("B9")).as_deref(), Some("x8"));
        s.set_cell(at("B9"), "").unwrap();
        s.set_cell(at("B8"), "x8").unwrap();
        let undo_len = s.undo_len();
        s.drop_table_handle(id, range("B2", "C8")).unwrap();
        assert_eq!(s.undo_len(), undo_len + 1);
        assert_eq!(table_range(&s, "Table1"), range("B2", "C8"));
        assert_eq!(s.display(at("B8")).as_deref(), Some("Total"));
        assert_eq!(s.input(at("C8")).as_deref(), Some("=SUBTOTAL(109,[Score])"));
        assert_eq!(s.input(at("B6")), None);
        assert_eq!(s.input(at("B9")).as_deref(), Some("x8"));
        s.undo();
        assert_eq!(table_range(&s, "Table1"), range("B2", "C6"));
        assert_eq!(s.display(at("B6")).as_deref(), Some("Total"));
        assert_eq!(s.input(at("B8")).as_deref(), Some("x8"));
    }

    /// What a sheet holds, to compare with what Excel made of the same
    /// edit: each cell's input (a table's own name in its structured
    /// references dropped, which Excel writes and zcel leaves out inside
    /// the table) and value, the tables, names, conditional formats and
    /// validation.
    fn sheet_summary(book: &Book, conditional: bool) -> Vec<String> {
        let sheet = book.sheet_by_name("Data").unwrap();
        let mut out = Vec::new();
        let used = book.used_range(sheet).unwrap();
        for row in used.start.row..=used.end.row {
            for col in used.start.col..=used.end.col {
                let at = CellRef::new(row, col);
                if let Some(input) = book.input(sheet, at) {
                    let shown = book.display(sheet, at).unwrap_or_default();
                    out.push(format!("{at} {} = {shown}", input.replace("T[", "[")));
                }
            }
        }
        for t in book.tables() {
            out.push(format!(
                "table {} {:?} totals {}",
                t.name, t.range, t.totals_rows
            ));
        }
        let mut names: Vec<String> = book
            .names()
            .iter()
            .map(|n| format!("name {} {}", n.name(), n.formula()))
            .collect();
        names.sort();
        out.extend(names);
        if conditional {
            for rule in book.conditional_rules(sheet) {
                out.push(format!("rule {:?} {:?}", rule.ranges, rule.rule));
            }
        }
        for v in book.validations(sheet) {
            out.push(format!("validation {:?}", v.ranges()));
        }
        out
    }

    /// The table edits Excel 365 for Windows made of `table-rows-src.xlsx`
    /// (`tools/oracle/windows/make-excel-files.ps1`): a table with cells
    /// under it, formulas, names, a conditional format and validation
    /// reading them, and a second table below, given a totals row, a new
    /// row (`ListRows.Add`, as Tab from the last cell does), its header row
    /// hidden and shown with the row above taken, and a paste under it.
    /// zcel's edits leave the same cells, formulas, values, tables, names,
    /// rules and validation as Excel's.
    #[test]
    fn table_rows_move_the_cells_below_as_excel_moves_them() {
        type Edit = fn(&mut GridState);
        let edits: [(&str, Edit, bool); 4] = [
            (
                "totals",
                |s| s.toggle_table_option(TableOption::TotalRow).unwrap(),
                true,
            ),
            (
                "added",
                |s| {
                    s.select(at("D5"), false);
                    s.tab(true);
                },
                true,
            ),
            (
                "header",
                |s| {
                    s.toggle_table_option(TableOption::HeaderRow).unwrap();
                    s.set_cell(at("B2"), "p2").unwrap();
                    s.toggle_table_option(TableOption::HeaderRow).unwrap();
                },
                true,
            ),
            // Excel's paste takes the conditional format off the cells it
            // lands on, which zcel's paste does not (docs/limitations.md).
            (
                "pasted",
                |s| {
                    s.select(at("H1"), false);
                    s.select(at("I2"), true);
                    s.copy(false);
                    s.select(at("B6"), false);
                    s.paste(None);
                },
                false,
            ),
        ];
        let source = table_rows_edited(|_| {});
        for (name, edit, conditional) in edits {
            let s = table_rows_edited(edit);
            let excel = zcel_io::load(&excel_oracle(&format!("table-rows-{name}.xlsx")))
                .unwrap()
                .book;
            let ours = sheet_summary(&s.book, conditional);
            assert_ne!(ours, sheet_summary(&source.book, conditional), "{name}");
            assert_eq!(ours, sheet_summary(&excel, conditional), "{name}");
        }
    }

    fn excel_oracle(file: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zcel_io/tests/fixtures/excel-oracle")
            .join(file)
    }

    /// `table-rows-src.xlsx` after `edit`, with a cell of its first table
    /// active.
    fn table_rows_edited(edit: fn(&mut GridState)) -> GridState {
        let book = zcel_io::load(&excel_oracle("table-rows-src.xlsx"))
            .unwrap()
            .book;
        let mut s = GridState::new(book);
        s.select(at("B3"), false);
        edit(&mut s);
        s
    }

    /// Writes zcel's saves of the edits compared with Excel's above into
    /// `ZCEL_ORACLE_DIR/zcel`, for `tools/oracle/windows/open-check.ps1`.
    #[test]
    #[ignore = "writes files under ZCEL_ORACLE_DIR"]
    fn write_table_files_for_excel() {
        let dir = std::path::PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").unwrap()).join("zcel");
        std::fs::create_dir_all(&dir).unwrap();
        let source = excel_oracle("table-rows-src.xlsx");
        type Edit = fn(&mut GridState);
        let edits: [(&str, Edit); 5] = [
            ("totals", |s| {
                s.toggle_table_option(TableOption::TotalRow).unwrap()
            }),
            ("added", |s| {
                s.select(at("D5"), false);
                s.tab(true);
            }),
            ("header", |s| {
                s.toggle_table_option(TableOption::HeaderRow).unwrap();
                s.set_cell(at("B2"), "p2").unwrap();
                s.toggle_table_option(TableOption::HeaderRow).unwrap();
            }),
            ("pasted", |s| {
                s.select(at("H1"), false);
                s.select(at("I2"), true);
                s.copy(false);
                s.select(at("B6"), false);
                s.paste(None);
            }),
            ("resized", |s| {
                s.toggle_table_option(TableOption::TotalRow).unwrap();
                // T, the table above U; the order of the corners is not
                // the order of the tables on the sheet.
                let (id, _) = s
                    .table_corners()
                    .into_iter()
                    .min_by_key(|(_, corner)| corner.row)
                    .unwrap();
                s.drop_table_handle(id, range("B2", "E8")).unwrap();
            }),
        ];
        for (name, edit) in edits {
            let s = table_rows_edited(edit);
            let sheet = s.sheet();
            let out = dir.join(format!("table-rows-{name}.xlsx"));
            zcel_io::save_as(&s.book, sheet, &out, Some(&source)).unwrap();
            zcel_io::save(
                &s.book,
                sheet,
                &dir.join(format!("table-rows-{name}-new.xlsx")),
            )
            .unwrap();
        }
        println!("wrote {}", dir.display());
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
