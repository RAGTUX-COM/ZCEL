//! Making shapes and changing them, and what is done to several drawings
//! at once: selecting, ordering, lining up, grouping, naming and hiding.
//! Each is one undoable step.

use std::sync::Arc;

use zcel_core::shape::gallery::GalleryShape;
use zcel_core::shape::geometry::Geometry;
use zcel_core::shape::text::{RunLook, TextAlign, TextAnchor, Underline};
use zcel_core::shape::{Fill, ObjectKind, Shape};
use zcel_core::{Anchor, Drawing, DrawingId, DrawingKind, Follows, Marker};
use zcel_io::shapes::{self, BodyEdit, LetterEdit, Look, NewShape, ShapeEdit};

use super::GridState;
use super::drawings::{DrawingStep, Rect};

/// The size a shape is made at by a click, in pixels at 100%: Excel's inch.
pub const SHAPE_SIDE: f32 = 96.;

/// The size Excel makes new WordArt at, in EMU, before its words are
/// measured.
const WORDART_SIZE: (i64, i64) = (3_966_792, 937_693);

/// Where Align puts the selected drawings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignWay {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
    /// With the same gaps between them.
    Across,
    Down,
}

impl GridState {
    /// Changes what may be done with the selected drawings.
    pub fn set_rules(&mut self, change: impl Fn(&mut zcel_core::Rules)) -> bool {
        self.each_drawing(|d| change(&mut d.rules))
    }

    /// Says what the selected drawings do when the cells under them move
    /// or change size.
    pub fn set_follows(&mut self, follows: Follows) -> bool {
        let anchors: Vec<(DrawingId, Anchor)> = self
            .drawings()
            .map(|d| {
                let rect = self.anchor_rect(&d.anchor);
                let size = (self.pixels_to_emu(rect.w), self.pixels_to_emu(rect.h));
                let anchor = match d.anchor {
                    Anchor::TwoCell { from, to, .. } => Anchor::TwoCell {
                        from,
                        to,
                        follows,
                        size: Some(size),
                    },
                    // The other two ways of placing one do neither.
                    _ => match self.shape_anchor(rect) {
                        Anchor::TwoCell { from, to, .. } => Anchor::TwoCell {
                            from,
                            to,
                            follows,
                            size: Some(size),
                        },
                        other => other,
                    },
                };
                (d.id, anchor)
            })
            .collect();
        self.each_drawing(|d| {
            if let Some((_, anchor)) = anchors.iter().find(|(id, _)| *id == d.id) {
                d.anchor = *anchor;
            }
        })
    }

    /// Makes `change` to each selected drawing, as one undoable step.
    fn each_drawing(&mut self, change: impl Fn(&mut Drawing)) -> bool {
        let ids = self.selected_drawings();
        self.drawing_step(|s| {
            for id in ids {
                if let Some(mut drawing) = s.book.drawing(s.sheet, id).cloned() {
                    change(&mut drawing);
                    s.book.set_drawing(s.sheet, drawing);
                }
            }
        })
    }

    /// The drawings that are selected, back to front.
    pub fn selected_drawings(&self) -> Vec<DrawingId> {
        let Some(first) = self.selected_drawing().map(|d| d.id) else {
            return Vec::new();
        };
        let also: &[DrawingId] = match &self.also_drawings {
            (with, also) if *with == first => also,
            _ => &[],
        };
        self.drawings()
            .map(|d| d.id)
            .filter(|id| *id == first || also.contains(id))
            .collect()
    }

    /// Those selected, the one commands on one drawing are for last, as
    /// [`Self::select_drawings`] takes them.
    pub(super) fn selected_in_order(&self) -> Vec<DrawingId> {
        let mut ids = self.selected_drawings();
        if let Some(first) = self.selected_drawing().map(|d| d.id) {
            ids.retain(|id| *id != first);
            ids.push(first);
        }
        ids
    }

    /// Selects a drawing besides those selected, or takes it out of them.
    pub fn toggle_drawing(&mut self, id: DrawingId) {
        let mut now = self.selected_drawings();
        match now.iter().position(|d| *d == id) {
            Some(at) => {
                now.remove(at);
            }
            None => now.push(id),
        }
        self.select_drawings(&now);
    }

    /// Selects several drawings, the last of them the one that commands on
    /// one drawing are for.
    pub fn select_drawings(&mut self, ids: &[DrawingId]) {
        let last = ids.last().copied();
        self.select_drawing(last);
        if let Some(last) = last.filter(|l| self.drawing == Some(*l)) {
            let also = ids.iter().copied().filter(|id| *id != last).collect();
            self.also_drawings = (last, also);
        }
    }

    /// Makes a change to drawings one undoable step. Says whether it
    /// changed any.
    pub(super) fn drawing_step(&mut self, change: impl FnOnce(&mut Self)) -> bool {
        if self.on_chart_sheet() || self.refuse_group() {
            return false;
        }
        let before = DrawingStep::capture(self);
        let was = before.0.clone();
        let (drawing, also) = (self.drawing, self.also_drawings.clone());
        let node = self.diagram_node.clone();
        change(self);
        self.record_drawings(before);
        // A step that was refused, by a protected sheet or a workbook
        // marked as final, is put back, and changed nothing.
        let changed = self.book.drawing_snapshot() != was;
        if !changed {
            (self.drawing, self.also_drawings) = (drawing, also);
            self.diagram_node = node;
        }
        changed
    }

    /// The rectangles of `ids` on the sheet.
    fn rects_of(&self, ids: &[DrawingId]) -> Vec<(DrawingId, Rect)> {
        self.drawings()
            .filter(|d| ids.contains(&d.id))
            .map(|d| (d.id, self.anchor_rect(&d.anchor)))
            .collect()
    }

    fn put_at(&mut self, id: DrawingId, rect: Rect) {
        let rect = Rect {
            x: rect.x.max(0.),
            y: rect.y.max(0.),
            ..rect
        };
        let drawing = self.book.drawing(self.sheet, id);
        // A slicer set not to be moved or sized stays.
        let free =
            drawing.filter(|d| !matches!(&d.kind, DrawingKind::Slicer(slicer) if slicer.locked));
        if let Some(like) = free.map(|d| d.anchor) {
            let anchor = self.anchor_at(&like, rect);
            self.book.set_drawing_anchor(self.sheet, id, anchor);
        }
    }

    /// Moves the selected drawings together, by pixels.
    pub fn move_drawings(&mut self, dx: f32, dy: f32) -> bool {
        let rects = self.rects_of(&self.selected_drawings());
        let least =
            |of: fn(&Rect) -> f32| rects.iter().map(|(_, r)| of(r)).fold(f32::MAX, f32::min);
        // None of them passes the sheet's corner.
        let (dx, dy) = (dx.max(-least(|r| r.x)), dy.max(-least(|r| r.y)));
        self.drawing_step(|s| {
            for (id, rect) in rects {
                let rect = Rect {
                    x: rect.x + dx,
                    y: rect.y + dy,
                    ..rect
                };
                s.put_at(id, rect);
            }
        })
    }

    /// The width and the height of the selected drawing, in pixels at 100%.
    pub fn object_size(&self) -> Option<(f32, f32)> {
        let drawing = self.selected_drawing()?;
        let (rect, zoom) = (self.anchor_rect(&drawing.anchor), self.zoom());
        let (w, h) = (rect.w / zoom, rect.h / zoom);
        Some(if self.is_sideways(drawing.id) {
            (h, w)
        } else {
            (w, h)
        })
    }

    /// Gives the selected drawings a width or a height, in pixels at 100%.
    pub fn size_drawings(&mut self, width: Option<f32>, height: Option<f32>) -> bool {
        self.size_each(&|_| (width, height))
    }

    /// Gives each selected drawing the width or the height `size` says, in
    /// pixels at 100%.
    pub(super) fn size_each(
        &mut self,
        size: &dyn Fn(DrawingId) -> (Option<f32>, Option<f32>),
    ) -> bool {
        let zoom = self.zoom();
        let rects = self.rects_of(&self.selected_drawings());
        self.drawing_step(|s| {
            for (id, rect) in rects {
                let (width, height) = size(id);
                let side = |new: Option<f32>, old: f32| new.map_or(old, |v| v * zoom);
                // A shape on its side is as wide as its box is high.
                let sideways = s.is_sideways(id);
                let (w, h) = if sideways {
                    (height, width)
                } else {
                    (width, height)
                };
                let (mut w, mut h) = (side(w, rect.w), side(h, rect.h));
                // One that keeps its proportions, as a picture does.
                let drawing = s.book.drawing(s.sheet, id);
                let keeps = drawing.is_some_and(|d| d.rules.keeps_ratio);
                if keeps && rect.w > 0. && rect.h > 0. {
                    // What the box has across is the height of one on its
                    // side.
                    match (width.is_some() != sideways, width, height) {
                        (_, Some(_), Some(_)) => {}
                        (true, ..) => h = rect.h * w / rect.w,
                        (false, ..) => w = rect.w * h / rect.h,
                    }
                }
                let at = match sideways {
                    true => (rect.x - (w - rect.w) / 2., rect.y - (h - rect.h) / 2.),
                    false => (rect.x, rect.y),
                };
                s.put_at(
                    id,
                    Rect {
                        x: at.0,
                        y: at.1,
                        w,
                        h,
                    },
                );
            }
        })
    }

    fn is_sideways(&self, id: DrawingId) -> bool {
        let drawing = self.book.drawing(self.sheet, id);
        drawing
            .and_then(|d| d.kind.object())
            .is_some_and(|o| o.place.is_sideways())
    }

    /// A rectangle on the sheet in EMU.
    fn emu_rect(&self, rect: Rect) -> [i64; 4] {
        [rect.x, rect.y, rect.w, rect.h].map(|v| self.pixels_to_emu(v))
    }

    fn pixel_rect(&self, at: [i64; 4]) -> Rect {
        let [x, y, w, h] = at.map(|v| self.emu_to_pixels(v));
        Rect { x, y, w, h }
    }

    /// The anchor of a new shape at `rect`: it moves and sizes with cells.
    fn shape_anchor(&self, rect: Rect) -> Anchor {
        let like = Anchor::TwoCell {
            from: Marker::default(),
            to: Marker::default(),
            follows: Follows::MoveAndSize,
            size: Some((0, 0)),
        };
        self.anchor_at(&like, rect)
    }

    /// Puts a new shape at `rect` on the sheet and selects it. `flips` are
    /// for a line drawn from the right or from below.
    pub fn insert_shape(&mut self, shape: GalleryShape, rect: Rect, flips: (bool, bool)) -> bool {
        if !self.commit() {
            return false;
        }
        let new = shapes::new_shape(&NewShape {
            preset: shape.preset,
            name: format!("{} 0", shape.word()),
            text_box: shape.text_box,
            heads: shape.heads,
            flips,
            anchor: self.shape_anchor(rect),
            at: self.emu_rect(rect),
        });
        self.drawing_step(|s| {
            let id = s.book.paste_drawing(s.sheet, new);
            s.select_drawing(id);
        })
    }

    /// Puts new WordArt in a style of the gallery in the middle of what
    /// shows of the sheet, as large as its words, and selects it.
    pub fn insert_wordart(&mut self, style: &Look) -> bool {
        if !self.commit() {
            return false;
        }
        let (w, h) = (
            self.emu_to_pixels(WORDART_SIZE.0),
            self.emu_to_pixels(WORDART_SIZE.1),
        );
        let (sx, sy) = self.scrolled();
        let middle = (
            sx + self.viewport_width() / 2.,
            sy + self.viewport_height() / 2.,
        );
        let about = |w: f32, h: f32| Rect {
            x: (middle.0 - w / 2.).max(0.),
            y: (middle.1 - h / 2.).max(0.),
            w,
            h,
        };
        let made = |s: &Self, rect: Rect| {
            let like = Anchor::OneCell {
                from: Marker::default(),
                size: (0, 0),
            };
            let new = NewShape {
                preset: "rect",
                name: "Rectangle 0".to_owned(),
                text_box: false,
                heads: (false, false),
                flips: (false, false),
                anchor: s.anchor_at(&like, rect),
                at: s.emu_rect(rect),
            };
            shapes::new_wordart(&new, style)
        };
        let mut new = made(self, about(w, h));
        if let Some(rect) = self.grown(&new) {
            new = made(self, about(rect.w, rect.h));
        }
        self.drawing_step(|s| {
            let id = s.book.paste_drawing(s.sheet, new);
            s.select_drawing(id);
        })
    }

    /// A shape whose text a transform bends as it shows while the text is
    /// typed in: flat, as in Excel, with the caret where the letters are.
    /// `None` for any other.
    pub fn shape_unbent(&self, id: DrawingId) -> Option<Drawing> {
        let warp = self.shape_of(id)?.text.as_ref()?.warp.as_ref()?;
        let flat = ShapeEdit::Body(BodyEdit::Warp(None));
        self.shape_with(id, &[flat]).filter(|_| warp.is_known())
    }

    /// The shape with `edits` made, for a drag to show before it ends.
    pub fn shape_with(&self, id: DrawingId, edits: &[ShapeEdit]) -> Option<Drawing> {
        let drawing = self.book.drawing(self.sheet, id)?;
        shapes::edited_in(drawing, edits, &self.book.theme().effects)
    }

    /// Makes `edits` to the selected shapes.
    pub fn edit_shapes(&mut self, edits: &[ShapeEdit]) -> bool {
        // On a chart they format its selected part.
        if let Some(done) = self.restyle_chart_part(edits) {
            return done;
        }
        let ids = self.selected_drawings();
        self.edit_each(&ids, &|_| edits.to_vec())
    }

    fn edit_each(&mut self, ids: &[DrawingId], edits: &dyn Fn(&Drawing) -> Vec<ShapeEdit>) -> bool {
        let new: Vec<(Drawing, bool, bool)> = self
            .drawings()
            .filter(|d| ids.contains(&d.id))
            .filter_map(|d| {
                let was = self.is_sideways(d.id);
                // Text that loses its transform fits its shape again when
                // it is next changed.
                let bent = self.shape_of(d.id).and_then(|s| s.text.as_ref());
                let bent = bent.is_some_and(|t| t.warp.is_some());
                let new = shapes::edited_in(d, &edits(d), &self.book.theme().effects)?;
                let now = new.kind.object().is_some_and(|o| o.place.is_sideways());
                Some((new, was != now, bent))
            })
            .collect();
        self.drawing_step(|s| {
            for (mut new, tips, bent) in new {
                let grown = s.grown(&new);
                if tips {
                    // The box around it turns about its middle.
                    let r = s.anchor_rect(&new.anchor);
                    let rect = Rect {
                        x: (r.x + (r.w - r.h) / 2.).max(0.),
                        y: (r.y + (r.h - r.w) / 2.).max(0.),
                        w: r.h,
                        h: r.w,
                    };
                    new.anchor = s.anchor_at(&new.anchor, rect);
                }
                if let Some(rect) = grown.filter(|_| !tips && !bent) {
                    new.anchor = s.anchor_at(&new.anchor, rect);
                }
                s.book.set_drawing(s.sheet, new);
            }
        })
    }

    /// The box on the sheet of `drawing`, a shape made as high as its text,
    /// when that is not the one it has.
    fn grown(&self, drawing: &Drawing) -> Option<Rect> {
        let object = drawing.kind.object()?;
        let (rect, zoom) = (self.anchor_rect(&drawing.anchor), self.zoom());
        let side = object.place.is_sideways();
        let own = if side {
            (rect.h, rect.w)
        } else {
            (rect.w, rect.h)
        };
        let at_full = |v: f32| f64::from(v / zoom);
        let size = (at_full(own.0), at_full(own.1));
        let fonts = zcel_io::FontBook::system();
        let new = self
            .book
            .grown_shape(self.sheet, drawing, size, fonts)
            .filter(|new| (new.0 - size.0).abs() > 0.5 || (new.1 - size.1).abs() > 0.5)?;
        let (w, h) = (new.0 as f32 * zoom, new.1 as f32 * zoom);
        let (w, h) = if side { (h, w) } else { (w, h) };
        // It grows away from where its text is held.
        let anchor = self.anchor_of_text(object);
        let spare = rect.h - h;
        let y = match anchor {
            _ if side => rect.y,
            TextAnchor::Top => rect.y,
            TextAnchor::Middle => rect.y + spare / 2.,
            TextAnchor::Bottom => rect.y + spare,
        };
        Some(Rect {
            x: rect.x,
            y: y.max(0.),
            w,
            h,
        })
    }

    fn anchor_of_text(&self, object: &zcel_core::shape::Object) -> TextAnchor {
        match &object.kind {
            ObjectKind::Shape(shape) => shape.text.as_ref().map_or(TextAnchor::Top, |t| t.anchor),
            _ => TextAnchor::Top,
        }
    }

    /// Turns the selected shapes by `degrees`, clockwise.
    pub fn turn_shapes(&mut self, degrees: f64) -> bool {
        let ids = self.selected_drawings();
        self.edit_each(&ids, &|d| match d.kind.object() {
            Some(o) => vec![ShapeEdit::Turn(o.place.turn + degrees)],
            _ => Vec::new(),
        })
    }

    /// Mirrors the selected shapes as they show, left to right or (`down`)
    /// top to bottom.
    pub fn flip_shapes(&mut self, down: bool) -> bool {
        let ids = self.selected_drawings();
        self.edit_each(&ids, &|d| match d.kind.object() {
            // Mirrored, a turned shape leans the other way.
            Some(o) => vec![
                ShapeEdit::Turn(-o.place.turn),
                match down {
                    true => ShapeEdit::FlipDown,
                    false => ShapeEdit::FlipAcross,
                },
            ],
            _ => Vec::new(),
        })
    }

    /// Puts each selected drawing in front of the next, or behind the one
    /// before; those side by side go together.
    pub fn step_drawings(&mut self, forward: bool) -> bool {
        let mut ids = self.selected_drawings();
        if forward {
            ids.reverse();
        }
        self.drawing_step(|s| {
            let mut stuck: Vec<DrawingId> = Vec::new();
            for id in ids {
                // One already at the end keeps those behind it there.
                let all: Vec<DrawingId> = s.drawings().map(|d| d.id).collect();
                let at = all.iter().position(|d| *d == id).unwrap_or(0);
                let next = match forward {
                    true => all.get(at + 1),
                    false => at.checked_sub(1).and_then(|at| all.get(at)),
                };
                match next {
                    Some(next) if !stuck.contains(next) => {
                        s.book.step_drawing(s.sheet, id, forward);
                    }
                    _ => stuck.push(id),
                }
            }
        })
    }

    /// Lines the selected drawings up with each other.
    pub fn align_drawings(&mut self, way: AlignWay) -> bool {
        let mut rects = self.rects_of(&self.selected_drawings());
        let least = if matches!(way, AlignWay::Across | AlignWay::Down) {
            3
        } else {
            2
        };
        if rects.len() < least {
            return false;
        }
        let low =
            |of: &dyn Fn(&Rect) -> f32| rects.iter().map(|(_, r)| of(r)).fold(f32::MAX, f32::min);
        let high = |of: &dyn Fn(&Rect) -> f32| rects.iter().map(|(_, r)| of(r)).fold(0., f32::max);
        let (left, right) = (low(&|r| r.x), high(&|r| r.x + r.w));
        let (top, bottom) = (low(&|r| r.y), high(&|r| r.y + r.h));
        match way {
            AlignWay::Left => rects.iter_mut().for_each(|(_, r)| r.x = left),
            AlignWay::Center => rects
                .iter_mut()
                .for_each(|(_, r)| r.x = (left + right - r.w) / 2.),
            AlignWay::Right => rects.iter_mut().for_each(|(_, r)| r.x = right - r.w),
            AlignWay::Top => rects.iter_mut().for_each(|(_, r)| r.y = top),
            AlignWay::Middle => rects
                .iter_mut()
                .for_each(|(_, r)| r.y = (top + bottom - r.h) / 2.),
            AlignWay::Bottom => rects.iter_mut().for_each(|(_, r)| r.y = bottom - r.h),
            AlignWay::Across => {
                rects.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
                let filled: f32 = rects.iter().map(|(_, r)| r.w).sum();
                let gap = (right - left - filled) / (rects.len() - 1) as f32;
                let mut at = left;
                for (_, r) in &mut rects {
                    r.x = at;
                    at += r.w + gap;
                }
            }
            AlignWay::Down => {
                rects.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
                let filled: f32 = rects.iter().map(|(_, r)| r.h).sum();
                let gap = (bottom - top - filled) / (rects.len() - 1) as f32;
                let mut at = top;
                for (_, r) in &mut rects {
                    r.y = at;
                    at += r.h + gap;
                }
            }
        }
        self.drawing_step(|s| {
            for (id, rect) in rects {
                s.put_at(id, rect);
            }
        })
    }

    /// Whether Group has something to group: two selected drawings or more,
    /// each a shape or a picture.
    pub fn can_group(&self) -> bool {
        let ids = self.selected_drawings();
        let kinds = |d: &&Drawing| {
            matches!(d.kind, DrawingKind::Shape(_) | DrawingKind::Picture(_)) && ids.contains(&d.id)
        };
        ids.len() > 1 && self.drawings().filter(kinds).count() == ids.len()
    }

    /// Whether a selected drawing is a group.
    pub fn can_ungroup(&self) -> bool {
        let ids = self.selected_drawings();
        self.drawings()
            .any(|d| ids.contains(&d.id) && group_of(d).is_some())
    }

    /// Makes one group of the selected drawings, where the front one is.
    /// `package` is the file the book was read from.
    pub fn group_drawings(&mut self, package: Option<&[u8]>) -> bool {
        if !self.can_group() {
            return false;
        }
        let ids = self.selected_drawings();
        let mut members: Vec<Drawing> = self
            .drawings()
            .filter(|d| ids.contains(&d.id))
            .cloned()
            .collect();
        // What is in the file can stay there as it is when all of it is.
        let in_file = |d: &Drawing| d.source.is_some() && d.carried.is_none();
        if !members.iter().all(in_file) {
            for member in &mut members {
                match zcel_io::copied_drawing(&self.book, self.sheet, member, package) {
                    Some(copy) => *member = copy,
                    None => return false,
                }
            }
        }
        let rects: Vec<Rect> = members
            .iter()
            .map(|d| self.anchor_rect(&d.anchor))
            .collect();
        let edge = |of: &dyn Fn(&Rect) -> f32, from: f32, pick: fn(f32, f32) -> f32| {
            rects.iter().map(of).fold(from, pick)
        };
        let (x, y) = (
            edge(&|r| r.x, f32::MAX, f32::min),
            edge(&|r| r.y, f32::MAX, f32::min),
        );
        let whole = Rect {
            x,
            y,
            w: edge(&|r| r.x + r.w, 0., f32::max) - x,
            h: edge(&|r| r.y + r.h, 0., f32::max) - y,
        };
        let members: Vec<(Drawing, [i64; 4])> = members
            .into_iter()
            .zip(rects.iter().map(|r| self.emu_rect(*r)))
            .collect();
        let group = shapes::grouped(
            &members,
            &self.book.free_drawing_name(self.sheet, "Group"),
            shapes::free_number(&self.book, self.sheet),
            self.shape_anchor(whole),
            self.emu_rect(whole),
        );
        let Some(mut group) = group else {
            return false;
        };
        // One locked among them locks it, as in Excel.
        group.rules.locked = members.iter().any(|(d, _)| d.is_locked());
        self.drawing_step(|s| {
            let new = s.book.replace_drawings(s.sheet, &ids, vec![group]);
            s.select_drawings(&new);
        })
    }

    /// Takes the selected groups apart, their members selected then.
    pub fn ungroup_drawings(&mut self) -> bool {
        let ids = self.selected_drawings();
        let parts: Vec<(DrawingId, Vec<Drawing>)> = self
            .drawings()
            .filter(|d| ids.contains(&d.id) && group_of(d).is_some())
            .filter_map(|d| {
                let at = self.emu_rect(self.anchor_rect(&d.anchor));
                let anchor = |at| self.shape_anchor(self.pixel_rect(at));
                Some((d.id, shapes::ungrouped(d, at, &anchor)?))
            })
            .collect();
        self.drawing_step(|s| {
            let mut all = Vec::new();
            for (id, parts) in parts {
                let members = s.book.replace_drawings(s.sheet, &[id], parts);
                all.extend(members.iter().copied());
                s.old_groups.push(members);
            }
            if !all.is_empty() {
                s.select_drawings(&all);
            }
        })
    }

    /// The groups taken apart that a selected drawing was in, each by
    /// those of its members that are still there, two at the least.
    fn groups_to_make_again(&self) -> Vec<Vec<DrawingId>> {
        if self.old_groups.is_empty() {
            return Vec::new();
        }
        let selected = self.selected_drawings();
        let there = |id: &DrawingId| self.book.drawing(self.sheet, *id).is_some();
        let old = self.old_groups.iter();
        old.map(|g| g.iter().copied().filter(there).collect::<Vec<_>>())
            .filter(|g| g.len() > 1 && g.iter().any(|id| selected.contains(id)))
            .collect()
    }

    /// Whether Regroup has something to group: a selected drawing was in a
    /// group taken apart in this session, and another of it is left.
    pub fn can_regroup(&self) -> bool {
        !self.groups_to_make_again().is_empty()
    }

    /// Groups again what the selected drawings were grouped with, as one
    /// undoable step. `package` is the file the book was read from.
    pub fn regroup_drawings(&mut self, package: Option<&[u8]>) -> bool {
        let groups = self.groups_to_make_again();
        if groups.is_empty() || !self.may_add_drawing() {
            return false;
        }
        self.one_step(|s| {
            let mut made = Vec::with_capacity(groups.len());
            for members in &groups {
                s.select_drawings(members);
                if !s.group_drawings(package) {
                    return false;
                }
                made.extend(s.selected_drawings());
            }
            s.select_drawings(&made);
            true
        })
    }

    /// Changes what the Selection Pane and Alt Text say of a drawing.
    fn describe(&mut self, id: DrawingId, change: impl FnOnce(&mut Drawing)) -> bool {
        let Some(mut drawing) = self.book.drawing(self.sheet, id).cloned() else {
            return false;
        };
        change(&mut drawing);
        // A shape's object says the same, and draws nothing while hidden.
        if let DrawingKind::Shape(object) = &mut drawing.kind {
            let object = Arc::make_mut(object);
            object.name.clone_from(&drawing.name);
            object.hidden = drawing.hidden;
        }
        self.drawing_step(|s| {
            s.book.set_drawing(s.sheet, drawing);
        })
    }

    /// Names a drawing; nothing typed leaves its name.
    pub fn name_drawing(&mut self, id: DrawingId, name: &str) -> bool {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return false;
        }
        let of_filter = self
            .book
            .drawing(self.sheet, id)
            .is_some_and(|d| matches!(d.kind, DrawingKind::Slicer(_) | DrawingKind::Timeline(_)));
        if of_filter
            && self
                .book
                .is_slicer_name_taken(&name, Some((self.sheet, id)))
        {
            self.refuse(&super::slicers::name_taken(&name));
            return false;
        }
        self.describe(id, |d| {
            // A slicer's name and its drawing's are one.
            match &mut d.kind {
                DrawingKind::Slicer(s) => Arc::make_mut(s).name.clone_from(&name),
                DrawingKind::Timeline(t) => Arc::make_mut(t).name.clone_from(&name),
                _ => {}
            }
            d.name = name;
        })
    }

    /// Shows a drawing or hides it.
    pub fn show_drawing(&mut self, id: DrawingId, shown: bool) -> bool {
        self.describe(id, |d| d.hidden = !shown)
    }

    /// Shows every drawing of the sheet, or hides them all.
    pub fn show_drawings(&mut self, shown: bool) -> bool {
        let all: Vec<Drawing> = self.drawings().cloned().collect();
        self.drawing_step(|s| {
            for mut drawing in all {
                drawing.hidden = !shown;
                if let DrawingKind::Shape(object) = &mut drawing.kind {
                    Arc::make_mut(object).hidden = !shown;
                }
                s.book.set_drawing(s.sheet, drawing);
            }
        })
    }
}

/// A switch or a step of the Font group, for the text of shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LetterStyle {
    Bold,
    Italic,
    Underline,
}

impl GridState {
    /// The shape drawing `id` is, if it is one shape.
    fn shape_of(&self, id: DrawingId) -> Option<&Shape> {
        match &self.book.drawing(self.sheet, id)?.kind {
            DrawingKind::Shape(object) => match &object.kind {
                ObjectKind::Shape(shape) => Some(shape),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether text can be typed in a drawing: a shape that is no line.
    pub fn takes_text(&self, id: DrawingId) -> bool {
        self.shape_of(id).is_some_and(|s| {
            let line =
                matches!(&s.geometry, Geometry::Preset { name, .. } if shapes::is_line(name));
            !line && s.link.is_none() && !matches!(s.fill, Some(Fill::Picture(_)))
        })
    }

    /// Whether the shape selected can have text to colour, or the group
    /// selected has: Excel greys Text Fill for a line alone.
    pub fn shape_has_text(&self) -> bool {
        let Some(DrawingKind::Shape(object)) = self.selected_drawing().map(|d| &d.kind) else {
            return false;
        };
        match &object.kind {
            zcel_core::shape::ObjectKind::Shape(shape) => !matches!(
                &shape.geometry,
                Geometry::Preset { name, .. } if shapes::is_line(name)
            ),
            _ => true,
        }
    }

    /// The text of a shape, empty when it has none.
    #[cfg(test)]
    pub fn shape_text(&self, id: DrawingId) -> Option<String> {
        let shape = self.shape_of(id)?;
        Some(shape.text.as_ref().map_or_else(String::new, |t| t.plain()))
    }

    /// What is typed in a shape from now on is a step of its own.
    pub fn begin_shape_text(&mut self) {
        self.typing_step = None;
    }

    /// The text of a shape as it is typed in: each equation as its tree
    /// between its marks (`zcel_core::math::edit`), where
    /// `Self::shape_text` has its linear form.
    pub fn shape_typed_text(&self, id: DrawingId) -> Option<String> {
        let shape = self.shape_of(id)?;
        Some(shape.text.as_ref().map_or_else(String::new, |t| t.typed()))
    }

    /// Makes `text` a shape's. What is typed without anything else between
    /// is one step.
    pub fn type_in_shape(&mut self, id: DrawingId, text: &str) -> bool {
        if !self.takes_text(id) {
            return false;
        }
        let edits = [ShapeEdit::Text(text.to_owned())];
        let Some(mut new) = self.shape_with(id, &edits) else {
            return false;
        };
        if let Some(rect) = self.grown(&new) {
            new.anchor = self.anchor_at(&new.anchor, rect);
        }
        if self.typing_step == Some((id, self.undo.len(), self.revision)) {
            self.book.set_drawing(self.sheet, new);
            self.revision += 1;
        } else if !self.drawing_step(|s| {
            s.book.set_drawing(s.sheet, new);
        }) {
            return false;
        }
        self.typing_step = Some((id, self.undo.len(), self.revision));
        true
    }

    /// How the text of the selected shape begins to look.
    pub fn shape_look(&self) -> Option<RunLook> {
        let shape = self.shape_of(self.selected_drawing()?.id)?;
        let paragraphs = shape.text.as_ref().map(|t| &t.paragraphs[..]);
        let first = paragraphs.and_then(|p| p.first());
        Some(first.map_or_else(
            || RunLook {
                size: 11.,
                ..RunLook::default()
            },
            |p| p.runs.first().map_or(&p.end, |r| &r.look).clone(),
        ))
    }

    /// How the text of the selected shape lies: across and down.
    pub fn shape_lay(&self) -> Option<(TextAlign, TextAnchor)> {
        let text = self.shape_of(self.selected_drawing()?.id)?.text.as_ref()?;
        let across = text.paragraphs.first().map_or(TextAlign::Left, |p| p.align);
        Some((across, text.anchor))
    }

    /// Whether the commands for cells' text are for shapes now: one is
    /// selected.
    fn on_shapes(&self) -> bool {
        self.editor.is_none()
            && self
                .selected_drawing()
                .is_some_and(|d| matches!(d.kind, DrawingKind::Shape(_)))
    }

    /// Does `edit` to the text of the selected shapes. Says whether shapes
    /// are selected; if not, the command is for the cells.
    pub(super) fn restyle_shapes(&mut self, edit: ShapeEdit) -> bool {
        if self.editor.is_none()
            && self
                .restyle_chart_part(std::slice::from_ref(&edit))
                .is_some()
        {
            return true;
        }
        let shapes = self.on_shapes();
        if shapes {
            self.edit_shapes(&[edit]);
        }
        shapes
    }

    /// Switches a look of the text of the selected shapes, if any are.
    pub(super) fn style_letters(&mut self, style: LetterStyle) -> bool {
        // The text of a chart's part.
        if self.editor.is_none()
            && let Some(text) = self.chart_part_text()
        {
            return self.restyle_shapes(ShapeEdit::Letters(match style {
                LetterStyle::Bold => LetterEdit::Bold(!text.face.bold),
                LetterStyle::Italic => LetterEdit::Italic(!text.face.italic),
                LetterStyle::Underline => LetterEdit::Underline(!text.face.underline),
            }));
        }
        let look = self.shape_look().unwrap_or_default();
        self.restyle_shapes(ShapeEdit::Letters(match style {
            LetterStyle::Bold => LetterEdit::Bold(!look.bold),
            LetterStyle::Italic => LetterEdit::Italic(!look.italic),
            LetterStyle::Underline => LetterEdit::Underline(look.underline == Underline::None),
        }))
    }
}

/// The members of a group.
pub fn group_of(drawing: &Drawing) -> Option<&[zcel_core::shape::Object]> {
    match &drawing.kind {
        DrawingKind::Shape(object) => match &object.kind {
            ObjectKind::Group { members, .. } => Some(members),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::shape::color::ShapeColor;
    use zcel_core::shape::gallery::by_label;
    use zcel_core::{Axis, Book, CellRef};

    use super::*;

    fn state(shapes: &[(&str, [f32; 4])]) -> GridState {
        let mut state = GridState::new(Book::new());
        for (label, [x, y, w, h]) in shapes {
            let rect = Rect {
                x: *x,
                y: *y,
                w: *w,
                h: *h,
            };
            assert!(state.insert_shape(by_label(label).unwrap(), rect, (false, false)));
        }
        state
    }

    fn rects(state: &GridState) -> Vec<[i32; 4]> {
        let at = |d: &Drawing| state.anchor_rect(&d.anchor);
        state
            .drawings()
            .map(at)
            .map(|r| [r.x, r.y, r.w, r.h].map(|v| v.round() as i32))
            .collect()
    }

    fn names(state: &GridState) -> Vec<String> {
        state.drawings().map(|d| d.name.clone()).collect()
    }

    fn select_all(state: &mut GridState) {
        let ids: Vec<_> = state.drawings().map(|d| d.id).collect();
        state.select_drawings(&ids);
    }

    const THREE: [(&str, [f32; 4]); 3] = [
        ("Oval", [10., 10., 50., 40.]),
        ("Rectangle", [100., 60., 80., 20.]),
        ("Diamond", [300., 200., 40., 40.]),
    ];

    #[test]
    fn a_shape_is_made_changed_and_turned_a_step_at_a_time() {
        let mut s = state(&[("Oval", [100., 100., 120., 60.])]);
        assert_eq!(names(&s), ["Oval 1"]);
        assert_eq!(rects(&s), [[100, 100, 120, 60]]);
        assert!(s.edit_shapes(&[ShapeEdit::Fill(Some(ShapeColor::rgb(0xff_0000)))]));
        assert!(s.turn_shapes(90.));
        // The box around it is as wide as it was high.
        assert_eq!(rects(&s), [[130, 70, 60, 120]]);
        assert!(s.turn_shapes(-90.));
        assert_eq!(rects(&s), [[100, 100, 120, 60]]);
        assert!(s.size_drawings(Some(200.), None));
        assert_eq!(rects(&s), [[100, 100, 200, 60]]);
        for _ in 0..5 {
            s.undo();
        }
        assert_eq!(s.drawings().count(), 0);
        s.redo();
        assert_eq!(names(&s), ["Oval 1"]);
    }

    #[test]
    fn several_are_moved_lined_up_and_spread() {
        let mut s = state(&THREE);
        select_all(&mut s);
        s.move_drawings(-40., 5.);
        assert_eq!(rects(&s)[0], [0, 15, 50, 40], "no further than the edge");
        assert_eq!(rects(&s)[1], [90, 65, 80, 20]);
        s.undo();
        select_all(&mut s);
        s.align_drawings(AlignWay::Right);
        assert_eq!(rects(&s).map_x(), [290, 260, 300]);
        s.undo();
        select_all(&mut s);
        s.align_drawings(AlignWay::Middle);
        assert_eq!(rects(&s).map_y(), [105, 115, 105]);
        s.undo();
        select_all(&mut s);
        s.align_drawings(AlignWay::Across);
        assert_eq!(rects(&s).map_x(), [10, 140, 300]);
        s.undo();
        select_all(&mut s);
        let all = s.selected_drawings();
        s.toggle_drawing(all[1]);
        assert_eq!(s.selected_drawings(), [all[0], all[2]]);
        assert!(!s.align_drawings(AlignWay::Down), "it takes three");
        assert!(s.delete_drawing());
        assert_eq!(names(&s), ["Rectangle 1"]);
        s.undo();
        assert_eq!(s.drawings().count(), 3);
    }

    trait Sides {
        fn map_x(&self) -> Vec<i32>;
        fn map_y(&self) -> Vec<i32>;
    }

    impl Sides for Vec<[i32; 4]> {
        fn map_x(&self) -> Vec<i32> {
            self.iter().map(|r| r[0]).collect()
        }

        fn map_y(&self) -> Vec<i32> {
            self.iter().map(|r| r[1]).collect()
        }
    }

    #[test]
    fn order_names_and_visibility_are_steps() {
        let mut s = state(&THREE);
        let ids: Vec<_> = s.drawings().map(|d| d.id).collect();
        s.select_drawing(Some(ids[0]));
        assert!(s.step_drawings(true));
        assert_eq!(names(&s), ["Rectangle 1", "Oval 1", "Diamond 1"]);
        s.select_drawings(&[ids[2], ids[0]]);
        assert!(!s.step_drawings(true), "both are in front already");
        assert!(s.step_drawings(false));
        assert_eq!(names(&s), ["Oval 1", "Diamond 1", "Rectangle 1"]);
        assert!(s.name_drawing(ids[1], " Box "));
        assert!(!s.name_drawing(ids[1], "  "));
        assert!(s.show_drawing(ids[1], false));
        let shown = |s: &GridState| s.drawings().filter(|d| !d.hidden).count();
        assert_eq!((names(&s)[2].as_str(), shown(&s)), ("Box", 2));
        assert!(s.show_drawings(false));
        assert_eq!(shown(&s), 0);
        s.undo();
        s.undo();
        assert_eq!(shown(&s), 3);
    }

    /// Seen in Excel 365, whose undo and redo select the shapes they
    /// changed, wherever the selection was.
    #[test]
    fn undo_and_redo_select_the_shapes_they_change() {
        let mut s = state(&THREE);
        let ids: Vec<_> = s.drawings().map(|d| d.id).collect();
        s.select_drawing(Some(ids[0]));
        assert!(s.turn_shapes(90.));
        s.undo();
        assert_eq!(s.selected_drawings(), [ids[0]]);
        s.redo();
        assert_eq!(s.selected_drawings(), [ids[0]]);
        // From a cell, and from another shape.
        s.select(zcel_core::CellRef::new(4, 3), false);
        assert_eq!(s.selected_drawings(), []);
        s.undo();
        assert_eq!(s.selected_drawings(), [ids[0]]);
        s.select_drawing(Some(ids[1]));
        s.redo();
        assert_eq!(s.selected_drawings(), [ids[0]]);
        // Two of them.
        s.select_drawings(&ids[..2]);
        s.move_drawings(5., 5.);
        s.select(zcel_core::CellRef::new(4, 3), false);
        s.undo();
        assert_eq!(s.selected_drawings(), ids[..2]);
        // Only their order.
        s.select_drawing(Some(ids[0]));
        assert!(s.step_drawings(true));
        s.select(zcel_core::CellRef::new(4, 3), false);
        s.undo();
        assert_eq!(s.selected_drawings(), [ids[0]]);
        // One deleted comes back selected, and goes again.
        assert!(s.delete_drawing());
        s.undo();
        assert_eq!(s.selected_drawings(), [ids[0]]);
        s.redo();
        assert_eq!(s.selected_drawings(), []);
        // A step of cells has none selected.
        s.select(zcel_core::CellRef::new(0, 0), false);
        s.type_text("1");
        s.confirm(true);
        s.select_drawing(Some(ids[1]));
        s.undo();
        assert_eq!(s.selected_drawings(), []);
    }

    /// Seen in Excel 365: a shape as high as its text keeps its size while
    /// the text has a transform, and when that is taken off, until the text
    /// is another.
    #[test]
    fn a_shape_keeps_its_size_while_its_text_is_bent() {
        let mut s = state(&[]);
        assert!(s.insert_wordart(&shapes::wordart_styles()[0]));
        let id = s.selected_drawing().unwrap().id;
        let warp = |name| ShapeEdit::Body(BodyEdit::Warp(name));
        let rect = |s: &GridState| s.anchor_rect(&s.selected_drawing().unwrap().anchor);
        let first = rect(&s);
        assert!(s.edit_shapes(&[warp(Some("textWave1"))]));
        assert!(s.type_in_shape(id, "Your text here, and more of it"));
        assert!(s.edit_shapes(&[ShapeEdit::Letters(LetterEdit::Size(80.))]));
        assert_eq!(rect(&s), first);
        assert!(s.edit_shapes(&[warp(None)]));
        assert_eq!(rect(&s), first);
        assert!(s.type_in_shape(id, "Your text here, and more"));
        assert!(rect(&s).w > first.w + 10.);
    }

    #[test]
    fn wordart_is_made_in_the_middle_and_styled_a_step_at_a_time() {
        let styles = shapes::wordart_styles();
        let mut s = state(&[]);
        let steps = s.undo_len();
        assert!(s.insert_wordart(&styles[2]));
        assert_eq!(s.undo_len(), steps + 1);
        let id = s.selected_drawing().unwrap().id;
        assert_eq!(s.shape_text(id).as_deref(), Some("Your text here"));
        let rect = s.anchor_rect(&s.selected_drawing().unwrap().anchor);
        let middle = (rect.x + rect.w / 2., rect.y + rect.h / 2.);
        let window = (s.viewport_width() / 2., s.viewport_height() / 2.);
        assert!(
            (middle.0 - window.0).abs() < 1.5 || rect.x == 0.,
            "{rect:?}"
        );
        assert!(
            (middle.1 - window.1).abs() < 1.5 || rect.y == 0.,
            "{rect:?}"
        );
        assert!(matches!(
            s.selected_drawing().unwrap().anchor,
            Anchor::OneCell { .. }
        ));
        let look = s.shape_look().unwrap();
        assert!(look.bold && look.size == 54. && look.outline.is_some());
        // Another style, a transform and an effect are each a step.
        let glow = shapes::glows()[0];
        for (n, edit) in [
            ShapeEdit::WordArt(Some(styles[0])),
            ShapeEdit::Body(BodyEdit::Warp(Some("textArchUp"))),
            ShapeEdit::Letters(LetterEdit::Look(glow)),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(s.edit_shapes(&[edit]));
            assert_eq!(s.undo_len(), steps + 2 + n);
        }
        let look = s.shape_look().unwrap();
        assert!(!look.bold && look.size == 54.);
        assert!(look.effects.glow.is_some() && look.effects.shadow.is_some());
        assert!(s.shape_unbent(id).is_some());
        for _ in 0..3 {
            s.undo();
        }
        s.select_drawing(Some(id));
        assert!(s.shape_look().unwrap().bold && s.shape_unbent(id).is_none());
        // Nor does a sheet that keeps its objects take any of it, nor a
        // workbook marked as final.
        s.protect_sheet(zcel_core::SheetProtection::default(), "");
        assert!(!s.insert_wordart(&styles[1]));
        assert!(!s.edit_shapes(&[ShapeEdit::WordArt(Some(styles[1]))]));
        assert_eq!(s.drawings().count(), 1);
        s.unprotect_sheet("").unwrap();
        s.set_final(true);
        let steps = s.undo_len();
        assert!(!s.insert_wordart(&styles[1]));
        assert!(!s.edit_shapes(&[ShapeEdit::WordArt(Some(styles[1]))]));
        assert_eq!((s.drawings().count(), s.undo_len()), (1, steps));
    }

    /// A workbook marked as final takes no shape and no typing in one:
    /// the step is put back, and what is typed next is no part of a step
    /// that never was.
    #[test]
    fn a_final_workbook_keeps_its_shapes_as_they_are() {
        let mut s = state(&[("Oval", [100., 100., 120., 60.])]);
        let id = s.selected_drawing().unwrap().id;
        assert!(s.type_in_shape(id, "was"));
        s.set_final(true);
        let steps = s.undo_len();
        assert!(!s.type_in_shape(id, "a"));
        assert!(!s.type_in_shape(id, "ab"));
        assert_eq!(s.shape_text(id).as_deref(), Some("was"));
        let oval = by_label("Oval").unwrap();
        let rect = Rect {
            x: 10.,
            y: 10.,
            w: 30.,
            h: 30.,
        };
        assert!(!s.insert_shape(oval, rect, (false, false)));
        assert_eq!((s.drawings().count(), s.undo_len()), (1, steps));
    }

    #[test]
    fn what_is_typed_in_a_shape_is_one_step() {
        let mut s = state(&[("Oval", [100., 100., 120., 60.])]);
        let id = s.selected_drawing().unwrap().id;
        assert!(s.takes_text(id));
        for text in ["o", "on", "one", "one\ntwo"] {
            assert!(s.type_in_shape(id, text));
        }
        assert_eq!(s.shape_text(id).as_deref(), Some("one\ntwo"));
        // The Font group's commands are the shape's while it is selected.
        assert!(s.style_letters(LetterStyle::Bold));
        assert!(s.shape_look().unwrap().bold);
        let cell = s.style_at(s.active());
        s.toggle_font(crate::state::FontToggle::Bold);
        assert!(!s.shape_look().unwrap().bold);
        assert_eq!(s.style_at(s.active()), cell);
        s.undo();
        s.undo();
        s.undo();
        assert_eq!(s.shape_text(id).as_deref(), Some(""));
        assert_eq!(s.drawings().count(), 1);
        // A line has no text.
        let mut s = state(&[("Line", [100., 100., 120., 60.])]);
        let id = s.selected_drawing().unwrap().id;
        assert!(!s.takes_text(id) && !s.type_in_shape(id, "x"));
    }

    #[test]
    fn a_group_and_its_members_are_where_they_were() {
        let mut s = state(&THREE);
        let was = rects(&s);
        assert!(!s.can_group());
        select_all(&mut s);
        assert!(s.can_group() && s.group_drawings(None));
        assert_eq!(names(&s), ["Group 1"]);
        assert_eq!(rects(&s), [[10, 10, 330, 230]]);
        assert!(s.can_ungroup());
        s.move_drawings(20., 0.);
        assert!(s.ungroup_drawings());
        assert_eq!(names(&s), ["Oval 1", "Rectangle 1", "Diamond 1"]);
        let moved: Vec<_> = was
            .iter()
            .map(|[x, y, w, h]| [x + 20, *y, *w, *h])
            .collect();
        assert_eq!(rects(&s), moved);
        assert_eq!(s.selected_drawings().len(), 3);
        for _ in 0..3 {
            s.undo();
        }
        assert_eq!(rects(&s), was);
    }

    /// Whatever is done to drawings and in whatever order, on two sheets
    /// and between edits of cells and lines, each command is one step at
    /// the most, undoing them goes back through what there was, with what
    /// was selected before a change to drawings, and doing them again comes
    /// to the same.
    #[test]
    fn any_run_of_commands_on_drawings_is_undone_and_done_again() {
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut below = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 20) as usize % n
        };
        for run in 0..60 {
            let mut s = state(&THREE);
            s.add_sheet();
            let sheets = s.book.sheet_ids();
            s.switch_sheet(sheets[0]);
            s.undo.clear();
            let kept = |s: &GridState| (s.book.drawing_snapshot(), s.sheet, s.selected_drawings());
            let (mut were, mut by) = (vec![kept(&s)], Vec::new());
            let mut copied = None;
            let mut did = Vec::new();
            for _ in 0..40 {
                let all: Vec<_> = s.drawings().map(|d| d.id).collect();
                let (steps, before) = (s.undo.len(), kept(&s));
                let what = below(17);
                match what {
                    0 | 1 => {
                        let some: Vec<_> = all.into_iter().filter(|_| below(2) == 0).collect();
                        s.select_drawings(&some);
                    }
                    2 | 3 => drop(s.group_drawings(None)),
                    4 | 5 => drop(s.ungroup_drawings()),
                    6 | 7 => drop(s.regroup_drawings(None)),
                    8 => drop(s.move_drawings(3., 5.)),
                    9 => drop(s.duplicate_drawing(None, None)),
                    10 => copied = s.copy_drawing(None),
                    11 => {
                        if let Some(copied) = &copied {
                            s.paste_drawing(copied, true);
                        }
                    }
                    12 => drop(s.delete_drawing()),
                    13 => s.switch_sheet(sheets[below(2)]),
                    14 => {
                        s.select(CellRef::new(1, 1), false);
                        s.type_text(&below(9).to_string());
                        s.commit();
                    }
                    15 => drop(s.insert_lines(Axis::Rows)),
                    _ => drop(s.step_drawings(below(2) == 0)),
                }
                did.push(what);
                let more = s.undo.len() - steps;
                assert!(more <= 1, "run {run}: {did:?} took {more} steps");
                let now = kept(&s);
                if more == 1 {
                    // With what was selected since the last step.
                    *were.last_mut().unwrap() = before;
                    were.push(now);
                    by.push(what);
                } else {
                    assert_eq!(now.0, before.0, "run {run}: {did:?} left no step");
                }
            }
            for pass in 0..2 {
                for (n, (was, what)) in were.iter().zip(&by).enumerate().rev() {
                    s.undo();
                    let now = kept(&s);
                    assert_eq!(now.0, was.0, "run {run}, undo {pass} to {n}: {did:?}");
                    // A step of cells or lines goes back to the cells, and
                    // one made with none selected leaves what is.
                    if *what < 14 && !was.2.is_empty() {
                        assert_eq!(now.2, was.2, "run {run}, undo {pass} to {n}: {did:?}");
                    }
                }
                for (n, was) in were.iter().enumerate().skip(1) {
                    s.redo();
                    assert_eq!(kept(&s).0, was.0, "run {run}, redo {pass} to {n}: {did:?}");
                }
            }
        }
    }

    /// None of the commands on drawings gets past Mark as Final or a
    /// protected sheet, Regroup and a paste of what was copied before
    /// among them.
    #[test]
    fn no_command_on_drawings_gets_past_protection_or_the_final_mark() {
        type Command = fn(&mut GridState) -> bool;
        let commands: [(&str, Command); 14] = [
            ("group", |s| s.group_drawings(None)),
            ("ungroup", GridState::ungroup_drawings),
            ("regroup", |s| s.regroup_drawings(None)),
            ("move", |s| s.move_drawings(5., 5.)),
            ("size", |s| s.size_drawings(Some(90.), None)),
            ("turn", |s| s.turn_shapes(90.)),
            ("flip", |s| s.flip_shapes(true)),
            ("step", |s| s.step_drawings(false)),
            ("align", |s| s.align_drawings(AlignWay::Left)),
            ("duplicate", |s| s.duplicate_drawing(None, None).is_some()),
            ("cut", GridState::cut_drawing),
            ("delete", GridState::delete_drawing),
            ("hide", |s| s.show_drawings(false)),
            ("insert", |s| {
                let rect = Rect {
                    x: 9.,
                    y: 9.,
                    w: 50.,
                    h: 50.,
                };
                s.insert_shape(by_label("Oval").unwrap(), rect, (false, false))
            }),
        ];
        for is_final in [true, false] {
            for (what, command) in commands {
                let mut s = state(&THREE);
                // Two that were a group, and one that is.
                select_all(&mut s);
                assert!(s.group_drawings(None) && s.ungroup_drawings());
                let copied = s.copy_drawing(None).unwrap();
                match is_final {
                    true => s.set_final(true),
                    false => s.protect_sheet(zcel_core::SheetProtection::default(), ""),
                }
                select_all(&mut s);
                let (was, steps) = (s.book.drawing_snapshot(), s.undo.len());
                command(&mut s);
                s.paste_drawing(&copied, true);
                assert!(
                    s.book.drawing_snapshot() == was,
                    "{what}, final: {is_final}"
                );
                assert_eq!(s.undo.len(), steps, "{what}, final: {is_final}");
            }
        }
    }
}
