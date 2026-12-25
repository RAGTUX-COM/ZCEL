//! What is done to a picture: cropping it, by hand, to a proportion or to
//! its box; taking off what was done to it; showing another image in its
//! place and making its image smaller. Each is one undoable step. The
//! places and shares are Excel's, read from it over COM.

use std::sync::Arc;

use zcel_core::shape::adjust::PictureEffect;
use zcel_core::shape::mark::Affine;
use zcel_core::shape::{Object, Place};
use zcel_core::{
    Anchor, CellInput, CellPicture, CellRef, Drawing, DrawingId, DrawingKind, Follows, Marker,
    Picture, SheetId,
};
use zcel_io::shapes::{self, Adjusting, ShapeEdit};
use zcel_io::{FontBook, raster};

use super::GridState;
use super::drawings::{DrawingStep, Handle, Rect};

/// What Compress Pictures does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Compression {
    /// Only the selected pictures, not all of the book.
    pub selected: bool,
    /// Takes what is cropped off out of the image.
    pub cut: bool,
    /// The pixels left to an inch of the sheet, or all there are.
    pub per_inch: Option<f32>,
}

/// Pictures being changed. Making an image anew takes as long as it is
/// large, so what changes is begun and ended by the state and made between
/// the two, on another thread when there is much of it.
#[derive(Debug)]
pub struct PictureWork {
    sheet: SheetId,
    /// Each picture as it was, and what is made of it.
    of: Vec<(Drawing, Work)>,
}

#[derive(Debug)]
enum Work {
    Image(Box<Adjusting>),
    Done(Box<Drawing>),
}

/// What [`PictureWork`] made.
#[derive(Debug)]
pub struct MadePictures {
    sheet: SheetId,
    of: Vec<(Drawing, Drawing)>,
    /// The pictures whose images could not be made anew: too large ones,
    /// and ones kept in a way zcel does not read.
    pub failed: usize,
    /// Whether an image was made anew without an artistic effect it has,
    /// which zcel cannot make.
    pub plainer: bool,
}

impl PictureWork {
    pub fn is_empty(&self) -> bool {
        self.of.is_empty()
    }

    /// The dots of the images to be made.
    pub fn dots(&self) -> u64 {
        let dots = self.of.iter().map(|(_, work)| match work {
            Work::Image(image) => image.dots(),
            Work::Done(_) => 0,
        });
        dots.fold(0, u64::saturating_add)
    }

    pub fn make(self) -> MadePictures {
        let all = self.of.len();
        let made = self.of.into_iter().filter_map(|(was, work)| {
            let new = match work {
                Work::Image(image) => image.make()?,
                Work::Done(new) => *new,
            };
            Some((was, new))
        });
        let of: Vec<_> = made.collect();
        let plainer = of.iter().any(|(was, now): &(Drawing, Drawing)| {
            let effects = |d: &Drawing| Some(d.kind.object()?.picture()?.effects.clone());
            let undrawn = |e: &PictureEffect| !e.is_drawn();
            effects(now) != effects(was) && effects(now).is_some_and(|e| e.iter().any(undrawn))
        });
        MadePictures {
            plainer,
            sheet: self.sheet,
            failed: all - of.len(),
            of,
        }
    }
}

/// The box of the whole image when `own` shows what `crop` leaves of it,
/// neither of them turned.
pub fn whole_box(own: Rect, [l, t, r, b]: [f64; 4]) -> Rect {
    let side = |long: f32, gone: f64| long / (1. - gone).max(1e-3) as f32;
    let (w, h) = (side(own.w, l + r), side(own.h, t + b));
    Rect {
        x: own.x - w * l as f32,
        y: own.y - h * t as f32,
        w,
        h,
    }
}

/// What is cropped off the image filling `whole` when `own` shows.
pub fn crop_of(own: Rect, whole: Rect) -> [f64; 4] {
    let share = |part: f32, all: f32| if all > 0. { f64::from(part / all) } else { 0. };
    [
        share(own.x - whole.x, whole.w),
        share(own.y - whole.y, whole.h),
        share(whole.x + whole.w - own.x - own.w, whole.w),
        share(whole.y + whole.h - own.y - own.h, whole.h),
    ]
}

/// The largest box in the middle of `own` that is `ratio` times as wide as
/// it is high.
fn of_ratio(own: Rect, ratio: f32) -> Rect {
    let w = own.w.min(own.h * ratio);
    middle_of(own, (w, w / ratio))
}

fn middle_of(own: Rect, (w, h): (f32, f32)) -> Rect {
    Rect {
        x: own.x + (own.w - w) / 2.,
        y: own.y + (own.h - h) / 2.,
        w,
        h,
    }
}

/// `rect` turned a quarter about its middle.
fn tipped(rect: Rect) -> Rect {
    middle_of(rect, (rect.h, rect.w))
}

/// Where the box `new`, given in the plane of a picture whose box is
/// `own`, is on the sheet, itself not turned: the middle of `own` is what
/// that plane is flipped and turned about.
pub fn on_sheet(new: Rect, own: Rect, place: &Place) -> Rect {
    let middle = |r: Rect| (r.x + r.w / 2., r.y + r.h / 2.);
    let (was, now) = (middle(own), middle(new));
    let flipped = |v: f32, flip: bool| f64::from(if flip { -v } else { v });
    let moved = (
        flipped(now.0 - was.0, place.flip_h),
        flipped(now.1 - was.1, place.flip_v),
    );
    let (dx, dy) = Affine::rotate(place.turn).apply(moved);
    Rect {
        x: was.0 + dx as f32 - new.w / 2.,
        y: was.1 + dy as f32 - new.h / 2.,
        ..new
    }
}

/// What of a picture being cropped by hand is pulled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CropGrab {
    /// A side or a corner of what stays.
    Edge(Handle),
    /// The image, moved under what stays.
    Image,
    /// A corner of the whole image, which is made larger or smaller.
    Whole(Handle),
}

/// A picture being cropped by hand. The boxes are in its own plane, about
/// the middle of the box it had, in pixels at 100%.
#[derive(Debug, Clone, PartialEq)]
pub struct Crop {
    pub id: DrawingId,
    object: Arc<Object>,
    /// The box it had.
    pub was: Rect,
    /// What stays of the image, and the whole of it.
    pub own: Rect,
    pub whole: Rect,
}

impl Crop {
    pub fn place(&self) -> &Place {
        &self.object.place
    }

    /// The crop with what `grab` says pulled by `delta`, a distance on
    /// screen at 100%. A corner keeps the proportions with `keep`; one of the
    /// whole image always does.
    pub fn pulled(&self, grab: CropGrab, delta: (f32, f32), keep: bool) -> Self {
        let place = self.place();
        let turned = Affine::rotate(-place.turn).apply((f64::from(delta.0), f64::from(delta.1)));
        let flipped = |v: f64, flip: bool| if flip { -v as f32 } else { v as f32 };
        let delta = (
            flipped(turned.0, place.flip_h),
            flipped(turned.1, place.flip_v),
        );
        let mut new = self.clone();
        match grab {
            CropGrab::Edge(handle) => new.own = handle.pull(self.own, delta, keep, 1.),
            CropGrab::Whole(handle) => new.whole = handle.pull(self.whole, delta, true, 1.),
            CropGrab::Image => {
                new.whole.x += delta.0;
                new.whole.y += delta.1;
            }
        }
        new
    }
}

fn scaled(r: Rect, by: f32) -> Rect {
    Rect {
        x: r.x * by,
        y: r.y * by,
        w: r.w * by,
        h: r.h * by,
    }
}

/// How a picture is cropped by one command.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CropTo {
    /// To so many times as wide as high.
    Ratio(u32, u32),
    /// All of its box filled, none of the image out of proportion.
    Fill,
    /// All of the image in its box.
    Fit,
}

impl GridState {
    /// The picture `id` with its box before it is turned, on the sheet.
    pub fn picture_box(&self, id: DrawingId) -> Option<(&Drawing, &Object, Rect)> {
        let drawing = self.book.drawing(self.sheet, id)?;
        let object = drawing.kind.object()?;
        object.picture()?;
        let rect = self.anchor_rect(&drawing.anchor);
        let own = match object.place.is_sideways() {
            true => tipped(rect),
            false => rect,
        };
        Some((drawing, object, own))
    }

    /// `drawing` with `edits` made and its box, before it is turned, at
    /// `own` on the sheet.
    fn picture_at(&self, drawing: &Drawing, edits: &[ShapeEdit], own: Rect) -> Option<Drawing> {
        let mut new = shapes::edited_in(drawing, edits, &self.book.theme().effects)?;
        let rect = match new.kind.object()?.place.is_sideways() {
            true => tipped(own),
            false => own,
        };
        let rect = Rect {
            x: rect.x.max(0.),
            y: rect.y.max(0.),
            ..rect
        };
        new.anchor = self.anchor_at(&new.anchor, rect);
        Some(new)
    }

    /// The picture `id` showing the part of its image in `own`, a box in
    /// its own plane, with the whole image in `whole`.
    pub fn cropped_picture(&self, id: DrawingId, own: Rect, whole: Rect) -> Option<Drawing> {
        let (drawing, object, was) = self.picture_box(id)?;
        let crop = crop_of(own, whole);
        let mut at = on_sheet(own, was, &object.place);
        // A picture is not mirrored with a right-to-left sheet, whose
        // places run the other way.
        if self.right_to_left() {
            at.x = 2. * was.x + was.w - at.x - at.w;
        }
        self.picture_at(drawing, &[ShapeEdit::Crop(crop)], at)
    }

    /// Begins to crop the selected picture by hand. A picture that is
    /// not of pixels is cropped like any other.
    pub fn begin_crop(&self) -> Option<Crop> {
        let ids = self.selected_drawings();
        let [id] = ids[..] else {
            return None;
        };
        let (drawing, object, own) = self.picture_box(id)?;
        let (own, crop) = (scaled(own, 1. / self.zoom()), object.picture()?.crop);
        Some(Crop {
            id,
            object: Arc::clone(drawing.kind.object()?),
            was: own,
            own,
            whole: whole_box(own, crop),
        })
    }

    /// Ends cropping by hand: the picture is what was made of it, unless it
    /// was changed or went meanwhile.
    pub fn end_crop(&mut self, crop: &Crop) -> bool {
        let same = self.begin_crop().is_some_and(|now| {
            now.id == crop.id && Arc::ptr_eq(&now.object, &crop.object) && now != *crop
        });
        if !same {
            return false;
        }
        let zoom = self.zoom();
        let (own, whole) = (scaled(crop.own, zoom), scaled(crop.whole, zoom));
        let new = self.cropped_picture(crop.id, own, whole);
        self.put_pictures(new.into_iter().collect())
    }

    /// Makes the colour the picture `id` has at `at`, a place on the sheet,
    /// one that shows what is behind it.
    pub fn clear_color_at(&mut self, id: DrawingId, at: (f32, f32)) -> bool {
        let new = self.picture_box(id).and_then(|(drawing, object, own)| {
            let place = &object.place;
            let from_middle = (
                f64::from(self.sheet_dx(at.0 - own.x - own.w / 2.)),
                f64::from(at.1 - own.y - own.h / 2.),
            );
            let (x, y) = Affine::rotate(-place.turn).apply(from_middle);
            let share =
                |v: f64, side: f32, flip: bool| (if flip { -v } else { v }) / f64::from(side) + 0.5;
            let fill = object.picture()?;
            let [l, t, r, b] = fill.crop;
            let across = l + share(x, own.w, place.flip_h) * (1. - l - r);
            let down = t + share(y, own.h, place.flip_v) * (1. - t - b);
            let color = zcel_io::picture_color(&fill.picture, across, down)?;
            shapes::edited(drawing, &[ShapeEdit::Clear(Some(color))])
        });
        self.put_pictures(new.into_iter().collect())
    }

    pub(super) fn put_pictures(&mut self, new: Vec<Drawing>) -> bool {
        !new.is_empty()
            && self.drawing_step(|s| {
                for drawing in new {
                    s.book.set_drawing(s.sheet, drawing);
                }
            })
    }

    /// Makes of each selected picture what `change` makes of it.
    fn each_picture(&mut self, change: impl Fn(&Self, DrawingId) -> Option<Drawing>) -> bool {
        let ids = self.selected_drawings();
        let new = ids.into_iter().filter_map(|id| change(self, id)).collect();
        self.put_pictures(new)
    }

    /// Crops the selected pictures to a proportion or to their boxes.
    pub fn crop_pictures(&mut self, to: CropTo) -> bool {
        self.each_picture(|s, id| {
            let (_, object, own) = s.picture_box(id)?;
            let fill = object.picture()?;
            if let CropTo::Ratio(w, h) = to {
                let new = of_ratio(own, w as f32 / h as f32);
                return s.cropped_picture(id, new, whole_box(own, fill.crop));
            }
            let (w, h) = fill.picture.pixel_size()?;
            let (across, down) = (own.w / w as f32, own.h / h as f32);
            let scale = match to {
                CropTo::Fill => across.max(down),
                _ => across.min(down),
            };
            let whole = middle_of(own, (w as f32 * scale, h as f32 * scale));
            s.cropped_picture(id, own, whole)
        })
    }

    /// Begins to give the pictures `ids` on the sheet `sheet` these
    /// effects, each in the place of the one of its kind. `package` is the
    /// file the book was read from.
    pub fn begin_effects(
        &self,
        (sheet, ids): (SheetId, &[DrawingId]),
        package: Option<&[u8]>,
        effects: &[PictureEffect],
    ) -> PictureWork {
        let begun = |drawing: &Drawing| {
            let image = drawing.kind.image()?;
            // What is drawn of lines has no effects, but can be lit.
            let lit = effects.iter().find_map(|e| match *e {
                PictureEffect::Light { bright, contrast } => {
                    Some(ShapeEdit::Light { bright, contrast })
                }
                _ => None,
            });
            if image.format.is_metafile() {
                let new = shapes::edited(drawing, &[lit?])?;
                return Some(Work::Done(Box::new(new)));
            }
            shapes::adjusting(&self.book, sheet, drawing, package, effects)
                .map(|a| Work::Image(Box::new(a)))
        };
        self.begin_pictures(sheet, ids, begun)
    }

    /// Begins to take what was done to them off the pictures `ids` on this
    /// sheet; with `size` also their crop, how they are turned and what
    /// they were sized to.
    pub fn begin_reset(
        &self,
        ids: &[DrawingId],
        package: Option<&[u8]>,
        size: bool,
    ) -> PictureWork {
        let begun = |drawing: &Drawing| {
            let new = self.without_looks(drawing.id, size)?;
            let image = shapes::restoring(&self.book, self.sheet, &new, package);
            Some(match image {
                Some(image) => Work::Image(Box::new(image)),
                None => Work::Done(Box::new(new)),
            })
        };
        self.begin_pictures(self.sheet, ids, begun)
    }

    fn begin_pictures(
        &self,
        sheet: SheetId,
        ids: &[DrawingId],
        begun: impl Fn(&Drawing) -> Option<Work>,
    ) -> PictureWork {
        let found = ids.iter().filter_map(|id| self.book.drawing(sheet, *id));
        PictureWork {
            sheet,
            of: found.filter_map(|d| Some((d.clone(), begun(d)?))).collect(),
        }
    }

    /// Ends work on pictures, one step to undo. A picture changed or gone
    /// meanwhile stays as it is; one only moved stays where it is.
    pub fn end_pictures(&mut self, made: MadePictures) -> bool {
        let sheet = made.sheet;
        let mut new = Vec::new();
        for (was, mut now) in made.of {
            let Some(held) = self.book.drawing(sheet, was.id) else {
                continue;
            };
            let same = match (held.kind.object(), was.kind.object()) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            };
            if !same {
                continue;
            }
            if now.anchor == was.anchor {
                now.anchor = held.anchor;
            }
            now.name.clone_from(&held.name);
            now.description.clone_from(&held.description);
            now.hidden = held.hidden;
            new.push(now);
        }
        !new.is_empty()
            && self.drawing_step(|s| {
                for drawing in new {
                    s.book.set_drawing(sheet, drawing);
                }
            })
    }

    /// The picture `id` with what was done to it taken off, but for what
    /// its image was made with.
    fn without_looks(&self, id: DrawingId, size: bool) -> Option<Drawing> {
        let (drawing, object, own) = self.picture_box(id)?;
        if !size {
            return shapes::edited(drawing, &[ShapeEdit::Reset]);
        }
        let place = &object.place;
        let mut edits = vec![
            ShapeEdit::Reset,
            ShapeEdit::Crop([0.; 4]),
            ShapeEdit::Turn(0.),
        ];
        edits.extend(place.flip_h.then_some(ShapeEdit::FlipAcross));
        edits.extend(place.flip_v.then_some(ShapeEdit::FlipDown));
        let fill = object.picture()?;
        let whole = whole_box(own, fill.crop);
        let (w, h) = natural_size(&fill.picture)?;
        let own = Rect {
            w: w * self.zoom(),
            h: h * self.zoom(),
            ..whole
        };
        self.picture_at(drawing, &edits, own)
    }

    /// Shows `picture` in the place of each selected picture's image, in
    /// its own proportions, as large as fits in the old one's box.
    /// `package` is the file the book was read from.
    pub fn change_picture(&mut self, package: Option<&[u8]>, picture: Picture) -> bool {
        let picture = Arc::new(picture);
        self.each_picture(|s, id| {
            let (drawing, _, own) = s.picture_box(id)?;
            let new = shapes::with_image(&s.book, s.sheet, drawing, package, Arc::clone(&picture))?;
            let (w, h) = natural_size(&picture)?;
            let scale = (own.w / w).min(own.h / h);
            let own = middle_of(own, (w * scale, h * scale));
            s.picture_at(&new, &[ShapeEdit::Crop([0.; 4])], own)
        })
    }

    /// Puts the selected pictures in the cells their top left corners are
    /// over, in place of what those hold, and selects the last. A cell
    /// shows an image and no more, so what was done to a picture becomes
    /// part of its image, as in Excel.
    pub fn place_in_cells(&mut self) -> bool {
        // Taking a picture off the sheet is a change to its objects,
        // which a protected sheet may not allow whatever its cells do.
        if !self.commit() || self.selected_drawings().is_empty() || !self.may_change_drawings() {
            return false;
        }
        let mut edits = Vec::new();
        let mut placed = Vec::new();
        for id in self.selected_drawings() {
            let Some((drawing, object, own)) = self.picture_box(id) else {
                continue;
            };
            let image = match drawing.kind.plain_picture() {
                Some(image) => Some(Arc::clone(image)),
                None => self.image_of_look(drawing, object, own),
            };
            let Some(image) = image else {
                continue;
            };
            let Anchor::TwoCell { from, .. } = self.moving_with_cells(own) else {
                continue;
            };
            let corner = CellRef::new(from.row, from.col);
            let picture = CellPicture {
                image,
                alt: drawing.description.clone().unwrap_or_default(),
            };
            edits.push((self.sheet(), corner, CellInput::Picture(Arc::new(picture))));
            placed.push(id);
        }
        let Some((_, last, _)) = edits.last().cloned() else {
            return false;
        };
        let before = DrawingStep::capture(self);
        let (undo_len, refusals) = (self.undo_len(), self.refusal_count());
        self.apply_inputs_with(edits, None);
        if self.refusal_count() != refusals {
            return false;
        }
        for id in placed {
            self.book.remove_drawing(self.sheet(), id);
        }
        self.select_drawing(None);
        self.record_drawings_since(before, undo_len);
        self.select(last, false);
        true
    }

    /// The picture `drawing` as an image with all that was done to it, as
    /// sharp as its own.
    fn image_of_look(&self, drawing: &Drawing, object: &Object, own: Rect) -> Option<Arc<Picture>> {
        let size = (
            f64::from(own.w / self.zoom()),
            f64::from(own.h / self.zoom()),
        );
        let fill = object.picture()?;
        let shown = 1. - fill.crop[0] - fill.crop[2];
        let across = fill.picture.pixel_size().map_or(0., |(w, _)| f64::from(w)) * shown;
        let scale = (across / size.0.max(1.)).clamp(1., 4.);
        let fonts = FontBook::system();
        let marks = self
            .book
            .drawing_marks(self.sheet(), drawing, size, fonts)?;
        let png = raster::draw(&marks, scale, None, fonts)?.png()?;
        Picture::from_bytes(png, None).map(Arc::new)
    }

    /// The anchor of a picture at `rect` that moves with its cell and keeps
    /// its size, as Excel gives new ones.
    fn moving_with_cells(&self, rect: Rect) -> Anchor {
        let like = Anchor::TwoCell {
            from: Marker::default(),
            to: Marker::default(),
            follows: Follows::Move,
            size: Some((0, 0)),
        };
        self.anchor_at(&like, rect)
    }

    /// Puts a picture in the active cell.
    pub fn insert_picture_in_cell(&mut self, image: Picture, alt: Option<String>) -> bool {
        if !self.commit() {
            return false;
        }
        let picture = CellPicture {
            image: Arc::new(image),
            alt: alt.unwrap_or_default(),
        };
        let edit = CellInput::Picture(Arc::new(picture));
        let refusals = self.refusal_count();
        self.apply_inputs_with(vec![(self.sheet(), self.active(), edit)], None);
        self.refusal_count() == refusals
    }

    /// Whether a selected cell holds a picture that can be taken out of it.
    pub fn holds_pictures(&self) -> bool {
        self.held_pictures().next().is_some()
    }

    /// The pictures the selected cells hold, those formulas give left out.
    fn held_pictures(&self) -> impl Iterator<Item = (CellRef, Arc<CellPicture>)> + '_ {
        let held = |at: CellRef| match self.book.untyped_input(self.sheet(), at)? {
            CellInput::Picture(picture) => Some((at, picture)),
            _ => None,
        };
        self.areas().into_iter().flat_map(move |area| {
            let filled = self.book.inputs_in(self.sheet(), area);
            filled.into_iter().filter_map(move |(at, _)| held(at))
        })
    }

    /// Takes the pictures out of the selected cells and puts them over the
    /// sheet in their own sizes: the first at the corner of the selection,
    /// each other a step further, as Excel puts them.
    pub fn place_over_cells(&mut self) -> bool {
        const STEP: f32 = 15.75;
        if !self.commit() {
            return false;
        }
        let pictures: Vec<_> = self.held_pictures().collect();
        if pictures.is_empty() || !self.may_add_drawing() {
            return false;
        }
        let corner = self.selection().start;
        let sheet = self.sheet();
        let emptied = pictures
            .iter()
            .map(|(at, _)| (sheet, *at, CellInput::Typed(String::new())))
            .collect();
        let before = DrawingStep::capture(self);
        let (undo_len, refusals) = (self.undo_len(), self.refusal_count());
        self.apply_inputs_with(emptied, None);
        if self.refusal_count() != refusals {
            return false;
        }
        for (i, (_, picture)) in pictures.into_iter().enumerate() {
            let (w, h) = natural_size(&picture.image).unwrap_or((200., 200.));
            let (step, zoom) = (STEP * i as f32, self.zoom());
            let rect = Rect {
                x: self.col_span(0, corner.col) + step * zoom,
                y: self.row_span(0, corner.row) + step * zoom,
                w: w * zoom,
                h: h * zoom,
            };
            let anchor = self.moving_with_cells(rect);
            let alt = Some(picture.alt.clone()).filter(|alt| !alt.is_empty());
            let kind = DrawingKind::picture(Arc::clone(&picture.image));
            self.book.add_drawing(sheet, anchor, kind, alt);
        }
        self.record_drawings_since(before, undo_len);
        true
    }

    /// Makes the images of pictures smaller. Gives the bytes saved, or
    /// `None` when there was nothing to save.
    pub fn compress_pictures(&mut self, package: Option<&[u8]>, how: Compression) -> Option<usize> {
        let selected = self.selected_drawings();
        let zoom = self.zoom();
        let sheets = match how.selected {
            true => vec![self.sheet],
            false => self.book.sheet_ids(),
        };
        let mut new: Vec<(SheetId, Drawing)> = Vec::new();
        let (mut saved, mut kept) = (0, false);
        for sheet in sheets {
            let protection = self.book.active_protection(sheet);
            let keeps = protection.is_some_and(|p| !p.edit_objects);
            for drawing in self.book.drawings(sheet) {
                if how.selected && !selected.contains(&drawing.id) {
                    continue;
                }
                // Protection of any sheet keeps its locked pictures.
                if keeps && drawing.is_locked() {
                    kept |= drawing.kind.object().is_some_and(|o| o.picture().is_some());
                    continue;
                }
                let Some(object) = drawing.kind.object() else {
                    continue;
                };
                let Some(fill) = object.picture() else {
                    continue;
                };
                // One the file only links to takes no room in it.
                let xml = drawing.source.as_ref().map_or("", |(xml, _)| xml);
                if xml.contains("r:link=") && !xml.contains("r:embed=") {
                    continue;
                }
                // The other sheets' columns are not laid out: what their
                // drawings say of their size is taken.
                let shown = match sheet == self.sheet {
                    true => self
                        .picture_box(drawing.id)
                        .map(|(_, _, own)| (own.w / zoom, own.h / zoom)),
                    false => drawing.anchor.size().map(|(w, h)| {
                        let pixels = |v: i64| v as f32 / zcel_core::EMU_PER_PIXEL as f32;
                        (pixels(w), pixels(h))
                    }),
                };
                let most = how.per_inch.zip(shown).map(|(per_inch, (w, h))| {
                    let whole = whole_box(Rect { x: 0., y: 0., w, h }, fill.crop);
                    let pixels = |v: f32| (v / 96. * per_inch).ceil().max(1.) as u32;
                    (pixels(whole.w), pixels(whole.h))
                });
                let cut = how.cut.then_some(fill.crop);
                let Some((small, crop)) = zcel_io::smaller_picture(&fill.picture, cut, most) else {
                    continue;
                };
                let less = fill.picture.bytes.len().saturating_sub(small.bytes.len());
                let made = shapes::with_image(&self.book, sheet, drawing, package, Arc::new(small));
                let made = made.and_then(|d| match crop {
                    Some(crop) => shapes::edited(&d, &[ShapeEdit::Crop(crop)]),
                    None => Some(d),
                });
                if let Some(made) = made {
                    saved += less;
                    new.push((sheet, made));
                }
            }
        }
        if new.is_empty() {
            if kept {
                self.may_not_change_objects();
            }
            return None;
        }
        self.drawing_step(|s| {
            for (sheet, drawing) in new {
                s.book.set_drawing(sheet, drawing);
            }
        })
        .then_some(saved)
    }
}

/// How large a picture is by its own measure, in pixels at 100%.
fn natural_size(picture: &Picture) -> Option<(f32, f32)> {
    let (w, h) = picture.pixel_size()?;
    (w > 0 && h > 0).then_some((w as f32, h as f32))
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, CellValue, LineEdit};

    use super::*;

    /// A picture 60 by 40 pixels large, at 100, 80.
    fn state() -> (GridState, DrawingId) {
        let image = image_of(60, 40);
        let mut state = GridState::new(Book::new());
        assert!(state.insert_picture(image, None));
        let id = state.selected_drawing().unwrap().id;
        state.place_drawing(
            id,
            Rect {
                x: 100.,
                y: 80.,
                w: 60.,
                h: 40.,
            },
        );
        (state, id)
    }

    fn image_of(w: u32, h: u32) -> Picture {
        let raster = zcel_io::raster::Raster {
            width: w,
            height: h,
            rect: [0.; 4],
            rgba: (0..w * h)
                .flat_map(|i| [(i % w * 4) as u8, (i / w * 6) as u8, 0, 255])
                .collect(),
        };
        Picture::from_bytes(raster.png().unwrap(), None).unwrap()
    }

    fn reset(state: &mut GridState, size: bool) -> bool {
        let work = state.begin_reset(&state.selected_drawings(), None, size);
        state.end_pictures(work.make())
    }

    fn give(state: &GridState, effects: &[PictureEffect]) -> PictureWork {
        let of = (state.sheet(), &state.selected_drawings()[..]);
        state.begin_effects(of, None, effects)
    }

    #[test]
    fn effects_are_made_of_the_image_as_it_was() {
        let (mut state, id) = state();
        let image = |s: &GridState| {
            let drawing = s.book.drawing(s.sheet(), id).unwrap();
            drawing.kind.image().unwrap().bytes.clone()
        };
        let was = image(&state);
        let light = |bright| PictureEffect::Light {
            bright,
            contrast: 0.,
        };
        let steps = state.undo_len();
        let work = give(&state, &[light(0.4)]);
        assert_eq!(work.dots(), 2400);
        assert!(state.end_pictures(work.make()));
        assert_eq!(state.undo_len(), steps + 1);
        let bright = image(&state);
        assert_ne!(bright, was);
        // Again it is another picture; the same again is no change.
        let work = give(&state, &[light(-0.4)]);
        assert!(state.end_pictures(work.make()));
        let work = give(&state, &[light(0.4)]);
        assert!(state.end_pictures(work.make()));
        assert_eq!(image(&state), bright, "made of the first image");
        assert!(give(&state, &[light(0.4)]).is_empty());
        // Nothing is left of the change when it is taken back.
        let work = give(&state, &[light(0.)]);
        assert!(state.end_pictures(work.make()));
        assert_eq!(image(&state), was);
        state.undo();
        assert_eq!(image(&state), bright);
        state.select_drawing(Some(id));
        assert!(reset(&mut state, false));
        assert_eq!(image(&state), was);
        let effects = |s: &GridState| {
            let (_, object, _) = s.picture_box(id).unwrap();
            object.picture().unwrap().effects.clone()
        };
        assert_eq!(effects(&state), []);
        // One moved while its image is made stays where it was put, and
        // one changed meanwhile as it was changed.
        let work = give(&state, &[PictureEffect::Saturation(0.)]);
        let at = Rect {
            x: 10.,
            y: 20.,
            w: 60.,
            h: 40.,
        };
        state.place_drawing(id, at);
        assert!(state.end_pictures(work.make()));
        near(shown(&state, id).0, [10., 20., 60., 40.]);
        assert_eq!(effects(&state), [PictureEffect::Saturation(0.)]);
        let work = give(&state, &[light(0.4)]);
        assert!(state.edit_shapes(&[ShapeEdit::Transparency(0.5)]));
        assert!(!state.end_pictures(work.make()));
        assert_eq!(effects(&state).len(), 1);
    }

    fn shown(state: &GridState, id: DrawingId) -> (Rect, [f64; 4]) {
        let (_, object, own) = state.picture_box(id).unwrap();
        (own, object.picture().unwrap().crop)
    }

    fn near(rect: Rect, to: [f32; 4]) {
        let now = [rect.x, rect.y, rect.w, rect.h];
        let off = now.iter().zip(to).any(|(a, b)| (a - b).abs() > 0.1);
        assert!(!off, "{now:?} is not {to:?}");
    }

    fn close(crop: [f64; 4], to: [f64; 4]) {
        let off = crop.iter().zip(to).any(|(a, b)| (a - b).abs() > 1e-3);
        assert!(!off, "{crop:?} is not {to:?}");
    }

    #[test]
    fn a_crop_keeps_what_is_left_where_it_is() {
        let (mut state, id) = state();
        let crop = state.begin_crop().unwrap();
        let left = CropGrab::Edge(Handle { dx: -1, dy: 0 });
        let crop = crop.pulled(left, (15., 0.), false);
        assert!(state.end_crop(&crop));
        let (own, by) = shown(&state, id);
        near(own, [115., 80., 45., 40.]);
        close(by, [0.25, 0., 0., 0.]);
        // The image is moved under it, and the box stays.
        let crop = state.begin_crop().unwrap();
        let crop = crop.pulled(CropGrab::Image, (-6., 0.), false);
        assert!(state.end_crop(&crop));
        let (own, by) = shown(&state, id);
        near(own, [115., 80., 45., 40.]);
        close(by, [0.35, 0., -0.1, 0.]);
        // Each was one step, and one that changes nothing is none.
        let crop = state.begin_crop().unwrap();
        assert!(!state.end_crop(&crop));
        state.undo();
        state.undo();
        close(shown(&state, id).1, [0.; 4]);
    }

    #[test]
    fn a_turned_picture_is_cropped_along_its_own_sides() {
        let (mut state, id) = state();
        state.turn_shapes(90.);
        let crop = state.begin_crop().unwrap();
        // Its left side is at the top; pulled down, it is cropped.
        let left = CropGrab::Edge(Handle { dx: -1, dy: 0 });
        assert!(state.end_crop(&crop.pulled(left, (0., 15.), false)));
        close(shown(&state, id).1, [0.25, 0., 0., 0.]);
        // It was 40 wide and 60 high about 130, 100.
        let rect = state.anchor_rect(&state.selected_drawing().unwrap().anchor);
        near(rect, [110., 85., 40., 45.]);
    }

    #[test]
    fn a_proportion_is_cut_out_of_the_middle() {
        let (mut state, id) = state();
        assert!(state.crop_pictures(CropTo::Ratio(1, 1)));
        let (own, by) = shown(&state, id);
        near(own, [110., 80., 40., 40.]);
        close(by, [1. / 6., 0., 1. / 6., 0.]);
        // Excel goes on from what is left.
        assert!(state.crop_pictures(CropTo::Ratio(2, 1)));
        near(shown(&state, id).0, [110., 90., 40., 20.]);
    }

    #[test]
    fn fill_and_fit_keep_the_box_and_the_proportions() {
        let (mut state, id) = state();
        let narrow = Rect {
            x: 100.,
            y: 80.,
            w: 20.,
            h: 40.,
        };
        state.place_drawing(id, narrow);
        assert!(state.crop_pictures(CropTo::Fill));
        close(shown(&state, id).1, [1. / 3., 0., 1. / 3., 0.]);
        // All of it is 20 by 13.3 there, with as much again above.
        assert!(state.crop_pictures(CropTo::Fit));
        close(shown(&state, id).1, [0., -1., 0., -1.]);
        near(shown(&state, id).0, [100., 80., 20., 40.]);
    }

    #[test]
    fn a_size_is_reset_with_the_crop_and_the_turn() {
        let (mut state, id) = state();
        let crop = state.begin_crop().unwrap();
        let corner = CropGrab::Edge(Handle { dx: -1, dy: -1 });
        state.end_crop(&crop.pulled(corner, (15., 10.), false));
        state.turn_shapes(30.);
        state.flip_shapes(false);
        assert!(state.edit_shapes(&[ShapeEdit::Transparency(0.5)]));
        assert!(reset(&mut state, false));
        let (_, object, _) = state.picture_box(id).unwrap();
        assert!(object.place.turn != 0. && object.place.flip_h, "kept");
        assert!(reset(&mut state, true));
        let (own, by) = shown(&state, id);
        near(own, [100., 80., 60., 40.]);
        close(by, [0.; 4]);
        assert_eq!(state.picture_box(id).unwrap().1.place.turn, 0.);
    }

    #[test]
    fn another_image_fits_in_the_box_of_the_first() {
        let (mut state, id) = state();
        state.turn_shapes(10.);
        assert!(state.change_picture(None, image_of(20, 40)));
        let (own, _) = shown(&state, id);
        near(own, [120., 80., 20., 40.]);
        let (drawing, object, _) = state.picture_box(id).unwrap();
        assert_eq!(object.place.turn, 10.);
        assert_eq!(drawing.kind.image().unwrap().pixel_size(), Some((20, 40)));
        state.undo();
        near(shown(&state, id).0, [100., 80., 60., 40.]);
    }

    #[test]
    fn compressing_takes_what_is_cropped_off() {
        let (mut state, id) = state();
        let how = Compression {
            selected: true,
            cut: true,
            per_inch: None,
        };
        assert_eq!(state.compress_pictures(None, how), None);
        let crop = state.begin_crop().unwrap();
        let left = CropGrab::Edge(Handle { dx: -1, dy: 0 });
        state.end_crop(&crop.pulled(left, (15., 0.), false));
        assert!(state.compress_pictures(None, how).is_some());
        let (own, by) = shown(&state, id);
        near(own, [115., 80., 45., 40.]);
        close(by, [0.; 4]);
        // Half the pixels, on every sheet.
        let how = Compression {
            selected: false,
            cut: false,
            per_inch: Some(48.),
        };
        state.select_drawing(None);
        assert!(state.compress_pictures(None, how).is_some());
        let sheet: SheetId = state.sheet();
        let image = state.book.drawings(sheet).next().unwrap().kind.image();
        assert_eq!(image.unwrap().pixel_size(), Some((23, 20)));
    }

    /// Compressing all pictures leaves the locked ones of protected
    /// sheets, this one or another, and compresses the unlocked.
    #[test]
    fn pictures_protection_keeps_are_not_compressed() {
        let (mut state, _) = state();
        let first = state.sheet();
        let mut pictures = Vec::new();
        for locked in [true, false] {
            let sheet = state.book.duplicate_sheet(first).unwrap();
            let mut drawing = state.book.drawings(sheet).next().unwrap().clone();
            drawing.rules.locked = locked;
            state.book.set_drawing(sheet, drawing);
            let protection = zcel_core::SheetProtection::default();
            state.book.set_sheet_protection(sheet, Some(protection));
            pictures.push(sheet);
        }
        let how = Compression {
            selected: false,
            cut: false,
            per_inch: Some(48.),
        };
        state.select_drawing(None);
        assert!(state.compress_pictures(None, how).is_some());
        let width = |state: &GridState, sheet: SheetId| {
            let image = state.book.drawings(sheet).next().unwrap().kind.image();
            image.unwrap().pixel_size().unwrap().0
        };
        let widths = [first, pictures[0], pictures[1]].map(|sheet| width(&state, sheet));
        assert_eq!(widths, [30, 60, 30]);
        // With no other left, it says why nothing is done.
        assert!(state.take_refusal().is_none());
        assert!(state.compress_pictures(None, how).is_none());
        assert!(state.take_refusal().is_some());
    }

    #[test]
    fn the_colour_pressed_is_made_clear() {
        let (mut state, id) = state();
        state.turn_shapes(180.);
        // The pixel 5 across and 3 down from the corner now at the lower
        // right.
        assert!(state.clear_color_at(id, (160. - 5.5, 120. - 3.5)));
        let (_, object, _) = state.picture_box(id).unwrap();
        let tones = &object.picture().unwrap().tones;
        assert!(
            format!("{tones:?}").contains(&0x14_1200.to_string()),
            "{tones:?}"
        );
        assert!(!state.clear_color_at(id, (0., 0.)));
    }

    /// A protected sheet that does not let its objects be edited keeps
    /// its pictures where they are, over the cells or in them, though the
    /// cells themselves are unlocked.
    #[test]
    fn a_protected_sheet_keeps_pictures_over_and_in_their_cells() {
        let (mut state, id) = state();
        let sheet = state.sheet();
        state.select_all();
        state.toggle_locked();
        let b5: CellRef = "B5".parse().unwrap();
        state.select(b5, false);
        state.select_drawing(Some(id));
        state.protect_sheet(zcel_core::SheetProtection::default(), "");
        assert!(state.book.style_at(sheet, b5).unlocked);
        state.select_drawing(Some(id));
        assert!(!state.place_in_cells());
        assert_eq!(state.book.drawings(sheet).count(), 1);
        state.unprotect_sheet("").unwrap();
        state.select_drawing(Some(id));
        assert!(state.place_in_cells());
        state.protect_sheet(zcel_core::SheetProtection::default(), "");
        state.select(b5, false);
        assert!(state.holds_pictures());
        assert!(!state.place_over_cells());
        assert!(state.book.cell_picture(sheet, b5).is_some());
        assert_eq!(state.book.drawings(sheet).count(), 0);
    }

    #[test]
    fn a_picture_goes_in_its_cell_and_back_over_it() {
        let (mut state, id) = state();
        let sheet = state.sheet();
        let b5: CellRef = "B5".parse().unwrap();
        assert!(state.edit_shapes(&[ShapeEdit::Crop([0.5, 0., 0., 0.])]));
        state.set_alt_text(id, Some("Mine".into()), false);
        let steps = state.undo_len();
        assert!(state.place_in_cells());
        assert_eq!(state.undo_len(), steps + 1);
        assert_eq!(state.active(), b5, "the cell its corner is over");
        assert_eq!(state.book.drawings(sheet).count(), 0);
        let held = state.book.cell_picture(sheet, b5).unwrap().clone();
        assert_eq!(held.alt, "Mine");
        let (w, h) = held.image.pixel_size().unwrap();
        // As it looks, cropped and stretched over its box, with the dots
        // around it that its edges fade into.
        assert_eq!((w, h), (62, 42));
        assert_eq!(state.input(b5).as_deref(), Some("Mine"));
        // Editing it and leaving it as it is leaves the picture.
        state.begin_edit();
        assert!(state.commit());
        assert_eq!(state.book.cell_picture(sheet, b5), Some(&held));

        // Copied, filled and sorted it is a picture still.
        state.copy(false);
        state.select("D5".parse().unwrap(), false);
        state.paste(None);
        let shown =
            |s: &GridState, cell: &str| s.book.cell_picture(sheet, cell.parse().unwrap()).cloned();
        assert_eq!(shown(&state, "D5").as_ref(), Some(&held));
        state.undo();
        assert_eq!(shown(&state, "D5"), None);
        state.book.apply(&[
            (sheet, "B4".parse().unwrap(), "z".into()),
            (sheet, "B6".parse().unwrap(), "3".into()),
            (sheet, "C5".parse().unwrap(), "=B5".into()),
        ]);
        assert_eq!(shown(&state, "C5").as_ref(), Some(&held));
        let edit = LineEdit::insert(zcel_core::Axis::Rows, 1, 2);
        state.book.edit_lines(sheet, edit).unwrap();
        assert_eq!(shown(&state, "B7").as_ref(), Some(&held));
        assert_eq!(shown(&state, "C7").as_ref(), Some(&held));

        state.select("B7".parse().unwrap(), false);
        assert!(state.holds_pictures());
        let steps = state.undo_len();
        assert!(state.place_over_cells());
        assert_eq!(state.undo_len(), steps + 1);
        assert_eq!(state.book.get(sheet, "B7".parse().unwrap()), None);
        let over = state.book.drawings(sheet).next().unwrap().clone();
        assert_eq!(over.description.as_deref(), Some("Mine"));
        assert_eq!(over.kind.image(), Some(&held.image));
        state.undo();
        assert_eq!(shown(&state, "B7").as_ref(), Some(&held));
        assert_eq!(state.book.drawings(sheet).count(), 0);
        // What a formula shows is not the cell's to give.
        state.select("C7".parse().unwrap(), false);
        assert!(!state.holds_pictures());
        assert!(!state.place_over_cells());
        assert_ne!(
            state.book.get(sheet, "B4".parse().unwrap()),
            Some(&CellValue::Number(3.))
        );
    }
}
