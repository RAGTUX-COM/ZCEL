//! Cells dragged between others with Shift, or dropped with one of the
//! Shift choices of the menu a drag with the right button ends in: room is
//! made for them where they are dropped. Cells moved within their own
//! columns (rows, going right) leave no gap behind; moved to others they
//! leave empty cells.

use zcel_core::formula::quote_sheet_name;
use zcel_core::{Axis, CellRange, CellRef, MAX_COLS, MAX_ROWS};

use super::{GridState, PasteSpecial, SizeStep};

const TORN: &str = "Cells can't be put between some of their own";

/// First and last line of `range` along `axis`, and its lanes across.
fn spans(range: CellRange, axis: Axis) -> ((u32, u32), (u32, u32)) {
    let rows = (range.start.row, range.end.row);
    let cols = (range.start.col, range.end.col);
    match axis {
        Axis::Rows => (rows, cols),
        Axis::Cols => (cols, rows),
    }
}

/// `range` moved by `by` lines along `axis`.
fn shifted(range: CellRange, axis: Axis, by: i64) -> CellRange {
    let to = |at: CellRef| match axis {
        Axis::Rows => at.offset(by, 0),
        Axis::Cols => at.offset(0, by),
    };
    CellRange::new(to(range.start), to(range.end))
}

/// What the menu does that a drag of cells with the right button ends in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DropAs {
    Move,
    Copy,
    Values,
    Formats,
    Link,
    Hyperlink,
    /// Between the cells there, which move down or right.
    Insert {
        axis: Axis,
        copy: bool,
    },
}

impl GridState {
    /// Drops the selection with its first cell at `to` as `how` says, as
    /// one undoable step. The clipboard is left as it was.
    pub fn drop_as(&mut self, to: CellRef, how: DropAs) -> Result<(), String> {
        if !self.commit() {
            return Ok(());
        }
        let special = match how {
            DropAs::Insert { axis, copy } => return self.insert_dragged(to, axis, copy),
            DropAs::Move | DropAs::Copy => {
                let result = self.move_selection(to, how == DropAs::Copy);
                return result.map_err(|e| e.to_string());
            }
            DropAs::Hyperlink => {
                let source = self.selection();
                let sheet = quote_sheet_name(self.book.sheet_name(self.sheet));
                let text = self.display(source.start);
                self.select_alone(to);
                return self.set_hyperlink(&format!("#{sheet}!{source}"), text.as_deref());
            }
            DropAs::Values => Some(PasteSpecial::values()),
            DropAs::Formats => Some(PasteSpecial::formats()),
            DropAs::Link => None,
        };
        let saved = self.clip.take();
        self.copy_range(self.selection(), false);
        let clip = self.clip.take();
        self.select_alone(to);
        let result = match (special, &clip) {
            (Some(special), _) => self
                .try_paste_from(clip, None, &special)
                .map_err(|e| e.to_string()),
            (None, Some(clip)) => {
                self.paste_link(clip);
                Ok(())
            }
            (None, None) => Ok(()),
        };
        self.clip = saved;
        result
    }

    /// Where the selection would go in, dropped with its first cell at
    /// `to`; `None` past the end of the sheet, for whole rows and columns
    /// put in across, or where nothing would change.
    pub fn insertion_at(&self, to: CellRef, axis: Axis, copy: bool) -> Option<CellRange> {
        let source = self.selection();
        let crosswise = match axis {
            Axis::Rows => source.is_whole_columns(),
            Axis::Cols => source.is_whole_rows(),
        };
        if crosswise
            || u64::from(to.row) + u64::from(source.rows()) > u64::from(MAX_ROWS)
            || u64::from(to.col) + u64::from(source.cols()) > u64::from(MAX_COLS)
        {
            return None;
        }
        let end = to.offset(i64::from(source.rows()) - 1, i64::from(source.cols()) - 1);
        let landing = CellRange::new(to, end);
        let ((first, last), lanes) = spans(source, axis);
        let ((at, _), into) = spans(landing, axis);
        let shares = lanes.0 <= into.1 && into.0 <= lanes.1;
        let inside = shares && first < at && at <= last;
        let stays = !copy && lanes == into && (at == first || at == last + 1);
        (!inside && !stays).then_some(landing)
    }

    /// Moves the selection, or with `copy` copies it, to between the cells
    /// at `to`, those there moving down or right. One undoable step.
    pub fn insert_dragged(&mut self, to: CellRef, axis: Axis, copy: bool) -> Result<(), String> {
        if !self.commit() || self.refuse_final() || self.refuse_several_areas() {
            return Ok(());
        }
        let source = self.selection();
        let Some(landing) = self.insertion_at(to, axis, copy) else {
            return Ok(());
        };
        let ((first, last), lanes) = spans(source, axis);
        let ((at, _), into) = spans(landing, axis);
        let count = i64::from(last - first) + 1;
        let same = lanes == into;
        if !same && lanes.0 <= into.1 && into.0 <= lanes.1 && at <= first {
            return Err(TORN.to_owned());
        }
        let lines = match axis {
            Axis::Rows => source.is_whole_rows(),
            Axis::Cols => source.is_whole_columns(),
        };
        let sheet = self.sheet;
        let heights: Vec<_> = match lines && axis == Axis::Rows {
            true => (source.start.row..=source.end.row)
                .map(|row| self.book.row_height(sheet, row))
                .collect(),
            false => Vec::new(),
        };
        let widths: Vec<_> = match lines && axis == Axis::Cols {
            true => (source.start.col..=source.end.col)
                .map(|col| self.book.col_width_setting(sheet, col))
                .collect(),
            false => Vec::new(),
        };
        let mut why = None;
        self.as_part(|s| {
            s.one_step(|s| {
                let mut shift = |s: &mut Self, range: CellRange, insert: bool| {
                    s.select_range(range);
                    let result = match (lines, insert) {
                        (true, true) => s.insert_lines(axis).map_err(|e| e.to_string()),
                        (true, false) => s.delete_lines(axis).map_err(|e| e.to_string()),
                        (false, _) => s.shift_cells(insert, axis).map_err(str::to_owned),
                    };
                    why = result.err();
                    why.is_none()
                };
                if !shift(s, landing, true) {
                    return false;
                }
                let pushed = same && at <= first;
                let from = shifted(source, axis, if pushed { count } else { 0 });
                s.select_range(from);
                if let Err(e) = s.move_selection(landing.start, copy) {
                    why = Some(e.to_string());
                    return false;
                }
                if !heights.is_empty() {
                    let had = s.put_heights(landing, |i| heights[i]);
                    s.record_size(SizeStep::Rows(had, None));
                }
                if !widths.is_empty() {
                    let had = s.put_widths(landing, |i| widths[i]);
                    s.record_size(SizeStep::Cols(had));
                }
                let mut now = landing;
                if !copy && same {
                    // The gap they leave is closed.
                    let mut close = |s: &mut Self| {
                        s.select_range(from);
                        let result = match lines {
                            true => s.delete_lines(axis).map_err(|e| e.to_string()),
                            false => s.shift_cells(false, axis).map_err(str::to_owned),
                        };
                        why = result.err();
                        why.is_none()
                    };
                    if !close(s) {
                        return false;
                    }
                    if !pushed {
                        now = shifted(landing, axis, -count);
                    }
                }
                s.select_range(now);
                true
            })
        });
        why.map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::Book;

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// A1:A5 hold a to e and B1:B5 1 to 5; D1 adds up B1:B5.
    fn state() -> GridState {
        let mut s = GridState::new(Book::new());
        for (row, text) in ["a", "b", "c", "d", "e"].into_iter().enumerate() {
            let row = row as u32;
            s.set_cell(CellRef::new(row, 0), text).unwrap();
            let number = (row + 1).to_string();
            s.set_cell(CellRef::new(row, 1), &number).unwrap();
        }
        s.set_cell(at("D1"), "=SUM(B1:B5)").unwrap();
        s.set_cell(at("D2"), "=B2").unwrap();
        s
    }

    fn column(s: &GridState, col: u32) -> String {
        (0..7)
            .map(|row| {
                s.input(CellRef::new(row, col))
                    .map_or("-".into(), |i| i.into_owned())
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn select(s: &mut GridState, range: &str) {
        let (a, b) = range.split_once(':').unwrap_or((range, range));
        s.select(at(a), false);
        s.select(at(b), true);
    }

    #[test]
    fn cells_move_between_others_and_close_the_gap() {
        for (range, to, a, b, selected) in [
            // Down past c, and up before a.
            ("A2:B2", "A4", "a c b d e - -", "1 3 2 4 5 - -", "A3:B3"),
            ("A4:B5", "A1", "d e a b c - -", "4 5 1 2 3 - -", "A1:B2"),
            // One column alone.
            ("A2", "A6", "a c d e b - -", "1 2 3 4 5 - -", "A5"),
        ] {
            let mut s = state();
            select(&mut s, range);
            let undo = s.undo_len();
            s.insert_dragged(at(to), Axis::Rows, false).unwrap();
            assert_eq!(
                (column(&s, 0), column(&s, 1)),
                (a.into(), b.into()),
                "{range}"
            );
            assert_eq!(s.selection().to_string(), selected);
            assert_eq!(s.undo_len(), undo + 1);
            assert_eq!(s.display(at("D2")).as_deref(), Some("2"), "{range}");
            s.undo();
            assert_eq!(column(&s, 0), "a b c d e - -");
            assert_eq!(s.input(at("D1")).as_deref(), Some("=SUM(B1:B5)"));
            assert_eq!(s.input(at("D2")).as_deref(), Some("=B2"));
        }
    }

    #[test]
    fn a_copy_makes_room_and_leaves_its_source() {
        let mut s = state();
        select(&mut s, "A4:B4");
        s.insert_dragged(at("A2"), Axis::Rows, true).unwrap();
        assert_eq!(column(&s, 0), "a d b c d e -");
        assert_eq!(column(&s, 1), "1 4 2 3 4 5 -");
        assert_eq!(s.selection().to_string(), "A2:B2");
        s.undo();
        assert_eq!(column(&s, 0), "a b c d e - -");
        // To the right, in rows of its own.
        select(&mut s, "A1");
        s.insert_dragged(at("B2"), Axis::Cols, true).unwrap();
        assert_eq!(s.input(at("B2")).as_deref(), Some("a"));
        assert_eq!(s.input(at("C2")).as_deref(), Some("2"));
        assert_eq!(s.input(at("A1")).as_deref(), Some("a"));
    }

    #[test]
    fn a_drop_brings_values_formats_or_links() {
        for (how, input, bold) in [
            (DropAs::Copy, "=E2", true),
            (DropAs::Values, "2", false),
            (DropAs::Formats, "", true),
            (DropAs::Link, "=$D$2", false),
            (DropAs::Hyperlink, "2", false),
        ] {
            let mut s = state();
            select(&mut s, "D2");
            s.toggle_font(crate::state::FontToggle::Bold);
            let undo = s.undo_len();
            s.drop_as(at("G2"), how).unwrap();
            let got = s.input(at("G2")).unwrap_or_default().into_owned();
            assert_eq!(got, input, "{how:?}");
            assert_eq!(s.style_at(at("G2")).bold, bold, "{how:?}");
            let linked = s.hyperlink_at(at("G2")).is_some();
            assert_eq!(linked, how == DropAs::Hyperlink);
            assert_eq!(s.undo_len(), undo + 1);
            assert_eq!(s.input(at("D2")).as_deref(), Some("=B2"));
        }
    }

    #[test]
    fn whole_rows_take_their_height_along() {
        let mut s = state();
        s.select_rows(4, false);
        s.set_row_height_text("40").unwrap();
        s.insert_dragged(at("A2"), Axis::Rows, false).unwrap();
        assert_eq!(column(&s, 0), "a e b c d - -");
        assert_eq!(
            s.selection().to_string(),
            CellRange::rows_span(1, 1).to_string()
        );
        let height = |s: &GridState, row| s.book.row_height(s.sheet, row).is_some();
        assert!(height(&s, 1) && !height(&s, 4) && !height(&s, 5));
        s.undo();
        assert!(height(&s, 4) && !height(&s, 1));
        assert_eq!(column(&s, 0), "a b c d e - -");
    }

    #[test]
    fn dropped_where_they_are_nothing_moves() {
        let mut s = state();
        select(&mut s, "A2:A3");
        let undo = s.undo_len();
        for to in ["A2", "A3", "A4"] {
            assert_eq!(s.insertion_at(at(to), Axis::Rows, false), None, "{to}");
            s.insert_dragged(at(to), Axis::Rows, false).unwrap();
        }
        // Whole rows do not go in from the left.
        s.select_rows(1, false);
        assert_eq!(s.insertion_at(at("A4"), Axis::Cols, false), None);
        assert_eq!(s.undo_len(), undo);
        // Only some of the columns they lie in would move down.
        select(&mut s, "A4:B4");
        assert!(s.insert_dragged(at("B2"), Axis::Rows, false).is_err());
        assert_eq!(s.undo_len(), undo);
        assert_eq!(column(&s, 0), "a b c d e - -");
    }

    /// What reads the cells dragged, or those that make room, goes with
    /// them.
    #[test]
    fn all_that_refers_to_the_cells_follows_them() {
        let mut s = state();
        s.set_cell(at("E1"), "=B2+B3").unwrap();
        s.set_cell(at("E2"), "=SUM(B2:B3)").unwrap();
        s.define_name("two", None, "=Sheet1!$B$2").unwrap();
        s.set_cell(at("E3"), "=two*10").unwrap();
        select(&mut s, "A2:B2");
        s.insert_dragged(at("A5"), Axis::Rows, false).unwrap();
        assert_eq!(column(&s, 1), "1 3 4 2 5 - -");
        assert_eq!(s.input(at("E1")).as_deref(), Some("=B4+B2"));
        assert_eq!(s.input(at("D1")).as_deref(), Some("=SUM(B1:B5)"));
        assert_eq!(s.input(at("D2")).as_deref(), Some("=B4"));
        assert_eq!(s.display(at("E3")).as_deref(), Some("20"));
        s.undo();
        assert_eq!(s.input(at("E1")).as_deref(), Some("=B2+B3"));
        assert_eq!(s.input(at("E2")).as_deref(), Some("=SUM(B2:B3)"));
        assert_eq!(s.display(at("E3")).as_deref(), Some("20"));
        s.redo();
        assert_eq!(s.input(at("E1")).as_deref(), Some("=B4+B2"));
        // Whole rows, up.
        s.select_rows(4, false);
        s.insert_dragged(at("A1"), Axis::Rows, false).unwrap();
        assert_eq!(column(&s, 1), "5 1 3 4 2 - -");
    }
}
