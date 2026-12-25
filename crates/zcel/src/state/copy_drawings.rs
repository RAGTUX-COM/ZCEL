//! Copying drawings: what a copy holds, pasting it on any sheet of any
//! window, and duplicating a drawing on its own sheet, each an undoable
//! step.

use std::sync::atomic::{AtomicU64, Ordering};

use zcel_core::{
    Anchor, Drawing, DrawingId, DrawingKind, Follows, Marker, SheetId, SlicerTies, TimelineTies,
};

use super::GridState;
use super::drawings::{CHART_SIZE, DrawingStep, Rect};

/// How far a copy lands from what it is a copy of, across and down, in
/// pixels at 100%: Excel's 12 points.
const COPY_STEP: f32 = 16.;
const TIMELINE_ELSEWHERE: &str = "zcel can't paste a timeline in another workbook: the PivotTables \
     it filters are not there";
const SLICER_ELSEWHERE: &str = "zcel can't paste a slicer in another workbook: what it filters is \
     not there";

/// What a copied slicer or timeline was of.
#[derive(Debug, Clone)]
pub enum FilterTies {
    Slicer(SlicerTies),
    Timeline(TimelineTies),
}

/// A drawing copied or cut. It holds all of the drawing, so it pastes
/// whatever becomes of the original, its book and its file.
#[derive(Debug, Clone)]
pub struct CopiedDrawing {
    /// Tells one copy from another, across windows.
    pub id: u64,
    /// The sheet it was on, of the book it was copied in.
    sheet: SheetId,
    /// The drawing, with what its element names in the file.
    pub drawing: Drawing,
    /// What it is in another book, which does not have the cells it
    /// reads.
    alone: DrawingKind,
    /// For a slicer or a timeline, what it was of.
    ties: Option<FilterTies>,
    /// Its width and height, in pixels at 100%.
    size: (f32, f32),
}

impl CopiedDrawing {
    /// Whether it pastes in another book than its own as itself: a slicer
    /// or a timeline has nothing to filter there.
    pub fn goes_anywhere(&self) -> bool {
        self.ties.is_none()
    }

    /// What it takes in memory, about, in bytes.
    pub fn weight(&self) -> usize {
        let picture = match &self.drawing.kind {
            kind @ DrawingKind::Picture(_) => kind.image().map_or(0, |p| p.bytes.len()),
            _ => 0,
        };
        let element = self.drawing.source.as_ref().map_or(0, |(xml, _)| xml.len());
        let parts = self.drawing.carried.iter().flat_map(|c| &c.parts);
        picture + element + parts.map(|p| p.bytes.len()).sum::<usize>()
    }
}

impl GridState {
    /// Whether what Copy takes is the selected drawing, not cells: one is
    /// selected, nothing is being typed, and it is of a kind that can be
    /// copied.
    pub fn copies_drawing(&self) -> bool {
        self.editor.is_none()
            && self.selected_drawing().is_some_and(|d| match &d.kind {
                // The part of a form control with what it is linked to is
                // the sheet's, not the drawing's (docs/limitations.md).
                // So is the object behind the picture of an embedded one.
                DrawingKind::Control(_) | DrawingKind::Embedded(_) => false,
                // One zcel cannot read is named by a part of its own.
                DrawingKind::Other(_) => d
                    .source
                    .as_ref()
                    .is_some_and(|(xml, _)| !xml.contains("slicer")),
                _ => true,
            })
    }

    /// Takes away the drawing [`Self::copy_drawing`] copies, and no other:
    /// with several selected only the one copied is cut, since the rest
    /// would be gone without a copy to paste.
    pub fn cut_drawing(&mut self) -> bool {
        let Some(id) = self.selected_drawing().map(|d| d.id) else {
            return false;
        };
        self.select_drawing(Some(id));
        self.delete_drawing()
    }

    /// Copies the selected drawing. `package` is the file the book was read
    /// from, which has the parts the drawing's element names.
    pub fn copy_drawing(&mut self, package: Option<&[u8]>) -> Option<CopiedDrawing> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        if !self.copies_drawing() {
            return None;
        }
        let drawing = self.selected_drawing()?;
        let rect = self.anchor_rect(&drawing.anchor);
        let zoom = self.zoom();
        let mut size = (rect.w / zoom, rect.h / zoom);
        // The chart of a chart sheet is as large as its window.
        if self.on_chart_sheet() || size == (0., 0.) {
            size = CHART_SIZE;
        }
        let (copy, ties) = match &drawing.kind {
            DrawingKind::Timeline(timeline) => {
                let mut copy = drawing.clone();
                let mut timeline = timeline.clone();
                // As far along as it is scrolled in this window.
                std::sync::Arc::make_mut(&mut timeline).scroll =
                    self.timeline_view(drawing.id)?.first;
                let ties = self.book.timeline_ties(&timeline.cache)?;
                copy.kind = DrawingKind::Timeline(timeline);
                (copy, Some(FilterTies::Timeline(ties)))
            }
            DrawingKind::Slicer(slicer) => {
                let ties = self.book.slicer_ties(&slicer.cache)?;
                (drawing.clone(), Some(FilterTies::Slicer(ties)))
            }
            _ => {
                let copy = zcel_io::copied_drawing(&self.book, self.sheet, drawing, package)?;
                (copy, None)
            }
        };
        let copied = CopiedDrawing {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            sheet: self.sheet,
            alone: self.book.drawing_alone(self.sheet, drawing),
            drawing: copy,
            ties,
            size,
        };
        // The cells copied before are not on the clipboard any more.
        self.clip = None;
        Some(copied)
    }

    /// Pastes a copied drawing, as Excel does: a step from the drawing
    /// that is selected, or with its corner at the active cell. It is
    /// selected then. `here` says whether it was copied in this book.
    pub fn paste_drawing(&mut self, copied: &CopiedDrawing, here: bool) -> bool {
        let zoom = self.zoom();
        let corner = match self.selected_drawing() {
            Some(beside) => {
                let rect = self.anchor_rect(&beside.anchor);
                (rect.x + COPY_STEP * zoom, rect.y + COPY_STEP * zoom)
            }
            None => {
                let at = self.active();
                (self.col_span(0, at.col), self.row_span(0, at.row))
            }
        };
        self.paste_drawing_at(copied, here, corner)
    }

    /// Pastes a copied drawing with its corner at `corner`, in pixels from
    /// the sheet's.
    pub fn paste_drawing_at(
        &mut self,
        copied: &CopiedDrawing,
        here: bool,
        (x, y): (f32, f32),
    ) -> bool {
        if self.on_chart_sheet() || !self.commit() {
            return false;
        }
        if let (Some(ties), false) = (&copied.ties, here) {
            self.refuse(match ties {
                FilterTies::Slicer(_) => SLICER_ELSEWHERE,
                FilterTies::Timeline(_) => TIMELINE_ELSEWHERE,
            });
            return false;
        }
        let mut drawing = copied.drawing.clone();
        if !here {
            // A chart's part would still name the cells of its own book.
            if matches!(drawing.kind, DrawingKind::Chart(_)) {
                (drawing.source, drawing.carried) = (None, None);
            }
            drawing.kind = copied.alone.clone();
            // The sheet of another file.
            drawing.moved_from = None;
        } else if copied.sheet != self.sheet && self.book.contains_sheet(copied.sheet) {
            drawing.kind = self.book.naming_sheet(copied.sheet, &drawing.kind);
        }
        let zoom = self.zoom();
        let rect = Rect {
            x: x.max(0.),
            y: y.max(0.),
            w: copied.size.0 * zoom,
            h: copied.size.1 * zoom,
        };
        let like = match drawing.anchor {
            // One that was on a chart sheet moves and sizes with cells
            // now.
            Anchor::Absolute { .. } if matches!(drawing.kind, DrawingKind::Chart(_)) => {
                Anchor::TwoCell {
                    from: Marker::default(),
                    to: Marker::default(),
                    follows: Follows::MoveAndSize,
                    size: None,
                }
            }
            anchor => anchor,
        };
        drawing.anchor = self.anchor_at(&like, rect);
        if let Some(ties) = &copied.ties {
            return self.paste_filter(drawing, ties);
        }
        let before = DrawingStep::capture(self);
        let id = self.book.paste_drawing(self.sheet, drawing);
        self.drawing = id;
        self.record_drawings(before);
        // Protection may have taken it off again.
        self.select_drawing(id);
        id.is_some()
    }

    /// Puts a copy of the selected drawing on its sheet: a step from it
    /// (Ctrl+D), or with its corner at `corner`.
    pub fn duplicate_drawing(
        &mut self,
        package: Option<&[u8]>,
        corner: Option<(f32, f32)>,
    ) -> Option<DrawingId> {
        if self.on_chart_sheet() {
            return None;
        }
        // What the clipboard holds is not touched.
        let clip = self.clip.clone();
        let copied = self.copy_drawing(package);
        self.clip = clip;
        let copied = copied?;
        let done = match corner {
            Some(corner) => self.paste_drawing_at(&copied, true, corner),
            None => self.paste_drawing(&copied, true),
        };
        self.drawing.filter(|_| done)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use zcel_core::chart::{Chart, ChartType};
    use zcel_core::{Book, Picture};

    use super::*;

    fn picture() -> Picture {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend([0, 0, 0, 40, 0, 0, 0, 20]);
        Picture::from_bytes(bytes, None).unwrap()
    }

    fn at(cell: &str) -> zcel_core::CellRef {
        cell.parse().unwrap()
    }

    fn rects(state: &GridState) -> Vec<(String, i32, i32, i32, i32)> {
        state
            .drawings()
            .map(|d| {
                let r = state.anchor_rect(&d.anchor);
                let n = |v: f32| v.round() as i32;
                (d.name.clone(), n(r.x), n(r.y), n(r.w), n(r.h))
            })
            .collect()
    }

    #[test]
    fn tab_goes_round_the_drawings_that_show() {
        let mut state = GridState::new(Book::new());
        for _ in 0..3 {
            state.insert_picture(picture(), None);
        }
        let mut seen = Vec::new();
        for forward in [true, true, true, false, false] {
            state.tab(forward);
            seen.push(state.selected_drawing().unwrap().name.clone());
        }
        assert_eq!(
            seen,
            ["1", "2", "3", "2", "1"].map(|n| format!("Picture {n}"))
        );
        assert_eq!(state.active(), at("A1"));
        state.select_drawing(None);
        state.tab(true);
        assert_eq!(state.active(), at("B1"));
    }

    #[test]
    fn a_cut_takes_only_what_it_copied() {
        let mut state = GridState::new(Book::new());
        for _ in 0..3 {
            state.insert_picture(picture(), None);
        }
        let ids: Vec<_> = state.drawings().map(|d| d.id).collect();
        state.select_drawings(&ids);
        let copied = state.copy_drawing(None).unwrap();
        assert!(state.cut_drawing());
        let left: Vec<_> = state.drawings().map(|d| d.name.clone()).collect();
        assert_eq!(left, ["Picture 1", "Picture 2"]);
        assert!(state.paste_drawing(&copied, true));
        assert_eq!(state.drawings().count(), 3);
        state.undo();
        state.undo();
        assert_eq!(state.drawings().count(), 3);
    }

    #[test]
    fn a_copy_lands_a_step_away_or_at_the_active_cell() {
        let mut state = GridState::new(Book::new());
        state.insert_picture(picture(), Some("a dot".into()));
        let copied = state.copy_drawing(None).unwrap();
        // Beside the one selected, and again from that.
        assert!(state.paste_drawing(&copied, true));
        assert!(state.paste_drawing(&copied, true));
        let named = |n: u32, x: i32, y: i32| (format!("Picture {n}"), x, y, 40, 20);
        assert_eq!(
            rects(&state),
            [named(1, 0, 0), named(2, 16, 16), named(3, 32, 32)]
        );
        assert_eq!(state.selected_drawing().unwrap().name, "Picture 3");
        let last = state.selected_drawing().unwrap();
        assert_eq!(last.description.as_deref(), Some("a dot"));
        // Each paste is a step of its own.
        state.undo();
        assert_eq!(rects(&state).len(), 2);
        state.redo();
        assert_eq!(rects(&state).len(), 3);
        // With cells selected, at the active cell.
        state.select(at("C3"), false);
        assert!(state.paste_drawing(&copied, true));
        let (x, y) = (state.col_span(0, 2), state.row_span(0, 2));
        assert_eq!(
            rects(&state)[3],
            named(4, x.round() as i32, y.round() as i32)
        );
    }

    #[test]
    fn a_duplicate_leaves_the_clipboard_and_the_original() {
        let mut state = GridState::new(Book::new());
        state.set_cell(at("A1"), "1").unwrap();
        state.select(at("A1"), false);
        state.copy(false).unwrap();
        state.insert_picture(picture(), None);
        let first = state.selected_drawing().unwrap().id;
        let second = state.duplicate_drawing(None, None).unwrap();
        assert_ne!(first, second);
        assert!(state.duplicate_drawing(None, Some((200., 100.))).is_some());
        assert_eq!(rects(&state)[2].1, 200);
        assert!(state.clip().is_some());
        // Nothing is selected: nothing is copied.
        state.select(at("B2"), false);
        assert!(state.duplicate_drawing(None, None).is_none());
        assert!(state.copy_drawing(None).is_none());
    }

    #[test]
    fn a_chart_reads_its_cells_from_another_sheet_and_its_values_in_another_book() {
        let mut state = GridState::new(Book::new());
        for (cell, input) in [("A1", "a"), ("A2", "b"), ("B1", "3"), ("B2", "4")] {
            state.set_cell(at(cell), input).unwrap();
        }
        state.select(at("A1"), false);
        state.insert_chart(ChartType::Column).unwrap();
        let copied = state.copy_drawing(None).unwrap();
        let values = |state: &GridState| -> (Option<String>, Vec<Option<f64>>) {
            let (_, chart) = state.selected_chart().unwrap();
            let chart: Arc<Chart> = chart;
            let source = chart.plots[0].series[0].values.clone().unwrap();
            let items = state.book.chart_source(state.sheet(), &source, false).0;
            (source.formula, items.into_iter().map(|i| i.0).collect())
        };
        state.add_sheet();
        assert!(state.paste_drawing(&copied, true));
        assert_eq!(
            values(&state),
            (Some("Sheet1!$B$1:$B$2".into()), vec![Some(3.), Some(4.)])
        );
        let mut other = GridState::new(Book::new());
        assert!(other.paste_drawing(&copied, false));
        assert_eq!(values(&other), (None, vec![Some(3.), Some(4.)]));
    }
}
