//! Right-to-left sheets in the window: the command, and what of the
//! mirroring is the window's own. Where the columns lie is
//! `state/direction.rs`.

use gpui::{Context, Div, InteractiveElement, actions};
use zcel_core::{CellRef, CellStyle, CellValue, HAlign, ReadingOrder};

use super::{SCROLL_BAR, Workbook};
use crate::state::GridState;
use crate::state::direction::reads_right_to_left;

actions!(zcel, [ToggleRightToLeft]);

impl Workbook {
    /// Handles Page Layout > Sheet Right-to-Left.
    pub(super) fn on_direction_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ToggleRightToLeft, _, cx| {
            this.update(cx, GridState::toggle_right_to_left);
        }))
    }

    /// How far the grid is moved across its place on a right-to-left
    /// sheet, so that its cell area still starts the row headers' width
    /// from its origin, as everything placed in it counts: there the
    /// vertical scroll bar is before the cells and the headers after
    /// them.
    pub(super) fn direction_shift(&self) -> f32 {
        if self.state.right_to_left() {
            SCROLL_BAR - self.state.header_width()
        } else {
            0.
        }
    }

    /// Where the dropdown button of the cell in `col` goes in a row
    /// `row_h` tall, from the left of the grid: `sheet_look::dropdown_place`
    /// at the edge the next column lies at, which is the cell's left one
    /// on a right-to-left sheet (measured in Excel: a filter's button is
    /// inside the cell against that edge, a list's just past it).
    pub(super) fn dropdown_at(&self, col: u32, row_h: f32, outside: bool) -> (f32, f32, f32) {
        let s = &self.state;
        let far = s.col_offset(col) + s.col_width(col);
        let (left, top, side) = super::sheet_look::dropdown_place(far, row_h, s.zoom(), outside);
        (s.header_width() + s.view_x(left, side), top, side)
    }

    /// `style` as the cell's text is placed with it: with the General
    /// alignment, text that reads from right to left stands at the right,
    /// as in Excel, and so does any text whose reading order is set to
    /// right-to-left.
    pub(super) fn sided(&self, cell: CellRef, mut style: CellStyle) -> CellStyle {
        if style.h_align != HAlign::General || style.reading_order == ReadingOrder::LeftToRight {
            return style;
        }
        if let Some(CellValue::Text(text)) = self.shown_value(cell).as_deref()
            && (style.reading_order == ReadingOrder::RightToLeft || reads_right_to_left(text))
        {
            style.h_align = HAlign::Right;
        }
        style
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext, point, px};
    use zcel_core::{Book, PaneId};

    /// The middle of `cell` in the window, in the pane entered.
    fn middle(wb: &Workbook, cell: CellRef, across: f32, down: f32) -> gpui::Point<gpui::Pixels> {
        let (header_w, header_h) = wb.header_size();
        let x = wb.grid_left() + across + header_w + wb.col_x(cell.col);
        let y = wb.grid_top() + down + header_h + wb.row_y(cell.row);
        point(
            px(x + wb.state.col_width(cell.col) / 2.),
            px(y + wb.state.row_height(cell.row) / 2.),
        )
    }

    #[gpui::test]
    fn a_click_on_a_right_to_left_sheet_lands_on_the_cell_under_it(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(crate::workbook::key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        let before = wb.read_with(vcx, |wb, _| middle(wb, CellRef::new(2, 1), 0., 0.));
        vcx.dispatch_action(ToggleRightToLeft);
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.state.right_to_left()));
        // The first columns are at the right of the window now.
        let (a, b) = wb.read_with(vcx, |wb, _| {
            (
                middle(wb, CellRef::new(2, 0), 0., 0.),
                middle(wb, CellRef::new(2, 1), 0., 0.),
            )
        });
        assert!(a.x > b.x && b.x > before.x, "{a:?} {b:?} {before:?}");
        for target in [CellRef::new(2, 0), CellRef::new(4, 3), CellRef::new(7, 1)] {
            let at = wb.read_with(vcx, |wb, _| middle(wb, target, 0., 0.));
            vcx.simulate_click(at, Modifiers::none());
            vcx.run_until_parked();
            assert_eq!(wb.read_with(vcx, |wb, _| wb.state.active()), target);
        }
        // The arrows go the way they point, and Tab on along the columns,
        // as Excel 365 moved from D5.
        let at = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            wb.read_with(vcx, |wb, _| wb.state.active())
        };
        let d5 = wb.read_with(vcx, |wb, _| middle(wb, CellRef::new(4, 3), 0., 0.));
        vcx.simulate_click(d5, Modifiers::none());
        vcx.simulate_keystrokes("right");
        assert_eq!(at(vcx), CellRef::new(4, 2));
        vcx.simulate_keystrokes("left left");
        assert_eq!(at(vcx), CellRef::new(4, 4));
        vcx.simulate_keystrokes("tab");
        assert_eq!(at(vcx), CellRef::new(4, 5));
        vcx.simulate_keystrokes("home");
        assert_eq!(at(vcx), CellRef::new(4, 0));
        vcx.simulate_keystrokes("shift-left");
        wb.read_with(vcx, |wb, _| {
            let s = wb.state.selection();
            assert_eq!((s.start.col, s.end.col), (0, 1));
        });
        // A press where B3 was before lands on a column far along.
        vcx.simulate_click(before, Modifiers::none());
        vcx.run_until_parked();
        let there = wb.read_with(vcx, |wb, _| wb.state.active());
        assert!(there.row == 2 && there.col > 3, "{there:?}");
        // A row's header is past the cells: a press on it takes the row.
        let header = wb.read_with(vcx, |wb, _| {
            let (header_w, header_h) = wb.header_size();
            let x = wb.grid_left() + header_w + wb.state.full_width() + header_w / 2.;
            let y = wb.grid_top() + header_h + wb.row_y(5) + wb.state.row_height(5) / 2.;
            point(px(x), px(y))
        });
        vcx.simulate_click(header, Modifiers::none());
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            let s = wb.state.selection();
            assert_eq!((s.start.row, s.end.row), (5, 5));
            assert!(s.end.col > 1000, "{s:?}");
        });
    }

    #[gpui::test]
    fn a_click_in_a_pane_of_a_split_right_to_left_sheet_lands_on_its_cell(cx: &mut TestAppContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.toggle_right_to_left();
                s.select(CellRef::new(5, 3), false);
                s.split_view();
            });
        });
        vcx.run_until_parked();
        // The panes with the first columns are the ones at the right.
        wb.read_with(vcx, |wb, _| {
            assert!(wb.state.pane_left(PaneId::TopLeft) > wb.state.pane_left(PaneId::TopRight));
            assert_eq!(wb.state.pane_left(PaneId::TopRight), 0.);
        });
        for (pane, target) in [
            (PaneId::BottomRight, CellRef::new(8, 5)),
            (PaneId::BottomLeft, CellRef::new(8, 1)),
            (PaneId::TopRight, CellRef::new(2, 4)),
        ] {
            let at = wb.update(vcx, |wb, _| {
                let active = wb.state.active_pane();
                wb.state.enter_pane(pane);
                let across = wb.state.pane_left(pane);
                let down = wb.state.pane_bounds(pane).top;
                let at = middle(wb, target, across, down);
                wb.state.enter_pane(active);
                at
            });
            vcx.simulate_click(at, Modifiers::none());
            vcx.run_until_parked();
            assert_eq!(
                wb.read_with(vcx, |wb, _| wb.state.active()),
                target,
                "{pane:?}"
            );
        }
    }

    #[gpui::test]
    fn text_that_reads_from_the_right_stands_at_the_right(cx: &mut TestAppContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                for (row, text) in ["text", "\u{5e9}\u{5dc}\u{5d5}\u{5dd}", "12"]
                    .iter()
                    .enumerate()
                {
                    s.select(CellRef::new(row as u32, 0), false);
                    s.type_text(text);
                    s.commit();
                }
            });
        });
        wb.read_with(vcx, |wb, _| {
            let side = |row| {
                let cell = CellRef::new(row, 0);
                wb.sided(cell, wb.state.style_at(cell)).h_align
            };
            assert_eq!(side(0), HAlign::General);
            assert_eq!(side(1), HAlign::Right);
            assert_eq!(side(2), HAlign::General);
        });
    }
}
