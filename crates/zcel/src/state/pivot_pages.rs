//! Show Report Filter Pages in the grid: a sheet for every item of a
//! report filter, each a copy of the pivot table filtered to it, as one
//! undoable step. Which items, what a page holds and what its sheet is
//! called are the engine's (`zcel_core`'s `book/pivot_pages.rs`).

use zcel_core::CellRef;

use super::GridState;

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
            // The last first, as Excel makes them.
            for item in items.iter().rev() {
                match s.add_pivot_page(index, field, item) {
                    Ok(page) => made.push(page),
                    Err(e) => {
                        failed = Some(e);
                        return false;
                    }
                }
            }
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
    /// place of its table.
    fn add_pivot_page(&mut self, index: usize, field: usize, item: &str) -> Result<usize, String> {
        const REFUSED: &str = "A sheet for the PivotTable could not be added";
        let first = self.sheet;
        let undo_len = self.undo.len();
        self.add_sheet();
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
        let snapshot = self.book.pivot_snapshot();
        let page = self.book.pivot_page(index, field, item, sheet);
        let page = self.book.add_pivot_table(page.ok_or(REFUSED)?);
        match self.book.refresh_pivot(page) {
            Ok(edits) => {
                self.record_pivots(snapshot, edits, undo_len, vec![page]);
                Ok(page)
            }
            Err(e) => {
                self.book.restore_pivots(snapshot);
                Err(e.to_string())
            }
        }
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
}
