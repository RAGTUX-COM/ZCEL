//! The picture behind a sheet's cells (Page Layout > Background). As in
//! Excel it starts at the corner of the first cell, is repeated to every
//! side, a dot of it for a dot of the screen at any zoom, goes along when
//! the sheet scrolls and shows wherever a cell has no fill. It is not
//! printed.

use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, Context, Div, PathPromptOptions, Pixels, Point, Window, actions, canvas,
    div, point, prelude::*, px, size,
};
use zcel_core::CellRef;

use super::Workbook;
use super::document::Notice;

actions!(
    zcel,
    [
        /// Picks a picture for behind the cells, or takes away the one
        /// there is.
        SheetBackground
    ]
);

/// The first multiple of `step` from `origin` on that is not past `from`.
fn first_tile(origin: f32, step: f32, from: f32) -> f32 {
    origin + ((from - origin) / step).floor() * step
}

/// Where the tiles of `tile`'s size that cover `area` start when one
/// starts at `origin`.
fn tiles(
    origin: Point<Pixels>,
    tile: (f32, f32),
    area: Bounds<Pixels>,
) -> impl Iterator<Item = Point<Pixels>> {
    let along = |origin: f32, step: f32, from: f32, to: f32| {
        let first = first_tile(origin, step, from);
        let count = ((to - first) / step).ceil().max(0.) as usize;
        (0..count).map(move |n| first + n as f32 * step)
    };
    let (left, top) = (f32::from(area.left()), f32::from(area.top()));
    let (right, bottom) = (f32::from(area.right()), f32::from(area.bottom()));
    let (x, y) = (f32::from(origin.x), f32::from(origin.y));
    along(y, tile.1, top, bottom)
        .flat_map(move |y| along(x, tile.0, left, right).map(move |x| point(px(x), px(y))))
}

/// Lines next to each other on the screen as (start, length): a page's
/// margins in Page Layout view part them.
fn stretches(lines: impl Iterator<Item = (f32, f32)>) -> Vec<(f32, f32)> {
    let mut lines: Vec<_> = lines.collect();
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f32, f32)> = Vec::new();
    for (at, len) in lines {
        match out.last_mut() {
            Some((start, whole)) if (*start + *whole - at).abs() < 0.5 => {
                *whole = at + len - *start
            }
            _ => out.push((at, len)),
        }
    }
    out
}

impl Workbook {
    pub(super) fn on_background_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &SheetBackground, window, cx| {
            let sheet = this.state.sheet();
            if this.state.book.background(sheet).is_some() {
                this.update(cx, |s| s.set_background(None));
            } else {
                this.choose_background(window, cx);
            }
        }))
    }

    fn choose_background(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Insert".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |wb, cx| match super::drawings::read_picture(&path) {
                Ok(picture) => wb.update(cx, |s| s.set_background(Some(Arc::new(picture)))),
                Err(e) => {
                    wb.notice = Some(Notice::error(format!("Couldn't use the picture: {e}")));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The background of the cells on screen, for under all else of the
    /// grid; `header` is what the headers take.
    pub(super) fn background_layer(
        &mut self,
        rows: &[u32],
        cols: &[u32],
        header: (f32, f32),
    ) -> Option<AnyElement> {
        let sheet = self.state.sheet();
        let picture = self.state.book.background(sheet)?.clone();
        let across = stretches(
            cols.iter()
                .map(|&c| (self.col_x(c), self.state.col_width(c))),
        );
        let down = stretches(
            rows.iter()
                .map(|&r| (self.row_y(r), self.state.row_height(r))),
        );
        let areas: Vec<_> = across
            .iter()
            .flat_map(|&(x, w)| down.iter().map(move |&(y, h)| (x, y, w, h)))
            .collect();
        let image = self.drawings.image(&picture)?;
        self.tiled(&picture, image, areas, (0., 0.)).map(|tiled| {
            div()
                .absolute()
                .left(px(header.0))
                .top(px(header.1))
                .size_full()
                .child(tiled)
                .into_any_element()
        })
    }

    /// What of the background is behind `cell`, a merged block, for the
    /// block to be drawn on.
    pub(super) fn background_of(&self, cell: CellRef) -> Option<AnyElement> {
        let sheet = self.state.sheet();
        let picture = self.state.book.background(sheet)?.clone();
        let (w, h) = self.cell_room(cell);
        let (x, y) = (self.col_x(cell.col), self.row_y(cell.row));
        let image = self.drawings.seen_image(&picture)?;
        let tiled = self.tiled(&picture, image, vec![(0., 0., w, h)], (-x, -y))?;
        Some(div().absolute().size_full().child(tiled).into_any_element())
    }

    /// `picture` repeated over `areas` of an element whose corner is
    /// `-from` of the cell area.
    fn tiled(
        &self,
        picture: &zcel_core::Picture,
        image: super::picture_images::ShownPicture,
        areas: Vec<(f32, f32, f32, f32)>,
        from: (f32, f32),
    ) -> Option<impl IntoElement + use<>> {
        let (w, h) = picture.pixel_size().filter(|(w, h)| *w > 0 && *h > 0)?;
        let (sx, sy) = self.state.scrolled();
        let start = (from.0 - sx, from.1 - sy);
        let paint =
            move |bounds: Bounds<Pixels>, data: Option<_>, window: &mut Window, _: &mut _| {
                let Some(data) = data else { return };
                let scale = window.scale_factor();
                let tile = (w as f32 / scale, h as f32 / scale);
                let origin = bounds.origin + point(px(start.0), px(start.1));
                for &(x, y, w, h) in &areas {
                    let area = Bounds::new(bounds.origin + point(px(x), px(y)), size(px(w), px(h)));
                    let seen = area.intersect(&window.content_mask().bounds);
                    if seen.is_empty() {
                        continue;
                    }
                    let mask = gpui::ContentMask { bounds: seen };
                    window.with_content_mask(Some(mask), |window| {
                        for at in tiles(origin, tile, seen) {
                            let at = Bounds::new(at, size(px(tile.0), px(tile.1)));
                            let corners = gpui::Corners::default();
                            let data = Arc::clone(&data);
                            let _ = window.paint_image(at, at, corners, data, 0, false);
                        }
                    });
                }
            };
        let read = move |_: Bounds<Pixels>, window: &mut Window, cx: &mut gpui::App| {
            image.use_render_image(window, cx)
        };
        Some(canvas(read, paint).size_full())
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use zcel_core::{Book, Picture};

    use super::*;

    #[test]
    fn tiles_cover_an_area_from_the_corner_of_the_sheet() {
        let area = Bounds::new(point(px(50.), px(10.)), size(px(40.), px(20.)));
        let at: Vec<_> = tiles(point(px(-10.), px(0.)), (32., 24.), area)
            .map(|p| (f32::from(p.x), f32::from(p.y)))
            .collect();
        assert_eq!(
            at,
            [
                (22., 0.),
                (54., 0.),
                (86., 0.),
                (22., 24.),
                (54., 24.),
                (86., 24.)
            ]
        );
        assert_eq!(
            stretches([(20., 10.), (0., 20.), (50., 5.)].into_iter()),
            [(0., 30.), (50., 5.)]
        );
    }

    #[gpui::test]
    fn a_background_is_set_shown_and_deleted(cx: &mut TestAppContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        let image = zcel_io::raster::Raster {
            width: 60,
            height: 40,
            rect: [0.; 4],
            rgba: [200, 230, 30, 255].repeat(60 * 40),
        };
        let image = Arc::new(Picture::from_bytes(image.png().unwrap(), None).unwrap());
        wb.update_in(vcx, |wb, window, cx| {
            let focus = wb.focus.clone();
            window.focus(&focus, cx);
            assert!(wb.background_layer(&[0], &[0], (0., 0.)).is_none());
            wb.update(cx, |s| s.set_background(Some(image.clone())));
            assert!(wb.background_layer(&[0], &[0], (0., 0.)).is_some());
        });
        vcx.run_until_parked();
        vcx.dispatch_action(SheetBackground);
        wb.update(vcx, |wb, _| {
            let sheet = wb.state.sheet();
            assert_eq!(wb.state.book.background(sheet), None);
            wb.state.undo();
            assert_eq!(wb.state.book.background(sheet), Some(&image));
            wb.state.undo();
            assert_eq!(wb.state.book.background(sheet), None);
        });
    }
}
