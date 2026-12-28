//! Checkbox cells in the window: the boxes painted over the cells, a
//! click on one, and the command that makes them. What ticks when is the
//! grid's (`state/checkboxes.rs`), where a box is the core's
//! (`zcel_core::checkbox`).

use gpui::{
    AnyElement, Bounds, Context, Div, Hsla, MenuItem, MouseDownEvent, PathBuilder, Pixels, Point,
    actions, canvas, div, point, prelude::*, px, size,
};
use zcel_core::checkbox::CheckBox;
use zcel_core::{CellRef, CellStyle};

use super::{Workbook, colors, styling};
use crate::state::metrics;

actions!(zcel, [InsertCheckbox]);

/// How strongly the box over an empty cell shows.
const EMPTY: f32 = 0.4;

/// The Insert menu's item.
pub(super) fn menu_item() -> MenuItem {
    MenuItem::action("Checkbox", InsertCheckbox)
}

/// A box as it is painted.
struct Look {
    place: CheckBox,
    /// `None` over an empty cell.
    ticked: Option<bool>,
    ink: Hsla,
    /// What the tick is drawn in: the colour behind the box.
    ground: Hsla,
}

impl Workbook {
    pub(super) fn on_checkbox_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InsertCheckbox, _, cx| {
            this.update(cx, crate::state::GridState::insert_checkboxes);
        }))
    }

    /// The size of a cell, or of the merged block it starts.
    pub(super) fn cell_room(&self, cell: CellRef) -> (f32, f32) {
        match self.state.merge_at(cell) {
            Some(merge) => (
                self.state.col_span(merge.start.col, merge.end.col + 1),
                self.state.row_span(merge.start.row, merge.end.row + 1),
            ),
            None => (
                self.state.col_width(cell.col),
                self.state.row_height(cell.row),
            ),
        }
    }

    /// The box of a cell that shows one.
    fn checkbox_look(&self, cell: CellRef) -> Option<Look> {
        let ticked = self.state.checkbox(cell)?;
        // The entry covers the box while it is typed.
        if self.state.editor().is_some() && cell == self.state.active()
            || self
                .state
                .conditional_look(cell)
                .is_some_and(|look| look.hide_value)
        {
            return None;
        }
        let style = self.state.style_at(cell);
        let (ink, ground) = checkbox_colors(&style);
        let point = metrics::PX_PER_POINT * self.state.zoom();
        Some(Look {
            place: CheckBox::new(
                self.cell_room(cell),
                &style,
                styling::font_px(&style),
                point,
            ),
            ticked,
            ink,
            ground,
        })
    }

    /// The boxes of the checkbox cells on screen.
    pub(super) fn checkbox_layer(&self, rows: &[u32], cols: &[u32]) -> Vec<AnyElement> {
        if !self.state.book.has_checkboxes(self.state.sheet()) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for &row in rows {
            for &col in cols {
                let cell = CellRef::new(row, col);
                if self.state.merge_at(cell).is_some_and(|m| m.start != cell) {
                    continue;
                }
                let Some(look) = self.checkbox_look(cell) else {
                    continue;
                };
                let (w, h) = self.cell_room(cell);
                out.push(
                    div()
                        .absolute()
                        .left(px(self.col_x(col)))
                        .top(px(self.row_y(row)))
                        .w(px(w))
                        .h(px(h))
                        .overflow_hidden()
                        .child(
                            canvas(
                                |_, _, _| {},
                                move |bounds, (), window, _| look.paint(bounds.origin, window),
                            )
                            .size_full(),
                        )
                        .into_any_element(),
                );
            }
        }
        out
    }

    /// A press on `cell`: on its box, the cell becomes the active one and
    /// is ticked or unticked. Says whether the press was that.
    pub(super) fn checkbox_mouse_down(
        &mut self,
        cell: CellRef,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let cell = self.state.merge_at(cell).map_or(cell, |m| m.start);
        let Some(look) = self.checkbox_look(cell) else {
            return false;
        };
        let corner = self.cell_in_window(cell);
        let at = event.position - corner;
        if !look.place.contains((f32::from(at.x), f32::from(at.y))) {
            return false;
        }
        self.update(cx, |s| {
            s.click(cell, false);
            s.click_checkbox(cell);
        });
        true
    }

    /// Where a cell's top left corner is in the window.
    pub(super) fn cell_in_window(&self, cell: CellRef) -> Point<Pixels> {
        let (dx, dy) = self.pane_shift();
        let (header_w, header_h) = self.header_size();
        point(
            px(self.col_x(cell.col) + dx + self.grid_left() + header_w),
            px(self.row_y(cell.row) + dy + self.grid_top() + header_h),
        )
    }
}

/// A box's colour, the cell's text's, and the one behind it.
fn checkbox_colors(style: &CellStyle) -> (Hsla, Hsla) {
    let fill = styling::ground_color(style);
    let ink = match (style.font_color, fill) {
        (Some(c), _) => styling::color(c).into(),
        (None, Some(fill)) => styling::automatic_text(fill).into(),
        (None, None) => colors::cell_text().into(),
    };
    let ground = fill.map_or_else(|| colors::cell_bg().into(), |c| styling::color(c).into());
    (ink, ground)
}

impl Look {
    fn paint(&self, origin: Point<Pixels>, window: &mut gpui::Window) {
        let b = &self.place;
        let bounds = Bounds::new(
            origin + point(px(b.x), px(b.y)),
            size(px(b.side), px(b.side)),
        );
        let ticked = self.ticked == Some(true);
        let ink = match self.ticked {
            None => self.ink.opacity(EMPTY),
            Some(_) => self.ink,
        };
        let inside = if ticked {
            ink
        } else {
            gpui::transparent_black()
        };
        window.paint_quad(gpui::quad(
            bounds,
            px(b.radius),
            inside,
            px(b.line.max(1.)),
            ink,
            gpui::BorderStyle::Solid,
        ));
        if !ticked {
            return;
        }
        let mut path = PathBuilder::stroke(px(b.line.max(1.)));
        for (i, (x, y)) in b.tick().into_iter().enumerate() {
            let at = origin + point(px(x), px(y));
            if i == 0 {
                path.move_to(at);
            } else {
                path.line_to(at);
            }
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, self.ground);
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::key_bindings;

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        for _ in 0..3 {
            vcx.run_until_parked();
            wb.update(vcx, |_, cx| cx.notify());
        }
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn at(cell: &str) -> CellRef {
        cell.parse().unwrap()
    }

    fn shown(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, cell: &str) -> String {
        wb.read_with(vcx, |wb, _| wb.state.display(at(cell)).unwrap_or_default())
    }

    #[gpui::test]
    fn space_a_click_and_delete_work_checkbox_cells(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update(vcx, |wb, _| {
            wb.state.select(at("B2"), false);
            wb.state.select(at("B3"), true);
        });
        vcx.dispatch_action(InsertCheckbox);
        assert_eq!(shown(&wb, vcx, "B2"), "FALSE");
        let boxes = |vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| wb.checkbox_layer(&[0, 1, 2], &[0, 1]).len())
        };
        assert_eq!(boxes(vcx), 2);
        vcx.simulate_input(" ");
        assert_eq!(shown(&wb, vcx, "B2"), "TRUE");
        assert_eq!(shown(&wb, vcx, "B3"), "TRUE");
        // The cell itself shows no text, only the box.
        wb.read_with(vcx, |wb, _| {
            let value = wb.shown_value(at("B2")).unwrap().into_owned();
            assert_eq!(value, zcel_core::CellValue::Text(String::new()));
        });

        // A click on a box ticks it; beside it, the cell is only selected.
        let place = |vcx: &mut VisualTestContext, cell: &str, on_box: bool| {
            wb.read_with(vcx, |wb, _| {
                let b = wb.checkbox_look(at(cell)).unwrap().place;
                let inside = if on_box {
                    point(px(b.x + b.side / 2.), px(b.y + b.side / 2.))
                } else {
                    point(px(b.x / 2.), px(b.y + b.side / 2.))
                };
                wb.cell_in_window(at(cell)) + inside
            })
        };
        let spot = place(vcx, "B3", true);
        vcx.simulate_click(spot, Modifiers::none());
        assert_eq!(shown(&wb, vcx, "B3"), "FALSE");
        assert_eq!(shown(&wb, vcx, "B2"), "TRUE");
        assert_eq!(wb.read_with(vcx, |wb, _| wb.state.active()), at("B3"));
        let spot = place(vcx, "B2", false);
        vcx.simulate_mouse_down(spot, MouseButton::Left, Modifiers::none());
        vcx.simulate_mouse_up(spot, MouseButton::Left, Modifiers::none());
        assert_eq!(shown(&wb, vcx, "B2"), "TRUE");
        assert_eq!(wb.read_with(vcx, |wb, _| wb.state.active()), at("B2"));

        vcx.simulate_keystrokes("delete");
        assert_eq!(shown(&wb, vcx, "B2"), "FALSE");
        vcx.simulate_keystrokes("delete");
        assert_eq!(shown(&wb, vcx, "B2"), "");
        wb.read_with(vcx, |wb, _| assert_eq!(wb.state.checkbox(at("B2")), None));
        // Space is typed again.
        vcx.simulate_input(" ");
        wb.read_with(vcx, |wb, _| assert!(wb.state.editor().is_some()));
    }
}
