//! SVG pictures in the window: each is drawn into an image on a background
//! task (`zcel_io::raster::draw_svg`), one after another, and painted from
//! that. GPUI would draw one while it makes the frame, and a file that means
//! harm would hang the window or end zcel.

use std::sync::Arc;

use gpui::{AnyElement, App, Context, RenderImage, Window, canvas, div, prelude::*};
use zcel_core::Picture;
use zcel_io::raster::{self, Fineness};

use super::Workbook;

struct Svg {
    picture: Arc<Picture>,
    drawn: Option<(Arc<RenderImage>, Fineness)>,
    /// The zoom of the sheet when that was asked for.
    zoom: f32,
    /// It is damaged, or takes too much to draw.
    refused: bool,
    /// The size in the window's pixels it is to be drawn for.
    wanted: Option<(f32, f32)>,
}

/// The SVG pictures shown.
#[derive(Default)]
pub(super) struct SvgUi {
    svgs: Vec<Svg>,
    drawing: bool,
}

impl SvgUi {
    /// Lets go of the images of pictures no sheet holds any more.
    fn tidy(&mut self, window: &mut Window, cx: &mut App) {
        self.svgs.retain_mut(|svg| {
            let keep = Arc::strong_count(&svg.picture) > 1;
            if !keep && let Some((image, _)) = svg.drawn.take() {
                cx.drop_image(image, Some(window));
            }
            keep
        });
    }
}

impl Workbook {
    /// The element that paints an SVG `size` pixels large, empty until it is
    /// drawn. `None` for one that cannot be shown.
    pub(super) fn svg_element(
        &mut self,
        picture: &Arc<Picture>,
        size: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ui = &mut self.drawings.svgs;
        let at = ui
            .svgs
            .iter()
            .position(|s| Arc::ptr_eq(&s.picture, picture));
        let at = at.unwrap_or_else(|| {
            ui.tidy(window, cx);
            ui.svgs.push(Svg {
                picture: picture.clone(),
                drawn: None,
                zoom: 0.,
                refused: false,
                wanted: None,
            });
            ui.svgs.len() - 1
        });
        let svg = &mut ui.svgs[at];
        if svg.refused {
            return None;
        }
        let dots = window.scale_factor();
        let zoom = self.state.zoom();
        let shown = (size.0 * dots, size.1 * dots);
        // Far too many pixels make thin lines ragged, as too few do.
        let serves = |f: &Fineness| f.serves(shown) && (zoom * 4. > svg.zoom || f.scale <= 2.);
        if !svg.drawn.as_ref().is_some_and(|(_, f)| serves(f)) {
            // Shown twice, it is drawn for the larger.
            let (w, h) = svg.wanted.unwrap_or_default();
            svg.wanted = Some((w.max(shown.0), h.max(shown.1)));
        }
        let image = svg.drawn.as_ref().map(|(image, _)| image.clone());
        let is_wanted = svg.wanted.is_some();
        if is_wanted && !std::mem::replace(&mut ui.drawing, true) {
            Self::draw_svgs(window, cx);
        }
        let Some(image) = image else {
            return Some(div().size_full().into_any_element());
        };
        let paint = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let corners = gpui::Corners::default();
                let _ = window.paint_image(bounds, bounds, corners, image, 0, false);
            },
        );
        Some(paint.size_full().into_any_element())
    }

    /// Draws the SVGs wanted, and those that come to be while it does.
    fn draw_svgs(window: &Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let next = this.update_in(cx, |wb, window, cx| {
                    let ui = &mut wb.drawings.svgs;
                    ui.tidy(window, cx);
                    let zoom = wb.state.zoom();
                    let mut svgs = ui.svgs.iter_mut();
                    let next = svgs.find_map(|s| {
                        let shown = s.wanted.take()?;
                        s.zoom = zoom;
                        Some((shown, s.picture.clone()))
                    });
                    ui.drawing = next.is_some();
                    next
                });
                let Ok(Some((shown, picture))) = next else {
                    return;
                };
                let draw = cx.background_executor().spawn({
                    let picture = picture.clone();
                    async move {
                        let drawn = raster::draw_svg(&picture.bytes, shown)?;
                        let image = RenderImage::new(vec![drawn.raster.into_frame()]);
                        Some((Arc::new(image), drawn.fineness))
                    }
                });
                let drawn = draw.await;
                let done = this.update_in(cx, |wb, window, cx| {
                    let svgs = &mut wb.drawings.svgs.svgs;
                    let Some(svg) = svgs.iter_mut().find(|s| Arc::ptr_eq(&s.picture, &picture))
                    else {
                        return;
                    };
                    match (drawn, &mut svg.drawn) {
                        (None, None) => svg.refused = true,
                        // What was drawn before is as good as it gets.
                        (None, Some((_, fineness))) => fineness.is_finest = true,
                        (Some(new), old) => {
                            if let Some((image, _)) = old.replace(new) {
                                cx.drop_image(image, Some(window));
                            }
                        }
                    }
                    cx.notify();
                });
                if done.is_err() {
                    return;
                }
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext, px};
    use zcel_core::Book;

    use super::*;

    fn window<'a>(
        svg: &str,
        cx: &'a mut TestAppContext,
    ) -> (Entity<Workbook>, &'a mut VisualTestContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.simulate_resize(gpui::size(px(1280.), px(900.)));
        let picture = Picture::from_bytes(svg.as_bytes().to_vec(), Some("svg")).unwrap();
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.insert_picture(picture, None);
            });
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    const GOOD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"><circle cx="48" cy="48" r="40" fill="green"/></svg>"#;

    #[gpui::test]
    fn an_svg_is_drawn_off_the_windows_thread_and_again_when_zoomed(cx: &mut TestAppContext) {
        let (wb, vcx) = window(GOOD, cx);
        let scale = |wb: &Workbook| {
            let svgs = &wb.drawings.svgs;
            assert!(!svgs.drawing && !svgs.svgs[0].refused);
            svgs.svgs[0].drawn.as_ref().unwrap().1.scale
        };
        let first = wb.read_with(vcx, |wb, _| scale(wb));
        assert!(first >= 2.);
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.set_zoom(4.)));
        vcx.run_until_parked();
        let (now, needed) = wb.read_with(vcx, |wb, _| {
            let drawing = wb.state.drawings().next().unwrap();
            (scale(wb), wb.state.drawing_rect(&drawing.anchor).w / 96.)
        });
        assert!(now > first && now >= needed, "{first} {now} {needed}");
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.set_zoom(1.)));
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| scale(wb)), first);
        // Another is drawn beside it.
        let picture = Picture::from_bytes(GOOD.as_bytes().to_vec(), Some("svg")).unwrap();
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.insert_picture(picture, None);
            });
        });
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            let svgs = &wb.drawings.svgs.svgs;
            assert!(svgs.len() == 2 && svgs.iter().all(|s| s.drawn.is_some()));
        });
    }

    #[gpui::test]
    fn one_that_cannot_be_drawn_is_refused_once(cx: &mut TestAppContext) {
        let far = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="80"><path d="M-719651000 -310980000L943651999 419326000L-587581000 -948069000" fill="red"/></svg>"#;
        for svg in [far, "<svg", ""] {
            let (wb, vcx) = window(svg, cx);
            wb.update_in(vcx, |wb, window, cx| {
                let drawing = wb.state.drawings().next().unwrap().clone();
                let picture = drawing.kind.image().unwrap().clone();
                assert!(wb.drawings.svgs.svgs[0].refused, "{svg}");
                assert!(wb.svg_element(&picture, (50., 50.), window, cx).is_none());
                assert!(!wb.drawings.svgs.drawing);
                // GPUI is not given it either.
                assert!(wb.drawings.image(&picture).is_none());
            });
        }
    }
}
