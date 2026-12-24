//! The Format Painter: the selection's formats are picked up, and the
//! next cells selected with the mouse are painted with them
//! ([`zcel_core::paint`]), once, or again and again until Escape when
//! the painter is locked on (a double-click of its button). The cells
//! picked up from keep a marquee meanwhile, as a copy does.

use zcel_core::paint::{line_sources, painted_range};
use zcel_core::{CellRange, MergeError, SheetId};

use super::styling::FormatLayers;
use super::{Change, FormatStep, GridState, SizeStep};

/// Formats picked up and waiting to be painted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Painter {
    sheet: SheetId,
    source: CellRange,
    /// Keep painting until Escape.
    pub locked: bool,
}

impl GridState {
    /// The painter, while formats are picked up.
    pub fn format_painter(&self) -> Option<Painter> {
        self.painter
    }

    /// The cells the painter picked its formats from, when they are on
    /// the sheet shown.
    pub fn painter_range(&self) -> Option<CellRange> {
        self.painter
            .filter(|p| p.sheet == self.sheet)
            .map(|p| p.source)
    }

    /// The Format Painter button: picks up the selection's formats, to
    /// paint once or with `locked` until Escape. Pressed while formats
    /// are picked up, it puts the painter down.
    pub fn toggle_format_painter(&mut self, locked: bool) {
        if self.painter.take().is_some() && !locked {
            return;
        }
        // Excel picks the formats of one area up.
        if !self.commit() || self.refuse_several_areas() {
            return;
        }
        self.painter = Some(Painter {
            sheet: self.sheet,
            source: self.selection(),
            locked,
        });
    }

    /// Paints the picked-up formats on the selection, which grows to the
    /// cells painted, as one undoable step: styles, number formats,
    /// merged cells and conditional formats, and the widths of whole
    /// columns and heights of whole rows. The painter is put down unless
    /// it is locked on. Does nothing when no formats are picked up.
    pub fn paint_formats(&mut self) -> Result<(), MergeError> {
        let Some(painter) = self.painter else {
            return Ok(());
        };
        if !self.group_others().is_empty() {
            let mut result = Ok(());
            self.over_group_while(|s| {
                s.painter = Some(painter);
                result = s.paint_formats();
                result.is_ok()
            });
            if !painter.locked {
                self.painter = None;
            }
            return result;
        }
        if !painter.locked {
            self.painter = None;
        }
        if !self.book.contains_sheet(painter.sheet) {
            self.painter = None;
            return Ok(());
        }
        if !self.commit() {
            return Ok(());
        }
        let (sheet, source) = (self.sheet, painter.source);
        let dest = painted_range(source, self.selection());
        let view = self.view();
        let previous = FormatLayers::capture(&self.book, sheet);
        self.book
            .paint_formats(painter.sheet, source, sheet, dest)?;
        self.revision += 1;
        let undo_len = self.undo_len();
        self.push_change(Change {
            formats: Some(FormatStep::Layers(previous)),
            ..Change::at(view)
        });
        // Protection may have put the formats back and refused.
        if self.undo_len() == undo_len {
            return Ok(());
        }
        let mut sizes = Vec::new();
        if source.is_whole_columns() && dest.is_whole_columns() {
            let cols = line_sources(
                (source.start.col, source.end.col),
                (dest.start.col, dest.end.col),
            );
            let mut before = Vec::new();
            for (col, from) in cols {
                let width = self.book.col_width_setting(painter.sheet, from);
                before.push((col, self.book.col_width_setting(sheet, col)));
                self.book.put_col_width(sheet, col, width);
            }
            sizes.push(SizeStep::Cols(before));
        }
        if source.is_whole_rows() && dest.is_whole_rows() {
            let rows = line_sources(
                (source.start.row, source.end.row),
                (dest.start.row, dest.end.row),
            );
            let mut before = Vec::new();
            for (row, from) in rows {
                let height = self.book.row_height(painter.sheet, from);
                before.push((row, self.book.row_height(sheet, row)));
                self.book.set_row_height(sheet, row, height);
            }
            sizes.push(SizeStep::Rows(before, None));
        }
        if !sizes.is_empty() {
            self.record_size(SizeStep::Steps(sizes));
            self.merge_changes_since(undo_len);
        }
        self.anchor = dest.start;
        self.extent = dest.end;
        if !dest.contains(self.active) {
            self.active = dest.start;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::state::FontToggle;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn select(s: &mut GridState, range: &str) {
        let (a, b) = range.split_once(':').unwrap_or((range, range));
        s.select(at(a), false);
        s.select(at(b), true);
    }

    /// A1 bold with the value 1, B1 italic.
    fn state() -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_cell(at("A1"), "1").unwrap();
        select(&mut s, "A1");
        s.toggle_font(FontToggle::Bold);
        select(&mut s, "B1");
        s.toggle_font(FontToggle::Italic);
        s
    }

    fn look(s: &GridState, cell: &str) -> (bool, bool) {
        let style = s.style_at(at(cell));
        (style.bold, style.italic)
    }

    #[test]
    fn one_paint_puts_the_painter_down_and_undoes_as_one_step() {
        let mut s = state();
        select(&mut s, "A1:B1");
        s.toggle_format_painter(false);
        assert_eq!(s.painter_range().unwrap().to_string(), "A1:B1");
        select(&mut s, "D3");
        s.paint_formats().unwrap();
        assert_eq!(look(&s, "D3"), (true, false));
        assert_eq!(look(&s, "E3"), (false, true));
        // Formats only: no value came along.
        assert!(s.input(at("D3")).is_none());
        assert_eq!(s.selection().to_string(), "D3:E3");
        assert!(s.format_painter().is_none());
        // A second selection paints nothing.
        select(&mut s, "D5");
        s.paint_formats().unwrap();
        assert_eq!(look(&s, "D5"), (false, false));
        s.undo();
        assert_eq!(look(&s, "D3"), (false, false));
        assert_eq!(look(&s, "E3"), (false, false));
    }

    #[test]
    fn a_locked_painter_paints_until_it_is_dropped() {
        let mut s = state();
        select(&mut s, "A1");
        s.toggle_format_painter(true);
        for cell in ["C1", "C3:D4"] {
            select(&mut s, cell);
            s.paint_formats().unwrap();
        }
        assert!(s.format_painter().unwrap().locked);
        assert_eq!(look(&s, "C1"), (true, false));
        assert_eq!(look(&s, "D4"), (true, false));
        // Escape puts it down before it clears anything else.
        s.cancel();
        assert!(s.format_painter().is_none());
        select(&mut s, "F1");
        s.paint_formats().unwrap();
        assert_eq!(look(&s, "F1"), (false, false));
    }

    #[test]
    fn the_button_pressed_again_puts_the_painter_down() {
        let mut s = state();
        select(&mut s, "A1");
        s.toggle_format_painter(false);
        s.toggle_format_painter(false);
        assert!(s.format_painter().is_none());
        // A double-click arrives as a click and then a lock.
        s.toggle_format_painter(false);
        s.toggle_format_painter(true);
        assert!(s.format_painter().unwrap().locked);
    }

    #[test]
    fn whole_columns_bring_their_widths_and_whole_rows_their_heights() {
        let mut s = state();
        s.set_col_width(0, 150.);
        s.set_row_height(0, 40.);
        s.select_columns(0, false);
        s.toggle_format_painter(false);
        s.select_columns(3, false);
        s.select_columns(4, true);
        s.paint_formats().unwrap();
        assert_eq!(s.col_width(3), 150.);
        assert_eq!(s.col_width(4), 150.);
        assert_eq!(look(&s, "D1"), (true, false));
        s.undo();
        assert_ne!(s.col_width(3), 150.);
        assert_eq!(look(&s, "D1"), (false, false));
        s.select_rows(0, false);
        s.toggle_format_painter(false);
        s.select_rows(5, false);
        s.paint_formats().unwrap();
        assert_eq!(s.row_height(5), 40.);
        // Cells painted from a cell take no size.
        select(&mut s, "A1");
        s.toggle_format_painter(false);
        select(&mut s, "H9");
        s.paint_formats().unwrap();
        assert_ne!(s.col_width(7), 150.);
    }

    #[test]
    fn painting_across_sheets_reads_the_sheet_picked_up_from() {
        let mut s = state();
        select(&mut s, "A1");
        s.toggle_format_painter(false);
        s.add_sheet();
        assert!(s.painter_range().is_none());
        select(&mut s, "B2");
        s.paint_formats().unwrap();
        assert_eq!(look(&s, "B2"), (true, false));
    }
}
