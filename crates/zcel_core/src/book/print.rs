//! Each sheet's page setup (see `print.rs`), which moves with the sheet's
//! rows and columns, and the block of cells a sheet prints when it has no
//! print area.

use std::sync::OnceLock;

use super::{Book, Grid};
use crate::print::PageSetup;
use crate::{CellRange, CellRef, HAlign, LineEdit, MAX_COLS, MAX_ROWS, SheetId};

fn default_setup() -> &'static PageSetup {
    static DEFAULT: OnceLock<PageSetup> = OnceLock::new();
    DEFAULT.get_or_init(PageSetup::default)
}

impl Book {
    /// How `sheet` prints.
    pub fn page_setup(&self, sheet: SheetId) -> &PageSetup {
        self.grid(sheet)
            .and_then(|g| g.page.as_deref())
            .unwrap_or_else(|| default_setup())
    }

    /// Sets how `sheet` prints. Not undoable, as in Excel.
    pub fn set_page_setup(&mut self, sheet: SheetId, mut setup: PageSetup) {
        // The mark of a break goes with the break.
        let PageSetup {
            row_breaks,
            col_breaks,
            pivot_row_breaks,
            pivot_col_breaks,
            ..
        } = &mut setup;
        pivot_row_breaks.retain(|b| row_breaks.contains(b));
        pivot_col_breaks.retain(|b| col_breaks.contains(b));
        if let Some(grid) = self.grid_mut(sheet) {
            grid.page = (!setup.is_default()).then(|| Box::new(setup));
        }
    }

    /// The blocks arrays spill into on `sheet`, whose values print.
    pub(crate) fn spilled_blocks(&self, sheet: SheetId) -> Vec<CellRange> {
        self.spill_areas(sheet).collect()
    }

    /// The block of cells a sheet prints without a print area: from `A1`,
    /// as Excel prints, to the last used row and column, counting cells
    /// that hold something, spilled values, merged blocks and cells with a
    /// fill or a border, which print even when empty. `None` for a sheet
    /// with nothing to print.
    pub fn print_extent(&self, sheet: SheetId) -> Option<CellRange> {
        let grid = self.grid(sheet)?;
        let mut extent: Option<CellRange> = None;
        let mut add = |r: CellRange| {
            extent = Some(extent.map_or(r, |e| e.union(&r)));
        };
        if let (Some(last_row), Some(last_col)) = (grid.cells.last_row(), grid.cells.last_col()) {
            add(CellRange::single(CellRef::new(last_row, last_col)));
        }
        for area in self.spill_areas(sheet) {
            add(area);
        }
        for m in grid.merges.iter() {
            add(*m);
        }
        // Cells that text may be centred across print where the rows hold
        // something, though they are empty.
        let last_row = grid.cells.last_row();
        for (at, style) in grid.cell_styles.iter() {
            if style.shown_fill().is_some()
                || style.gradient.is_some()
                || !style.borders.is_empty()
                || (style.h_align == HAlign::CenterAcross && Some(at.row) <= last_row)
            {
                add(CellRange::single(*at));
            }
        }
        for (range, patch) in grid.styles.iter() {
            let across = patch.h_align == Some(HAlign::CenterAcross);
            if let Some(last_row) = last_row.filter(|r| across && *r >= range.start.row)
                && !range.is_whole_rows()
            {
                let end = CellRef::new(range.end.row.min(last_row), range.end.col);
                add(CellRange::new(range.start, end));
            }
            let visible = matches!(patch.fill, Some(Some(_)))
                || matches!(patch.gradient, Some(Some(_)))
                || [patch.left, patch.right, patch.top, patch.bottom]
                    .iter()
                    .any(|b| matches!(b, Some(Some(_))));
            if visible && !range.is_whole_rows() && !range.is_whole_columns() {
                add(*range);
            }
        }
        // A table prints whole, its empty cells too.
        for table in self.tables.iter().filter(|t| t.sheet == sheet) {
            add(table.range);
        }
        // What floats over the cells or is drawn in them prints too.
        for group in grid.sparklines.groups() {
            for sparkline in &group.sparklines {
                add(CellRange::single(sparkline.at));
            }
        }
        for drawing in grid.drawings.iter() {
            if let Some(end) = self.drawing_end(sheet, &drawing.anchor) {
                add(CellRange::single(end));
            }
        }
        extent.map(|e| CellRange::new(CellRef::new(0, 0), e.end))
    }

    /// The last cell a drawing reaches into, going by the sizes Excel
    /// gives the columns and rows.
    fn drawing_end(&self, sheet: SheetId, anchor: &crate::Anchor) -> Option<CellRef> {
        use crate::{Anchor, EMU_PER_PIXEL, Follows};
        // The line `size` pixels on from `start` pixels into line `line`.
        let walk = |mut line: u32, start: f32, size: f32, px: &dyn Fn(u32) -> f32, max: u32| {
            let mut left = start + size;
            while line + 1 < max && left > px(line) {
                left -= px(line);
                line += 1;
            }
            line
        };
        let col_px = |c: u32| {
            if self.is_col_hidden(sheet, c) {
                0.
            } else {
                self.col_width(sheet, c).map_or(64., |w| (w * 7.).round())
            }
        };
        let row_px = |r: u32| {
            if self.is_row_hidden(sheet, r) {
                0.
            } else {
                self.row_points(sheet, r) * 96. / 72.
            }
        };
        let px = |emu: i64| emu as f32 / EMU_PER_PIXEL as f32;
        let sized = |from: crate::Marker, size: (i64, i64)| {
            CellRef::new(
                walk(
                    from.row,
                    px(from.row_off),
                    px(size.1) - 1.,
                    &row_px,
                    MAX_ROWS,
                ),
                walk(
                    from.col,
                    px(from.col_off),
                    px(size.0) - 1.,
                    &col_px,
                    MAX_COLS,
                ),
            )
        };
        Some(match *anchor {
            Anchor::TwoCell {
                from,
                size: Some(size),
                follows: Follows::Move,
                ..
            }
            | Anchor::OneCell { from, size } => sized(from, size),
            // A corner at the very start of a cell does not reach into it.
            Anchor::TwoCell { from, to, .. } => CellRef::new(
                if to.row_off == 0 && to.row > from.row {
                    to.row - 1
                } else {
                    to.row
                },
                if to.col_off == 0 && to.col > from.col {
                    to.col - 1
                } else {
                    to.col
                },
            ),
            Anchor::Absolute { pos, size } => {
                sized(crate::Marker::default(), (pos.0 + size.0, pos.1 + size.1))
            }
        })
    }
}

/// Moves a sheet's page setup with its rows or columns.
pub(super) fn shift_lines(grid: &mut Grid, edit: &LineEdit) {
    if let Some(page) = &mut grid.page {
        **page = page.after(edit);
    }
}

#[cfg(test)]
mod tests {
    use crate::print::{PageSetup, parse_range};
    use crate::{Axis, Book, CellRef, LineEdit};

    #[test]
    fn page_setup_moves_with_rows_and_undoes() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, CellRef::new(30, 0), "x").unwrap();
        let setup = PageSetup {
            print_area: vec![parse_range("A1:C20").unwrap()],
            row_breaks: [10].into(),
            ..PageSetup::default()
        };
        book.set_page_setup(sheet, setup.clone());
        let undo = book
            .edit_lines(sheet, LineEdit::insert(Axis::Rows, 0, 2))
            .unwrap();
        assert_eq!(
            book.page_setup(sheet).print_area,
            vec![parse_range("A3:C22").unwrap()]
        );
        assert_eq!(book.page_setup(sheet).row_breaks, [12].into());
        book.undo_lines(undo);
        assert_eq!(book.page_setup(sheet), &setup);
    }

    #[test]
    fn copies_of_a_sheet_print_alike() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let setup = PageSetup {
            scale: 80,
            ..PageSetup::default()
        };
        book.set_page_setup(sheet, setup.clone());
        let copy = book.duplicate_sheet(sheet).unwrap();
        assert_eq!(book.page_setup(copy), &setup);
    }

    #[test]
    fn the_print_extent_runs_from_a1_to_the_last_used_cell() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        assert_eq!(book.print_extent(sheet), None);
        book.set_input(sheet, CellRef::new(4, 3), "x").unwrap();
        book.set_input(sheet, CellRef::new(9, 5), "y").unwrap();
        assert_eq!(
            book.print_extent(sheet),
            Some(parse_range("A1:F10").unwrap())
        );
        book.set_style(
            sheet,
            parse_range("H12").unwrap(),
            crate::StylePatch {
                fill: Some(Some(crate::Color::rgb(0xFF0000))),
                ..crate::StylePatch::default()
            },
        );
        assert_eq!(
            book.print_extent(sheet),
            Some(parse_range("A1:H12").unwrap())
        );
    }
}
