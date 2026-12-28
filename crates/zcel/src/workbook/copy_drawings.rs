//! Copying drawings in the window: Copy, Cut and Paste with a drawing
//! selected, Duplicate (Ctrl+D) and dragging with Ctrl held. A copy goes on
//! the system clipboard as an image other applications paste, and the
//! drawing itself is kept for zcel's own windows.

use std::sync::Arc;
use zcel_core::chart::Face;

use gpui::{App, ClipboardEntry, ClipboardItem, Context, Global};
use zcel_core::chart::{self, Align};
use zcel_core::print::{Font, Measure};
use zcel_core::shape::color::Rgba;
use zcel_core::shape::mark::{Affine, Cap, Join, Mark, Paint, Segment};
use zcel_core::{
    Drawing, DrawingId, DrawingKind, Slicer, SlicerItem, SlicerLook, Timeline, TimelineLook,
    TimelineShown,
};
use zcel_io::{FontBook, raster};

use super::Workbook;
use super::document::Notice;
use super::office_clipboard::{self, Held};
use super::templates::Source;
use crate::state::{CopiedDrawing, Rect};

/// The drawing last copied in any window of this app, with what is on the
/// system clipboard while it still holds that copy.
pub(super) struct SharedDrawing {
    pub(super) copied: CopiedDrawing,
    /// The image of it the clipboard was given, once there is one.
    pub(super) image: Option<Arc<gpui::Image>>,
    /// The window it was copied in.
    from: gpui::WeakEntity<Workbook>,
}

impl Global for SharedDrawing {}

/// What is said of a shape that is made of parts of its file, when the file
/// cannot be read any more.
pub(super) const NOT_COPIED: &str = "zcel can't copy this object: the workbook's file, which has the rest \
     of it, can't be read";

/// Said when nothing selected is of a kind zcel copies.
const NO_COPY: &str = "zcel can't copy or cut form controls, embedded objects and signature lines";
/// And when some of it is not.
const LEFT: &str = "Form controls, embedded objects and signature lines were left out: zcel can't \
     copy or cut them";

/// What stands on the clipboard for copy `id` until its image is drawn,
/// and for one no image can be drawn of: no text, marked with the copy.
fn marker(id: u64) -> ClipboardItem {
    ClipboardItem::new_string_with_metadata(String::new(), mark(id))
}

fn mark(id: u64) -> String {
    format!("drawing {id}")
}

/// Whether the clipboard's `item` is the drawing copied last.
fn is_shared(item: &ClipboardItem, shared: &SharedDrawing) -> bool {
    if item
        .metadata()
        .is_some_and(|m| *m == mark(shared.copied.id))
    {
        return true;
    }
    shared.image.as_ref().is_some_and(|ours| holds(item, ours))
}

/// Whether the clipboard's `item` is the image `ours`.
pub(super) fn holds(item: &ClipboardItem, ours: &gpui::Image) -> bool {
    // Windows gives a clipboard's bytes back with some room after them.
    const ROOM: usize = 64;
    item.entries().iter().any(|entry| match entry {
        ClipboardEntry::Image(image) => {
            image.bytes.starts_with(&ours.bytes) && image.bytes.len() - ours.bytes.len() < ROOM
        }
        _ => false,
    })
}

impl Workbook {
    /// The bytes of the file this book was read from, which have what
    /// drawings zcel did not make are made of.
    pub(super) fn package(&self) -> Option<Arc<Vec<u8>>> {
        // Only a drawing read from the file has something there.
        if !self.state.copies_from_file() {
            return None;
        }
        match self.save_source()? {
            Source::Package(bytes) => Some(bytes),
            Source::File(path) => std::fs::read(path).ok().map(Arc::new),
        }
    }

    /// Copies or cuts the selected drawing, if one is selected. Says
    /// whether that was what there was to copy.
    pub(super) fn copy_selected_drawing(&mut self, cut: bool, cx: &mut Context<Self>) -> bool {
        if self.is_modal() {
            return false;
        }
        let leaves = self.state.leaves_drawings_out();
        if !self.state.copies_drawing() {
            return self.say_not_copied(cx);
        }
        // Of a picture the image is there; of the rest one is drawn, off
        // the window's thread.
        let image = self.selected_picture_image().map(Arc::new);
        let marks = match (&image, self.state.selected_drawing()) {
            (None, Some(drawing)) => self.marks_to_copy(drawing),
            _ => None,
        };
        let package = self.package();
        let Some(copied) = self
            .state
            .copy_drawing(package.as_ref().map(|p| p.as_slice()))
        else {
            self.notice = Some(Notice::error(NOT_COPIED));
            cx.notify();
            return true;
        };
        let id = copied.id;
        cx.write_to_clipboard(match &image {
            Some(image) => ClipboardItem::new_image(image),
            None => marker(id),
        });
        let from = cx.entity().downgrade();
        let held = Held::Drawing(Arc::new(copied.clone()), from.clone(), image.clone());
        office_clipboard::keep(held, cx);
        cx.set_global(SharedDrawing {
            copied,
            image,
            from,
        });
        if let Some(marks) = marks {
            draw_for_clipboard(id, marks, cx);
        }
        if cut {
            self.update(cx, |s| {
                s.cut_drawing();
            });
        }
        if leaves {
            self.notice = Some(Notice::info(LEFT));
        }
        cx.notify();
        true
    }

    /// Says so when drawings are selected and none is of a kind that is
    /// copied: the cells under them are not what was meant. Says whether
    /// that was so.
    fn say_not_copied(&mut self, cx: &mut Context<Self>) -> bool {
        let none = self.state.leaves_drawings_out();
        if none {
            self.notice = Some(Notice::info(NO_COPY));
            cx.notify();
        }
        none
    }

    /// Pastes the drawing copied last, when that is what the clipboard's
    /// `item` is. Says whether it was.
    pub(super) fn paste_copied_drawing(
        &mut self,
        item: Option<&ClipboardItem>,
        cx: &mut Context<Self>,
    ) -> bool {
        // Into an entry, only text is pasted.
        if self.state.editor().is_some() {
            return false;
        }
        let Some(shared) = cx.try_global::<SharedDrawing>() else {
            return false;
        };
        if !item.is_some_and(|item| is_shared(item, shared)) {
            return false;
        }
        let copied = shared.copied.clone();
        let from = shared.from.clone();
        let shared_image = shared.image.is_some();
        let here = self.is_of(&from, cx);
        // What cannot be itself in another book is a picture there.
        if !here && !copied.goes_anywhere() && shared_image {
            return false;
        }
        self.update(cx, |s| {
            s.paste_drawing(&copied, here);
        });
        true
    }

    /// Whether window `from` is this one, or another of the same book.
    pub(super) fn is_of(&self, from: &gpui::WeakEntity<Self>, cx: &Context<Self>) -> bool {
        *from == cx.entity().downgrade()
            || from
                .upgrade()
                .is_some_and(|other| self.shares_book_with(other.read(cx)))
    }

    /// Ctrl+D with a drawing selected: a copy a step from it. Says whether
    /// one was selected.
    pub(super) fn duplicate_selected_drawing(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.state.copies_drawing() {
            return self.say_not_copied(cx);
        }
        let package = self.package();
        self.update(cx, |s| {
            s.duplicate_drawing(package.as_ref().map(|p| p.as_slice()), None);
        });
        true
    }

    /// Drops a copy of the drawing being dragged where it is, for a drag
    /// that ends with Ctrl held.
    pub(super) fn drop_drawing_copy(&mut self, id: DrawingId, now: Rect, cx: &mut Context<Self>) {
        self.state.select_drawing(Some(id));
        let package = self.package();
        self.update(cx, |s| {
            s.duplicate_drawing(package.as_ref().map(|p| p.as_slice()), Some((now.x, now.y)));
        });
    }

    /// What `drawing` is drawn with at 100%, for its image on the
    /// clipboard: `None` for one zcel does not draw.
    pub(super) fn marks_to_copy(&self, drawing: &Drawing) -> Option<ToDraw> {
        let rect = self.state.anchor_rect(&drawing.anchor);
        let zoom = self.state.zoom();
        let size = (rect.w / zoom, rect.h / zoom);
        match &drawing.kind {
            DrawingKind::Chart(chart) => Some(ToDraw::Chart {
                chart: chart.clone(),
                data: self.state.book.chart_data(self.state.sheet(), chart),
                size: match self.state.on_chart_sheet() {
                    true => crate::state::CHART_SIZE,
                    false => size,
                },
            }),
            DrawingKind::Shape(_) | DrawingKind::Picture(_) | DrawingKind::Diagram(_) => {
                let size = (f64::from(size.0), f64::from(size.1));
                let marks = self.state.book.drawing_marks(
                    self.state.sheet(),
                    drawing,
                    size,
                    FontBook::system(),
                )?;
                Some(ToDraw::Marks(marks))
            }
            DrawingKind::Slicer(slicer) => {
                let mut slicer = slicer.as_ref().clone();
                let view = self.state.slicer_view(drawing.id)?;
                slicer.start_item = u32::try_from(view.first_row)
                    .unwrap_or(0)
                    .saturating_mul(slicer.columns);
                Some(ToDraw::Slicer {
                    look: self.slicer_colors(&slicer),
                    slicer,
                    items: view.items.to_vec(),
                    size,
                })
            }
            DrawingKind::Timeline(timeline) => {
                let mut timeline = timeline.as_ref().clone();
                let view = self.state.timeline_view(drawing.id)?;
                timeline.scroll = view.first;
                Some(ToDraw::Timeline {
                    look: self.timeline_colors(&timeline),
                    timeline,
                    shown: view.shown.as_ref().clone(),
                    size,
                })
            }
            _ => None,
        }
    }
}

/// A drawing on its way to an image.
pub(super) enum ToDraw {
    Marks(Vec<Mark>),
    Chart {
        chart: Arc<chart::Chart>,
        data: chart::ChartData,
        size: (f32, f32),
    },
    Slicer {
        slicer: Slicer,
        items: Vec<SlicerItem>,
        look: SlicerLook,
        size: (f32, f32),
    },
    Timeline {
        timeline: Timeline,
        shown: TimelineShown,
        look: TimelineLook,
        size: (f32, f32),
    },
}

impl ToDraw {
    /// The drawing as a PNG, two pixels to one at 100%.
    fn png(self) -> Option<Vec<u8>> {
        self.raster(2.)?.png()
    }

    /// The drawing as an image, `dots` dots to a pixel at 100%.
    pub(super) fn raster(self, dots: f64) -> Option<raster::Raster> {
        let fonts = FontBook::system();
        let measure = |text: &str, size: f32, face: Face| fonts.width(text, &font(size, face));
        let mut within = None;
        let marks = match self {
            Self::Marks(marks) => marks,
            Self::Slicer {
                slicer,
                items,
                look,
                size,
            } => {
                let marks = zcel_core::slicer_marks(&slicer, &items, &look, size, &measure);
                marks.iter().flat_map(|m| shape_marks(m, fonts)).collect()
            }
            Self::Timeline {
                timeline,
                shown,
                look,
                size,
            } => {
                // What does not fit in its height is cut off, past its border.
                let (w, h) = (f64::from(size.0), f64::from(size.1));
                within = Some([-0.5, -0.5, w + 0.5, h + 0.5]);
                let marks = zcel_core::timeline_marks(&timeline, &shown, &look, size, &measure);
                marks.iter().flat_map(|m| shape_marks(m, fonts)).collect()
            }
            Self::Chart { chart, data, size } => {
                let marks = chart::layout(&chart, &data, size, &measure);
                marks.iter().flat_map(|m| shape_marks(m, fonts)).collect()
            }
        };
        raster::draw(&marks, dots, within, fonts)
    }
}

/// Draws copy `id` on a background task and gives the clipboard the image,
/// if nothing else has been copied by then.
fn draw_for_clipboard(id: u64, drawing: ToDraw, cx: &mut Context<Workbook>) {
    let draw = cx.background_executor().spawn(async move { drawing.png() });
    cx.spawn(async move |_, cx| {
        let Some(png) = draw.await else {
            return;
        };
        cx.update(|cx: &mut App| {
            let ours = |item: &ClipboardItem| item.metadata().is_some_and(|m| *m == mark(id));
            if !cx.read_from_clipboard().as_ref().is_some_and(ours) {
                return;
            }
            let image = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, png));
            cx.write_to_clipboard(ClipboardItem::new_image(&image));
            if cx
                .try_global::<SharedDrawing>()
                .is_some_and(|s| s.copied.id == id)
            {
                cx.global_mut::<SharedDrawing>().image = Some(image);
            }
        });
    })
    .detach();
}

/// The font of a chart's text, `size` pixels large.
fn font(size: f32, face: Face) -> Font {
    Font {
        family: face.family.map_or("Calibri", |f| f.name()).to_owned(),
        size,
        bold: face.bold,
        italic: face.italic,
    }
}

/// A chart's mark as a shape's are, which images are drawn from.
fn shape_marks(mark: &chart::Mark, fonts: &FontBook) -> Vec<Mark> {
    let point = |(x, y): (f32, f32)| (f64::from(x), f64::from(y));
    let path = |points: &[(f32, f32)], closed: bool| -> Vec<Segment> {
        let step = |(i, p): (usize, &(f32, f32))| match i {
            0 => Segment::Move(point(*p)),
            _ => Segment::Line(point(*p)),
        };
        let steps = points.iter().enumerate().map(step);
        steps.chain(closed.then_some(Segment::Close)).collect()
    };
    let paint = |color: u32| Paint::Solid(Rgba::solid(color));
    let stroke = |path, color, width: f32| Mark::Stroke {
        path,
        paint: paint(color),
        width: f64::from(width),
        dash: Vec::new(),
        cap: Cap::Flat,
        join: Join::Round,
    };
    // Text about its middle, or from its left, on its baseline.
    let words = |text: &str, font: Font, color: u32, place: Affine| Mark::Text {
        text: text.replace('\n', " "),
        font,
        color: Rgba::solid(color),
        spacing: 0.,
        place,
        clip: None,
    };
    let under = match mark {
        chart::Mark::Text {
            text,
            size,
            face,
            color,
            ..
        }
        | chart::Mark::Turned {
            text,
            size,
            face,
            color,
            ..
        } => mark
            .underline(fonts.width(text, &font(*size, *face)))
            .map(|ends| stroke(path(&ends, false), *color, (size / 14.).max(1.))),
        _ => None,
    };
    let drawn = match mark {
        chart::Mark::Rect {
            x,
            y,
            w,
            h,
            fill,
            stroke: line,
        } => {
            let corners = [(*x, *y), (x + w, *y), (x + w, y + h), (*x, y + h)];
            let path = path(&corners, true);
            let inside = fill.map(|fill| Mark::Fill {
                path: path.clone(),
                paint: paint(fill),
            });
            let outline = line.map(|(color, width)| stroke(path, color, width));
            return inside.into_iter().chain(outline).collect();
        }
        chart::Mark::Line {
            points,
            color,
            width,
        } => stroke(path(points, false), *color, *width),
        chart::Mark::Polygon { points, fill } => Mark::Fill {
            path: path(points, true),
            paint: paint(*fill),
        },
        chart::Mark::Text {
            x,
            y,
            text,
            size,
            face,
            color,
            align,
        } => {
            let font = font(*size, *face);
            let width = fonts.width(text, &font);
            let left = match align {
                Align::Start => *x,
                Align::Center => x - width / 2.,
                Align::End => x - width,
            };
            // The line is 1.3 of the size, the text in its middle.
            let (up, down) = (fonts.ascent(&font), fonts.descent(&font));
            let baseline = y + (size * 1.3 - up - down) / 2. + up;
            words(
                text,
                font,
                *color,
                Affine::translate(f64::from(left), f64::from(baseline)),
            )
        }
        chart::Mark::Turned {
            x,
            y,
            text,
            size,
            face,
            color,
            degrees,
        } => {
            let font = font(*size, *face);
            let (up, down) = (fonts.ascent(&font), fonts.descent(&font));
            let place = Affine::translate(
                f64::from(-fonts.width(text, &font) / 2.),
                f64::from((up - down) / 2.),
            )
            .then(Affine::rotate(f64::from(*degrees)))
            .then(Affine::translate(f64::from(*x), f64::from(*y)));
            words(text, font, *color, place)
        }
    };
    std::iter::once(drawn).chain(under).collect()
}

#[cfg(test)]
mod tests;
