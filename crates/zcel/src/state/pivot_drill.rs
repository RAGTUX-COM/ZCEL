//! What is behind and under a pivot table's cells: a value's records on a
//! sheet of their own (Excel's Show Details), and items expanded and
//! collapsed, one at a time or a whole field, each as one undoable step.

use std::cell::RefCell;
use std::rc::Rc;

use zcel_core::{CellRef, CellStyle, ColWidth, PivotDim, PivotDrill, SheetId};

use super::GridState;
use super::data::DataStep;

/// The labels with buttons on a sheet, by pivot table.
type Drills = Rc<[(usize, PivotDrill)]>;

/// The labels with buttons on the sheet last drawn, which stand until
/// the book changes.
#[derive(Debug, Clone, Default)]
pub(super) struct DrillCache(RefCell<Option<(u64, SheetId, Drills)>>);

/// Show Details on a cell that is no value.
const NO_VALUE: &str = "Select a value in a PivotTable to show the records behind it";

impl GridState {
    /// The labels on the current sheet whose items can be expanded and
    /// collapsed, each with its pivot table.
    pub fn pivot_drills(&self) -> Drills {
        if let Some((revision, sheet, drills)) = &*self.drills.0.borrow()
            && (*revision, *sheet) == (self.revision, self.sheet)
        {
            return drills.clone();
        }
        let drills: Drills = self
            .book
            .pivot_tables()
            .iter()
            .enumerate()
            .filter(|(_, p)| p.sheet == self.sheet)
            .flat_map(|(i, _)| self.book.pivot_drills(i).into_iter().map(move |d| (i, d)))
            .collect();
        *self.drills.0.borrow_mut() = Some((self.revision, self.sheet, drills.clone()));
        drills
    }

    /// The label at the active cell, when its item can be expanded and
    /// collapsed.
    pub fn active_pivot_drill(&self) -> Option<(usize, PivotDrill)> {
        self.active_pivot()?;
        self.pivot_drills()
            .iter()
            .find(|(_, d)| d.at == self.active)
            .cloned()
    }

    /// Shows or hides what is under the item labelled at the active cell.
    pub fn expand_pivot_item(&mut self, expand: bool) -> Result<(), String> {
        let (index, drill) = self
            .active_pivot_drill()
            .ok_or("Select the label of an item with others under it")?;
        if drill.expanded == expand {
            return Ok(());
        }
        self.arrange_pivot(index, |p| {
            let collapsed = &mut p.fields[drill.field].collapsed;
            collapsed.retain(|i| *i != drill.item);
            if !expand {
                collapsed.push(drill.item);
            }
        })
    }

    /// Expands the item labelled at the active cell when it is collapsed,
    /// and collapses it when it is not.
    pub fn toggle_pivot_item(&mut self) -> Result<(), String> {
        let expanded = self.active_pivot_drill().is_some_and(|(_, d)| d.expanded);
        self.expand_pivot_item(!expanded)
    }

    /// Expand Field and Collapse Field: shows or hides what is under
    /// every item of the field at the active cell.
    pub fn expand_pivot_field(&mut self, expand: bool) -> Result<(), String> {
        let (index, field) = self
            .active_pivot_field()
            .ok_or("Select a cell in a PivotTable first")?;
        let pivot = &self.book.pivot_tables()[index];
        if !pivot.field_can_collapse(field) {
            return Err(format!(
                "The field \u{201c}{}\u{201d} has no field under it to show or hide",
                pivot.fields[field].shown_name()
            ));
        }
        self.arrange_pivot(index, |p| {
            let f = &mut p.fields[field];
            f.collapsed = if expand { Vec::new() } else { f.items.clone() };
        })
    }

    /// The fields the item labelled at the active cell can be shown up or
    /// down to, outermost first: each with its name and whether it is
    /// inside the item's own, to expand to.
    pub fn pivot_drill_targets(&self) -> Vec<(usize, String, bool)> {
        let Some((index, field)) = self.active_pivot_field() else {
            return Vec::new();
        };
        let pivot = &self.book.pivot_tables()[index];
        let axis = [&pivot.rows, &pivot.cols];
        let Some(axis) = axis.into_iter().find(|a| a.contains(&field)) else {
            return Vec::new();
        };
        let own = axis.iter().position(|f| *f == field).unwrap_or(0);
        // A heading, a total and a blank line name no item.
        if axis.len() < 2
            || self
                .book
                .pivot_drilled_to(index, self.active, field)
                .is_none()
        {
            return Vec::new();
        }
        axis.iter()
            .enumerate()
            .filter(|(level, f)| *level > own || pivot.field_can_collapse(**f))
            .map(|(level, f)| (*f, pivot.fields[*f].shown_name().to_owned(), level > own))
            .collect()
    }

    /// Collapse to and Expand to: shows the item labelled at the active
    /// cell up or down to field `to` of its axis.
    pub fn show_pivot_to(&mut self, to: usize) -> Result<(), String> {
        if !self.commit() {
            return Ok(());
        }
        let index = self
            .active_pivot()
            .ok_or("Select a cell in a PivotTable first")?;
        let changes = self
            .book
            .pivot_drilled_to(index, self.active, to)
            .ok_or("Select the label of an item with others under it")?;
        self.arrange_pivot(index, |p| {
            for (field, items) in changes {
                p.fields[field].collapsed = items;
            }
        })
    }

    /// Shows or hides the buttons that expand and collapse items.
    pub fn toggle_pivot_buttons(&mut self) -> Result<(), String> {
        let index = self
            .active_pivot()
            .ok_or("Select a cell in a PivotTable first")?;
        self.arrange_pivot(index, |p| p.show_buttons = !p.show_buttons)
    }

    /// Shows or hides "Row Labels", "Column Labels" and the fields' names.
    pub fn toggle_pivot_headers(&mut self) -> Result<(), String> {
        let index = self
            .active_pivot()
            .ok_or("Select a cell in a PivotTable first")?;
        self.arrange_pivot(index, |p| p.show_headers = !p.show_headers)
    }

    /// Whether the active cell is a value of a pivot table.
    pub fn at_pivot_value(&self) -> bool {
        self.active_pivot()
            .is_some_and(|i| self.book.pivot_tables()[i].is_value_cell(self.active))
    }

    /// Show Details: lists the records behind the value at the active
    /// cell in a table on a new sheet before this one, and selects it, as
    /// one undoable step.
    pub fn show_pivot_details(&mut self) -> Result<(), String> {
        if !self.commit() {
            return Ok(());
        }
        if !self.at_pivot_value() {
            return Err(NO_VALUE.to_owned());
        }
        let index = self.active_pivot().ok_or(NO_VALUE)?;
        if !self.book.pivot_tables()[index].options.show_details {
            return Err("We can\u{2019}t change this part of the PivotTable.".to_owned());
        }
        let details = self
            .book
            .pivot_details(index, self.active)
            .ok_or("The records behind this value cannot be shown. Refresh the PivotTable first")?;
        let from = self.sheet;
        let before = self.tables_undo();
        let undo_len = self.undo.len();
        self.as_part(Self::add_sheet);
        // Refused, with its own reason said, where the book is protected.
        if self.undo.len() == undo_len && self.sheet == from {
            return Ok(());
        }
        let sheet = self.sheet;
        if let Some(at) = self.book.sheet_ids().iter().position(|s| *s == from) {
            self.book.move_sheet(sheet, at);
        }
        let range = match self.book.write_pivot_details(&details, sheet) {
            Ok(range) => range,
            Err(e) => {
                self.undo();
                return Err(e.message().to_owned());
            }
        };
        // The sheet's cells go and come with it; the table is the book's.
        if let Some(change) = self.undo.last_mut() {
            change.data = Some(DataStep::Tables(Box::new(before)));
        }
        self.revision += 1;
        self.details_to_fit = Some((sheet, range));
        self.select_range(range);
        Ok(())
    }

    /// Widens the columns of the details just shown to what they hold.
    pub(super) fn fit_details(
        &mut self,
        measure: &mut impl FnMut(&str, &CellStyle) -> f32,
    ) -> bool {
        let Some((sheet, range)) = self.details_to_fit.take() else {
            return false;
        };
        if !self.book.contains_sheet(sheet) {
            return false;
        }
        let mut widths = vec![0f32; range.cols() as usize];
        for (at, _) in self.book.values_in(sheet, range) {
            let Some(text) = self.book.display(sheet, at) else {
                continue;
            };
            let button = if at.row == range.start.row {
                super::pivots::HEADING_BUTTON * self.zoom
            } else {
                0.
            };
            let style = self.book.style_at(sheet, at);
            let width = measure(&text, &style).ceil() + super::CELL_CHROME + 1. + button;
            let widest = &mut widths[(at.col - range.start.col) as usize];
            *widest = widest.max(width);
        }
        for (col, width) in (range.start.col..).zip(widths) {
            // No narrower than a column nobody has sized.
            if width > self.col_width(col) {
                let chars = self.pixels_to_chars(width);
                self.book
                    .put_col_width(sheet, col, Some(ColWidth::fitted(chars)));
            }
        }
        self.resizes += 1;
        self.revision += 1;
        true
    }

    /// The room a pivot table's button takes before the label at `at` of
    /// the current sheet, in pixels at this zoom.
    pub(super) fn pivot_button_room(&self, at: CellRef) -> u8 {
        self.book.pivot_at(self.sheet, at).map_or(0, |i| {
            let room = self.book.pivot_tables()[i].button_room(at);
            (f32::from(room) * self.zoom).round() as u8
        })
    }

    /// Whether a PivotTable's value clicked while typing a formula is
    /// written as GETPIVOTDATA.
    pub fn pivot_formulas(&self) -> bool {
        self.pivot_formulas
    }

    pub fn set_pivot_formulas(&mut self, on: bool) {
        self.pivot_formulas = on;
    }

    /// What Active Field shows: the value field the active cell is a value
    /// of, or else the field at it.
    pub fn active_pivot_field_name(&self) -> Option<String> {
        if self.at_pivot_value()
            && let Some((index, data)) = self.active_pivot_value()
        {
            let pivot = &self.book.pivot_tables()[index];
            return Some(pivot.data.get(data)?.name.clone());
        }
        let (index, field) = self.active_pivot_field()?;
        let pivot = &self.book.pivot_tables()[index];
        Some(pivot.fields.get(field)?.shown_name().to_owned())
    }

    /// Whether the field at the active cell has another under it.
    pub fn active_pivot_field_can_collapse(&self) -> bool {
        self.active_pivot_field().is_some_and(|(index, field)| {
            let pivot = &self.book.pivot_tables()[index];
            pivot
                .row_dims()
                .iter()
                .chain(&pivot.col_dims())
                .any(|d| *d == PivotDim::Field(field))
                && pivot.field_can_collapse(field)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Book, Direction};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// Region and City down the side with Amount summed, on a sheet of
    /// its own: North (Bergen, Oslo) and South (Rome).
    fn state() -> GridState {
        let mut state = GridState::new(Book::new());
        let rows = [
            ["Region", "City", "Amount", "When"],
            ["North", "Oslo", "10", "2024-01-15"],
            ["South", "Rome", "20", "2024-02-15"],
            ["North", "Bergen", "5", "2024-03-15"],
            ["North", "Oslo", "1", "2024-04-15"],
        ];
        for (r, row) in rows.iter().enumerate() {
            for (c, text) in row.iter().enumerate() {
                state.select(CellRef::new(r as u32, c as u32), false);
                state.type_text(text);
                state.commit();
            }
        }
        state.select(at("A2"), false);
        state.insert_pivot_table().unwrap();
        state.arrange_pivot(0, |p| p.rows = vec![0, 1]).unwrap();
        state
    }

    fn column(state: &GridState, letter: &str) -> Vec<String> {
        let shown = |row| {
            state
                .book
                .display(state.sheet(), at(&format!("{letter}{row}")))
        };
        (4..12).map_while(shown).collect()
    }

    #[test]
    fn items_and_fields_are_collapsed_and_expanded_with_undo() {
        let mut state = state();
        let all = ["North", "Bergen", "Oslo", "South", "Rome", "Grand Total"];
        assert_eq!(column(&state, "A"), all);
        state.select(at("A4"), false);
        state.toggle_pivot_item().unwrap();
        assert_eq!(
            column(&state, "A"),
            ["North", "South", "Rome", "Grand Total"]
        );
        assert_eq!(column(&state, "B"), ["16", "20", "20", "36"]);
        state.undo();
        assert_eq!(column(&state, "A"), all);
        state.redo();
        state.toggle_pivot_item().unwrap();
        assert_eq!(column(&state, "A"), all);

        state.select(at("A7"), false);
        state.expand_pivot_field(false).unwrap();
        assert_eq!(column(&state, "A"), ["North", "South", "Grand Total"]);
        // The active cell is where it was, off the labels; the first
        // field is the one meant.
        state.select(at("A5"), false);
        state.expand_pivot_field(true).unwrap();
        assert_eq!(column(&state, "A"), all);
        // The innermost field has nothing under it.
        state.select(at("A5"), false);
        assert!(!state.active_pivot_field_can_collapse());
        assert!(state.expand_pivot_field(false).is_err());
        assert!(state.toggle_pivot_item().is_err());
    }

    /// As `PivotItem.DrillTo` did it in Excel (build 20625).
    #[test]
    fn an_item_is_shown_up_or_down_to_a_field() {
        let mut state = state();
        // Region, City and When down the side.
        state.arrange_pivot(0, |p| p.rows = vec![0, 1, 3]).unwrap();
        let targets = |state: &GridState| -> Vec<(usize, bool)> {
            let found = state.pivot_drill_targets();
            found
                .into_iter()
                .map(|(f, _, inside)| (f, inside))
                .collect()
        };
        let lines = |state: &GridState| state.book.pivot_tables()[0].lines.len();
        let all = lines(&state);
        // Bergen, under North.
        state.select(at("A5"), false);
        assert_eq!(targets(&state), [(0, false), (1, false), (3, true)]);
        state.show_pivot_to(0).unwrap();
        assert_eq!(column(&state, "A")[..3], ["North", "South", "Rome"]);
        assert_eq!(state.book.pivot_tables()[0].fields[0].collapsed, ["North"]);
        // North down to its cities, which are collapsed; Rome, not under
        // it, stays as it is.
        state.select(at("A4"), false);
        assert_eq!(targets(&state), [(0, false), (1, true), (3, true)]);
        state.show_pivot_to(1).unwrap();
        assert_eq!(
            column(&state, "A")[..5],
            ["North", "Bergen", "Oslo", "South", "Rome"]
        );
        let mut shut = state.book.pivot_tables()[0].fields[1].collapsed.clone();
        shut.sort();
        assert_eq!(shut, ["Bergen", "Oslo"]);
        // And down to the innermost field.
        state.select(at("A4"), false);
        state.show_pivot_to(3).unwrap();
        assert_eq!(lines(&state), all);
        state.undo();
        state.undo();
        state.undo();
        assert_eq!(lines(&state), all);
        // A value and the grand total have none.
        state.select(at("B4"), false);
        assert!(state.show_pivot_to(0).is_err());
        let total = state.book.pivot_tables()[0].range.end.row;
        state.select(CellRef::new(total, 0), false);
        assert!(targets(&state).is_empty());
    }

    #[test]
    fn a_value_clicked_in_a_formula_is_written_as_getpivotdata() {
        let mut state = state();
        let entry = |state: &GridState| state.editor().unwrap().buffer.text().to_owned();
        state.select(at("H1"), false);
        state.type_text("=1+");
        state.click(at("B5"), false);
        let bergen = "GETPIVOTDATA(\"Amount\",$A$3,\"Region\",\"North\",\"City\",\"Bergen\")";
        assert_eq!(entry(&state), format!("=1+{bergen}"));
        // Another cell clicked takes its place; a label is a reference, and
        // so is a range dragged over.
        state.click(at("B9"), false);
        assert_eq!(entry(&state), "=1+GETPIVOTDATA(\"Amount\",$A$3)");
        state.click(at("A5"), false);
        assert_eq!(entry(&state), "=1+A5");
        state.click(at("B5"), false);
        state.drag_to(at("B6"));
        assert_eq!(entry(&state), "=1+B5:B6");
        state.click(at("B5"), false);
        assert!(state.commit());
        assert_eq!(
            state.book.display(state.sheet(), at("H1")).as_deref(),
            Some("6")
        );
        // It follows the value to where a refresh puts it, and back.
        let read = |state: &GridState| state.book.display(state.sheet(), at("H1"));
        state.arrange_pivot(0, |p| p.rows = vec![1, 0]).unwrap();
        assert_eq!(read(&state).as_deref(), Some("6"));
        state.arrange_pivot(0, |p| p.rows = vec![1]).unwrap();
        assert_eq!(read(&state).as_deref(), Some("#REF!"));
        state.undo();
        assert_eq!(read(&state).as_deref(), Some("6"));
        // The arrows write what a click does, and Shift a range.
        state.select(at("D5"), false);
        state.type_text("=");
        state.arrow(Direction::Left, false);
        assert_eq!(entry(&state), "=C5");
        state.arrow(Direction::Left, false);
        assert_eq!(entry(&state), format!("={bergen}"));
        state.arrow(Direction::Down, true);
        assert_eq!(entry(&state), "=B5:B6");
        state.cancel();
        // Turned off, the reference is written.
        state.set_pivot_formulas(false);
        state.select(at("H2"), false);
        state.type_text("=");
        state.click(at("B5"), false);
        assert_eq!(entry(&state), "=B5");
    }

    #[test]
    fn the_buttons_make_room_and_the_headers_go() {
        let mut state = state();
        state.select(at("A4"), false);
        assert_eq!(state.pivot_drills().len(), 2);
        assert_eq!(state.style_at(at("A4")).lead, 15);
        assert_eq!(
            (
                state.style_at(at("A5")).lead,
                state.style_at(at("A5")).indent
            ),
            (21, 1)
        );
        assert_eq!(state.style_at(at("A9")).lead, 0, "the grand total");
        state.toggle_pivot_buttons().unwrap();
        assert_eq!(state.style_at(at("A4")).lead, 0);
        state.toggle_pivot_headers().unwrap();
        let shown = |s: &GridState, c: &str| s.book.display(s.sheet(), at(c));
        assert_eq!(shown(&state, "A3"), None);
        assert_eq!(shown(&state, "B3").as_deref(), Some("Sum of Amount"));
        state.undo();
        assert_eq!(shown(&state, "A3").as_deref(), Some("Row Labels"));
    }

    #[test]
    fn show_details_lists_the_records_on_a_sheet_of_their_own() {
        let mut state = state();
        let pivot = state.sheet();
        let sheets = state.book.sheet_ids().len();
        state.select(at("A4"), false);
        assert!(state.show_pivot_details().is_err(), "a label");
        state.select(at("B4"), false);
        state.show_pivot_details().unwrap();
        let sheet = state.sheet();
        assert_ne!(sheet, pivot);
        let order = state.book.sheet_ids();
        let place = |s| order.iter().position(|o| *o == s).unwrap();
        assert_eq!(place(sheet) + 1, place(pivot), "before the PivotTable's");
        assert_eq!(state.active(), at("A1"));
        assert_eq!(state.selection().to_string(), "A1:D4");
        let table = state.active_table().unwrap().clone();
        assert_eq!(
            (table.range.to_string().as_str(), table.name.as_str()),
            ("A1:D4", "Table1")
        );
        let shown = |s: &GridState, c: &str| s.book.display(s.sheet(), at(c)).unwrap_or_default();
        // By city, then as the source has them.
        assert_eq!(
            ["B2", "B3", "B4"].map(|c| shown(&state, c)),
            ["Bergen", "Oslo", "Oslo"]
        );
        assert_eq!(shown(&state, "D2"), "3/15/2024");
        assert!(state.fit_pivots(|text, _| text.len() as f32 * 10.));
        assert!(!state.fit_pivots(|_, _| 0.));

        // One step takes the sheet and its table away, and brings both back.
        state.undo();
        assert_eq!(state.sheet(), pivot);
        assert_eq!(state.active(), at("B4"));
        assert_eq!(
            (state.book.sheet_ids().len(), state.book.tables().len()),
            (sheets, 0)
        );
        state.redo();
        assert_eq!(state.book.tables().len(), 1);
        assert_eq!(state.book.tables()[0], table);
        assert_eq!(shown(&state, "B2"), "Bergen");
        state.undo();
        assert_eq!(state.book.tables().len(), 0);
    }

    #[test]
    fn a_protected_book_gets_no_sheet_of_details() {
        let mut state = state();
        state.select(at("B4"), false);
        let sheets = state.book.sheet_ids().len();
        state.protect_workbook("");
        state.show_pivot_details().unwrap();
        assert!(state.take_refusal().is_some());
        assert_eq!(state.book.sheet_ids().len(), sheets);
        assert!(state.book.tables().is_empty());
    }
}
