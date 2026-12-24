//! Pictures in cells: how the sheet shows them, and the commands that put
//! a picture in a cell and take it out again.

use gpui::{AnyElement, Context, Div, MenuItem, actions, canvas, div, prelude::*, px};
use zcel_core::{CellRef, picture_place};

use super::Workbook;

actions!(
    zcel,
    [
        /// Picks a picture file for the active cell.
        InsertPictureInCell,
        /// The selected pictures go in the cells under them.
        PlaceInCell,
        /// The pictures in the selected cells go over the sheet.
        PlaceOverCells
    ]
);

/// The menu of Insert > Pictures.
pub fn insert_menu() -> Vec<MenuItem> {
    let from = |name: &str, item| {
        MenuItem::submenu(gpui::Menu {
            disabled: false,
            name: name.to_owned().into(),
            items: vec![item],
        })
    };
    vec![
        from(
            "Place in Cell",
            MenuItem::action("This Device\u{2026}", InsertPictureInCell),
        ),
        from(
            "Place over Cells",
            MenuItem::action("This Device\u{2026}", super::drawings::InsertPicture),
        ),
    ]
}

/// The cell menu's entries when a selected cell holds a picture.
pub(super) fn context_items(state: &crate::state::GridState) -> Vec<MenuItem> {
    if !state.holds_pictures() {
        return Vec::new();
    }
    vec![
        MenuItem::separator(),
        MenuItem::action("Place Picture over Cells", PlaceOverCells),
    ]
}

impl Workbook {
    pub(super) fn on_cell_picture_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InsertPictureInCell, window, cx| {
            this.choose_pictures(true, window, cx);
        }))
        .on_action(cx.listener(|this, _: &PlaceInCell, _, cx| {
            this.finish_crop(cx);
            this.update(cx, |s| {
                s.place_in_cells();
            });
        }))
        .on_action(cx.listener(|this, _: &PlaceOverCells, _, cx| {
            this.update(cx, |s| {
                s.place_over_cells();
            });
        }))
    }

    /// The pictures of the cells on screen, each as large as its cell lets
    /// it be.
    pub(super) fn cell_picture_layer(&mut self, rows: &[u32], cols: &[u32]) -> Vec<AnyElement> {
        let mut out = Vec::new();
        if self.state.show_formulas() {
            return out;
        }
        for &row in rows {
            for &col in cols {
                let here = CellRef::new(row, col);
                // A merged block shows its first cell's from the first of
                // its cells on screen.
                let cell = match self.state.merge_at(here) {
                    Some(m) => {
                        let first_row = rows.iter().find(|r| (m.start.row..=m.end.row).contains(r));
                        let first_col = cols.iter().find(|c| (m.start.col..=m.end.col).contains(c));
                        if (first_row, first_col) != (Some(&row), Some(&col)) {
                            continue;
                        }
                        m.start
                    }
                    None => here,
                };
                let Some(image) = self.shown_in_cell(cell) else {
                    continue;
                };
                let Some((w, h)) = image.pixel_size() else {
                    continue;
                };
                let Some(drawn) = self.drawings.image(&image) else {
                    continue;
                };
                let room = self.cell_room(cell);
                let style = self.state.style_at(cell);
                let [x, y, w, h] = picture_place((w as f32, h as f32), room, &style);
                let picture = canvas(
                    move |_, window, cx| drawn.use_render_image(window, cx),
                    |bounds, data, window, _| {
                        if let Some(data) = data {
                            let corners = gpui::Corners::default();
                            let _ = window.paint_image(bounds, bounds, corners, data, 0, false);
                        }
                    },
                )
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .h(px(h));
                out.push(
                    div()
                        .absolute()
                        .left(px(self.col_x(cell.col)))
                        .top(px(self.row_y(cell.row)))
                        .w(px(room.0))
                        .h(px(room.1))
                        .overflow_hidden()
                        .child(picture)
                        .into_any_element(),
                );
            }
        }
        out
    }

    /// The image a cell shows now: none while it is typed in, or when a
    /// conditional format hides its value.
    fn shown_in_cell(&self, cell: CellRef) -> Option<std::sync::Arc<zcel_core::Picture>> {
        let state = &self.state;
        let picture = state.book.cell_picture(state.sheet(), cell)?;
        let typed_in = state.editor().is_some() && cell == state.active();
        let hidden = state
            .conditional_look(cell)
            .is_some_and(|look| look.hide_value);
        (!typed_in && !hidden).then(|| picture.image.clone())
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::{Book, Picture};
    use zcel_io::raster;

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn window(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        let image = raster::Raster {
            width: 60,
            height: 40,
            rect: [0.; 4],
            rgba: [200, 30, 30, 255].repeat(60 * 40),
        };
        let image = Picture::from_bytes(image.png().unwrap(), None).unwrap();
        wb.update_in(vcx, |wb, window, cx| {
            let focus = wb.focus.clone();
            window.focus(&focus, cx);
            wb.update(cx, |s| {
                s.select(at("B2"), false);
                s.insert_picture(image, Some("A red box".into()));
            });
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    #[gpui::test]
    fn a_picture_goes_in_a_cell_and_out_again(cx: &mut TestAppContext) {
        let (wb, vcx) = window(cx);
        vcx.dispatch_action(PlaceInCell);
        vcx.run_until_parked();
        let cells = |wb: &mut Workbook| wb.cell_picture_layer(&[0, 1, 2], &[0, 1, 2]).len();
        wb.update(vcx, |wb, _| {
            assert_eq!(wb.state.drawings().count(), 0);
            assert_eq!(wb.state.active(), at("B2"));
            assert_eq!(wb.state.display(at("B2")).unwrap_or_default(), "");
            assert_eq!(cells(wb), 1);
            // The entry covers the picture while it is typed.
            wb.state.begin_edit();
            assert_eq!(cells(wb), 0);
            wb.state.cancel();
            assert_eq!(cells(wb), 1);
            assert_eq!(context_items(&wb.state).len(), 2);
        });
        vcx.dispatch_action(PlaceOverCells);
        vcx.run_until_parked();
        wb.update(vcx, |wb, _| {
            assert_eq!(cells(wb), 0);
            assert!(context_items(&wb.state).is_empty());
            let over = wb.state.drawings().next().unwrap();
            assert_eq!(over.description.as_deref(), Some("A red box"));
        });
    }
}
