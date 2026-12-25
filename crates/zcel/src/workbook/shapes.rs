//! Shapes in the window: each is laid out as marks, drawn into an image on
//! a background task and painted from that, so that a sheet full of them
//! scrolls as fast as one without. A press lands on what is drawn, not on
//! the box around it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{
    App, Bounds, Context, IntoElement, Pixels, Point, RenderImage, Styled, Window, canvas, point,
    px, size,
};
use zcel_core::control::ControlKind;
use zcel_core::shape::mark::{Mark, bounds, hit};
use zcel_core::{DrawingId, SheetId};
use zcel_io::{FontBook, raster};

use super::Workbook;
use crate::state::Rect;

/// How near a line a press may be, in pixels.
const REACH: f32 = 4.;

/// Whether the fonts shapes are set in have been read, which takes too
/// long to wait for on the window's thread.
static FONTS_READ: AtomicBool = AtomicBool::new(false);

/// What a layout was made for: the revision of the book, the shape's
/// width and height in pixels at 100%, and whether it was being typed in.
type LaidOutFor = (u64, f32, f32, bool);

/// An image of marks, and where it goes.
#[derive(Clone)]
struct Drawn {
    marks: Arc<[Mark]>,
    /// The size of the shape it was drawn for, in pixels at 100%.
    of: (f32, f32),
    /// The image's pixels to one at 100%.
    scale: f32,
    /// `None` where nothing shows.
    image: Option<(Arc<RenderImage>, [f64; 4])>,
}

struct Shown {
    key: LaidOutFor,
    marks: Arc<[Mark]>,
    /// The box around what is drawn, which can reach out of the shape's.
    reach: Option<[f64; 4]>,
    drawn: Option<Drawn>,
    drawing: bool,
}

/// The shapes on screen.
#[derive(Default)]
pub(super) struct ShapeUi {
    shown: HashMap<(SheetId, DrawingId), Shown>,
    reading_fonts: bool,
}

impl Workbook {
    /// Lets go of the images of shapes that are not on the sheet shown.
    pub(super) fn drop_other_shapes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.drawings.shapes.shown.is_empty() {
            return;
        }
        let sheet = self.state.sheet();
        let here: std::collections::HashSet<_> = self.state.drawings().map(|d| d.id).collect();
        self.drawings.shapes.shown.retain(|(on, id), shown| {
            let keep = *on == sheet && here.contains(id);
            if !keep && let Some((image, _)) = shown.drawn.take().and_then(|d| d.image) {
                cx.drop_image(image, Some(window));
            }
            keep
        });
    }

    /// Lays a shape out `size` pixels large at 100%, unless that is done,
    /// and gives the box around what it draws. `None` while the fonts are
    /// being read, or when nothing is drawn.
    pub(super) fn lay_out_shape(
        &mut self,
        id: DrawingId,
        size: (f32, f32),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<[f64; 4]> {
        if !FONTS_READ.load(Ordering::Acquire) {
            self.read_fonts(window, cx);
            return None;
        }
        let sheet = self.state.sheet();
        // While it is turned or its form pulled it is laid out as it would
        // be then.
        let preview = self.shape_tools.previewed(id);
        let revision = preview.map_or(self.state.revision(), |(_, look)| look);
        let typing = self.typing_shape() == Some(id);
        let key = (revision, size.0, size.1, typing);
        let shown = self.drawings.shapes.shown.get(&(sheet, id));
        if let Some(shown) = shown.filter(|s| s.key == key) {
            return shown.reach;
        }
        // While it is typed in, its equations are the letters typed.
        let typed = self.typed_view(id);
        let drawing = match (&typed, preview) {
            (Some(drawing), _) => drawing,
            (None, Some((drawing, _))) => drawing,
            (None, None) => self.state.book.drawing(sheet, id)?,
        };
        let shapes = &mut self.drawings.shapes.shown;
        let size = (f64::from(size.0), f64::from(size.1));
        let marks = self
            .state
            .book
            .drawing_marks(sheet, drawing, size, FontBook::system())?;
        let reach = bounds(&marks);
        let old = shapes.remove(&(sheet, id));
        // What did not change keeps its image.
        let marks: Arc<[Mark]> = match &old {
            Some(old) if *old.marks == *marks => old.marks.clone(),
            _ => marks.into(),
        };
        let (drawn, drawing) = old.map_or((None, false), |o| (o.drawn, o.drawing));
        shapes.insert(
            (sheet, id),
            Shown {
                key,
                marks,
                reach,
                drawn,
                drawing,
            },
        );
        reach
    }

    fn read_fonts(&mut self, window: &Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.drawings.shapes.reading_fonts, true) {
            return;
        }
        let read = cx.background_executor().spawn(async {
            FontBook::system();
        });
        cx.spawn_in(window, async move |this, cx| {
            read.await;
            FONTS_READ.store(true, Ordering::Release);
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// The element that paints a shape laid out by [`Self::lay_out_shape`],
    /// as large as its frame. It starts drawing the image at this zoom if
    /// there is none, and until that is done paints the one before.
    pub(super) fn shape_element(
        &mut self,
        id: DrawingId,
        zoom: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let at = (self.state.sheet(), id);
        let shown = self.drawings.shapes.shown.get_mut(&at)?;
        let scale = zoom * window.scale_factor();
        let current = shown
            .drawn
            .as_ref()
            .is_some_and(|d| Arc::ptr_eq(&d.marks, &shown.marks) && d.scale == scale);
        if !current && !shown.drawing {
            shown.drawing = true;
            let (marks, of) = (shown.marks.clone(), (shown.key.1, shown.key.2));
            let draw = cx.background_executor().spawn({
                let marks = marks.clone();
                async move { raster::draw(&marks, f64::from(scale), None, FontBook::system()) }
            });
            cx.spawn_in(window, async move |this, cx| {
                let image = draw.await.map(image_of);
                let _ = this.update_in(cx, |wb, window, cx| {
                    let Some(shown) = wb.drawings.shapes.shown.get_mut(&at) else {
                        return;
                    };
                    shown.drawing = false;
                    let old = shown.drawn.replace(Drawn {
                        marks,
                        of,
                        scale,
                        image,
                    });
                    if let Some((image, _)) = old.and_then(|d| d.image) {
                        cx.drop_image(image, Some(window));
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        let drawn = shown.drawn.as_ref()?;
        let (image, rect) = drawn.image.clone()?;
        // An image of another size, while the shape is being pulled, is
        // stretched to this one.
        let stretch = |now: f32, of: f32| if of > 0. { now / of * zoom } else { zoom };
        let (kx, ky) = (
            stretch(shown.key.1, drawn.of.0),
            stretch(shown.key.2, drawn.of.1),
        );
        let paint = canvas(
            |_, _, _| {},
            move |frame: Bounds<Pixels>, (), window, _| {
                let place = Bounds::new(
                    frame.origin + point(px(rect[0] as f32 * kx), px(rect[1] as f32 * ky)),
                    size(px(rect[2] as f32 * kx), px(rect[3] as f32 * ky)),
                );
                let _ = window.paint_image(place, place, gpui::Corners::default(), image, 0, false);
            },
        );
        Some(paint.absolute().size_full().into_any_element())
    }

    /// The drawing at a place in the window, the front one first: a shape
    /// where it draws something, any other anywhere in its frame.
    pub(super) fn drawing_at(&self, position: Point<Pixels>) -> Option<DrawingId> {
        // Only shapes let a press through to what is under them.
        if self.drawings.shapes.shown.is_empty() || self.is_modal() {
            return None;
        }
        let (dx, dy) = self.pane_shift();
        let (header_w, header_h) = self.header_size();
        // Counted the way the sheet runs, as the drawings' places are.
        let x = self
            .state
            .sheet_x(f32::from(position.x) - dx - self.grid_left() - header_w);
        let y = f32::from(position.y) - dy - self.grid_top() - header_h;
        let zoom = self.state.zoom();
        let frozen = (self.state.frozen_width(), self.state.frozen_height());
        let sheet = self.state.sheet();
        self.state
            .drawings()
            .rev()
            .find(|drawing| {
                // One that is hidden is not there to be pressed.
                if drawing.hidden {
                    return false;
                }
                // One that scrolls passes under the frozen cells.
                let (still_x, still_y) = self.state.drawing_frozen(&drawing.anchor);
                let left = if still_x { 0. } else { frozen.0 };
                let top = if still_y { 0. } else { frozen.1 };
                if x < left || y < top {
                    return false;
                }
                let Rect { x: rx, y: ry, w, h } = self.state.drawing_rect(&drawing.anchor);
                // The shape itself is not mirrored.
                let rtl = self.state.right_to_left();
                let (x, y) = (
                    crate::state::direction::mirrored(rtl, w, x - rx, 0.),
                    y - ry,
                );
                // A control is pressed anywhere in it, but for the frame
                // of a group box.
                let whole = self
                    .state
                    .control(drawing.id)
                    .is_some_and(|c| c.kind != ControlKind::GroupBox);
                if whole {
                    return (0. ..=w).contains(&x) && (0. ..=h).contains(&y);
                }
                match self.drawings.shapes.shown.get(&(sheet, drawing.id)) {
                    Some(shown) => hit(
                        &shown.marks,
                        (f64::from(x / zoom), f64::from(y / zoom)),
                        f64::from(REACH / zoom),
                    ),
                    None => (0. ..=w).contains(&x) && (0. ..=h).contains(&y),
                }
            })
            .map(|d| d.id)
    }
}

/// What the window paints of a raster, and where it goes.
pub(super) fn image_of(raster: raster::Raster) -> (Arc<RenderImage>, [f64; 4]) {
    let rect = raster.rect;
    (Arc::new(RenderImage::new(vec![raster.into_frame()])), rect)
}

/// The images of the shapes on the page Print Preview shows, by the marks
/// they are of and the scale they were drawn at.
#[derive(Clone, Default)]
pub(super) struct PageShapes(Rc<RefCell<Vec<Drawn>>>);

impl PageShapes {
    /// The image of `marks` at `scale` pixels to each of theirs.
    pub(super) fn image(
        &self,
        marks: &Arc<[Mark]>,
        scale: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<(Arc<RenderImage>, [f64; 4])> {
        let mut kept = self.0.borrow_mut();
        let place = kept.iter().position(|d| Arc::ptr_eq(&d.marks, marks));
        if let Some(drawn) = place.map(|i| &kept[i])
            && drawn.scale == scale
        {
            return drawn.image.clone();
        }
        let image = raster::draw(marks, f64::from(scale), None, FontBook::system()).map(image_of);
        if let Some(old) = place.map(|i| kept.swap_remove(i)) {
            old.drop(window, cx);
        }
        kept.push(Drawn {
            marks: marks.clone(),
            of: (0., 0.),
            scale,
            image: image.clone(),
        });
        image
    }

    /// Lets go of the images of all marks but these.
    pub(super) fn keep(&self, marks: &[&Arc<[Mark]>], window: &mut Window, cx: &mut App) {
        let mut kept = self.0.borrow_mut();
        let mut i = 0;
        while i < kept.len() {
            if marks.iter().any(|m| Arc::ptr_eq(m, &kept[i].marks)) {
                i += 1;
            } else {
                kept.swap_remove(i).drop(window, cx);
            }
        }
    }
}

impl Drawn {
    fn drop(self, window: &mut Window, cx: &mut App) {
        if let Some((image, _)) = self.image {
            cx.drop_image(image, Some(window));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui::{Modifiers, MouseButton, TestAppContext};

    use super::*;
    use crate::workbook::Workbook;

    /// A shape hidden in the Selection Pane lets a press through to the
    /// cell under it, as in Excel.
    #[gpui::test]
    fn a_hidden_shape_is_not_pressed(cx: &mut TestAppContext) {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zcel_io/tests/fixtures/excel-oracle/shapes.xlsx");
        let book = zcel_io::load(&file).unwrap().book;
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        for _ in 0..3 {
            vcx.run_until_parked();
            wb.update(vcx, |_, cx| cx.notify());
        }
        vcx.run_until_parked();
        let (triangle, middle) = wb.read_with(vcx, |wb, _| {
            let drawing = wb.state.drawings().find(|d| d.name == "T7").unwrap();
            let rect = wb.state.drawing_rect(&drawing.anchor);
            let (dx, dy) = wb.pane_shift();
            let (header_w, header_h) = wb.header_size();
            let place = point(
                px(rect.x + rect.w * 0.5 + dx + wb.grid_left() + header_w),
                px(rect.y + rect.h * 0.6 + dy + wb.grid_top() + header_h),
            );
            (drawing.id, place)
        });
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.drawing_at(middle), Some(triangle))
        });
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                assert!(s.show_drawing(triangle, false));
            });
        });
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| assert_eq!(wb.drawing_at(middle), None));
        vcx.simulate_click(middle, Modifiers::default());
        wb.read_with(vcx, |wb, _| assert!(wb.state.selected_drawing().is_none()));
    }

    #[gpui::test]
    fn a_shape_is_pressed_where_it_is_drawn(cx: &mut TestAppContext) {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zcel_io/tests/fixtures/excel-oracle/shapes.xlsx");
        let book = zcel_io::load(&file).unwrap().book;
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        // The fonts are read, the shapes laid out and then drawn.
        for _ in 0..3 {
            vcx.run_until_parked();
            wb.update(vcx, |_, cx| cx.notify());
        }
        vcx.run_until_parked();
        // Where a share of a shape's frame is in the window.
        let at = |wb: &Workbook, name: &str, (across, down): (f32, f32)| {
            let drawing = wb.state.drawings().find(|d| d.name == name).unwrap();
            let rect = wb.state.drawing_rect(&drawing.anchor);
            let (dx, dy) = wb.pane_shift();
            let (header_w, header_h) = wb.header_size();
            let place = point(
                px(rect.x + rect.w * across + dx + wb.grid_left() + header_w),
                px(rect.y + rect.h * down + dy + wb.grid_top() + header_h),
            );
            (drawing.id, rect, place)
        };
        // The first sheet's isosceles triangle: not its corner, but its
        // middle.
        let (triangle, before, corner) = wb.read_with(vcx, |wb, _| at(wb, "T7", (0.05, 0.1)));
        let (_, _, middle) = wb.read_with(vcx, |wb, _| at(wb, "T7", (0.5, 0.6)));
        wb.read_with(vcx, |wb, _| {
            assert!(
                wb.drawings.shapes.shown[&(wb.state.sheet(), triangle)]
                    .drawn
                    .is_some()
            );
            assert_eq!(wb.drawing_at(corner), None);
            assert_eq!(wb.drawing_at(middle), Some(triangle));
        });
        vcx.simulate_click(corner, Modifiers::default());
        wb.read_with(vcx, |wb, _| {
            assert!(wb.state.selected_drawing().is_none());
            assert_ne!(
                wb.state.active(),
                "A1".parse().unwrap(),
                "the cell under it"
            );
        });
        // Pressed in the middle it is dragged, as one step to undo.
        vcx.simulate_mouse_down(middle, MouseButton::Left, Modifiers::default());
        let to = middle + point(px(40.), px(25.));
        vcx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        vcx.run_until_parked();
        let after = wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.selected_drawing().map(|d| d.id), Some(triangle));
            at(wb, "T7", (0., 0.)).1
        });
        assert!((after.x - before.x - 40.).abs() < 0.1 && (after.y - before.y - 25.).abs() < 0.1);
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.undo()));
        let back = wb.read_with(vcx, |wb, _| at(wb, "T7", (0., 0.)).1);
        assert!((back.x - before.x).abs() < 0.1 && (back.y - before.y).abs() < 0.1);
        // A right press on one opens its menu and selects it.
        vcx.simulate_mouse_down(middle, MouseButton::Right, Modifiers::default());
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.selected_drawing().map(|d| d.id), Some(triangle));
        });
        // Those of a sheet left behind let their images go.
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                let other = s.book.sheet_by_name("Groups").unwrap();
                s.switch_sheet(other);
            });
        });
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            let sheet = wb.state.sheet();
            assert!(wb.drawings.shapes.shown.keys().all(|(on, _)| *on == sheet));
            assert_eq!(wb.drawings.shapes.shown.len(), wb.state.drawings().count());
        });
    }
}
