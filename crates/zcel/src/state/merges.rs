//! Merged cells: merging and unmerging the selection, and what selecting,
//! moving, pasting and filling do with merged cells.
//!
//! As in other spreadsheets a merged cell acts as its top-left cell, its
//! anchor: selections grow to take in whole merged cells, the active cell
//! is always an anchor (so edits go there), and moving steps over the
//! rest of a merged cell. Merging and unmerging are undoable steps, kept
//! with the sheet's format layers.

use zcel_core::{CellRange, CellRef, HAlign, MAX_COLS, MAX_ROWS, MergeError, StylePatch};

use super::styling::FormatLayers;
use super::{Clip, FillHow, GridState};

/// Merge Across makes at most this many merged cells at once.
const MAX_ACROSS_ROWS: u32 = 100_000;

/// At most this many cells are stepped over when a selection is extended
/// past merged cells.
const MAX_EXTEND_STEPS: u32 = 100_000;

/// The ways of merging the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeKind {
    /// Merge Cells: the selection becomes one cell.
    Merge,
    /// Merge & Center: one cell, with its contents centred.
    Center,
    /// Merge Across: each selected row becomes one cell.
    Across,
}

fn intersection(a: &CellRange, b: &CellRange) -> Option<CellRange> {
    let start = CellRef::new(a.start.row.max(b.start.row), a.start.col.max(b.start.col));
    let end = CellRef::new(a.end.row.min(b.end.row), a.end.col.min(b.end.col));
    (start.row <= end.row && start.col <= end.col).then_some(CellRange { start, end })
}

fn encloses(outer: &CellRange, inner: &CellRange) -> bool {
    outer.contains(inner.start) && outer.contains(inner.end)
}

fn sorted(mut merges: Vec<CellRange>) -> Vec<CellRange> {
    merges.sort_unstable_by_key(|m| (m.start, m.end));
    merges
}

impl GridState {
    /// The current sheet's merged ranges.
    pub fn merges(&self) -> &[CellRange] {
        self.book.merges(self.sheet)
    }

    /// The merged ranges with a cell in the frozen panes or among the
    /// scrolling lines that fill a cell area `width` by `height` pixels:
    /// the ones a frame may have to draw, however many the sheet holds.
    pub fn merges_on_screen(&self, width: f32, height: f32) -> Vec<CellRange> {
        if self.merges().is_empty() {
            return Vec::new();
        }
        let frozen = self.frozen();
        let span = |frozen: u32, on_screen: Vec<u32>| {
            let scrolling = match (on_screen.first(), on_screen.last()) {
                (Some(first), Some(last)) => Some((*first, *last)),
                _ => None,
            };
            [(frozen > 0).then(|| (0, frozen - 1)), scrolling]
        };
        let rows = span(frozen.rows, self.rows_on_screen(height));
        let cols = span(frozen.cols, self.cols_on_screen(width));
        let mut merges: Vec<CellRange> = Vec::new();
        for (r0, r1) in rows.into_iter().flatten() {
            for (c0, c1) in cols.into_iter().flatten() {
                let pane = CellRange::new(CellRef::new(r0, c0), CellRef::new(r1, c1));
                for merge in self.book.merges_in(self.sheet, pane) {
                    if !merges.contains(&merge) {
                        merges.push(merge);
                    }
                }
            }
        }
        merges
    }

    /// The merged range `at` is part of, if any.
    pub fn merge_at(&self, at: CellRef) -> Option<CellRange> {
        self.book.merge_at(self.sheet, at)
    }

    /// The cell standing for `at`: its merged cell's anchor, or itself.
    pub fn merge_anchor(&self, at: CellRef) -> CellRef {
        self.book.merge_anchor(self.sheet, at)
    }

    /// The cells from `anchor` to `extent`, grown to take in the merged
    /// cells they touch. Whole rows or columns stay as they are, so lines
    /// can be inserted into and deleted from merged cells.
    pub(super) fn selected(&self, anchor: CellRef, extent: CellRef) -> CellRange {
        let range = CellRange::new(anchor, extent);
        if range.rows() == MAX_ROWS || range.cols() == MAX_COLS {
            range
        } else {
            self.book.expand_to_merges(self.sheet, range)
        }
    }

    /// The first cell from `at` (down, or else right) that is not merged
    /// away: the active cell of a whole row or column.
    pub(super) fn unmerged_from(&self, at: CellRef, down: bool) -> CellRef {
        let mut at = at;
        while let Some(m) = self.merge_at(at).filter(|m| m.start != at) {
            let next = if down {
                CellRef::new(m.end.row + 1, at.col)
            } else {
                CellRef::new(at.row, m.end.col + 1)
            };
            if next.row >= MAX_ROWS || next.col >= MAX_COLS {
                return m.start;
            }
            at = next;
        }
        at
    }

    /// Whether the selection is one cell, merged or not.
    pub fn selection_is_cell(&self) -> bool {
        let selection = self.selection();
        selection.is_single() || self.merge_at(self.active) == Some(selection)
    }

    /// Merged ranges lying entirely inside `range`.
    pub(super) fn merges_inside(&self, range: CellRange) -> Vec<CellRange> {
        self.book
            .merges_in(self.sheet, range)
            .filter(|m| encloses(&range, m))
            .collect()
    }

    /// Merges the selection, as one undoable step, and returns how many
    /// values that discarded: a merged cell keeps only its upper-left value
    /// (Undo brings the others back). Merging a selection that is one
    /// merged cell (except across) unmerges it instead, as the toolbar
    /// buttons of other spreadsheets toggle.
    pub fn merge_cells(&mut self, kind: MergeKind) -> Result<usize, MergeError> {
        if let Some(result) = self.repeated(move |s| s.merge_cells(kind)) {
            return result;
        }
        if !self.commit() {
            return Ok(0);
        }
        // Each area selected becomes a merged cell of its own, unless
        // two of them share cells, which Excel refuses too.
        if self.several_areas() && super::areas::overlapping(&self.areas()) {
            self.refuse(super::OVERLAPPING_SELECTIONS);
            return Ok(0);
        }
        if !self.group_others().is_empty() {
            return self.merge_in_group(kind);
        }
        // A merged cell among areas still to be merged stays merged; when
        // each of them is one already, they are all unmerged.
        let merged = |a: &CellRange| self.merge_at(a.start) == Some(*a);
        let keep = kind != MergeKind::Across && !self.areas().iter().all(merged);
        let mut lost = 0;
        if let Some(result) = self.try_areas(|s| {
            if keep && s.merge_at(s.active) == Some(s.selection()) {
                if kind == MergeKind::Center {
                    s.set_style(StylePatch {
                        h_align: Some(HAlign::Center),
                        ..StylePatch::default()
                    });
                }
                return Ok(());
            }
            s.merge_cells(kind).map(|n| lost += n)
        }) {
            return result.map(|()| lost);
        }
        let selection = self.selection();
        if kind != MergeKind::Across && self.selection_is_cell() && !selection.is_single() {
            self.unmerge_cells();
            return Ok(0);
        }
        let across = kind == MergeKind::Across;
        let regions: Vec<CellRange> = if across {
            if selection.cols() < 2 {
                return Err(MergeError::SingleCell);
            }
            if selection.rows() > MAX_ACROSS_ROWS {
                return Err(MergeError::TooLarge);
            }
            (selection.start.row..=selection.end.row)
                .map(|row| {
                    CellRange::new(
                        CellRef::new(row, selection.start.col),
                        CellRef::new(row, selection.end.col),
                    )
                })
                .collect()
        } else {
            vec![selection]
        };

        let sheet = self.sheet;
        let previous = FormatLayers::capture(&self.book, sheet);
        let (edits, discarded) = self.book.merge_edits(sheet, selection, across);
        // Merged cells the selection takes in give way to the new ones.
        self.book.unmerge(sheet, selection);
        for region in &regions {
            if let Err(e) = self.book.merge(sheet, *region) {
                previous.restore(&mut self.book, sheet);
                return Err(e);
            }
        }
        if kind == MergeKind::Center {
            let center = StylePatch {
                h_align: Some(HAlign::Center),
                ..StylePatch::default()
            };
            self.book.set_style(sheet, selection, center);
        }
        self.clip = None;
        self.apply_inputs_with(edits, Some(previous));
        self.active = selection.start;
        self.anchor = selection.start;
        self.extent = selection.end;
        self.tab_origin = None;
        Ok(discarded)
    }

    /// [`GridState::merge_cells`] on every sheet of the group. The sheet
    /// shown says whether to merge or to unmerge.
    fn merge_in_group(&mut self, kind: MergeKind) -> Result<usize, MergeError> {
        let is_merged = |s: &Self| {
            let areas = s.areas();
            areas.iter().all(|a| s.merge_at(a.start) == Some(*a))
        };
        if kind != MergeKind::Across && is_merged(self) {
            self.unmerge_cells();
            return Ok(0);
        }
        let (mut lost, mut failed) = (0, None);
        self.over_group_while(|s| {
            if kind != MergeKind::Across && is_merged(s) {
                // As it is to be already, but for where its text goes.
                if kind == MergeKind::Center {
                    s.set_style(StylePatch {
                        h_align: Some(HAlign::Center),
                        ..StylePatch::default()
                    });
                }
                return true;
            }
            match s.merge_cells(kind) {
                Ok(n) => lost += n,
                Err(e) => failed = Some(e),
            }
            failed.is_none()
        });
        failed.map_or(Ok(lost), Err)
    }

    /// Unmerges every merged cell in the selection, as one undoable step.
    /// Each keeps its value in its top-left cell.
    pub fn unmerge_cells(&mut self) {
        if self.repeated(Self::unmerge_cells).is_some() {
            return;
        }
        if !self.commit() {
            return;
        }
        if self.over_group(Self::unmerge_cells) || self.over_areas(Self::unmerge_cells) {
            return;
        }
        let previous = FormatLayers::capture(&self.book, self.sheet);
        if self.book.unmerge(self.sheet, self.selection()) > 0 {
            self.apply_with(Vec::new(), Some(previous));
        }
    }

    // ---- Moving ----------------------------------------------------------

    /// `from` moved by `rows` and `cols` (as [`GridState::step`] does),
    /// starting from the far side of the merged cell it is part of, so
    /// moving off a merged cell leaves it whole.
    pub(super) fn step_out(&self, from: CellRef, rows: i64, cols: i64) -> CellRef {
        let from = match self.merge_at(from) {
            Some(m) => CellRef::new(
                if rows > 0 { m.end.row } else { from.row },
                if cols > 0 { m.end.col } else { from.col },
            ),
            None => from,
        };
        self.step(from, rows, cols)
    }

    /// Where Shift+arrow moves the selection's extent: its edge moves by
    /// one cell and on over merged cells, so the selection always changes
    /// (unless it reaches the sheet's edge).
    pub(super) fn extend_step(&self, rows: i64, cols: i64) -> CellRef {
        if self.merges().is_empty() {
            return self.step(self.extent, rows, cols);
        }
        let before = self.selection();
        // The edge on the extent's side moves, or with the extent beside
        // the anchor, the edge in the direction of movement.
        let mut extent = self.extent;
        if cols != 0 {
            let far = extent.col > self.anchor.col || (extent.col == self.anchor.col && cols > 0);
            extent.col = if far {
                before.end.col
            } else {
                before.start.col
            };
        }
        if rows != 0 {
            let far = extent.row > self.anchor.row || (extent.row == self.anchor.row && rows > 0);
            extent.row = if far {
                before.end.row
            } else {
                before.start.row
            };
        }
        for _ in 0..MAX_EXTEND_STEPS {
            let next = self.step(extent, rows, cols);
            if next == extent {
                break;
            }
            extent = next;
            let after = self.selected(self.anchor, extent);
            if after != before {
                break;
            }
        }
        extent
    }

    // ---- Pasting and filling ---------------------------------------------

    /// The current sheet's merged ranges after pasting `clip` into `dest`,
    /// its block tiled `tiles` times, or `None` when they stay as they are.
    /// Merged cells inside `dest` give way to the copied ones (none, for
    /// text from other apps), and cutting moves them. A merged cell partly
    /// inside `dest` is refused, unless only its anchor is: a value can be
    /// pasted into a merged cell.
    pub(super) fn pasted_merges(
        &self,
        clip: &Clip,
        dest: CellRange,
        (tile_rows, tile_cols): (u32, u32),
    ) -> Result<Option<Vec<CellRange>>, MergeError> {
        let original = sorted(self.merges().to_vec());
        let moved = clip.cut && clip.sheet == Some(self.sheet);
        let mut merges: Vec<CellRange> = original
            .iter()
            .filter(|m| !(moved && clip.merges.contains(m)) && !encloses(&dest, m))
            .copied()
            .collect();
        let broken = |m: &CellRange| {
            intersection(m, &dest).is_some_and(|part| part != CellRange::single(m.start))
        };
        if merges.iter().any(broken) {
            return Err(MergeError::PartOfMerge);
        }
        let (rows, cols) = (clip.source.rows(), clip.source.cols());
        for tile_row in 0..tile_rows {
            for tile_col in 0..tile_cols {
                let dr = i64::from(dest.start.row) + i64::from(tile_row * rows)
                    - i64::from(clip.source.start.row);
                let dc = i64::from(dest.start.col) + i64::from(tile_col * cols)
                    - i64::from(clip.source.start.col);
                for m in &clip.merges {
                    let start = m.start.offset(dr, dc);
                    let end = m.end.offset(dr, dc);
                    // Merged cells pushed past the sheet's edge are left out.
                    if start.offset(-dr, -dc) != m.start || end.offset(-dr, -dc) != m.end {
                        continue;
                    }
                    let pasted = CellRange::new(start, end);
                    if merges.iter().any(|k| intersection(k, &pasted).is_some()) {
                        return Err(MergeError::PartOfMerge);
                    }
                    merges.push(pasted);
                }
            }
        }
        let merges = sorted(merges);
        Ok((merges != original).then_some(merges))
    }

    /// Whether merged cells keep a fill over `region` from happening: fills
    /// do not cross merged cells.
    pub(super) fn check_fill(&self, region: CellRange) -> Result<(), MergeError> {
        match self.book.merges_in(self.sheet, region).next() {
            Some(_) => Err(MergeError::DifferentSizes),
            None => Ok(()),
        }
    }

    /// [`GridState::fill_down`], saying why when merged cells keep it from
    /// filling.
    pub fn try_fill_down(&mut self) -> Result<(), MergeError> {
        if let Some(result) = self.repeated(Self::try_fill_down) {
            return result;
        }
        if self.spreads() {
            return self.try_fill_areas(Self::fill_down);
        }
        let s = self.selection();
        let above = CellRef::new(s.start.row.saturating_sub(1), s.start.col);
        self.check_fill(CellRange::new(above, s.end))?;
        self.fill_down();
        Ok(())
    }

    /// [`GridState::fill_right`], saying why when merged cells keep it from
    /// filling.
    pub fn try_fill_right(&mut self) -> Result<(), MergeError> {
        if let Some(result) = self.repeated(Self::try_fill_right) {
            return result;
        }
        if self.spreads() {
            return self.try_fill_areas(Self::fill_right);
        }
        let s = self.selection();
        let left = CellRef::new(s.start.row, s.start.col.saturating_sub(1));
        self.check_fill(CellRange::new(left, s.end))?;
        self.fill_right();
        Ok(())
    }

    /// [`GridState::fill_to_as`], saying why when merged cells keep it
    /// from filling.
    pub fn try_fill_to_as(&mut self, target: CellRange, how: FillHow) -> Result<(), MergeError> {
        let s = self.selection();
        if target != s {
            let start = CellRef::new(
                s.start.row.min(target.start.row),
                s.start.col.min(target.start.col),
            );
            let end = CellRef::new(s.end.row.max(target.end.row), s.end.col.max(target.end.col));
            self.check_fill(CellRange::new(start, end))?;
        }
        self.fill_to_as(target, how);
        Ok(())
    }

    /// A fill over several areas, when no merged cells are in the way
    /// of any.
    pub(super) fn try_fill_areas(&mut self, fill: fn(&mut Self)) -> Result<(), MergeError> {
        for area in self.areas() {
            self.check_fill(area)?;
        }
        fill(self);
        Ok(())
    }

    /// Runs a fill or a merge for each area selected, as one undoable
    /// step, when several are: Excel fills each from its own first
    /// cells. Merged cells in the way of one keep all from changing.
    pub(super) fn try_areas(
        &mut self,
        mut fill: impl FnMut(&mut Self) -> Result<(), MergeError>,
    ) -> Option<Result<(), MergeError>> {
        if !self.spreads() {
            return None;
        }
        let mut result = Ok(());
        let areas = self.areas();
        self.over_these(areas, |s| {
            result = fill(s);
            result.is_ok()
        });
        Some(result)
    }

    /// Whether a fill reading `source` and writing `dest` would touch
    /// merged cells.
    pub(super) fn fill_meets_merges(&self, source: CellRange, dest: CellRange) -> bool {
        self.book.merges_in(self.sheet, source).next().is_some()
            || self.book.merges_in(self.sheet, dest).next().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::state;
    use super::*;
    use zcel_core::{Axis, Direction, SortError};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(at(a), at(b))
    }

    fn merges(s: &GridState) -> Vec<String> {
        sorted(s.merges().to_vec())
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    /// A state with `cells` filled and `area` selected.
    fn with(cells: &[(&str, &str)], area: &str) -> GridState {
        let mut s = state();
        for (cell, input) in cells {
            s.set_cell(at(cell), input).unwrap();
        }
        let r = range(area);
        s.select(r.start, false);
        s.select(r.end, true);
        s
    }

    #[test]
    fn merging_keeps_the_upper_left_value_and_undoes() {
        let mut s = with(&[("A1", "keep"), ("B2", "lose"), ("C1", "=A1&B2")], "B2:A1");
        assert_eq!(s.merge_cells(MergeKind::Merge), Ok(1));
        assert_eq!(merges(&s), ["A1:B2"]);
        assert_eq!(s.input(at("B2")), None);
        assert_eq!(s.display(at("C1")).as_deref(), Some("keep"));
        assert_eq!((s.active(), s.selection()), (at("A1"), range("A1:B2")));
        assert!(s.selection_is_cell());
        assert_eq!(s.name_box_text(), "A1", "the name box shows the anchor");

        s.undo();
        assert!(s.merges().is_empty());
        assert_eq!(s.input(at("B2")).as_deref(), Some("lose"));
        s.redo();
        assert_eq!(merges(&s), ["A1:B2"]);
        assert_eq!(s.input(at("B2")), None);

        // Merging a merged cell again unmerges it.
        assert_eq!(s.merge_cells(MergeKind::Center), Ok(0));
        assert!(s.merges().is_empty());
        assert_eq!(s.input(at("A1")).as_deref(), Some("keep"));
        s.undo();
        assert_eq!(merges(&s), ["A1:B2"]);
    }

    #[test]
    fn merge_and_center_and_merge_across() {
        let mut s = with(&[("B1", "title"), ("C2", "x")], "A1:C2");
        assert_eq!(s.merge_cells(MergeKind::Across), Ok(0), "a value per row");
        assert_eq!(merges(&s), ["A1:C1", "A2:C2"]);
        assert_eq!(
            s.input(at("A1")).as_deref(),
            Some("title"),
            "moved to the anchor"
        );
        assert_eq!(s.input(at("A2")).as_deref(), Some("x"));
        s.undo();
        assert_eq!(s.input(at("B1")).as_deref(), Some("title"));

        assert_eq!(s.merge_cells(MergeKind::Center), Ok(1));
        assert_eq!(merges(&s), ["A1:C2"]);
        assert_eq!(s.style_at(at("A1")).h_align, HAlign::Center);
        s.undo();
        assert_eq!(s.style_at(at("A1")).h_align, HAlign::General);

        s.select(at("D4"), false);
        assert_eq!(s.merge_cells(MergeKind::Merge), Err(MergeError::SingleCell));
        s.select(at("D9"), true);
        assert_eq!(
            s.merge_cells(MergeKind::Across),
            Err(MergeError::SingleCell)
        );
        // Merging around merged cells takes them in.
        s.merge_cells(MergeKind::Merge).unwrap();
        s.select(at("C3"), false);
        s.select(at("D4"), true);
        assert_eq!(s.selection(), range("C3:D9"), "grows over D4:D9");
        s.merge_cells(MergeKind::Merge).unwrap();
        assert_eq!(merges(&s), ["C3:D9"]);
        s.unmerge_cells();
        assert!(s.merges().is_empty());
        s.undo();
        s.clear_formatting();
        assert!(s.merges().is_empty(), "clearing formats unmerges");
        s.undo();
        assert_eq!(merges(&s), ["C3:D9"]);
    }

    #[test]
    fn clicks_and_selections_take_whole_merged_cells() {
        let mut s = with(&[], "B2:C3");
        s.merge_cells(MergeKind::Merge).unwrap();
        s.select(at("C3"), false);
        assert_eq!((s.active(), s.selection()), (at("B2"), range("B2:C3")));
        // A selection reaching into a merged cell grows over it.
        s.select(at("A1"), false);
        s.select(at("B2"), true);
        assert_eq!(s.selection(), range("A1:C3"));
        s.drag_to(at("B3"));
        assert_eq!(s.selection(), range("A1:C3"));
        s.drag_to(at("A3"));
        assert_eq!(s.selection(), range("A1:A3"));
        s.select_columns(2, false);
        assert_eq!(s.selection().to_string(), "C:C", "whole lines stay");
        // Typing goes into the merged cell's anchor.
        s.select(at("C2"), false);
        s.type_text("hi");
        s.confirm(true);
        assert_eq!(s.input(at("B2")).as_deref(), Some("hi"));
        assert_eq!(s.active(), at("B4"), "Enter steps below the merged cell");
        s.select(at("C3"), false);
        assert_eq!(s.formula_text(), "hi");
    }

    #[test]
    fn moving_steps_over_merged_cells() {
        let mut s = with(&[], "B2:C3");
        s.merge_cells(MergeKind::Merge).unwrap();
        s.arrow(Direction::Right, false);
        assert_eq!(s.active(), at("D2"));
        s.arrow(Direction::Left, false);
        assert_eq!(s.active(), at("B2"), "into the merged cell");
        s.arrow(Direction::Down, false);
        assert_eq!(s.active(), at("B4"));
        s.select(at("C1"), false);
        s.arrow(Direction::Down, false);
        assert_eq!(s.active(), at("B2"));
        s.arrow(Direction::Up, false);
        assert_eq!(s.active(), at("B1"));
        s.select(at("B2"), false);
        s.tab(true);
        assert_eq!(s.active(), at("D2"));
        s.tab(false);
        s.tab(false);
        assert_eq!(s.active(), at("A2"));

        // Shift+arrows move the selection's edge past merged cells.
        s.select(at("B2"), false);
        s.arrow(Direction::Right, true);
        assert_eq!(s.selection(), range("B2:D3"));
        s.arrow(Direction::Down, true);
        assert_eq!(s.selection(), range("B2:D4"));
        s.arrow(Direction::Left, true);
        assert_eq!(s.selection(), range("B2:C4"));
        s.arrow(Direction::Up, true);
        s.arrow(Direction::Left, true);
        assert_eq!(s.selection(), range("A2:C3"));

        // Enter in a selection passes over the merged-away cells.
        s.select(at("A1"), false);
        s.select(at("C3"), true);
        let mut seen = Vec::new();
        for _ in 0..7 {
            seen.push(s.active().to_string());
            s.confirm(true);
        }
        assert_eq!(seen, ["A1", "A2", "A3", "B1", "B2", "C1", "A1"]);
    }

    #[test]
    fn copying_and_pasting_carries_merged_cells() {
        let mut s = with(&[("A1", "head"), ("C1", "x")], "A1:B1");
        s.merge_cells(MergeKind::Merge).unwrap();
        s.select(at("A1"), false);
        s.select(at("C1"), true);
        s.copy(false);
        s.select(at("A5"), false);
        s.paste(None);
        assert_eq!(merges(&s), ["A1:B1", "A5:B5"]);
        assert_eq!(s.input(at("A5")).as_deref(), Some("head"));
        assert_eq!(s.input(at("C5")).as_deref(), Some("x"));
        s.undo();
        assert_eq!(merges(&s), ["A1:B1"]);

        // Tiling repeats them; pasting over merged cells replaces them.
        s.select(at("A1"), false);
        s.select(at("C1"), true);
        s.copy(false);
        s.select(at("A5"), false);
        s.select(at("F6"), true);
        s.paste(None);
        assert_eq!(merges(&s), ["A1:B1", "A5:B5", "D5:E5", "A6:B6", "D6:E6"]);
        s.select(at("D5"), false);
        s.select(at("E6"), true);
        s.paste(Some("plain\ttext"));
        assert_eq!(merges(&s), ["A1:B1", "A5:B5", "A6:B6"]);

        // A paste that would break a merged cell is refused...
        s.select(at("B9"), false);
        s.copy(false);
        s.select(at("A5"), false);
        s.select(at("A6"), true);
        assert_eq!(s.selection(), range("A5:B6"));
        s.select(at("B5"), false);
        assert_eq!(s.active(), at("A5"));
        s.select(at("A8"), false);
        s.select(at("C8"), true);
        s.merge_cells(MergeKind::Merge).unwrap();
        s.select(at("B1"), false);
        s.select(at("C1"), true);
        assert_eq!(s.selection(), range("A1:C1"));
        s.select(at("C1"), false);
        s.select(at("D2"), true);
        s.copy(false);
        s.select(at("B7"), false);
        assert_eq!(s.try_paste(None), Err(MergeError::PartOfMerge));
        assert_eq!(s.input(at("B7")), None);
        // ...but a value can go into a merged cell.
        s.select(at("C1"), false);
        s.copy(false);
        s.select(at("B8"), false);
        assert_eq!(s.try_paste(None), Ok(()));
        assert_eq!(s.input(at("A8")).as_deref(), Some("x"));
        assert!(merges(&s).contains(&"A8:C8".to_owned()));

        // Cutting moves them.
        s.select(at("A5"), false);
        s.copy(true);
        s.select(at("H1"), false);
        s.paste(None);
        assert!(merges(&s).contains(&"H1:I1".to_owned()));
        assert!(!merges(&s).contains(&"A5:B5".to_owned()));
        assert_eq!(s.input(at("H1")).as_deref(), Some("head"));
    }

    #[test]
    fn fills_and_sorts_refuse_merged_cells() {
        let mut s = with(&[("A1", "1"), ("A2", "2"), ("B1", "b")], "B1:C1");
        s.merge_cells(MergeKind::Merge).unwrap();
        s.select(at("B1"), false);
        s.select(at("B4"), true);
        assert_eq!(s.try_fill_down(), Err(MergeError::DifferentSizes));
        assert_eq!(s.input(at("B4")), None);
        s.fill_down();
        assert_eq!(s.input(at("B4")), None, "refused without a message too");
        s.select(at("B1"), false);
        assert_eq!(
            s.try_fill_to_as(range("B1:C3"), FillHow::AUTO),
            Err(MergeError::DifferentSizes)
        );
        s.select(at("D1"), false);
        s.select(at("D2"), true);
        assert_eq!(s.try_fill_right(), Err(MergeError::DifferentSizes));
        s.select(at("E1"), false);
        s.select(at("E3"), true);
        assert_eq!(s.try_fill_down(), Ok(()));

        s.select(at("A1"), false);
        s.select(at("C2"), true);
        assert_eq!(
            s.sort_by_active(true, false),
            Err(SortError::MergedCells.message())
        );
    }

    #[test]
    fn merged_cells_follow_inserted_rows() {
        let mut s = with(&[("A1", "x")], "A1:B2");
        s.merge_cells(MergeKind::Merge).unwrap();
        s.select(at("A2"), false);
        assert_eq!(s.selection(), range("A1:B2"));
        s.select_rows(1, false);
        assert_eq!(s.active(), at("C2"), "not a merged-away cell");
        assert_eq!(s.selection().to_string(), "2:2");
        s.insert_lines(Axis::Rows).unwrap();
        assert_eq!(merges(&s), ["A1:B3"], "grows");
        s.undo();
        assert_eq!(merges(&s), ["A1:B2"]);
    }
}
