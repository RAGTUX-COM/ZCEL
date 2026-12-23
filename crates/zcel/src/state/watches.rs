//! The Watch Window's cells: which are watched is the book's
//! (`zcel_core/src/book/watches.rs`); here are the rows the window
//! lists for them, on every sheet, and its commands. Adding and
//! deleting watches change the book, so each is a step to undo.

use zcel_core::formula::quote_sheet_name;
use zcel_core::{CellRange, CellRef, SheetId, column_name};

use super::{Change, GridState};

/// The most cells one Add Watch takes: each is a row of the window.
const MAX_ADDED: u64 = 1_000;

/// A row of the Watch Window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watch {
    pub sheet: SheetId,
    pub at: CellRef,
    /// The sheet's name.
    pub sheet_name: String,
    /// The name defined for the cell, or nothing.
    pub name: String,
    /// The value as the cell shows it.
    pub value: String,
    /// The cell's formula with its `=`, or nothing.
    pub formula: String,
}

impl GridState {
    /// The watched cells of every sheet, sheet by sheet in the order
    /// they were added.
    pub fn watches(&self) -> Vec<Watch> {
        let mut rows = Vec::new();
        for sheet in self.book.sheet_ids() {
            for &at in self.book.watches(sheet) {
                let formula = self
                    .book
                    .input(sheet, at)
                    .filter(|input| input.starts_with('='))
                    .map(|input| input.into_owned());
                let named = self.book.name_for_range(sheet, CellRange::single(at));
                rows.push(Watch {
                    sheet,
                    at,
                    sheet_name: self.book.sheet_name(sheet).to_owned(),
                    name: named.unwrap_or_default().to_owned(),
                    value: self.book.display(sheet, at).unwrap_or_default(),
                    formula: formula.unwrap_or_default(),
                });
            }
        }
        rows
    }

    /// What Add Watch offers to watch: the selection, as Excel writes it
    /// (`=Sheet1!$B$2:$C$4`).
    pub fn watch_reference(&self) -> String {
        let cell = |at: CellRef| format!("${}${}", column_name(at.col), at.row + 1);
        let selection = self.selection();
        let cells = if selection.is_single() {
            cell(selection.start)
        } else {
            format!("{}:{}", cell(selection.start), cell(selection.end))
        };
        let sheet = quote_sheet_name(self.book.sheet_name(self.sheet));
        format!("={sheet}!{cells}")
    }

    /// Add Watch: watches every cell `text` stands for, a reference or
    /// a name of cells, on its sheet. The cells watched already stay as
    /// they are. Says how many were added.
    pub fn add_watches(&mut self, text: &str) -> Result<usize, String> {
        let text = text.trim();
        let text = text.strip_prefix('=').unwrap_or(text);
        if !self.commit() {
            return Ok(0);
        }
        let Some((sheet, range)) = self.reference_target(text).1 else {
            return Err("Reference isn't valid.".to_owned());
        };
        let cells = u64::from(range.rows()) * u64::from(range.cols());
        if cells > MAX_ADDED {
            return Err(format!(
                "zcel watches at most {MAX_ADDED} cells added at once. Select fewer cells."
            ));
        }
        let before = self.book.watches(sheet).to_vec();
        let mut watched = before.clone();
        for row in range.start.row..=range.end.row {
            for col in range.start.col..=range.end.col {
                let at = CellRef::new(row, col);
                if !watched.contains(&at) {
                    watched.push(at);
                }
            }
        }
        let added = watched.len() - before.len();
        if added > 0 {
            let view = self.view();
            self.book.set_watches(sheet, watched);
            self.record_watches(vec![(sheet, before)], view);
        }
        Ok(added)
    }

    /// Delete Watch: the cells are watched no longer, as one step.
    pub fn delete_watches(&mut self, cells: &[(SheetId, CellRef)]) {
        let view = self.view();
        let mut before = Vec::new();
        for sheet in self.book.sheet_ids() {
            let had = self.book.watches(sheet);
            let kept: Vec<CellRef> = had
                .iter()
                .copied()
                .filter(|at| !cells.contains(&(sheet, *at)))
                .collect();
            if kept.len() != had.len() {
                before.push((sheet, self.book.set_watches(sheet, kept)));
            }
        }
        if !before.is_empty() {
            self.record_watches(before, view);
        }
    }

    fn record_watches(&mut self, before: Vec<(SheetId, Vec<CellRef>)>, view: super::View) {
        self.revision += 1;
        self.push_change(Change {
            watches: before,
            ..Change::at(view)
        });
    }

    /// Goes to a watched cell, on its sheet, as a double-click on its
    /// row does.
    pub fn go_to_watch(&mut self, sheet: SheetId, at: CellRef) {
        if !self.book.contains_sheet(sheet) || !self.commit() {
            return;
        }
        self.switch_sheet(sheet);
        self.select_range(CellRange::single(at));
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::state;
    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// The rows as `Sheet!Cell name value formula`.
    fn rows(s: &GridState) -> Vec<String> {
        s.watches()
            .iter()
            .map(|w| {
                format!(
                    "{}!{} [{}] [{}] [{}]",
                    w.sheet_name, w.at, w.name, w.value, w.formula
                )
            })
            .collect()
    }

    #[test]
    fn watches_list_their_cells_as_they_change_and_are_undone() {
        let mut s = state();
        let first = s.sheet();
        let sheet = s.book.sheet_name(first).to_owned();
        s.set_cell(at("F1"), "5").unwrap();
        s.set_cell(at("F2"), "=F1*2").unwrap();
        s.define_name("Rate", None, &format!("{sheet}!$F$1"))
            .unwrap();
        s.select(at("F1"), false);
        s.select(at("F2"), true);
        assert_eq!(s.watch_reference(), format!("={sheet}!$F$1:$F$2"));
        let reference = s.watch_reference();
        assert_eq!(s.add_watches(&reference), Ok(2));
        assert_eq!(
            rows(&s),
            [
                format!("{sheet}!F1 [Rate] [5] []"),
                format!("{sheet}!F2 [] [10] [=F1*2]"),
            ]
        );
        // Watched once, however often it is added.
        assert_eq!(s.add_watches("F2"), Ok(0));
        assert_eq!(
            s.add_watches("nowhere at all"),
            Err("Reference isn't valid.".to_owned())
        );
        assert!(s.add_watches("A:A").is_err());
        // The value follows the cell, from any sheet.
        s.set_cell(at("F1"), "7").unwrap();
        s.add_sheet();
        s.set_cell(at("B2"), "=1+1").unwrap();
        assert_eq!(s.add_watches("B2"), Ok(1));
        let other = s.book.sheet_name(s.sheet()).to_owned();
        assert_eq!(
            rows(&s),
            [
                format!("{sheet}!F1 [Rate] [7] []"),
                format!("{sheet}!F2 [] [14] [=F1*2]"),
                format!("{other}!B2 [] [2] [=1+1]"),
            ]
        );
        // A double-click on a row goes to its cell.
        s.go_to_watch(first, at("F2"));
        assert_eq!((s.sheet(), s.active()), (first, at("F2")));
        // Deleting is one step, over sheets.
        let second = s.book.sheet_ids()[1];
        s.delete_watches(&[(first, at("F1")), (second, at("B2"))]);
        assert_eq!(rows(&s), [format!("{sheet}!F2 [] [14] [=F1*2]")]);
        s.undo();
        assert_eq!(rows(&s).len(), 3);
        s.redo();
        assert_eq!(rows(&s).len(), 1);
        s.undo();
        s.undo();
        assert_eq!(rows(&s).len(), 2);
    }
}
