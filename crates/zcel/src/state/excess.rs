//! Clearing the formatting nothing needs (Review > Check Performance);
//! `zcel_core`'s `excess.rs` says which that is.

use zcel_core::SheetId;

use super::{Change, FormatStep, GridState};

impl GridState {
    /// Takes the excess formatting off `sheets`, as one undoable step.
    /// Returns how many cells it was on; none when the change was refused.
    pub fn clear_excess(&mut self, sheets: &[SheetId]) -> u64 {
        if !self.commit() || self.refuse_final() {
            return 0;
        }
        let mut cleared = 0;
        let mut steps = Vec::new();
        for &sheet in sheets {
            let found = self.book.excess_formatting(sheet);
            if found.is_empty() {
                continue;
            }
            cleared += found.iter().map(|f| f.count()).sum::<u64>();
            if let Some(was) = self.book.clear_excess(sheet, &found) {
                steps.insert(0, FormatStep::Looks(Box::new(was)));
            }
        }
        if steps.is_empty() {
            return 0;
        }
        self.revision += 1;
        self.push_change(Change {
            formats: Some(FormatStep::Several(steps)),
            ..Change::at(self.view())
        });
        cleared
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, CellRef, Color};

    use super::*;

    #[test]
    fn excess_formatting_of_every_sheet_goes_in_one_step() {
        let mut s = GridState::new(Book::new());
        s.add_sheet();
        let sheets = s.book.sheet_ids();
        let far: CellRef = "D40".parse().unwrap();
        for &sheet in &sheets {
            s.switch_sheet(sheet);
            s.select("A1".parse().unwrap(), false);
            s.type_text("1");
            s.confirm(true);
            s.select(far, false);
            s.set_fill(Some(Color::rgb(0xFF0000)));
        }
        let fills = |s: &GridState| -> Vec<bool> {
            let fill = |sheet: &SheetId| s.book.style_at(*sheet, far).fill.is_some();
            sheets.iter().map(fill).collect()
        };
        assert_eq!(s.clear_excess(&sheets), 2);
        assert_eq!(fills(&s), [false, false]);
        assert_eq!(s.clear_excess(&sheets), 0);
        s.undo();
        assert_eq!(fills(&s), [true, true]);
        s.redo();
        assert_eq!(fills(&s), [false, false]);
        // Marked as final, the workbook stays as it is.
        s.undo();
        s.set_final(true);
        assert_eq!(s.clear_excess(&sheets), 0);
        assert_eq!(fills(&s), [true, true]);
    }
}
