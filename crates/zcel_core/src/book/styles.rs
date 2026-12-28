//! Cell styles: layers applied to ranges over styles stored per cell,
//! kept the same way as number formats.

use std::collections::HashMap;

use super::derived::Derived;
use super::spatial::held_by;
use super::{Book, Grid, area, cells_of};
use crate::{
    Axis, CellRange, CellRef, CellStyle, HAlign, LineEdit, MAX_COLS, MAX_ROWS, Rotation, SheetId,
    StylePatch,
};

/// The styles stored for single cells, with what is worked out from them
/// when asked for.
pub(super) type CellStyles = Derived<HashMap<CellRef, CellStyle>, OfStyles>;

#[derive(Debug, Default)]
pub(super) struct OfStyles {
    /// The cells whose style may make a row taller, in order (see
    /// [`Book::tall_style_ranges`]).
    tall: Vec<CellRef>,
    /// Whether any is a checkbox.
    checkboxes: bool,
}

impl OfStyles {
    fn new(styles: &HashMap<CellRef, CellStyle>) -> Self {
        let mut tall: Vec<CellRef> = styles
            .iter()
            .filter(|(_, style)| is_tall(style))
            .map(|(at, _)| *at)
            .collect();
        tall.sort_unstable();
        Self {
            tall,
            checkboxes: styles.values().any(|s| s.checkbox),
        }
    }
}

/// Whether a style may make its row taller.
fn is_tall(style: &CellStyle) -> bool {
    style.wraps() || style.font_size.is_some() || style.rotation != Rotation::None
}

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
    ranges: Vec<CellRange>,
    patch: StylePatch,
    /// Layers the edit hid parts of, by their index before the edit, as
    /// they were, and whether that emptied them (so they were dropped).
    touched: Vec<(usize, (CellRange, StylePatch), bool)>,
    /// Whether a layer was pushed for each range (an empty patch pushes
    /// none).
    pushed: bool,
}

impl StyleEdit {
    pub fn ranges(&self) -> &[CellRange] {
        &self.ranges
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
        for &i in grid.styles.hits(at).iter() {
            grid.styles[i as usize].1.apply(&mut style);
        }
        style
    }

    /// Ranges that between them hold every cell of the sheet whose style
    /// may ask for more than a line of the default font: text that wraps
    /// or is turned, or a font size of its own. Some of their cells may not, where a
    /// later layer undid it, so each cell's style still decides. On most
    /// sheets this is a handful of ranges, which is what lets a view fit
    /// rows to their text without reading every cell.
    pub fn tall_style_ranges(&self, sheet: SheetId) -> Vec<CellRange> {
        let Some(grid) = self.grid(sheet) else {
            return Vec::new();
        };
        let cells = &grid.cell_styles.derived(OfStyles::new).tall;
        let mut ranges: Vec<CellRange> = grid
            .styles
            .iter()
            .filter(|(_, patch)| {
                patch.wrap == Some(true)
                    || matches!(patch.h_align, Some(HAlign::Justify | HAlign::Distributed))
                    || matches!(patch.font_size, Some(Some(_)))
                    || patch.rotation.is_some_and(|r| r != Rotation::None)
            })
            .map(|(range, _)| *range)
            .collect();
        ranges.extend(
            grid.row_styles
                .iter()
                .filter(|(_, s)| is_tall(s))
                .map(|(row, _)| {
                    CellRange::new(CellRef::new(*row, 0), CellRef::new(*row, MAX_COLS - 1))
                }),
        );
        ranges.extend(
            grid.col_styles
                .iter()
                .filter(|(_, s)| is_tall(s))
                .map(|(col, _)| {
                    CellRange::new(CellRef::new(0, *col), CellRef::new(MAX_ROWS - 1, *col))
                }),
        );
        ranges.extend(cells.iter().map(|at| CellRange::single(*at)));
        ranges
    }

    /// `range` cut into blocks whose cells all give `key` the same
    /// answer, each with that answer: for a command that steps every
    /// cell from where it is (Increase Indent). `None` when the styles
    /// under the range cut it into more than `limit` blocks.
    pub fn style_pieces<K: PartialEq>(
        &self,
        sheet: SheetId,
        range: CellRange,
        limit: usize,
        key: impl Fn(&CellStyle) -> K,
    ) -> Option<Vec<(CellRange, K)>> {
        let grid = self.grid(sheet)?;
        let plain = key(&CellStyle::default());
        // Where a style that may change the answer starts or ends.
        let (mut rows, mut cols) = (vec![range.start.row], vec![range.start.col]);
        let mut cut = |r: &CellRange| {
            let Some(part) = intersect(r, &range) else {
                return;
            };
            rows.push(part.start.row);
            cols.push(part.start.col);
            if part.end.row < range.end.row {
                rows.push(part.end.row + 1);
            }
            if part.end.col < range.end.col {
                cols.push(part.end.col + 1);
            }
        };
        for (r, _) in grid.styles.iter() {
            cut(r);
        }
        let differs = |style: &CellStyle| key(style) != plain;
        for (at, style) in grid.cell_styles.iter() {
            if differs(style) {
                cut(&CellRange::single(*at));
            }
        }
        for (row, style) in &grid.row_styles {
            if differs(style) {
                let (from, to) = (CellRef::new(*row, 0), CellRef::new(*row, MAX_COLS - 1));
                cut(&CellRange::new(from, to));
            }
        }
        for (col, style) in &grid.col_styles {
            if differs(style) {
                let (from, to) = (CellRef::new(0, *col), CellRef::new(MAX_ROWS - 1, *col));
                cut(&CellRange::new(from, to));
            }
        }
        rows.sort_unstable();
        rows.dedup();
        cols.sort_unstable();
        cols.dedup();
        if rows.len().saturating_mul(cols.len()) > limit {
            return None;
        }
        let ends = |starts: &[u32], last: u32| -> Vec<(u32, u32)> {
            let next = starts.iter().skip(1).map(|s| s - 1).chain([last]);
            starts.iter().copied().zip(next).collect()
        };
        let mut pieces: Vec<(CellRange, K)> = Vec::new();
        for (left, right) in ends(&cols, range.end.col) {
            for &(top, bottom) in &ends(&rows, range.end.row) {
                let from = CellRef::new(top, left);
                let answer = key(&self.style_at(sheet, from));
                // A block under one with the same answer joins it.
                match pieces.last_mut() {
                    Some((above, k))
                        if *k == answer && above.start.col == left && above.end.row + 1 == top =>
                    {
                        above.end.row = bottom;
                    }
                    _ => pieces.push((CellRange::new(from, CellRef::new(bottom, right)), answer)),
                }
            }
        }
        Some(pieces)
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

    /// Gives a row's cells a style, the plain one included where a column
    /// has another.
    pub fn set_row_style(&mut self, sheet: SheetId, row: u32, style: Option<CellStyle>) {
        if let Some(grid) = self.grid_mut(sheet) {
            match style.filter(|s| !s.is_default() || !grid.col_styles.is_empty()) {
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

    /// Stores a style for one cell, as files record them: the plain one too
    /// where its row or column has another. Unlike [`Book::set_style`] this
    /// is meant for loading, not undoable edits.
    pub fn set_cell_style(&mut self, sheet: SheetId, at: CellRef, style: Option<CellStyle>) {
        if let Some(grid) = self.grid_mut(sheet) {
            let lent =
                grid.row_styles.contains_key(&at.row) || grid.col_styles.contains_key(&at.col);
            match style.filter(|s| lent || !s.is_default()) {
                Some(s) => grid.cell_styles.insert(at, s),
                None => grid.cell_styles.remove(&at),
            };
        }
    }

    /// Applies `patch` to every cell in `range`, including empty cells and
    /// cells filled later. Returns what it did, for [`Book::undo_style`].
    pub fn set_style(&mut self, sheet: SheetId, range: CellRange, patch: StylePatch) -> StyleEdit {
        self.set_style_on(sheet, &[range], patch)
    }

    /// [`Book::set_style`] of several ranges at once, which looks at the
    /// layers there are once and not again for each range.
    pub fn set_style_on(
        &mut self,
        sheet: SheetId,
        ranges: &[CellRange],
        patch: StylePatch,
    ) -> StyleEdit {
        let edit = self.lay_style(sheet, ranges, patch);
        if edit.pushed {
            self.appearance_changed();
        }
        edit
    }

    /// [`Book::set_style_on`] without working out again the formulas that
    /// read how cells look: the caller does, once for all it lays.
    pub(super) fn lay_style(
        &mut self,
        sheet: SheetId,
        ranges: &[CellRange],
        patch: StylePatch,
    ) -> StyleEdit {
        let mut edit = StyleEdit {
            sheet,
            ranges: ranges.to_vec(),
            patch,
            touched: Vec::new(),
            pushed: false,
        };
        if patch.is_empty() {
            return edit;
        }
        if let Some(grid) = self.grid_mut(sheet) {
            let styles = &mut *grid.styles;
            // What a layer sets is no longer needed from layers inside it.
            let hidden = held_by(ranges);
            for (i, (r, older)) in styles.iter_mut().enumerate() {
                if hidden(r) {
                    let was = (*r, *older);
                    older.hide(&patch);
                    if *older != was.1 {
                        edit.touched.push((i, was, older.is_empty()));
                    }
                }
            }
            styles.retain(|(_, p)| !p.is_empty());
            styles.extend(ranges.iter().map(|r| (*r, patch)));
            edit.pushed = true;
        }
        edit
    }

    /// Reverses a [`Book::set_style`], given what it did. The layers must
    /// be as that edit left them: later edits are undone first.
    pub fn undo_style(&mut self, edit: StyleEdit) {
        let Some(grid) = self.grid_mut(edit.sheet) else {
            return;
        };
        let styles = &mut *grid.styles;
        if edit.pushed {
            styles.truncate(styles.len().saturating_sub(edit.ranges.len()));
        }
        // Dropped layers go back where they were, lowest index first, so
        // the layers after them shift back into place; then the layers
        // that were only changed are as they were, by their old index.
        let mut dropped = edit.touched.iter().filter(|(.., d)| *d).peekable();
        if dropped.peek().is_some() {
            let mut kept = std::mem::take(styles).into_iter();
            loop {
                let next = match dropped.next_if(|(i, ..)| *i <= styles.len()) {
                    Some((_, layer, _)) => Some(*layer),
                    None => kept.next(),
                };
                match next {
                    Some(layer) => styles.push(layer),
                    None => break,
                }
            }
            styles.extend(dropped.map(|(_, layer, _)| *layer));
        }
        for (i, layer, dropped) in &edit.touched {
            if !*dropped && let Some(slot) = styles.get_mut(*i) {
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
            grid.styles = layers.into();
        }
    }

    /// Whether any cell of the sheet is a checkbox.
    pub fn has_checkboxes(&self, sheet: SheetId) -> bool {
        self.grid(sheet).is_some_and(|grid| {
            grid.styles
                .iter()
                .any(|(_, patch)| patch.checkbox == Some(true))
                || grid.col_styles.values().any(|s| s.checkbox)
                || grid.row_styles.values().any(|s| s.checkbox)
                || grid.cell_styles.derived(OfStyles::new).checkboxes
        })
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

/// Moves a sheet's row and column styles and number formats with their
/// lines.
pub(super) fn shift_line_styles(grid: &mut Grid, edit: &LineEdit) {
    grid.line_formats.shift(edit);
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
    use crate::book::spatial::tests::Rng;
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

    #[test]
    fn a_range_is_cut_where_its_cells_differ() {
        let mut book = Book::new();
        let indent = |n| StylePatch {
            indent: Some(n),
            ..StylePatch::default()
        };
        book.set_style(S, range("A2:A3"), indent(2));
        book.set_style(S, range("A3:B3"), indent(5));
        book.set_style(S, range("B1"), bold(true));
        let key = |s: &CellStyle| s.indent;
        let pieces = book.style_pieces(S, range("A1:B4"), 100, key).unwrap();
        let mut seen: Vec<(String, u8)> = pieces
            .iter()
            .map(|(r, k)| (format!("{}:{}", r.start, r.end), *k))
            .collect();
        seen.sort();
        assert_eq!(
            seen,
            [
                ("A1:A1".to_owned(), 0),
                ("A2:A2".to_owned(), 2),
                ("A3:A3".to_owned(), 5),
                ("A4:A4".to_owned(), 0),
                ("B1:B2".to_owned(), 0),
                ("B3:B3".to_owned(), 5),
                ("B4:B4".to_owned(), 0),
            ]
        );
        // A whole column is as few blocks, and too many are refused.
        let column = CellRange::new(at("A1"), CellRef::new(MAX_ROWS - 1, 0));
        assert_eq!(book.style_pieces(S, column, 100, key).unwrap().len(), 4);
        assert!(book.style_pieces(S, range("A1:B4"), 3, key).is_none());
        // A style a file stored for a cell cuts too.
        let stored = CellStyle {
            indent: 7,
            ..CellStyle::default()
        };
        book.set_cell_style(S, at("D9"), Some(stored));
        let pieces = book.style_pieces(S, range("D8:D10"), 100, key).unwrap();
        assert_eq!(
            pieces.iter().map(|(_, k)| *k).collect::<Vec<_>>(),
            [0, 7, 0]
        );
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
    fn tall_style_ranges_cover_what_wraps_or_has_a_font_size() {
        let mut book = Book::new();
        let s = book.first_sheet();
        assert!(book.tall_style_ranges(s).is_empty());
        book.set_style(s, range("A1:B2"), bold(true));
        assert!(book.tall_style_ranges(s).is_empty(), "bold fits a line");
        let wrap = StylePatch {
            wrap: Some(true),
            ..Default::default()
        };
        book.set_style(s, range("C3:C9"), wrap);
        let wrapped = CellStyle {
            wrap: true,
            ..Default::default()
        };
        book.set_cell_style(s, at("E5"), Some(wrapped));
        book.set_cell_style(s, at("E6"), Some(CellStyle::default()));
        book.set_row_style(s, 11, Some(wrapped));
        let ranges = book.tall_style_ranges(s);
        let covers = |cell: &str| ranges.iter().any(|r| r.contains(at(cell)));
        assert!(covers("C3") && covers("C9") && covers("E5") && covers("Z12"));
        assert!(!covers("A1") && !covers("E6") && !covers("C10"));

        book.set_cell_style(s, at("E5"), None);
        let ranges = book.tall_style_ranges(s);
        assert!(
            !ranges.iter().any(|r| r.contains(at("E5"))),
            "follows writes"
        );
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

    /// How a cell looks, worked out the way it was before layers were
    /// indexed: every layer on the sheet checked, in order.
    fn folded(book: &Book, at: CellRef) -> CellStyle {
        let grid = book.grid(S).unwrap();
        let mut style = grid
            .cell_styles
            .get(&at)
            .or_else(|| grid.row_styles.get(&at.row))
            .or_else(|| grid.col_styles.get(&at.col))
            .copied()
            .unwrap_or_default();
        for (range, patch) in book.style_layers(S) {
            if range.contains(at) {
                patch.apply(&mut style);
            }
        }
        style
    }

    fn random_patch(rng: &mut Rng) -> StylePatch {
        let color = |rng: &mut Rng| Color::rgb(rng.below(4) * 0x40_0000);
        if rng.chance(5) {
            return StylePatch::clear();
        }
        let mut patch = StylePatch::default();
        for _ in 0..1 + rng.below(3) {
            match rng.below(9) {
                0 => patch.bold = Some(rng.chance(50)),
                1 => patch.italic = Some(rng.chance(50)),
                2 => patch.fill = Some(rng.chance(80).then(|| color(rng))),
                3 => patch.fill_pattern = Some(crate::FillPattern::Gray125),
                4 => patch.fill_background = Some(Some(color(rng))),
                5 => {
                    patch.h_align =
                        Some([HAlign::Left, HAlign::Center, HAlign::Right][rng.below(3) as usize])
                }
                6 => patch.left = Some(rng.chance(70).then(Border::thin)),
                7 => patch.indent = Some(rng.below(4) as u8),
                _ => patch.font_color = Some(Some(color(rng))),
            }
        }
        patch
    }

    /// Several ranges at once look and undo as one after another does.
    #[test]
    fn a_style_laid_on_several_ranges_is_as_laid_on_each() {
        let mut rng = Rng::new(5);
        let mut together = Book::new();
        let mut apart = Book::new();
        for _ in 0..200 {
            let patch = random_patch(&mut rng);
            let ranges: Vec<CellRange> = (0..1 + rng.below(6)).map(|_| rng.range()).collect();
            let was = together.style_layers(S).to_vec();
            let edit = together.set_style_on(S, &ranges, patch);
            let after = together.style_layers(S).to_vec();
            together.undo_style(edit);
            assert_eq!(together.style_layers(S), was);
            together.set_style_on(S, &ranges, patch);
            assert_eq!(together.style_layers(S), after);
            for range in &ranges {
                apart.set_style(S, *range, patch);
            }
            for _ in 0..20 {
                let at = rng.probe(&ranges);
                assert_eq!(together.style_at(S, at), apart.style_at(S, at), "{at}");
            }
        }
    }

    /// The layers were gone through once for each range: minutes here.
    #[test]
    fn many_separate_cells_are_styled_in_a_moment() {
        let cells: Vec<CellRange> = (0..100_000)
            .map(|n| CellRange::single(CellRef::new(n * 2, n % 50)))
            .collect();
        let bold = |on| StylePatch {
            bold: Some(on),
            ..StylePatch::default()
        };
        let mut book = Book::new();
        let start = std::time::Instant::now();
        book.set_style_on(S, &cells, bold(true));
        let off = book.set_style_on(S, &cells, bold(false));
        assert_eq!(book.style_layers(S).len(), cells.len());
        book.undo_style(off);
        assert!(book.style_at(S, cells[70_000].start).bold);
        let took = start.elapsed();
        assert!(took.as_secs() < 20, "{took:?}");
    }

    enum Undo {
        Style(crate::StyleEdit),
        Lines(Box<crate::LinesUndo>),
        Sort(crate::SortUndo),
    }

    /// Random edits of every kind that moves styles, each followed by a
    /// check of cells near the layers' edges against [`folded`].
    #[test]
    fn indexed_styles_match_folding_every_layer() {
        let mut rng = Rng::new(11);
        let mut book = Book::new();
        let mut undo: Vec<Undo> = Vec::new();
        let mut most = 0;
        for step in 0..1_500 {
            match rng.below(100) {
                0..45 => {
                    let edit = book.set_style(S, rng.range(), random_patch(&mut rng));
                    undo.push(Undo::Style(edit));
                }
                45..60 => match undo.pop() {
                    Some(Undo::Style(edit)) => book.undo_style(edit),
                    Some(Undo::Lines(lines)) => _ = book.undo_lines(*lines),
                    Some(Undo::Sort(sort)) => _ = book.undo_sort(sort),
                    None => {}
                },
                60..70 => {
                    let axis = if rng.chance(50) {
                        Axis::Rows
                    } else {
                        Axis::Cols
                    };
                    let at = rng.probe(&[]);
                    let start = if axis == Axis::Rows { at.row } else { at.col };
                    let count = 1 + rng.below(3);
                    let edit = if rng.chance(50) {
                        LineEdit::insert(axis, start, count)
                    } else {
                        LineEdit::delete(axis, start.min(axis.size() - count), count)
                    };
                    if let Ok(lines) = book.edit_lines(S, edit) {
                        undo.push(Undo::Lines(Box::new(lines)));
                    }
                }
                70..76 => {
                    // Rows of numbers sorted, carrying their styles along.
                    let top = rng.row().min(MAX_ROWS - 12);
                    for row in top..top + 10 {
                        let n = rng.below(100).to_string();
                        book.set_input(S, CellRef::new(row, 1), &n).unwrap();
                    }
                    let range = CellRange::new(CellRef::new(top, 0), CellRef::new(top + 9, 3));
                    if let Ok(sort) = book.sort(S, range, &[crate::SortKey::ascending(1)]) {
                        undo.push(Undo::Sort(sort));
                    }
                }
                76..86 => {
                    let at = rng.probe(&[]);
                    let mut style = CellStyle::default();
                    random_patch(&mut rng).apply(&mut style);
                    book.set_cell_style(S, at, rng.chance(80).then_some(style));
                }
                86..92 => {
                    let mut style = CellStyle::default();
                    random_patch(&mut rng).apply(&mut style);
                    let at = rng.probe(&[]);
                    if rng.chance(50) {
                        book.set_row_style(S, at.row, Some(style));
                    } else {
                        book.set_col_style(S, at.col, Some(style));
                    }
                }
                92..95 => {
                    // Layers put back as undo in the app does, which leaves
                    // the edits made since without meaning.
                    let mut layers = book.style_layers(S).to_vec();
                    layers.truncate(rng.below(layers.len() as u32 + 1) as usize);
                    book.set_style_layers(S, layers);
                    undo.clear();
                }
                _ => {
                    // A copy of the sheet looks the same.
                    let copy = book.clone();
                    let ranges: Vec<CellRange> =
                        book.style_layers(S).iter().map(|(r, _)| *r).collect();
                    for _ in 0..20 {
                        let at = rng.probe(&ranges);
                        assert_eq!(copy.style_at(S, at), folded(&book, at));
                    }
                }
            }
            let ranges: Vec<CellRange> = book.style_layers(S).iter().map(|(r, _)| *r).collect();
            most = most.max(ranges.len());
            for _ in 0..40 {
                let at = rng.probe(&ranges);
                assert_eq!(
                    book.style_at(S, at),
                    folded(&book, at),
                    "step {step}, at {at}"
                );
            }
        }
        assert!(most > 40, "the layers piled up ({most})");
    }

    /// Number format layers are indexed the same way: a cell's format is
    /// the last layer over it, else the one stored for it.
    #[test]
    fn indexed_formats_match_a_scan() {
        use crate::NumberFormat;
        let mut rng = Rng::new(3);
        let mut book = Book::new();
        let codes = ["0.00", "General", "0%", "yyyy-mm-dd", "@"];
        let mut undo = Vec::new();
        for step in 0..1_500 {
            let code = codes[rng.below(codes.len() as u32) as usize];
            match rng.below(100) {
                0..50 => book.set_format(S, rng.range(), NumberFormat::new(code)),
                50..62 => {
                    let at = rng.probe(&[]);
                    book.set_cell_format(S, at, rng.chance(80).then(|| NumberFormat::new(code)));
                }
                62..72 => {
                    let at = rng.probe(&[]);
                    let input = ["12%", "3.5", "2026-11-09", "x"][rng.below(4) as usize];
                    book.set_input(S, at, input).unwrap();
                }
                72..82 => {
                    let axis = if rng.chance(50) {
                        Axis::Rows
                    } else {
                        Axis::Cols
                    };
                    let at = rng.probe(&[]);
                    let start = if axis == Axis::Rows { at.row } else { at.col };
                    let edit = if rng.chance(50) {
                        LineEdit::insert(axis, start, 1)
                    } else {
                        LineEdit::delete(axis, start, 1)
                    };
                    if let Ok(lines) = book.edit_lines(S, edit) {
                        undo.push(lines);
                    }
                }
                82..92 => {
                    if let Some(lines) = undo.pop() {
                        book.undo_lines(lines);
                    }
                }
                _ => {
                    let mut layers = book.format_layers(S).to_vec();
                    layers.truncate(rng.below(layers.len() as u32 + 1) as usize);
                    book.set_format_layers(S, layers);
                    undo.clear();
                }
            }
            let grid = book.grid(S).unwrap();
            let ranges: Vec<CellRange> = grid.formats.iter().map(|(r, _)| *r).collect();
            for _ in 0..40 {
                let at = rng.probe(&ranges);
                let applied = book
                    .format_layers(S)
                    .iter()
                    .rev()
                    .find(|(r, _)| r.contains(at))
                    .map(|(_, f)| f)
                    .or_else(|| grid.cell_formats.get(&at));
                assert_eq!(book.applied_format(S, at), applied, "step {step}, at {at}");
                // Without one, the format the input implies shows, which
                // the layers have nothing to do with.
                if let Some(f) = applied {
                    let shown = Some(f).filter(|f| !f.is_plain_general());
                    assert_eq!(book.format_at(S, at), shown, "step {step}, at {at}");
                }
            }
        }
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
