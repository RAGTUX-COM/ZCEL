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
        self.shown_reference(&format!("={sheet}!{cells}"))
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

    /// The watched cells of every sheet, to give
    /// [`GridState::record_watches_since`].
    pub(super) fn watches_as_they_are(&self) -> Vec<(SheetId, Vec<CellRef>)> {
        let sheets = self.book.sheet_ids().into_iter();
        sheets
            .map(|sheet| (sheet, self.book.watches(sheet).to_vec()))
            .collect()
    }

    /// Makes a change to the watches (from `before`) undoable, as part of
    /// the step pushed since the undo stack was `undo_len` long or as a
    /// step of its own. Does nothing if they did not change.
    pub(super) fn record_watches_since(
        &mut self,
        mut before: Vec<(SheetId, Vec<CellRef>)>,
        undo_len: usize,
    ) {
        before.retain(|(sheet, had)| self.book.watches(*sheet) != had.as_slice());
        if before.is_empty() {
            return;
        }
        if self.undo.len() > undo_len
            && let Some(change) = self.undo.last_mut()
        {
            for (sheet, had) in before {
                if !change.watches.iter().any(|(s, _)| *s == sheet) {
                    change.watches.push((sheet, had));
                }
            }
            return;
        }
        self.record_watches(before, self.view());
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
    use zcel_core::Axis;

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

    /// The watched cells as `Sheet!Cell`.
    fn watched(s: &GridState) -> String {
        let rows = s.watches();
        let cells: Vec<String> = rows
            .iter()
            .map(|w| format!("{}!{}", w.sheet_name, w.at))
            .collect();
        cells.join(" ")
    }

    fn select(s: &mut GridState, a: &str, b: &str) {
        s.select(at(a), false);
        s.select(at(b), true);
    }

    /// What `Application.Watches` of Excel 365 held after the same steps,
    /// each undone and done again here.
    #[test]
    fn watches_follow_cells_cut_inserted_and_deleted() {
        let mut s = GridState::new(zcel_core::Book::new());
        for cell in ["B2", "B3", "B4", "D5"] {
            s.set_cell(at(cell), "1").unwrap();
            assert_eq!(s.add_watches(cell), Ok(1));
        }
        fn step(s: &mut GridState, act: impl FnOnce(&mut GridState), excel: &str) {
            let before = watched(s);
            act(s);
            assert_eq!(watched(s), excel);
            s.undo();
            assert_eq!(watched(s), before);
            s.redo();
            assert_eq!(watched(s), excel);
        }
        let cut = |s: &mut GridState, from: &str, to: &str| {
            s.select(at(from), false);
            s.copy(true);
            s.select(at(to), false);
            s.paste(None);
        };
        step(
            &mut s,
            |s| cut(s, "D5", "F8"),
            "Sheet1!B2 Sheet1!B3 Sheet1!B4 Sheet1!F8",
        );
        step(
            &mut s,
            |s| {
                select(s, "A2", "B2");
                s.shift_cells(true, Axis::Rows).unwrap();
            },
            "Sheet1!B3 Sheet1!B4 Sheet1!B5 Sheet1!F8",
        );
        // Deleted cells are watched no longer; those under them move up.
        step(
            &mut s,
            |s| {
                select(s, "B3", "B3");
                s.shift_cells(false, Axis::Rows).unwrap();
            },
            "Sheet1!B3 Sheet1!B4 Sheet1!F8",
        );
        // A cut pasted on a watched cell takes its watch away.
        s.set_cell(at("H1"), "5").unwrap();
        step(&mut s, |s| cut(s, "H1", "B3"), "Sheet1!B4 Sheet1!F8");
        step(&mut s, |s| cut(s, "B4", "F8"), "Sheet1!F8");
        // To another sheet, and a copy takes no watch along.
        step(
            &mut s,
            |s| {
                s.select(at("F8"), false);
                s.copy(false);
                s.select(at("G9"), false);
                s.paste(None);
            },
            "Sheet1!F8",
        );
        let first = s.sheet();
        s.add_sheet();
        let second = s.sheet();
        s.switch_sheet(first);
        step(
            &mut s,
            |s| {
                s.select(at("F8"), false);
                s.copy(true);
                s.switch_sheet(second);
                s.select(at("H8"), false);
                s.paste(None);
            },
            "Sheet2!H8",
        );
    }

    #[test]
    fn a_watch_on_an_empty_cell_past_the_others_shifts_too() {
        let mut s = GridState::new(zcel_core::Book::new());
        s.set_cell(at("B2"), "1").unwrap();
        s.add_watches("B50").unwrap();
        s.add_watches("C50").unwrap();
        select(&mut s, "B1", "B1");
        s.shift_cells(true, Axis::Rows).unwrap();
        assert_eq!(watched(&s), "Sheet1!B51 Sheet1!C50");
        s.undo();
        assert_eq!(watched(&s), "Sheet1!B50 Sheet1!C50");
    }
}
