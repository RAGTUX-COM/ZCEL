//! Sorting and filtering the fields of a PivotTable, each change one
//! undoable step.

use zcel_core::{PivotLabelTest, PivotSort, PivotValueTest};

use super::GridState;

impl GridState {
    /// Keeps field `field` of pivot table `index` sorted as `sort` says,
    /// or leaves its items as they stand.
    pub fn sort_pivot_field(
        &mut self,
        index: usize,
        field: usize,
        sort: Option<PivotSort>,
    ) -> Result<(), String> {
        self.on_pivot_axis(index, field)?;
        self.arrange_pivot(index, |p| p.fields[field].sort = sort)
    }

    /// Shows only the items of the field whose labels or dates pass
    /// `test`; takes that filter off without one.
    pub fn filter_pivot_labels(
        &mut self,
        index: usize,
        field: usize,
        test: Option<PivotLabelTest>,
    ) -> Result<(), String> {
        self.on_pivot_axis(index, field)?;
        self.arrange_pivot(index, |p| p.filter_labels(field, test))
    }

    /// Shows only the items of the field whose values of a value field
    /// (by its place) pass a test; takes that filter off without one.
    pub fn filter_pivot_values(
        &mut self,
        index: usize,
        field: usize,
        by: Option<(usize, PivotValueTest)>,
    ) -> Result<(), String> {
        self.on_pivot_axis(index, field)?;
        self.arrange_pivot(index, |p| p.filter_values(field, by))
    }

    /// Leaves the items `hidden` of the field out of the table.
    pub fn hide_pivot_items(
        &mut self,
        index: usize,
        field: usize,
        hidden: Vec<String>,
    ) -> Result<(), String> {
        self.on_pivot_axis(index, field)?;
        self.arrange_pivot(index, |p| p.filter_by_hand(field, hidden))
    }

    /// Keep Only Selected Items and Hide Selected Items: the items whose
    /// labels are selected, of the field at the active cell, alone stay or
    /// go.
    pub fn hide_selected_pivot_items(&mut self, keep: bool) -> Result<(), String> {
        let (index, field) = self
            .active_pivot_field()
            .ok_or("Select a label in a PivotTable first")?;
        let (_, picked) = self
            .selected_pivot_labels()
            .ok_or("Select a label in a PivotTable first")?;
        let picked: Vec<String> = picked
            .into_iter()
            .filter(|(f, _)| *f == field)
            .map(|(_, item)| item)
            .collect();
        if picked.is_empty() {
            return Err("Select a label in a PivotTable first".to_owned());
        }
        let f = &self.book.pivot_tables()[index].fields[field];
        let goes = |i: &&String| f.hidden.contains(i) || picked.contains(i) != keep;
        let hidden: Vec<String> = f.items.iter().filter(goes).cloned().collect();
        if hidden.len() == f.items.len() {
            return Err("A field shows one item at least".to_owned());
        }
        self.hide_pivot_items(index, field, hidden)
    }

    /// Clear Filter: shows every item of the field again.
    pub fn clear_pivot_filter(&mut self, index: usize, field: usize) -> Result<(), String> {
        self.on_pivot_axis(index, field)?;
        self.arrange_pivot(index, |p| p.clear_field_filters(field))
    }

    fn on_pivot_axis(&self, index: usize, field: usize) -> Result<(), String> {
        let pivot = self.book.pivot_tables().get(index);
        let pivot = pivot.ok_or("There is no such PivotTable")?;
        if pivot.rows.contains(&field) || pivot.cols.contains(&field) {
            Ok(())
        } else {
            Err("The field is not on the rows or columns of the PivotTable".to_owned())
        }
    }

    /// The Sort buttons in a PivotTable: puts the items of the field at
    /// the active cell in order once, by their labels or by the values on
    /// the cell's line, as Excel does. `None` outside a PivotTable.
    pub fn sort_pivot_by_active(&mut self, descending: bool) -> Option<Result<(), String>> {
        let index = self.active_pivot()?;
        if !self.commit() {
            return Some(Ok(()));
        }
        let pivot = &self.book.pivot_tables()[index];
        let heading = pivot.heading_cells().contains(&self.active);
        let label = self.active_pivot_field().filter(|_| !heading);
        let sorted = self.book.sorted_by_pivot_cell(
            index,
            self.active,
            label.map(|(_, field)| field),
            descending,
        );
        Some(match sorted {
            Some((field, items)) => self.arrange_pivot(index, |p| {
                p.fields[field].sort = None;
                p.fields[field].items = items;
            }),
            None => Err("Cannot determine which PivotTable field to sort by.".to_owned()),
        })
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, CellRange, CellRef, PivotCompare, PivotSortBy, PivotTopOf};

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// Region and City down the side with Amount summed, from A3 of a
    /// sheet of its own.
    fn state() -> GridState {
        let mut state = GridState::new(Book::new());
        let rows = [
            ["Region", "City", "Amount"],
            ["North", "Oslo", "10"],
            ["South", "Rome", "20"],
            ["North", "Bergen", "15"],
            ["South", "Bari", "2"],
            ["West", "Cork", "9"],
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

    fn labels(state: &GridState) -> Vec<String> {
        let last = state.book.pivot_tables()[0].range.end.row;
        (3..=last)
            .map(|row| state.display(CellRef::new(row, 0)).unwrap_or_default())
            .collect()
    }

    const FIRST: [&str; 9] = [
        "North",
        "Bergen",
        "Oslo",
        "South",
        "Bari",
        "Rome",
        "West",
        "Cork",
        "Grand Total",
    ];

    #[test]
    fn a_field_is_sorted_and_the_sort_is_one_undo_step() {
        let mut state = state();
        assert_eq!(labels(&state), FIRST);
        let by = |descending, by| Some(PivotSort { descending, by });
        state.sort_pivot_field(0, 0, by(true, None)).unwrap();
        assert_eq!(
            labels(&state),
            [
                "West",
                "Cork",
                "South",
                "Bari",
                "Rome",
                "North",
                "Bergen",
                "Oslo",
                "Grand Total"
            ]
        );
        let total = PivotSortBy {
            data: 0,
            line: Vec::new(),
        };
        state
            .sort_pivot_field(0, 1, by(false, Some(total)))
            .unwrap();
        assert_eq!(labels(&state)[5..8], ["North", "Oslo", "Bergen"]);
        state.undo();
        state.undo();
        assert_eq!(labels(&state), FIRST);
        assert_eq!(state.book.pivot_tables()[0].fields[0].sort, None);
        state.redo();
        assert_eq!(labels(&state)[0], "West");
        assert!(state.sort_pivot_field(0, 2, None).is_err());
    }

    #[test]
    fn the_selected_items_are_kept_or_hidden() {
        let mut state = state();
        // Bergen and Bari, picked with Ctrl.
        let areas = ["A5", "A8"].map(|c| CellRange::new(at(c), at(c)));
        state.select_areas(areas.to_vec(), at("A8"));
        state.hide_selected_pivot_items(false).unwrap();
        let left = [
            "North",
            "Oslo",
            "South",
            "Rome",
            "West",
            "Cork",
            "Grand Total",
        ];
        assert_eq!(labels(&state), left);
        // One of those left alone; the ones hidden before stay so.
        state.select(at("A5"), false);
        state.hide_selected_pivot_items(true).unwrap();
        assert_eq!(labels(&state), ["North", "Oslo", "Grand Total"]);
        // The last item shown cannot go.
        state.select(at("A5"), false);
        assert!(state.hide_selected_pivot_items(false).is_err());
        state.undo();
        assert_eq!(labels(&state), left);
        state.undo();
        assert_eq!(labels(&state), FIRST);
    }

    #[test]
    fn filters_replace_one_another_and_clear() {
        let mut state = state();
        let not_o = PivotLabelTest::Text {
            compare: PivotCompare::NotContains,
            value: "O".to_owned(),
            high: String::new(),
        };
        state.filter_pivot_labels(0, 1, Some(not_o)).unwrap();
        assert_eq!(
            labels(&state),
            ["North", "Bergen", "South", "Bari", "Grand Total"]
        );
        // The highest city of each region, in place of the label filter.
        let top = PivotValueTest::Top {
            top: true,
            of: PivotTopOf::Items,
            count: 1.,
        };
        state.filter_pivot_values(0, 1, Some((0, top))).unwrap();
        assert_eq!(
            labels(&state),
            [
                "North",
                "Bergen",
                "South",
                "Rome",
                "West",
                "Cork",
                "Grand Total"
            ]
        );
        state
            .hide_pivot_items(0, 1, vec!["Rome".to_owned(), "Bari".to_owned()])
            .unwrap();
        assert_eq!(
            labels(&state),
            ["North", "Bergen", "Oslo", "West", "Cork", "Grand Total"]
        );
        let field = &state.book.pivot_tables()[0].fields[1];
        assert!(field.label_filter.is_none() && field.value_filter.is_none());
        state.clear_pivot_filter(0, 1).unwrap();
        assert_eq!(labels(&state), FIRST);
        state.undo();
        assert_eq!(labels(&state).len(), 6);
    }

    /// The Sort buttons order the items once: by the labels on a label, by
    /// the values beside a value.
    #[test]
    fn the_sort_buttons_sort_the_field_at_the_cell() {
        let mut state = state();
        state.select(at("A4"), false);
        state.sort_pivot_by_active(true).unwrap().unwrap();
        assert_eq!(labels(&state)[0], "West");
        // North's cities, on the line of one of them.
        state.undo();
        state.select(at("B5"), false);
        state.sort_pivot_by_active(false).unwrap().unwrap();
        assert_eq!(labels(&state)[..3], ["North", "Oslo", "Bergen"]);
        assert_eq!(state.book.pivot_tables()[0].fields[1].sort, None);
        // The regions, on the line of one.
        state.select(at("B4"), false);
        state.sort_pivot_by_active(false).unwrap().unwrap();
        assert_eq!(labels(&state)[0], "West");
        // Nothing to sort by.
        state.select(at("A3"), false);
        assert!(state.sort_pivot_by_active(false).unwrap().is_err());
        state.select(at("F20"), false);
        assert!(state.sort_pivot_by_active(false).is_none());
    }
}
