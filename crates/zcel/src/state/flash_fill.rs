//! Flash Fill on the grid: the examples typed in the active cell's
//! column and the cells beside them, and the rest of the column filled as
//! one undoable step ([`zcel_core::flash_fill`]).

use zcel_core::{CellInput, CellRange, CellRef, SheetId};

use super::GridState;

const NO_PATTERN: &str = "zcel saw no pattern to fill this column by. Type an example or two \
                          beside the data, and try again from the cell under them.";
const ONE_COLUMN: &str = "Flash Fill works on one column. Select a cell in the column to fill.";

impl GridState {
    /// Fills the empty cells of the active cell's column from the filled
    /// ones and the columns beside it: down the list the cell is in, or
    /// in the cells selected when there are several.
    pub fn try_flash_fill(&mut self) -> Result<(), &'static str> {
        if !self.commit() {
            return Ok(());
        }
        let selection = self.selection();
        if self.several_areas() || selection.cols() > 1 {
            return Err(ONE_COLUMN);
        }
        let (sheet, col) = (self.sheet, selection.start.col);
        let table = self.book.table_at(sheet, self.active());
        let mut list = match table.and_then(|t| t.data_range()) {
            Some(rows) => rows,
            None => self.book.current_region(sheet, self.active()),
        };
        if table.is_none() && self.book.has_header_row(sheet, list, col) {
            list.start.row += 1;
        }
        if list.cols() < 2 || !(list.start.col..=list.end.col).contains(&col) {
            return Err(NO_PATTERN);
        }
        let edits = self.flash_edits(sheet, list, col).or_else(|| {
            // The first row may be headings that look like the rest.
            let below = CellRef::new(list.start.row + 1, list.start.col);
            let headed = table.is_none()
                && below.row < list.end.row
                && self
                    .book
                    .get(sheet, CellRef::new(list.start.row, col))
                    .is_some();
            headed
                .then(|| self.flash_edits(sheet, CellRange::new(below, list.end), col))
                .flatten()
        });
        let mut edits = edits.ok_or(NO_PATTERN)?;
        if selection.rows() > 1 {
            edits.retain(|(_, at, _)| selection.contains(*at));
        }
        // Rows that are hidden, by hand or by a filter, are left as they
        // are, as Excel leaves them.
        edits.retain(|(_, at, _)| !self.book.is_row_hidden(sheet, at.row));
        if edits.is_empty() {
            return Err(NO_PATTERN);
        }
        self.apply_inputs_with(edits, None);
        Ok(())
    }

    fn flash_edits(
        &self,
        sheet: SheetId,
        list: CellRange,
        col: u32,
    ) -> Option<Vec<(SheetId, CellRef, CellInput)>> {
        let shown = |row: u32, col: u32| {
            let at = CellRef::new(row, col);
            self.book.display(sheet, at).unwrap_or_default()
        };
        let lines = list.start.row..=list.end.row;
        let examples: Vec<Option<String>> = lines
            .clone()
            .map(|row| {
                let at = CellRef::new(row, col);
                self.book.get(sheet, at).map(|_| shown(row, col))
            })
            .collect();
        if examples.iter().all(Option::is_none) {
            return None;
        }
        let rows: Vec<Vec<String>> = lines
            .clone()
            .map(|row| {
                (list.start.col..=list.end.col)
                    .filter(|c| *c != col)
                    .map(|c| shown(row, c))
                    .collect()
            })
            .collect();
        let made = zcel_core::flash_fill(&rows, &examples)?;
        let edits = lines.zip(made).filter_map(|(row, text)| {
            let text = text.filter(|t| !t.is_empty())?;
            // Entered as if typed, but never as a formula.
            let formula =
                text.starts_with(['=', '\'', '+', '-', '@']) && text.parse::<f64>().is_err();
            let at = CellRef::new(row, col);
            let input = match formula {
                true => CellInput::text(&text),
                false => self.book.placed_into(sheet, at, &text),
            };
            Some((sheet, at, input))
        });
        Some(edits.collect())
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::Book;

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state(cells: &[(&str, &str)], active: &str) -> GridState {
        let mut s = GridState::new(Book::new());
        for (cell, input) in cells {
            s.set_cell(at(cell), input).unwrap();
        }
        s.select(at(active), false);
        s
    }

    fn column(s: &GridState, cells: [&str; 3]) -> [String; 3] {
        cells.map(|c| s.input(at(c)).unwrap_or_default().into_owned())
    }

    const NAMES: [(&str, &str); 4] = [
        ("A1", "Ada Lovelace"),
        ("A2", "Grace Hopper"),
        ("A3", "Alan Turing"),
        ("B1", "Ada"),
    ];

    #[test]
    fn a_column_is_filled_from_its_example_in_one_step() {
        let mut s = state(&NAMES, "B2");
        assert_eq!(s.try_flash_fill(), Ok(()));
        assert_eq!(column(&s, ["B1", "B2", "B3"]), ["Ada", "Grace", "Alan"]);
        s.undo();
        assert_eq!(column(&s, ["B1", "B2", "B3"]), ["Ada", "", ""]);
        // Again from the example itself, and to the selection's end.
        s.select(at("B1"), false);
        s.select(at("B2"), true);
        assert_eq!(s.try_flash_fill(), Ok(()));
        assert_eq!(column(&s, ["B1", "B2", "B3"]), ["Ada", "Grace", ""]);
    }

    /// Excel, with row 2 hidden, fills rows 1 and 3 and leaves 2 empty.
    #[test]
    fn a_hidden_row_is_not_filled() {
        let mut s = state(&NAMES, "B3");
        let sheet = s.sheet();
        s.book.set_row_hidden(sheet, 1, true);
        assert_eq!(s.try_flash_fill(), Ok(()));
        assert_eq!(column(&s, ["B1", "B2", "B3"]), ["Ada", "", "Alan"]);
    }

    #[test]
    fn headings_are_not_examples() {
        let cells = [
            ("A1", "Name"),
            ("B1", "First"),
            ("A2", "Ada Lovelace"),
            ("A3", "Grace Hopper"),
            ("A4", "Alan Turing"),
            ("B2", "Ada"),
        ];
        let mut s = state(&cells, "B3");
        assert_eq!(s.try_flash_fill(), Ok(()));
        assert_eq!(column(&s, ["B1", "B3", "B4"]), ["First", "Grace", "Alan"]);
    }

    #[test]
    fn nothing_is_filled_without_a_pattern() {
        let mut s = state(&NAMES, "B2");
        s.set_cell(at("B1"), "Lovela").unwrap();
        assert_eq!(s.try_flash_fill(), Err(NO_PATTERN));
        s.select(at("F9"), false);
        assert_eq!(s.try_flash_fill(), Err(NO_PATTERN));
        s.select(at("A1"), false);
        s.select(at("B3"), true);
        assert_eq!(s.try_flash_fill(), Err(ONE_COLUMN));
        assert_eq!(column(&s, ["B1", "B2", "B3"]), ["Lovela", "", ""]);
    }

    #[test]
    fn what_is_filled_is_never_a_formula() {
        let cells = [("A1", "x: =B9"), ("A2", "y: =C9"), ("B1", "'=B9")];
        let mut s = state(&cells, "B2");
        assert_eq!(s.try_flash_fill(), Ok(()));
        assert_eq!(s.display(at("B2")).as_deref(), Some("=C9"));
    }
}
