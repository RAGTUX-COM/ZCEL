//! Find and replace on the grid: going to matches, and replacing as
//! undoable steps.

use zcel_core::{Found, Search, Within};

use super::GridState;

/// What a replace did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Replaced {
    /// Cells whose input changed.
    pub cells: usize,
    /// Matching cells left alone because the result would not parse.
    pub invalid: usize,
}

impl GridState {
    /// The active cell, as a place to search from.
    pub fn here(&self) -> Found {
        Found {
            sheet: self.sheet,
            at: self.active,
        }
    }

    /// The current sheet, or the whole book.
    pub fn search_scope(&self, all_sheets: bool) -> Within {
        if all_sheets {
            Within::Book
        } else {
            Within::Sheet(self.sheet)
        }
    }

    /// Selects a match, switching sheets if need be, and scrolls it into
    /// view. Returns `false` when an edit in progress could not be
    /// committed, leaving everything where it was.
    pub fn go_to(&mut self, found: Found) -> bool {
        if !self.commit() {
            return false;
        }
        self.switch_sheet(found.sheet);
        if self.sheet != found.sheet {
            return false;
        }
        self.select(found.at, false);
        self.scroll_into_view(found.at);
        true
    }

    /// Goes to the next match after the active cell (or the one before
    /// it), wrapping around and skipping rows a filter (or the file) hides.
    /// Returns it, or `None` when nothing visible matches.
    pub fn find_step(&mut self, search: &Search, within: Within, forward: bool) -> Option<Found> {
        let hidden = |book: &zcel_core::Book, f: Found| book.is_row_hidden(f.sheet, f.at.row);
        let first = search.find_next(&self.book, within, self.here(), forward)?;
        let mut found = first;
        while hidden(&self.book, found) {
            found = search.find_next(&self.book, within, found, forward)?;
            if found == first {
                return None;
            }
        }
        self.go_to(found).then_some(found)
    }

    /// Replaces the matches in the active cell's input, when it has any,
    /// as one undoable step, then goes to the next match.
    pub fn replace_current(&mut self, search: &Search, within: Within, with: &str) -> Replaced {
        if !self.commit() {
            return Replaced::default();
        }
        let (sheet, at) = (self.sheet, self.active);
        let mut done = Replaced::default();
        match search.replacement(&self.book, sheet, at, with) {
            Some(Ok(new)) if Some(new.as_str()) != self.input(at).as_deref() => {
                self.clip = None;
                self.apply_entry(vec![(sheet, at, new.into())], None);
                done.cells = 1;
            }
            Some(Err(_)) => done.invalid = 1,
            _ => {}
        }
        self.find_step(search, within, true);
        done
    }

    /// Replaces every match `within`, as one undoable step. Matches whose
    /// replacement would be a formula that does not parse are left alone.
    /// In a group, the sheet shown stands for all of its sheets.
    pub fn replace_all(&mut self, search: &Search, within: Within, with: &str) -> Replaced {
        if !self.commit() {
            return Replaced::default();
        }
        let mut places = vec![within];
        if matches!(within, Within::Sheet(sheet) if sheet == self.sheet) {
            places.extend(self.group_others().into_iter().map(Within::Sheet));
        }
        let (mut edits, mut done) = (Vec::new(), Replaced::default());
        for within in places {
            let mut found = search.replacements(&self.book, within, with);
            done.invalid += found.invalid.len();
            edits.append(&mut found.edits);
        }
        done.cells = edits.len();
        if done.cells > 0 {
            self.clip = None;
            let edits = edits.into_iter().map(|(s, at, new)| (s, at, new.into()));
            self.apply_entry(edits.collect(), None);
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Book, CellRef, SearchOptions};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state() -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_viewport(10. * crate::state::DEFAULT_ROW_H, 500.);
        s
    }

    fn search(query: &str) -> Search {
        Search::new(query, SearchOptions::default()).unwrap()
    }

    #[test]
    fn steps_over_matches_in_hidden_rows() {
        let mut s = state();
        let sheet = s.sheet();
        for cell in ["A1", "A2", "A3"] {
            s.set_cell(at(cell), "x").unwrap();
        }
        s.book.set_row_hidden(sheet, 1, true);
        let x = search("x");
        let within = s.search_scope(false);
        assert_eq!(s.find_step(&x, within, true).map(|f| f.at), Some(at("A3")));
        assert_eq!(s.find_step(&x, within, false).map(|f| f.at), Some(at("A1")));
        s.book.set_row_hidden(sheet, 0, true);
        s.book.set_row_hidden(sheet, 2, true);
        assert_eq!(s.find_step(&x, within, true), None, "all hidden");
    }

    #[test]
    fn steps_to_matches_on_other_sheets_and_scrolls_to_them() {
        let mut s = state();
        let first = s.sheet();
        s.set_cell(at("A1"), "apple").unwrap();
        s.set_cell(at("B40"), "Pineapple").unwrap();
        s.add_sheet();
        let second = s.sheet();
        s.set_cell(at("C3"), "apples").unwrap();
        s.switch_sheet(first);

        let apple = search("apple");
        let book = s.search_scope(true);
        assert_eq!(
            s.find_step(&apple, book, true).map(|f| f.at),
            Some(at("B40"))
        );
        assert_eq!(s.active(), at("B40"));
        assert!(s.origin().row > 0, "scrolled down to the match");
        s.find_step(&apple, book, true);
        assert_eq!((s.sheet(), s.active()), (second, at("C3")));
        s.find_step(&apple, book, true);
        assert_eq!((s.sheet(), s.active()), (first, at("A1")));
        s.find_step(&apple, book, false);
        assert_eq!((s.sheet(), s.active()), (second, at("C3")));

        // Within one sheet the search stays on it.
        let sheet = s.search_scope(false);
        s.find_step(&apple, sheet, true);
        assert_eq!((s.sheet(), s.active()), (second, at("C3")));
        assert_eq!(s.find_step(&search("pear"), sheet, true), None);
    }

    #[test]
    fn replace_all_is_one_undo_step() {
        let mut s = state();
        for (cell, input) in [("A1", "cat"), ("A2", "Cat nap"), ("A3", "=LEN(\"cat\")")] {
            s.set_cell(at(cell), input).unwrap();
        }
        let within = s.search_scope(false);
        let done = s.replace_all(&search("cat"), within, "dog");
        assert_eq!(
            done,
            Replaced {
                cells: 3,
                invalid: 0
            }
        );
        assert_eq!(s.input(at("A2")).as_deref(), Some("dog nap"));
        assert_eq!(s.input(at("A3")).as_deref(), Some("=LEN(\"dog\")"));
        s.undo();
        assert_eq!(s.input(at("A1")).as_deref(), Some("cat"));
        assert_eq!(s.input(at("A3")).as_deref(), Some("=LEN(\"cat\")"));
        assert!(!s.can_undo());

        // A replacement that would break a formula is skipped and counted.
        let done = s.replace_all(&search("\""), within, "(");
        assert_eq!(
            done,
            Replaced {
                cells: 0,
                invalid: 1
            }
        );
        assert_eq!(s.input(at("A3")).as_deref(), Some("=LEN(\"cat\")"));
        assert!(!s.can_undo());
    }

    #[test]
    fn replace_changes_the_active_match_then_moves_on() {
        let mut s = state();
        for (cell, input) in [("A1", "one"), ("B2", "one more"), ("C3", "none")] {
            s.set_cell(at(cell), input).unwrap();
        }
        let one = search("one");
        let within = s.search_scope(false);
        s.select(at("B1"), false);
        // Not on a match: Replace only finds the next one.
        assert_eq!(s.replace_current(&one, within, "1"), Replaced::default());
        assert_eq!(s.active(), at("B2"));
        assert_eq!(s.replace_current(&one, within, "1").cells, 1);
        assert_eq!(s.input(at("B2")).as_deref(), Some("1 more"));
        assert_eq!(s.active(), at("C3"));
        s.replace_current(&one, within, "1");
        assert_eq!(s.input(at("C3")).as_deref(), Some("n1"));
        assert_eq!(s.active(), at("A1"), "wraps around");
        s.undo();
        assert_eq!(s.input(at("C3")).as_deref(), Some("none"));
        assert_eq!(s.input(at("B2")).as_deref(), Some("1 more"));
    }
}
