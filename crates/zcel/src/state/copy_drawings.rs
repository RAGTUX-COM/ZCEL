//! Copying drawings: what a copy holds, pasting it on any sheet of any
//! window, and duplicating a drawing on its own sheet, each an undoable
//! step.

use std::sync::atomic::{AtomicU64, Ordering};

use zcel_core::{
    Anchor, Drawing, DrawingId, DrawingKind, Follows, Marker, SheetId, SlicerTies, TimelineTies,
};

use super::GridState;
use super::drawings::{CHART_SIZE, Rect};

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

/// The drawings copied or cut together. It holds all of them, so they
/// paste whatever becomes of the originals, their book and its file.
#[derive(Debug, Clone)]
pub struct CopiedDrawing {
    /// Tells one copy from another, across windows.
    pub id: u64,
    /// The sheet they were on, of the book they were copied in.
    sheet: SheetId,
    /// Back to front.
    parts: Vec<Copied>,
}

/// One of the drawings copied.
#[derive(Debug, Clone)]
struct Copied {
    /// The drawing, with what its element names in the file.
    drawing: Drawing,
    /// What it is in another book, which does not have the cells it
    /// reads.
    alone: DrawingKind,
    /// For a slicer or a timeline, what it was of.
    ties: Option<FilterTies>,
    /// How far it is from the left and the top of them all, and its width
    /// and height, in pixels at 100%.
    offset: (f32, f32),
    size: (f32, f32),
}

impl CopiedDrawing {
    /// Whether it pastes in another book than its own as itself: a slicer
    /// or a timeline has nothing to filter there.
    pub fn goes_anywhere(&self) -> bool {
        self.parts.iter().all(|part| part.ties.is_none())
    }

    /// The names of what was copied.
    pub fn name(&self) -> String {
        let names: Vec<&str> = self.parts.iter().map(|p| p.drawing.name.as_str()).collect();
        names.join(", ")
    }

    /// What it takes in memory, about, in bytes.
    pub fn weight(&self) -> usize {
        self.parts.iter().map(Copied::weight).sum()
    }
}

impl Copied {
    fn weight(&self) -> usize {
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
    /// Whether what Copy takes is drawings, not cells: one that can be
    /// copied is selected, and nothing is being typed.
    pub fn copies_drawing(&self) -> bool {
        self.editor.is_none() && !self.drawings_to_copy().is_empty()
    }

    /// The selected drawings that are of a kind that can be copied, back
    /// to front.
    fn drawings_to_copy(&self) -> Vec<DrawingId> {
        let can = |d: &Drawing| match &d.kind {
            // The part of a form control with what it is linked to is
            // the sheet's, not the drawing's (docs/limitations.md).
            // So is the object behind the picture of an embedded one.
            // A signature line is one place of the workbook to sign.
            DrawingKind::Control(_) | DrawingKind::Embedded(_) | DrawingKind::Signature(_) => false,
            // One zcel cannot read is named by a part of its own.
            DrawingKind::Other(_) => d
                .source
                .as_ref()
                .is_some_and(|(xml, _)| !xml.contains("slicer")),
            _ => true,
        };
        let mut ids = self.selected_drawings();
        ids.retain(|id| self.book.drawing(self.sheet, *id).is_some_and(can));
        ids
    }

    /// Whether Copy and Cut leave out some of the drawings selected, being
    /// of kinds that are not copied.
    pub fn leaves_drawings_out(&self) -> bool {
        self.editor.is_none() && self.drawings_to_copy().len() < self.selected_drawings().len()
    }

    /// Whether a selected drawing was read from a file, which has what
    /// its element names.
    pub fn copies_from_file(&self) -> bool {
        self.selected_drawings().iter().any(|id| {
            let drawing = self.book.drawing(self.sheet, *id);
            drawing.is_some_and(|d| d.source.is_some())
        })
    }

    /// Takes away the drawings [`Self::copy_drawing`] copies, and no
    /// other: one that cannot be copied stays, since it would be gone
    /// without a copy to paste.
    pub fn cut_drawing(&mut self) -> bool {
        let ids = self.drawings_to_copy();
        if ids.is_empty() {
            return false;
        }
        self.select_drawings(&ids);
        self.delete_drawing()
    }

    /// Copies the selected drawings. `package` is the file the book was
    /// read from, which has the parts the drawings' elements name.
    pub fn copy_drawing(&mut self, package: Option<&[u8]>) -> Option<CopiedDrawing> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        if !self.copies_drawing() {
            return None;
        }
        let ids = self.drawings_to_copy();
        let (left, top) = self.corner_of(&ids)?;
        let parts: Option<Vec<Copied>> = ids
            .into_iter()
            .map(|id| self.copied(id, (left, top), package))
            .collect();
        let copied = CopiedDrawing {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            sheet: self.sheet,
            parts: parts?,
        };
        // The cells copied before are not on the clipboard any more.
        self.clip = None;
        Some(copied)
    }

    /// The left and the top of drawings, together.
    fn corner_of(&self, ids: &[DrawingId]) -> Option<(f32, f32)> {
        let rects = ids
            .iter()
            .filter_map(|id| self.book.drawing(self.sheet, *id))
            .map(|d| self.anchor_rect(&d.anchor));
        rects
            .map(|r| (r.x, r.y))
            .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1)))
    }

    /// Drawing `id`, copied with others whose left and top are `corner`.
    fn copied(&self, id: DrawingId, corner: (f32, f32), package: Option<&[u8]>) -> Option<Copied> {
        let drawing = self.book.drawing(self.sheet, id)?;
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
        Some(Copied {
            alone: self.book.drawing_alone(self.sheet, drawing),
            drawing: copy,
            ties,
            offset: ((rect.x - corner.0) / zoom, (rect.y - corner.1) / zoom),
            size,
        })
    }

    /// Pastes copied drawings, as Excel does: a step from those that are
    /// selected, or with their corner at the active cell. They are
    /// selected then. `here` says whether they were copied in this book.
    pub fn paste_drawing(&mut self, copied: &CopiedDrawing, here: bool) -> bool {
        let zoom = self.zoom();
        let corner = match self.corner_of(&self.selected_drawings()) {
            Some((x, y)) => (x + COPY_STEP * zoom, y + COPY_STEP * zoom),
            None => {
                let at = self.active();
                (self.col_span(0, at.col), self.row_span(0, at.row))
            }
        };
        self.paste_drawing_at(copied, here, corner)
    }

    /// Pastes copied drawings with their corner at `corner`, in pixels
    /// from the sheet's, as one undoable step.
    pub fn paste_drawing_at(
        &mut self,
        copied: &CopiedDrawing,
        here: bool,
        (x, y): (f32, f32),
    ) -> bool {
        if self.on_chart_sheet() || !self.commit() || !self.may_add_drawing() {
            return false;
        }
        if !here && let Some(ties) = copied.parts.iter().find_map(|p| p.ties.as_ref()) {
            self.refuse(match ties {
                FilterTies::Slicer(_) => SLICER_ELSEWHERE,
                FilterTies::Timeline(_) => TIMELINE_ELSEWHERE,
            });
            return false;
        }
        let corner = (x.max(0.), y.max(0.));
        let (tied, plain): (Vec<&Copied>, Vec<&Copied>) =
            copied.parts.iter().partition(|part| part.ties.is_some());
        let from = here.then_some(copied.sheet);
        if tied.is_empty() {
            return self.paste_plain(&plain, from, corner);
        }
        // What filters something is a step of its own, made one with the
        // others.
        let mut made = Vec::new();
        self.one_step(|s| {
            for part in tied {
                let Some(ties) = &part.ties else { continue };
                let drawing = s.to_paste(part, from, corner);
                if !s.paste_filter(drawing, ties) {
                    return false;
                }
                made.extend(s.selected_drawings());
            }
            if !plain.is_empty() {
                if !s.paste_plain(&plain, from, corner) {
                    return false;
                }
                made.extend(s.selected_drawings());
            }
            s.select_drawings(&made);
            true
        })
    }

    /// Pastes the copies that filter nothing, as one step, and selects
    /// them.
    fn paste_plain(&mut self, parts: &[&Copied], from: Option<SheetId>, at: (f32, f32)) -> bool {
        let new: Vec<Drawing> = parts.iter().map(|p| self.to_paste(p, from, at)).collect();
        self.add_drawings(|s| {
            let paste = |drawing| s.book.paste_drawing(s.sheet, drawing);
            new.into_iter().filter_map(paste).collect()
        })
    }

    /// The drawing pasting `part` puts on the sheet, copied from sheet
    /// `from` of this book, or from another book.
    fn to_paste(&self, part: &Copied, from: Option<SheetId>, corner: (f32, f32)) -> Drawing {
        let mut drawing = part.drawing.clone();
        match from {
            None => {
                // A chart's part would still name the cells of its own
                // book.
                if matches!(drawing.kind, DrawingKind::Chart(_)) {
                    (drawing.source, drawing.carried) = (None, None);
                }
                drawing.kind = part.alone.clone();
                // The sheet of another file.
                drawing.moved_from = None;
            }
            Some(sheet) if sheet != self.sheet && self.book.contains_sheet(sheet) => {
                drawing.kind = self.book.naming_sheet(sheet, &drawing.kind);
            }
            Some(_) => {}
        }
        let zoom = self.zoom();
        let rect = Rect {
            x: corner.0 + part.offset.0 * zoom,
            y: corner.1 + part.offset.1 * zoom,
            w: part.size.0 * zoom,
            h: part.size.1 * zoom,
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
        drawing
    }

    /// Puts copies of the selected drawings on their sheet: a step from
    /// them (Ctrl+D), or with their corner at `corner`. The one commands on
    /// one drawing are for is returned.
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

    /// The places were read from Excel, with two shapes copied.
    #[test]
    fn several_are_copied_cut_and_pasted_together() {
        let mut state = GridState::new(Book::new());
        for cell in ["A1", "C4", "F9"] {
            state.select(at(cell), false);
            state.insert_picture(picture(), None);
        }
        let ids: Vec<_> = state.drawings().map(|d| d.id).collect();
        let first = rects(&state);
        state.select_drawings(&ids[..2]);
        let copied = state.copy_drawing(None).unwrap();
        // A step from those selected, as far apart as they were.
        assert!(state.paste_drawing(&copied, true));
        let now = rects(&state);
        assert_eq!(now.len(), 5);
        assert_eq!((now[3].1, now[3].2), (first[0].1 + 16, first[0].2 + 16));
        assert_eq!((now[4].1, now[4].2), (first[1].1 + 16, first[1].2 + 16));
        assert_eq!(state.selected_drawings().len(), 2);
        state.undo();
        assert_eq!(rects(&state), first);
        // Cut takes both, and one Undo brings them back selected.
        state.select_drawings(&ids[..2]);
        assert!(state.cut_drawing());
        assert_eq!(rects(&state), first[2..]);
        state.undo();
        assert_eq!(state.selected_drawings(), ids[..2]);
        state.redo();
        state.select(at("D10"), false);
        assert!(state.paste_drawing(&copied, true));
        let now = rects(&state);
        let corner = (state.col_span(0, 3), state.row_span(0, 9));
        let corner = (corner.0.round() as i32, corner.1.round() as i32);
        assert_eq!((now[1].1, now[1].2), corner);
        assert_eq!(now[2].1 - now[1].1, first[1].1 - first[0].1);
        assert_eq!(now[2].2 - now[1].2, first[1].2 - first[0].2);
    }

    #[test]
    fn a_cut_leaves_what_it_cannot_copy() {
        use zcel_core::DrawingKind;
        use zcel_core::control::{Control, ControlKind};
        let mut state = GridState::new(Book::new());
        state.insert_picture(picture(), None);
        let like = state.selected_drawing().unwrap().anchor;
        let button = DrawingKind::Control(Arc::new(Control::new(ControlKind::Button)));
        let sheet = state.sheet();
        state.book.add_drawing(sheet, like, button, None);
        let ids: Vec<_> = state.drawings().map(|d| d.id).collect();
        state.select_drawings(&ids);
        assert!(state.copy_drawing(None).is_some());
        assert!(state.cut_drawing());
        let left: Vec<_> = state.drawings().map(|d| d.id).collect();
        assert_eq!(left, ids[1..]);
    }

    #[test]
    fn a_final_workbook_and_a_group_take_no_drawing() {
        let mut state = GridState::new(Book::new());
        state.insert_picture(picture(), None);
        let id = state.selected_drawing().unwrap().id;
        let copied = state.copy_drawing(None).unwrap();
        let first = state.sheet();
        state.add_sheet();
        state.switch_sheet(first);
        let now = rects(&state);
        let refused = |state: &mut GridState| {
            assert!(!state.insert_picture(picture(), None));
            assert!(state.take_refusal().is_some());
            assert!(!state.paste_drawing(&copied, true));
            assert!(state.take_refusal().is_some());
            assert!(!state.show_drawing(id, false));
            assert!(!state.name_drawing(id, "Other"));
            let to = Rect {
                x: 300.,
                y: 300.,
                w: 40.,
                h: 20.,
            };
            state.place_drawing(id, to);
            assert!(state.take_refusal().is_some());
            assert_eq!(rects(state), now);
        };
        state.set_final(true);
        refused(&mut state);
        state.set_final(false);
        state.group_all_sheets();
        assert!(state.is_grouped());
        refused(&mut state);
        state.ungroup_sheets();
        assert!(state.insert_picture(picture(), None));
    }

    /// Read from Excel, with the Undo and Redo commands.
    #[test]
    fn undo_and_redo_select_the_drawings_of_the_step() {
        let mut state = GridState::new(Book::new());
        for _ in 0..3 {
            state.insert_picture(picture(), None);
        }
        let ids: Vec<_> = state.drawings().map(|d| d.id).collect();
        state.select_drawings(&ids[..2]);
        state.reorder_drawing(true);
        state.undo();
        assert_eq!(state.selected_drawings(), ids[..2]);
        state.select(at("D4"), false);
        state.redo();
        assert_eq!(state.selected_drawings(), ids[..2]);
        state.select_drawing(Some(ids[2]));
        state.undo();
        assert_eq!(state.selected_drawings(), ids[..2]);
        // Of a drawing not there any more, none.
        state.select(at("D4"), false);
        state.insert_picture(picture(), None);
        state.undo();
        assert!(state.selected_drawings().is_empty());
        state.redo();
        assert_eq!(state.selected_drawings().len(), 1);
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
