//! Show Report Filter Pages in the grid: a sheet for every item of a
//! report filter, each a copy of the pivot table filtered to it, as one
//! undoable step. Which items, what a page holds and what its sheet is
//! called are the engine's (`zcel_core`'s `book/pivot_pages.rs`).

use zcel_core::{CellInput, CellRef, SheetId};

use super::GridState;

/// What cells held, to put back.
type Before = Vec<(SheetId, CellRef, CellInput)>;

impl GridState {
    /// Whether the pivot table at the active cell has a report filter to
    /// show pages of.
    pub fn has_pivot_pages(&self) -> bool {
        self.active_pivot()
            .is_some_and(|i| !self.book.pivot_tables()[i].filters.is_empty())
    }

    /// Makes a sheet for each item of report filter `field` of pivot table
    /// `index`, in the field's order before the table's sheet, and shows
    /// the first of them.
    pub fn show_pivot_pages(&mut self, index: usize, field: usize) -> Result<(), String> {
        // Refused, with its own reason said, where the book is protected.
        if self.refuse_structure() || !self.commit() {
            return Ok(());
        }
        let tables = self.book.pivot_tables();
        if index >= tables.len() {
            return Err("There is no PivotTable here".to_owned());
        }
        let items = self.book.pivot_page_items(index, field);
        if items.is_empty() {
            return Err("There are no pages of this report filter to show.".to_owned());
        }
        let mut failed = None;
        let mut made = Vec::with_capacity(items.len());
        let done = self.one_step(|s| {
            // The tables are held once for all the pages: each table lists
            // every item, and held for each page they are more than there
            // is memory for with a thousand.
            let (tables, undo_len) = (s.book.pivot_snapshot(), s.undo.len());
            let mut edits = Vec::new();
            // The last first, as Excel makes them.
            for item in items.iter().rev() {
                match s.add_pivot_page(index, field, item) {
                    Ok((page, cells)) => {
                        made.push(page);
                        edits.extend(cells);
                    }
                    Err(e) => {
                        failed = Some(e);
                        s.book.restore_pivots(tables);
                        return false;
                    }
                }
            }
            // With the last sheet's step, undone before any sheet goes.
            s.record_pivots(tables, edits, undo_len, made.clone());
            true
        });
        if !done {
            return failed.map_or(Ok(()), Err);
        }
        self.pivots_to_fit = made;
        self.select_alone(CellRef::new(0, 0));
        Ok(())
    }

    /// One page, on a new sheet before the last one made. Returns the
    /// place of its table and what was in the cells it filled.
    fn add_pivot_page(
        &mut self,
        index: usize,
        field: usize,
        item: &str,
    ) -> Result<(usize, Before), String> {
        const REFUSED: &str = "A sheet for the PivotTable could not be added";
        let first = self.sheet;
        self.as_part(Self::add_sheet);
        let sheet = self.sheet;
        if sheet == first {
            return Err(REFUSED.to_owned());
        }
        if let Some(at) = self.book.sheet_ids().iter().position(|s| *s == first) {
            self.book.move_sheet(sheet, at);
        }
        if let Some(name) = self.book.pivot_page_name(index, field, item) {
            let named = self.book.rename_sheet(sheet, &name);
            named.map_err(|e| e.to_string())?;
        }
        let page = self.book.pivot_page(index, field, item, sheet);
        let page = self.book.add_pivot_table(page.ok_or(REFUSED)?);
        let edits = self.book.refresh_pivot(page);
        Ok((page, edits.map_err(|e| e.to_string())?))
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Aggregate, Book, DataField};

    use super::*;
    use crate::state::FilterChoice;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// Sales by product, filtered by region and by kind.
    fn state() -> GridState {
        let mut s = GridState::new(Book::new());
        for (row, line) in [
            ["Region", "Kind", "Product", "Amount"],
            ["North", "a", "Tea", "10"],
            ["South", "b", "Tea", "20"],
            ["a/b", "a", "Rum", "5"],
            ["", "a", "Tea", "7"],
            ["North", "b", "Rum", "1"],
        ]
        .iter()
        .enumerate()
        {
            for (col, text) in line.iter().enumerate() {
                let cell = CellRef::new(row as u32, col as u32);
                s.set_cell(cell, text).unwrap();
            }
        }
        s.select(at("A1"), false);
        s.make_pivot_table("Sheet1!A1:D6", None, |p| {
            p.filters = vec![(0, None), (1, None)];
            p.rows = vec![2];
            p.data = vec![DataField {
                field: 3,
                name: "Sum of Amount".to_owned(),
                function: Aggregate::Sum,
                ..DataField::default()
            }];
        })
        .unwrap();
        // On the table, below its filters.
        s.select(s.book.pivot_tables()[0].range.start, false);
        s
    }

    fn tabs(s: &GridState) -> Vec<String> {
        let ids = s.book.sheet_ids().into_iter();
        ids.map(|i| s.book.sheet_name(i).to_owned()).collect()
    }

    fn shown(s: &GridState, sheet: &str, cell: &str) -> String {
        let sheet = s.book.sheet_by_name(sheet).unwrap();
        s.book.display(sheet, at(cell)).unwrap_or_default()
    }

    #[test]
    fn every_item_of_a_filter_gets_a_sheet() {
        // Names, places and cells as `PivotTable.ShowPages` made them.
        let mut s = state();
        let (before, own) = (tabs(&s), s.sheet());
        let steps = s.undo.len();
        assert!(s.has_pivot_pages());
        s.show_pivot_pages(0, 0).unwrap();
        // An item no sheet can be named after leaves the sheet its own.
        let made = tabs(&s);
        assert_eq!(made.len(), before.len() + 4);
        assert_eq!(
            made[..4],
            ["Sheet6", "North", "South", "(blank)"],
            "{made:?}"
        );
        assert_eq!(made[4..], before[..]);
        assert_eq!(s.book.sheet_name(s.sheet()), "Sheet6");
        assert_eq!(s.active(), at("A1"));
        assert_eq!(s.undo.len(), steps + 1, "one step");
        for (sheet, item, total) in [
            ("North", "North", "11"),
            ("South", "South", "20"),
            ("Sheet6", "a/b", "5"),
            ("(blank)", "(blank)", "7"),
        ] {
            assert_eq!(shown(&s, sheet, "A1"), "Region");
            assert_eq!(shown(&s, sheet, "B1"), item);
            assert_eq!(shown(&s, sheet, "B2"), "(All)");
            assert_eq!(shown(&s, sheet, "A4"), "Row Labels");
            let table = s.book.sheet_by_name(sheet).unwrap();
            let table = s.book.pivot_tables().iter().find(|p| p.sheet == table);
            let last = table.unwrap().range.end;
            assert_eq!(shown(&s, sheet, &last.to_string()), total);
        }
        let names: Vec<_> = s.book.pivot_tables().iter().map(|p| &p.name[..]).collect();
        // The last item's was made first.
        assert_eq!(names[1..].len(), 4);
        assert_eq!(names[1], "PivotTable2");
        let first = &s.book.pivot_tables()[1];
        assert_eq!(s.book.sheet_name(first.sheet), "(blank)");
        assert_eq!(s.book.pivot_tables()[0].filters[0], (0, None), "as it was");
        assert!(s.fit_pivots(|text, _| text.len() as f32 * 9.));

        s.undo();
        assert_eq!(tabs(&s), before);
        assert_eq!(s.sheet(), own);
        assert_eq!(s.book.pivot_tables().len(), 1);
        s.redo();
        assert_eq!(tabs(&s), made);
        assert_eq!(shown(&s, "South", "B1"), "South");
        assert_eq!(s.book.pivot_tables().len(), 5);
    }

    #[test]
    fn a_filter_set_leaves_out_what_excel_leaves_out() {
        let mut s = state();
        // One item let through is shown already.
        s.set_pivot_filter(0, 0, FilterChoice::One("North".into()))
            .unwrap();
        let items = s.book.pivot_page_items(0, 0);
        assert_eq!(items, ["a/b", "South", "(blank)"]);
        // Of several, those ticked; the other filter stays as it is.
        let hidden = vec!["a/b".to_owned(), "(blank)".to_owned()];
        s.set_pivot_filter(0, 0, FilterChoice::Several { hidden })
            .unwrap();
        s.set_pivot_filter(0, 1, FilterChoice::One("b".into()))
            .unwrap();
        // A name that is taken is numbered, whatever its capitals.
        s.rename_sheet("north").unwrap();
        s.show_pivot_pages(0, 0).unwrap();
        assert_eq!(tabs(&s)[..3], ["North (2)", "South", "north"]);
        assert_eq!(shown(&s, "North (2)", "B1"), "North");
        assert_eq!(shown(&s, "North (2)", "B2"), "b");
        assert_eq!(shown(&s, "North (2)", "B6"), "1");
    }

    #[test]
    fn a_book_whose_structure_is_locked_gets_no_pages() {
        let mut s = state();
        let (before, steps) = (tabs(&s), s.undo.len());
        assert!(s.show_pivot_pages(0, 2).is_err(), "no report filter");
        s.protect_workbook("");
        s.show_pivot_pages(0, 0).unwrap();
        assert_eq!((tabs(&s), s.undo.len()), (before, steps));
    }

    /// Each table lists every item: held with each page, the tables of a
    /// thousand pages were gigabytes.
    #[test]
    fn the_tables_are_held_once_for_all_the_pages() {
        let mut s = GridState::new(Book::new());
        for row in 0..=300 {
            let line = match row {
                0 => ["Item".to_owned(), "Kind".to_owned(), "Amount".to_owned()],
                n => [format!("Item {n}"), (n % 7).to_string(), n.to_string()],
            };
            for (col, text) in line.iter().enumerate() {
                s.set_cell(CellRef::new(row, col as u32), text).unwrap();
            }
        }
        s.select(at("A1"), false);
        s.make_pivot_table("Sheet1!A1:C301", None, |p| {
            p.filters = vec![(0, None)];
            p.rows = vec![1];
            p.data = vec![DataField {
                field: 2,
                name: "Sum of Amount".to_owned(),
                function: Aggregate::Sum,
                ..DataField::default()
            }];
        })
        .unwrap();
        let before = tabs(&s);
        s.show_pivot_pages(0, 0).unwrap();
        let made = tabs(&s);
        assert_eq!(made.len(), before.len() + 300);
        let parts = &s.undo.last().unwrap().parts;
        assert_eq!(parts.len(), 300);
        assert_eq!(parts.iter().filter(|p| p.pivots.is_some()).count(), 1);
        for _ in 0..2 {
            s.undo();
            assert_eq!((tabs(&s), s.book.pivot_tables().len()), (before.clone(), 1));
            s.redo();
            assert_eq!((tabs(&s), s.book.pivot_tables().len()), (made.clone(), 301));
            assert_eq!(shown(&s, "Item 1", "B1"), "Item 1");
            assert_eq!(shown(&s, "Item 300", "B4"), "300");
        }
    }
}
