//! Cell styles: layers applied to ranges over styles stored per cell,
//! kept the same way as number formats.

use super::{Book, Grid, area, cells_of};
use crate::{
    Axis, CellRange, CellRef, CellStyle, LineEdit, MAX_COLS, MAX_ROWS, SheetId, StylePatch,
};

/// Layers up to this many cells, short of whole rows or columns, count
/// towards the block of cells [`Book::styled_cells`] lists; larger ones are
/// only listed where that block reaches.
const LISTED_LAYER_CELLS: u64 = 500_000;

/// What one [`Book::set_style`] did, so [`Book::undo_style`] can reverse
/// it without a copy of every layer: the layers inside its range that it
/// changed or dropped, as they were.
#[derive(Debug, Clone, PartialEq)]
pub struct StyleEdit {
    sheet: SheetId,
    range: CellRange,
    patch: StylePatch,
    /// Layers the edit hid parts of, by their index before the edit, as
    /// they were, and whether that emptied them (so they were dropped).
    touched: Vec<(usize, (CellRange, StylePatch), bool)>,
    /// Whether a layer was pushed (an empty patch pushes none).
    pushed: bool,
}

impl StyleEdit {
    pub fn range(&self) -> CellRange {
        self.range
    }

    pub fn patch(&self) -> StylePatch {
        self.patch
    }
}

impl Book {
    /// How a cell looks: the style stored for it (from a file), with the
    /// layers applied to ranges over it in order.
    pub fn style_at(&self, sheet: SheetId, at: CellRef) -> CellStyle {
        let Some(grid) = self.grid(sheet) else {
            return CellStyle::default();
        };
        // A cell's own style, else its row's, else its column's, as files
        // have it; then the layers applied since.
        let mut style = grid
            .cell_styles
            .get(&at)
            .or_else(|| grid.row_styles.get(&at.row))
            .or_else(|| grid.col_styles.get(&at.col))
            .copied()
            .unwrap_or_default();
        for (range, patch) in &grid.styles {
            if range.contains(at) {
                patch.apply(&mut style);
            }
        }
        style
    }

    /// The style every cell of column `col` has unless it or its row says
    /// otherwise, as files record a column's format.
    pub fn col_style(&self, sheet: SheetId, col: u32) -> Option<CellStyle> {
        self.grid(sheet)?.col_styles.get(&col).copied()
    }

    pub fn set_col_style(&mut self, sheet: SheetId, col: u32, style: Option<CellStyle>) {
        if let Some(grid) = self.grid_mut(sheet) {
            match style.filter(|s| !s.is_default()) {
                Some(s) => grid.col_styles.insert(col, s),
                None => grid.col_styles.remove(&col),
            };
        }
    }

    /// Columns with a style of their own, in order.
    pub fn col_styles(&self, sheet: SheetId) -> impl Iterator<Item = (u32, CellStyle)> + '_ {
        self.grid(sheet)
            .into_iter()
            .flat_map(|g| g.col_styles.iter().map(|(c, s)| (*c, *s)))
    }

    /// The style every cell of row `row` has unless it says otherwise.
    pub fn row_style(&self, sheet: SheetId, row: u32) -> Option<CellStyle> {
        self.grid(sheet)?.row_styles.get(&row).copied()
    }

    pub fn set_row_style(&mut self, sheet: SheetId, row: u32, style: Option<CellStyle>) {
        if let Some(grid) = self.grid_mut(sheet) {
            match style.filter(|s| !s.is_default()) {
                Some(s) => grid.row_styles.insert(row, s),
                None => grid.row_styles.remove(&row),
            };
        }
    }

    /// Rows with a style of their own, in order.
    pub fn row_styles(&self, sheet: SheetId) -> impl Iterator<Item = (u32, CellStyle)> + '_ {
        self.grid(sheet)
            .into_iter()
            .flat_map(|g| g.row_styles.iter().map(|(r, s)| (*r, *s)))
    }

    /// Stores a style for one cell, as files record them. Unlike
    /// [`Book::set_style`] this is meant for loading, not undoable edits.
    pub fn set_cell_style(&mut self, sheet: SheetId, at: CellRef, style: Option<CellStyle>) {
        if let Some(grid) = self.grid_mut(sheet) {
            match style.filter(|s| !s.is_default()) {
                Some(s) => grid.cell_styles.insert(at, s),
                None => grid.cell_styles.remove(&at),
            };
        }
    }

    /// Applies `patch` to every cell in `range`, including empty cells and
    /// cells filled later. Returns what it did, for [`Book::undo_style`].
    pub fn set_style(&mut self, sheet: SheetId, range: CellRange, patch: StylePatch) -> StyleEdit {
        let mut edit = StyleEdit {
            sheet,
            range,
            patch,
            touched: Vec::new(),
            pushed: false,
        };
        if patch.is_empty() {
            return edit;
        }
        if let Some(grid) = self.grid_mut(sheet) {
            // What this layer sets is no longer needed from layers inside it.
            for (i, (r, older)) in grid.styles.iter_mut().enumerate() {
                if range.contains(r.start) && range.contains(r.end) {
                    let was = (*r, *older);
                    older.hide(&patch);
                    if *older != was.1 {
                        edit.touched.push((i, was, older.is_empty()));
                    }
                }
            }
            grid.styles.retain(|(_, p)| !p.is_empty());
            grid.styles.push((range, patch));
            edit.pushed = true;
        }
        self.appearance_changed();
        edit
    }

    /// Reverses a [`Book::set_style`], given what it did. The layers must
    /// be as that edit left them: later edits are undone first.
    pub fn undo_style(&mut self, edit: StyleEdit) {
        let Some(grid) = self.grid_mut(edit.sheet) else {
            return;
        };
        if edit.pushed {
            grid.styles.pop();
        }
        // Dropped layers go back where they were, lowest index first, so
        // the layers after them shift back into place; then the layers
        // that were only changed are as they were, by their old index.
        for (i, layer, dropped) in &edit.touched {
            if *dropped {
                grid.styles.insert((*i).min(grid.styles.len()), *layer);
            }
        }
        for (i, layer, dropped) in &edit.touched {
            if !*dropped && let Some(slot) = grid.styles.get_mut(*i) {
                *slot = *layer;
            }
        }
    }

    /// All applied style layers of a sheet, for undo.
    pub fn style_layers(&self, sheet: SheetId) -> &[(CellRange, StylePatch)] {
        self.grid(sheet).map_or(&[], |g| g.styles.as_slice())
    }

    pub fn set_style_layers(&mut self, sheet: SheetId, layers: Vec<(CellRange, StylePatch)>) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.styles = layers;
        }
    }

    /// Cells whose style is not the default, in row-major order, for
    /// saving. Styling of whole rows or columns (or of huge blocks) is
    /// listed only as far as the sheet's contents and other styling reach.
    pub fn styled_cells(&self, sheet: SheetId) -> Vec<CellRef> {
        let Some(grid) = self.grid(sheet) else {
            return Vec::new();
        };
        let is_small = |r: &CellRange| {
            r.rows() < MAX_ROWS && r.cols() < MAX_COLS && area(r) <= LISTED_LAYER_CELLS
        };
        let mut extent = self.used_range(sheet);
        let stored = grid.cell_styles.keys().map(|at| CellRange::single(*at));
        let small = grid.styles.iter().map(|(r, _)| *r).filter(is_small);
        for r in stored.chain(small) {
            extent = Some(extent.map_or(r, |e| bounding(&e, &r)));
        }
        let Some(extent) = extent else {
            return Vec::new();
        };

        let mut cells: Vec<CellRef> = grid.cell_styles.keys().copied().collect();
        for (range, _) in &grid.styles {
            let mut part = *range;
            // Whole columns reach down as far as the rest, whole rows across
            // as far, and other huge blocks stay inside the rest.
            if part.rows() == MAX_ROWS {
                (part.start.row, part.end.row) = (extent.start.row, extent.end.row);
            }
            if part.cols() == MAX_COLS {
                (part.start.col, part.end.col) = (extent.start.col, extent.end.col);
            }
            if area(&part) > LISTED_LAYER_CELLS {
                match intersect(&part, &extent) {
                    Some(p) => part = p,
                    None => continue,
                }
            }
            cells.extend(cells_of(&part));
        }
        cells.sort_unstable();
        cells.dedup();
        cells.retain(|at| !self.style_at(sheet, *at).is_default());
        cells
    }
}

/// The smallest range holding both.
fn bounding(a: &CellRange, b: &CellRange) -> CellRange {
    CellRange::new(
        CellRef::new(a.start.row.min(b.start.row), a.start.col.min(b.start.col)),
        CellRef::new(a.end.row.max(b.end.row), a.end.col.max(b.end.col)),
    )
}

fn intersect(a: &CellRange, b: &CellRange) -> Option<CellRange> {
    let start = CellRef::new(a.start.row.max(b.start.row), a.start.col.max(b.start.col));
    let end = CellRef::new(a.end.row.min(b.end.row), a.end.col.min(b.end.col));
    (start.row <= end.row && start.col <= end.col).then_some(CellRange { start, end })
}

/// Moves a sheet's row and column styles with their lines.
pub(super) fn shift_line_styles(grid: &mut Grid, edit: &LineEdit) {
    let styles = match edit.axis {
        Axis::Rows => &mut grid.row_styles,
        Axis::Cols => &mut grid.col_styles,
    };
    *styles = std::mem::take(styles)
        .into_iter()
        .filter_map(|(line, style)| Some((edit.map_line(line)?, style)))
        .collect();
}

#[cfg(test)]
mod tests {
    use crate::{
        Axis, Book, Border, CellRange, CellRef, CellStyle, Color, HAlign, LineEdit, MAX_ROWS,
        SheetId, StylePatch,
    };

    #[test]
    fn rows_and_columns_lend_their_styles_to_empty_cells() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let blue = CellStyle {
            fill: Some(Color::rgb(0x0000FF)),
            ..CellStyle::default()
        };
        let bold = CellStyle {
            bold: true,
            ..CellStyle::default()
        };
        book.set_col_style(s, 2, Some(blue));
        book.set_row_style(s, 1, Some(bold));
        let at = |r, c| CellRef::new(r, c);
        assert_eq!(
            book.style_at(s, at(5, 2)),
            blue,
            "an empty cell takes its column's style"
        );
        assert_eq!(
            book.style_at(s, at(1, 2)),
            bold,
            "its row's wins over its column's"
        );
        assert_eq!(book.style_at(s, at(5, 3)), CellStyle::default());
        // The cell's own style wins, and layers apply over all of them.
        book.set_cell_style(s, at(5, 2), Some(bold));
        assert_eq!(book.style_at(s, at(5, 2)), bold);
        book.set_style(
            s,
            CellRange::new(at(6, 2), at(6, 2)),
            StylePatch {
                italic: Some(true),
                ..StylePatch::default()
            },
        );
        assert!(book.style_at(s, at(6, 2)).italic && book.style_at(s, at(6, 2)).fill.is_some());
        assert_eq!(book.col_styles(s).collect::<Vec<_>>(), [(2, blue)]);
        assert_eq!(book.row_styles(s).collect::<Vec<_>>(), [(1, bold)]);

        // They move with their lines and come back on undo.
        let undo = book
            .edit_lines(s, LineEdit::insert(Axis::Cols, 0, 1))
            .unwrap();
        assert_eq!(book.col_style(s, 3), Some(blue));
        assert_eq!(book.col_style(s, 2), None);
        book.undo_lines(undo);
        assert_eq!(book.col_style(s, 2), Some(blue));
        book.edit_lines(s, LineEdit::delete(Axis::Rows, 1, 1))
            .unwrap();
        assert_eq!(book.row_style(s, 1), None);
        book.set_col_style(s, 2, None);
        assert_eq!(book.col_styles(s).count(), 0);
    }

    const S: SheetId = SheetId(0);

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(at(a), at(b))
    }

    fn bold(on: bool) -> StylePatch {
        StylePatch {
            bold: Some(on),
            ..StylePatch::default()
        }
    }

    fn fill(rgb: u32) -> StylePatch {
        StylePatch {
            fill: Some(Some(Color::rgb(rgb))),
            ..StylePatch::default()
        }
    }

    /// Every style on the sheet, to check that undo restores them.
    fn styles(book: &Book) -> Vec<(CellRef, CellStyle)> {
        book.styled_cells(S)
            .into_iter()
            .map(|at| (at, book.style_at(S, at)))
            .collect()
    }

    #[test]
    fn layers_stack_over_stored_styles() {
        let mut book = Book::new();
        let stored = CellStyle {
            italic: true,
            h_align: HAlign::Right,
            ..CellStyle::default()
        };
        book.set_cell_style(S, at("B2"), Some(stored));
        book.set_style(S, range("A1:C3"), bold(true));
        book.set_style(S, range("B2"), fill(0xffff00));
        let b2 = book.style_at(S, at("B2"));
        assert!(b2.bold && b2.italic);
        assert_eq!(b2.h_align, HAlign::Right);
        assert_eq!(b2.fill, Some(Color::rgb(0xffff00)));
        assert!(
            book.style_at(S, at("C3")).bold,
            "empty cells are styled too"
        );
        assert!(book.style_at(S, at("D4")).is_default());

        // A later layer over an earlier one wins, and hides what it sets.
        book.set_style(S, range("A1:C3"), bold(false));
        assert!(!book.style_at(S, at("B2")).bold);
        assert_eq!(book.style_layers(S).len(), 2, "the old bold layer went");
        book.set_style(S, range("A1:D9"), StylePatch::clear());
        assert_eq!(book.style_layers(S).len(), 1);
        assert!(
            book.style_at(S, at("B2")).is_default(),
            "clear beats stored"
        );

        book.set_cell_style(S, at("A1"), Some(CellStyle::default()));
        book.set_style_layers(S, Vec::new());
        assert_eq!(styles(&book), [(at("B2"), stored)]);
    }

    #[test]
    fn styled_cells_lists_what_needs_saving() {
        let mut book = Book::new();
        book.set_input(S, at("A1"), "x").unwrap();
        book.set_input(S, at("A3"), "y").unwrap();
        book.set_style(S, range("B2:C2"), fill(0xff0000));
        // A whole column only counts as far as the rest reaches (row 3).
        book.set_style(
            S,
            CellRange::new(at("E1"), CellRef::new(MAX_ROWS - 1, 4)),
            bold(true),
        );
        book.set_style(S, range("C2"), StylePatch::clear());
        assert_eq!(
            book.styled_cells(S),
            [at("E1"), at("B2"), at("E2"), at("E3")]
        );
    }

    #[test]
    fn styles_move_with_lines_and_come_back_on_undo() {
        let mut book = Book::new();
        book.set_input(S, at("A1"), "1").unwrap();
        let red = CellStyle {
            font_color: Some(Color::rgb(0xff0000)),
            ..CellStyle::default()
        };
        book.set_cell_style(S, at("A3"), Some(red));
        book.set_style(S, range("B2:B4"), bold(true));
        book.set_style(S, range("C5"), StylePatch::borders(Some(Border::thin())));
        let before = styles(&book);

        let undo = book
            .edit_lines(S, LineEdit::insert(Axis::Rows, 1, 2))
            .unwrap();
        assert_eq!(book.style_at(S, at("A5")), red, "stored styles move");
        assert!(!book.style_at(S, at("A3")).italic);
        assert!(book.style_at(S, at("B4")).bold && book.style_at(S, at("B6")).bold);
        assert!(!book.style_at(S, at("B3")).bold, "the layer moved down");
        assert!(book.style_at(S, at("C7")).borders.top.is_some());
        book.undo_lines(undo);
        assert_eq!(styles(&book), before);

        // Deleting rows shrinks layers and drops styles of deleted cells.
        let undo = book
            .edit_lines(S, LineEdit::delete(Axis::Rows, 2, 2)) // rows 3 and 4
            .unwrap();
        assert_eq!(book.style_layers(S)[0].0, range("B2:B2"));
        assert!(book.style_at(S, at("A3")).is_default(), "A3 was deleted");
        assert!(
            book.style_at(S, at("C3")).borders.left.is_some(),
            "C5 moved"
        );
        book.undo_lines(undo);
        assert_eq!(styles(&book), before);

        // Columns too.
        let undo = book
            .edit_lines(S, LineEdit::insert(Axis::Cols, 0, 1))
            .unwrap();
        assert_eq!(book.style_at(S, at("B3")), red);
        assert!(book.style_at(S, at("C3")).bold);
        book.undo_lines(undo);
        assert_eq!(styles(&book), before);
    }

    #[test]
    fn style_edits_undo_exactly_without_copying_layers() {
        let mut book = Book::new();
        let mut snapshots = vec![book.style_layers(S).to_vec()];
        let mut edits = Vec::new();
        let steps = [
            ("A1:C3", bold(true)),
            ("B2", fill(0xffff00)),
            ("A1:C3", bold(false)),
            ("D4", StylePatch::default()),
            ("A1:D9", StylePatch::clear()),
            ("B2", fill(0xff0000)),
        ];
        for (r, p) in steps {
            edits.push(book.set_style(S, range(r), p));
            snapshots.push(book.style_layers(S).to_vec());
        }
        assert!(
            snapshots[5].len() < snapshots[4].len(),
            "clearing dropped the layers inside"
        );
        while let Some(edit) = edits.pop() {
            snapshots.pop();
            book.undo_style(edit);
            assert_eq!(book.style_layers(S), snapshots.last().unwrap().as_slice());
        }
        assert!(book.style_layers(S).is_empty());
    }
}
