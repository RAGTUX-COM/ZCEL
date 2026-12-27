//! Linked pictures: pictures of cells that follow them, as Paste > Linked
//! Picture and Excel's Camera make them. The workbook says which cells one
//! shows; its image is drawn again when what the cells look like changes,
//! which like recalculating is no step to undo.
//!
//! As Excel 365 has it (`tools/oracle/windows/make-linked-pictures.ps1`),
//! a picture as large as its cells stays as large as they are when a row
//! or a column of them changes size, and one sized by hand keeps its size;
//! one whose cells are deleted reads `#REF!` and stays as it was. What a
//! file has is shown until something in the workbook changes.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use zcel_core::{Anchor, CellRange, DrawingId, DrawingKind, Follows, Marker, Picture, SheetId};
use zcel_io::LaidRange;

use super::GridState;
use super::drawings::Rect;

/// The dots a picture has to each pixel at 100%, as one of Paste > Picture,
/// where it is not too large.
const FINE: f64 = 2.;

/// The most pixels at 100% drawn at [`FINE`] dots, and the most drawn at
/// all: a file can link a picture to a whole sheet.
const MOST_FINE: f32 = 4_000_000.;
const MOST: f32 = 16_000_000.;

/// How long pictures are drawn before the window shows what there is; the
/// others wait for the next frame.
const A_WHILE: Duration = Duration::from_millis(60);

/// How far, in pixels, a picture may be from as large as its cells and
/// still count as that: columns differ a little between programs.
const ABOUT: f32 = 2.;

/// What a linked picture was drawn from last.
#[derive(Debug, Clone)]
struct Drawn {
    /// The revision it was looked at.
    at: u64,
    laid: Option<LaidRange>,
    image: Arc<Picture>,
}

#[derive(Debug, Clone, Default)]
pub(super) struct LinkedPictures {
    /// The revision when the sheets were first shown, at which the images
    /// are as the file has them.
    opened: Option<u64>,
    drawn: HashMap<(SheetId, DrawingId), Drawn>,
}

fn image_of(laid: &LaidRange) -> Option<Picture> {
    let (w, h) = laid.size;
    let dots = match w * h {
        area if area <= MOST_FINE => FINE,
        area if area <= MOST => 1.,
        _ => return None,
    };
    Picture::from_bytes(laid.picture(dots, false)?.png, Some("png"))
}

/// The size of the cells a layout is of, which is a pixel less each way.
fn cells_size(laid: &LaidRange) -> (f32, f32) {
    (laid.size.0 - 1., laid.size.1 - 1.)
}

fn about(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() <= ABOUT && (a.1 - b.1).abs() <= ABOUT
}

impl GridState {
    /// Paste > Linked Picture: a picture at the active cell of the cells
    /// `range` of `source`, which follows them. Says whether it is there:
    /// not where the cells are hidden or too many to be a picture.
    pub fn insert_linked_picture(&mut self, source: SheetId, range: CellRange) -> bool {
        let screen = Some(self.screen_geometry());
        let Some(laid) = LaidRange::of(&self.book, source, range, screen) else {
            return false;
        };
        let Some(image) = image_of(&laid).map(Arc::new) else {
            return false;
        };
        let on = match source == self.sheet {
            true => String::new(),
            false => zcel_core::formula::quote_sheet_name(self.book.sheet_name(source)) + "!",
        };
        let cells = format!("{on}{}", zcel_core::print::absolute_range(range));
        let (w, h) = cells_size(&laid);
        if !self.commit() {
            return false;
        }
        self.add_drawings(|s| {
            let active = s.active();
            let rect = Rect {
                x: s.col_span(0, active.col),
                y: s.row_span(0, active.row),
                w: w * s.zoom(),
                h: h * s.zoom(),
            };
            let like = Anchor::TwoCell {
                from: Marker::default(),
                to: Marker::default(),
                follows: Follows::Move,
                size: Some((0, 0)),
            };
            let mut kind = DrawingKind::picture(image.clone());
            kind.set_pictured_cells(Some(cells));
            let anchor = s.anchor_at(&like, rect);
            let id = s.book.add_drawing(s.sheet, anchor, kind, None);
            if let Some(id) = id {
                let at = s.revision;
                let laid = Some(laid);
                s.linked_pictures
                    .drawn
                    .insert((s.sheet, id), Drawn { at, laid, image });
            }
            id.into_iter().collect()
        })
    }

    /// Draws the linked pictures of the sheet shown again whose cells look
    /// different now. Says whether some are left for the next frame.
    pub fn redraw_linked_pictures(&mut self) -> bool {
        let until = Instant::now() + A_WHILE;
        self.redraw_linked_on(self.sheet, Some(until))
    }

    /// The same for every sheet and to the end, for a save, a print or an
    /// export.
    pub fn redraw_all_linked_pictures(&mut self) {
        let shown = self.sheet;
        for sheet in self.book.sheet_ids() {
            // Where a drawing is comes from the sheet shown.
            self.sheet = sheet;
            self.redraw_linked_on(sheet, None);
        }
        self.sheet = shown;
    }

    fn redraw_linked_on(&mut self, sheet: SheetId, until: Option<Instant>) -> bool {
        let revision = self.revision;
        let opened = *self.linked_pictures.opened.get_or_insert(revision);
        let linked: Vec<_> = self
            .book
            .drawings(sheet)
            .filter(|d| d.kind.pictured_cells().is_some())
            .filter_map(|d| Some((d.id, d.anchor, d.kind.image()?.clone())))
            .collect();
        for (id, anchor, image) in linked {
            let key = (sheet, id);
            let was = self.linked_pictures.drawn.get(&key);
            let is_same = was.is_some_and(|w| Arc::ptr_eq(&w.image, &image));
            if is_same && was.is_some_and(|w| w.at == revision) {
                continue;
            }
            if until.is_some_and(|until| Instant::now() > until) {
                return true;
            }
            let was = was.and_then(|w| w.laid.clone());
            let laid = self.laid_cells(sheet, id);
            // One the file has as it is, one that looks as it did, and one
            // with no cells to draw keep their image.
            let new = laid
                .as_ref()
                .filter(|laid| match (is_same, &was) {
                    (true, Some(was)) => was != *laid,
                    _ => revision != opened,
                })
                .and_then(image_of);
            let image = match (new, &laid) {
                (Some(new), Some(laid)) => {
                    let anchor = self.sized_with_cells(anchor, was.as_ref(), &image, laid);
                    let new = Arc::new(new);
                    let shown = new.clone();
                    self.book.redraw_linked_picture(sheet, id, new, anchor);
                    shown
                }
                _ => image,
            };
            let at = revision;
            let drawn = Drawn { at, laid, image };
            self.linked_pictures.drawn.insert(key, drawn);
        }
        false
    }

    fn laid_cells(&self, sheet: SheetId, id: DrawingId) -> Option<LaidRange> {
        let drawing = self.book.drawing(sheet, id)?;
        let (source, range) = self.book.pictured_range(sheet, drawing)?;
        let geometry = self.screen_geometry();
        let (w, h) = zcel_core::print::range_points(&self.book, source, range, &geometry);
        // Points; the areas are of pixels.
        if w * h * (96. * 96.) / (72. * 72.) > MOST {
            return None;
        }
        LaidRange::of(&self.book, source, range, Some(geometry))
    }

    /// Where a picture goes whose cells were `was` and are `now`: as large
    /// as they are if it was so before.
    fn sized_with_cells(
        &self,
        anchor: Anchor,
        was: Option<&LaidRange>,
        image: &Picture,
        now: &LaidRange,
    ) -> Anchor {
        let rect = self.anchor_rect(&anchor);
        let zoom = self.zoom();
        let shown = (rect.w / zoom, rect.h / zoom);
        let as_large = match (was, image.pixel_size()) {
            (Some(was), _) => about(shown, cells_size(was)),
            // Not looked at before: its image says, one of zcel's with two
            // dots to the pixel and a pixel over.
            (None, Some((w, h))) => {
                let (w, h) = (w as f32, h as f32);
                about(shown, (w, h)) || about(shown, (w / 2. - 1., h / 2. - 1.))
            }
            (None, None) => false,
        };
        let (w, h) = cells_size(now);
        if !as_large || about(shown, (w, h)) {
            return anchor;
        }
        let (w, h) = (w * zoom, h * zoom);
        self.anchor_at(&anchor, Rect { w, h, ..rect })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::state;
    use zcel_core::CellRef;

    fn range(text: &str) -> CellRange {
        zcel_core::print::parse_range(text).unwrap()
    }

    fn image(s: &GridState) -> Arc<Picture> {
        s.drawings().next().unwrap().kind.image().unwrap().clone()
    }

    fn cells(s: &GridState) -> String {
        let drawing = s.drawings().next().unwrap();
        drawing.kind.pictured_cells().unwrap().to_owned()
    }

    fn size(s: &GridState) -> (f32, f32) {
        let rect = s.anchor_rect(&s.drawings().next().unwrap().anchor);
        (rect.w.round(), rect.h.round())
    }

    fn at(cell: &str) -> CellRef {
        cell.parse().unwrap()
    }

    fn typed(s: &mut GridState, cell: &str, text: &str) {
        s.select(at(cell), false);
        s.type_text(text);
        assert!(s.commit());
    }

    /// A sheet with a picture of A1:B3 at E2.
    fn linked() -> GridState {
        let mut s = state();
        typed(&mut s, "A1", "7");
        s.select(at("E2"), false);
        assert!(s.insert_linked_picture(s.sheet(), range("A1:B3")));
        s
    }

    #[test]
    fn a_linked_picture_follows_its_cells() {
        let mut s = linked();
        assert_eq!(cells(&s), "$A$1:$B$3");
        let first = image(&s);
        assert!(!s.redraw_linked_pictures());
        assert!(Arc::ptr_eq(&image(&s), &first), "nothing changed");
        // A cell elsewhere changes nothing of it, one of its own does.
        typed(&mut s, "H20", "1");
        s.redraw_linked_pictures();
        assert!(Arc::ptr_eq(&image(&s), &first));
        typed(&mut s, "B2", "88");
        s.redraw_linked_pictures();
        let second = image(&s);
        assert_ne!(second, first);
        // Drawing it is no step of its own: one undo takes the 88 back.
        s.undo();
        s.redraw_linked_pictures();
        assert_eq!(s.book.display(s.sheet(), at("B2")).unwrap_or_default(), "");
        assert_eq!(image(&s), first);
        s.undo();
        s.undo();
        assert_eq!(s.drawings().count(), 0);
        s.redo();
        s.redraw_linked_pictures();
        assert_eq!(image(&s), first);
    }

    #[test]
    fn it_is_as_large_as_its_cells_until_it_is_sized() {
        let mut s = linked();
        let (w, h) = size(&s);
        let row = s.row_height(1);
        assert_eq!((w, h), (2. * s.col_width(0), 3. * row));
        s.set_row_height(1, row + 30.);
        s.revision += 1;
        s.redraw_linked_pictures();
        assert_eq!(size(&s), (w, h + 30.));
        let id = s.drawings().next().unwrap().id;
        let anchor = s.drawings().next().unwrap().anchor;
        let rect = s.anchor_rect(&anchor);
        let wide = s.anchor_at(&anchor, Rect { w: 400., ..rect });
        let sheet = s.sheet();
        s.book.set_drawing_anchor(sheet, id, wide);
        s.set_row_height(1, row);
        s.revision += 1;
        s.redraw_linked_pictures();
        assert_eq!(size(&s), (400., h + 30.));
    }

    #[test]
    fn its_cells_deleted_it_stays_as_it_was() {
        let mut s = linked();
        let first = image(&s);
        s.select(at("A1"), false);
        s.select(at("A3"), true);
        let sheet = s.sheet();
        let delete = zcel_core::LineEdit::delete(zcel_core::Axis::Rows, 0, 3);
        s.book.edit_lines(sheet, delete).unwrap();
        s.revision += 1;
        s.redraw_linked_pictures();
        assert_eq!(cells(&s), "#REF!");
        assert_eq!(image(&s), first);
    }

    #[test]
    fn those_of_other_sheets_are_drawn_for_a_save() {
        let mut s = linked();
        let first = s.sheet();
        s.book.rename_sheet(first, "My data").unwrap();
        let second = s.book.add_sheet(None, None).unwrap();
        s.switch_sheet(second);
        s.select(at("B2"), false);
        assert!(s.insert_linked_picture(first, range("A1:A1")));
        assert_eq!(cells(&s), "'My data'!$A$1");
        let was = image(&s);
        let shown = |s: &GridState, sheet| {
            let drawing = s.book.drawings(sheet).next().unwrap();
            drawing.kind.image().unwrap().clone()
        };
        let other = shown(&s, first);
        s.book.set_input(first, at("A1"), "123").unwrap();
        s.revision += 1;
        s.redraw_linked_pictures();
        assert_ne!(image(&s), was);
        assert_eq!(shown(&s, first), other, "not shown, not drawn yet");
        s.redraw_all_linked_pictures();
        assert_ne!(shown(&s, first), other);
        assert_eq!(s.sheet(), second);
    }

    #[test]
    fn a_picture_of_a_file_is_as_the_file_has_it_until_a_change() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../zcel_io/tests/fixtures/excel-oracle/linked-pictures.xlsx"
        );
        let book = zcel_io::load(std::path::Path::new(path)).unwrap().book;
        let first = book.first_sheet();
        let mut s = GridState::new(book);
        s.switch_sheet(first);
        let was = image(&s);
        s.redraw_linked_pictures();
        assert!(Arc::ptr_eq(&image(&s), &was));
        typed(&mut s, "H20", "1");
        s.redraw_linked_pictures();
        assert!(Arc::ptr_eq(&image(&s), &was));
        typed(&mut s, "B2", "1");
        s.redraw_linked_pictures();
        assert_ne!(image(&s), was);
        let (w, h) = size(&s);
        assert!(w > 100. && h > 50., "{w} x {h}");
    }
}
