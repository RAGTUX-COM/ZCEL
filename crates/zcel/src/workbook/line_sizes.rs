//! Sizing rows and columns at their headings: the tip that says the size
//! while an edge is dragged. What is sized is in `state/sizes.rs`.

use gpui::accesskit::Role;
use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use zcel_core::Axis;

use super::a11y_shell::Access;
use super::tokens::{self, TokenStyle};
use super::{Drag, Line, SizeBefore, Workbook, chrome, colors};

/// The tip's height, border included.
const TIP_H: f32 = 24.;
/// How far it stays from the headings and the pointer.
const GAP: f32 = 4.;
/// What it is wider than its text: the space at both ends and the border.
const TIP_PADDING: f32 = 18.;

impl Workbook {
    /// Escape while an edge is dragged: the line has the size it had.
    /// Whether one was dragged.
    pub(super) fn cancel_resize(&mut self, cx: &mut Context<Self>) -> bool {
        let Drag::Resize { line, before, .. } = self.drag else {
            return false;
        };
        self.drag = Drag::None;
        match (line, before) {
            (Line::Column(col), SizeBefore::Col(before)) => self.state.put_back_col(col, before),
            (Line::Row(row), SizeBefore::Row(before)) => self.state.put_back_row(row, before),
            _ => {}
        }
        cx.notify();
        true
    }

    /// While the edge of a column or row is dragged, the size it has now:
    /// above the column headings, or beside the row heading, by the
    /// pointer.
    pub(super) fn resize_tip(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Drag::Resize { line, .. } = self.drag else {
            return None;
        };
        let pointer = window.mouse_position();
        let (text, left, top) = match line {
            Line::Column(col) => (
                self.state.size_tip(Axis::Cols, col),
                f32::from(pointer.x),
                self.grid_top() - TIP_H - GAP,
            ),
            Line::Row(row) => (
                self.state.size_tip(Axis::Rows, row),
                f32::from(pointer.x) + 4. * GAP,
                f32::from(pointer.y) - TIP_H - GAP,
            ),
        };
        // All of it stays in the window.
        let width = chrome::text_width(window, cx, &text, tokens::TYPE_BODY).ceil() + TIP_PADDING;
        let most = f32::from(window.viewport_size().width) - width - GAP;
        let (left, top) = (left.min(most).max(0.), top.max(0.));
        let tip = Access::new(Role::Tooltip, text.clone())
            .apply(div().id("line-size"))
            .debug_selector(|| "line-size".to_owned())
            .absolute()
            .left(px(left))
            .top(px(top))
            .h(px(TIP_H))
            .flex()
            .items_center()
            .px_2()
            .bg(colors::bg1())
            .border_1()
            .border_color(colors::stroke1())
            .radius_medium()
            .elevation(tokens::SHADOW8)
            .font_family(tokens::interface_font(cx))
            .type_body()
            .text_color(colors::fg1())
            .whitespace_nowrap()
            .child(text);
        Some(tip.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext};
    use gpui::{point, px};
    use zcel_core::Axis;

    use crate::workbook::Workbook;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = zcel_core::Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in [("B1", "a text of some length"), ("C2", "short")] {
            book.set_input(sheet, cell.parse().unwrap(), input).unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.simulate_resize(gpui::size(px(1200.), px(800.)));
        vcx.run_until_parked();
        (wb, vcx)
    }

    /// The edge after a line, in the middle of its heading.
    fn edge(
        wb: &Entity<Workbook>,
        vcx: &mut VisualTestContext,
        axis: Axis,
        line: u32,
    ) -> Point<Pixels> {
        wb.read_with(vcx, |wb, _| {
            let (header_w, header_h) = wb.header_size();
            match axis {
                Axis::Cols => point(
                    px(wb.grid_left() + header_w + wb.col_x(line + 1) - 1.),
                    px(wb.grid_top() + header_h / 2.),
                ),
                Axis::Rows => point(
                    px(wb.grid_left() + header_w / 2.),
                    px(wb.grid_top() + header_h + wb.row_y(line + 1) - 1.),
                ),
            }
        })
    }

    fn press(vcx: &mut VisualTestContext, at: Point<Pixels>) {
        vcx.simulate_mouse_move(at, None, Modifiers::none());
        vcx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        vcx.run_until_parked();
    }

    fn drag_to(vcx: &mut VisualTestContext, at: Point<Pixels>) {
        vcx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
        vcx.run_until_parked();
    }

    fn let_go(vcx: &mut VisualTestContext, at: Point<Pixels>) {
        vcx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        vcx.run_until_parked();
    }

    fn widths(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Vec<f32> {
        wb.read_with(vcx, |wb, _| (0..6).map(|c| wb.state.col_width(c)).collect())
    }

    fn heights(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Vec<f32> {
        wb.read_with(vcx, |wb, _| {
            (0..6).map(|r| wb.state.row_height(r)).collect()
        })
    }

    #[gpui::test]
    fn a_drag_sizes_every_column_selected_in_one_step(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let was = widths(&wb, vcx);
        // B:C and E, and F beside them is not selected.
        wb.update(vcx, |wb, _| {
            wb.state.select_columns(1, false);
            wb.state.select_columns(2, true);
            wb.state.add_columns(4);
        });
        let from = edge(&wb, vcx, Axis::Cols, 2);
        press(vcx, from);
        let to = point(from.x + px(30.), from.y);
        drag_to(vcx, to);
        let tip = wb.read_with(vcx, |wb, _| wb.state.size_tip(Axis::Cols, 2));
        assert!(tip.starts_with("Width: ") && tip.ends_with(" pixels)"));
        assert!(
            seen::last_frame().iter().any(|n| n.label == tip),
            "the tip shows: {tip}"
        );
        let_go(vcx, to);
        let wide = was[2] + 30.;
        assert_eq!(widths(&wb, vcx), [was[0], wide, wide, was[3], wide, was[5]]);
        assert!(
            !seen::last_frame().iter().any(|n| n.label == tip),
            "it is gone"
        );
        wb.update(vcx, |wb, _| wb.state.undo());
        assert_eq!(widths(&wb, vcx), was, "one step");
        assert!(!wb.read_with(vcx, |wb, _| wb.state.can_undo()));
        wb.update(vcx, |wb, _| wb.state.redo());
        assert_eq!(widths(&wb, vcx)[1], wide);
    }

    #[gpui::test]
    fn a_line_that_is_not_selected_is_sized_alone(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let was = widths(&wb, vcx);
        wb.update(vcx, |wb, _| {
            wb.state.select_columns(1, false);
            wb.state.select_columns(2, true);
        });
        let from = edge(&wb, vcx, Axis::Cols, 0);
        let to = point(from.x + px(20.), from.y);
        press(vcx, from);
        drag_to(vcx, to);
        let_go(vcx, to);
        let mut now = was.clone();
        now[0] += 20.;
        assert_eq!(widths(&wb, vcx), now);
        // A press that drags nothing changes nothing.
        let at = edge(&wb, vcx, Axis::Cols, 1);
        press(vcx, at);
        let_go(vcx, at);
        assert_eq!(widths(&wb, vcx), now);
    }

    #[gpui::test]
    fn rows_beside_selected_columns_keep_to_themselves(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let (wide, was) = (widths(&wb, vcx), heights(&wb, vcx));
        wb.update(vcx, |wb, _| {
            wb.state.select_rows(1, false);
            wb.state.add_rows(3);
            wb.state.add_columns(4);
        });
        let from = edge(&wb, vcx, Axis::Rows, 1);
        let to = point(from.x, from.y + px(12.));
        press(vcx, from);
        drag_to(vcx, to);
        let_go(vcx, to);
        let tall = was[1] + 12.;
        assert_eq!(
            heights(&wb, vcx),
            [was[0], tall, was[2], tall, was[4], was[5]]
        );
        assert_eq!(widths(&wb, vcx), wide);
        wb.update(vcx, |wb, _| wb.state.undo());
        assert_eq!(heights(&wb, vcx), was);
    }

    #[gpui::test]
    fn the_whole_sheet_takes_a_size_and_dragged_shut_lines_hide(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let was = heights(&wb, vcx);
        wb.update(vcx, |wb, _| wb.state.select_all());
        let from = edge(&wb, vcx, Axis::Rows, 1);
        let to = point(from.x, from.y + px(10.));
        press(vcx, from);
        drag_to(vcx, to);
        let_go(vcx, to);
        assert_eq!(heights(&wb, vcx), [was[1] + 10.; 6]);
        wb.update(vcx, |wb, _| wb.state.undo());
        assert_eq!(heights(&wb, vcx), was);
        // Two columns dragged shut are both hidden, and come back at once.
        wb.update(vcx, |wb, _| {
            wb.state.select_columns(1, false);
            wb.state.select_columns(2, true);
        });
        let from = edge(&wb, vcx, Axis::Cols, 1);
        let width = wb.read_with(vcx, |wb, _| wb.state.col_width(1));
        let to = point(from.x - px(width), from.y);
        press(vcx, from);
        drag_to(vcx, to);
        assert_eq!(
            wb.read_with(vcx, |wb, _| wb.state.size_tip(Axis::Cols, 1)),
            "Width: 0.00 (0 pixels)"
        );
        let_go(vcx, to);
        let hidden = |vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                (0..4)
                    .map(|c| wb.state.is_col_hidden(c))
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(hidden(vcx), [false, true, true, false]);
        wb.update(vcx, |wb, _| wb.state.undo());
        assert_eq!(hidden(vcx), [false; 4]);
    }

    #[gpui::test]
    fn escape_and_a_lost_release_leave_no_half_done_drag(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        let was = widths(&wb, vcx);
        wb.update(vcx, |wb, _| {
            wb.state.select_columns(1, false);
            wb.state.select_columns(2, true);
        });
        let from = edge(&wb, vcx, Axis::Cols, 1);
        let to = point(from.x + px(30.), from.y);
        for out in [px(30.), px(-200.)] {
            press(vcx, from);
            drag_to(vcx, point(from.x + out, from.y));
            vcx.simulate_keystrokes("escape");
            vcx.run_until_parked();
            assert_eq!(widths(&wb, vcx), was);
            assert!(!wb.read_with(vcx, |wb, _| wb.state.is_col_hidden(1)));
            // The button is still down.
            drag_to(vcx, to);
            let_go(vcx, to);
            assert_eq!(widths(&wb, vcx), was);
            assert!(!wb.read_with(vcx, |wb, _| wb.state.can_undo()));
        }
        // Let go outside: the pointer comes back with no button down.
        press(vcx, from);
        drag_to(vcx, to);
        vcx.simulate_mouse_move(point(to.x, to.y + px(200.)), None, Modifiers::none());
        vcx.run_until_parked();
        let wide = was[1] + 30.;
        assert_eq!(widths(&wb, vcx)[..4], [was[0], wide, wide, was[3]]);
        wb.update(vcx, |wb, _| wb.state.undo());
        assert_eq!(widths(&wb, vcx), was, "one step");
        // Dragged back to where it was, the others keep their widths.
        wb.update(vcx, |wb, _| wb.state.set_col_width(2, 90.));
        let steps = wb.read_with(vcx, |wb, _| wb.state.steps_made());
        press(vcx, from);
        drag_to(vcx, to);
        drag_to(vcx, from);
        let_go(vcx, from);
        assert_eq!(wb.read_with(vcx, |wb, _| wb.state.steps_made()), steps);
        assert_eq!(widths(&wb, vcx)[2], 90.);
    }

    #[gpui::test]
    fn the_tip_stays_in_the_window(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let from = edge(&wb, vcx, Axis::Cols, 1);
        press(vcx, from);
        for x in [1199., 2.] {
            drag_to(vcx, point(px(x), from.y));
            let tip = wb.read_with(vcx, |wb, _| wb.state.size_tip(Axis::Cols, 1));
            let frame = seen::last_frame();
            assert!(frame.iter().any(|n| n.label == tip), "{tip}");
            let bounds = vcx.debug_bounds("line-size").unwrap();
            assert!(
                bounds.left() >= px(0.) && bounds.right() <= px(1200.),
                "{bounds:?}"
            );
        }
    }

    /// Hidden columns among those selected show with the others' width,
    /// and rows a filter hides stay as they are, both as in Excel.
    #[gpui::test]
    fn hidden_lines_among_those_sized(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update(vcx, |wb, _| {
            let sheet = wb.state.sheet();
            wb.state.book.set_col_hidden(sheet, 2, true);
            wb.state.select_columns(1, false);
            wb.state.select_columns(3, true);
        });
        let from = edge(&wb, vcx, Axis::Cols, 1);
        let to = point(from.x + px(16.), from.y);
        press(vcx, from);
        drag_to(vcx, to);
        let_go(vcx, to);
        let now = widths(&wb, vcx);
        assert!(
            now[1] == now[2] && now[2] == now[3] && now[1] > now[0],
            "{now:?}"
        );
        assert!(!wb.read_with(vcx, |wb, _| wb.state.is_col_hidden(2)));
        wb.update(vcx, |wb, _| wb.state.undo());
        assert!(wb.read_with(vcx, |wb, _| wb.state.is_col_hidden(2)));
        // Rows 2 and 4 of a list are filtered away.
        let was = heights(&wb, vcx);
        wb.update(vcx, |wb, _| {
            let sheet = wb.state.sheet();
            for (cell, input) in [
                ("A1", "h"),
                ("A2", "b"),
                ("A3", "a"),
                ("A4", "b"),
                ("A5", "a"),
            ] {
                wb.state
                    .book
                    .set_input(sheet, cell.parse().unwrap(), input)
                    .unwrap();
            }
            let list = zcel_core::CellRange::new("A1".parse().unwrap(), "A5".parse().unwrap());
            wb.state.book.add_auto_filter(sheet, list);
            let only = zcel_core::ColumnFilter::values(vec!["a".to_owned()], false);
            wb.state.book.set_column_filter(sheet, 0, Some(only));
            wb.state.select_rows(0, false);
            wb.state.select_rows(4, true);
        });
        let from = edge(&wb, vcx, Axis::Rows, 0);
        let to = point(from.x, from.y + px(9.));
        press(vcx, from);
        drag_to(vcx, to);
        let_go(vcx, to);
        let hidden = wb.read_with(vcx, |wb, _| [1, 3].map(|r| wb.state.is_row_hidden(r)));
        assert_eq!(hidden, [true, true]);
        wb.update(vcx, |wb, _| {
            let sheet = wb.state.sheet();
            wb.state.book.set_column_filter(sheet, 0, None);
        });
        let tall = was[0] + 9.;
        assert_eq!(heights(&wb, vcx)[..5], [tall, was[1], tall, was[3], tall]);
    }

    /// Whatever the screen and the zoom, the columns sized together are as
    /// wide as the one dragged was when it was let go.
    #[test]
    fn columns_take_the_width_dragged_at_every_scale() {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            for zoom in [0.5, 1., 1.3] {
                let mut s = crate::state::GridState::new(zcel_core::Book::new());
                s.set_font_metrics(crate::workbook::styling::book_font_metrics(), scale);
                s.set_zoom(zoom);
                for wide in [31., 47., 90., 133.] {
                    s.select_columns(1, false);
                    s.select_columns(3, true);
                    let before = s.col_width_setting(2);
                    s.set_col_width(2, wide);
                    let dragged = s.col_width_setting(2).map(|w| w.chars);
                    s.end_col_resize(2, before);
                    for col in 1..4 {
                        let now = s.col_width_setting(col).map(|w| w.chars);
                        assert_eq!(now, dragged, "column {col}, {wide} at {scale}, {zoom}");
                    }
                }
            }
        }
    }

    /// Every column, and every row but the first, in a time nobody waits.
    #[test]
    fn a_huge_selection_is_sized_at_once() {
        let mut s = crate::state::GridState::new(zcel_core::Book::new());
        s.select_all();
        let began = std::time::Instant::now();
        let before = s.col_width_setting(2);
        s.set_col_width(2, 100.);
        s.end_col_resize(2, before);
        assert_eq!(s.col_width(zcel_core::MAX_COLS - 1), 100.);
        assert!(began.elapsed().as_secs() < 5, "{:?}", began.elapsed());
        // One line of the file has them all.
        let path = std::env::temp_dir().join(format!("zcel-all-{}.xlsx", std::process::id()));
        zcel_io::save(&s.book, s.sheet(), &path).unwrap();
        let size = std::fs::metadata(&path).unwrap().len();
        let _ = std::fs::remove_file(&path);
        assert!(size < 20_000, "{size}");
        let began = std::time::Instant::now();
        s.select_rows(1, false);
        s.select_rows(zcel_core::MAX_ROWS - 1, true);
        let before = s.row_height_setting(2);
        s.set_row_height(2, 40.);
        s.end_row_resize(2, before);
        assert_eq!(s.row_height(zcel_core::MAX_ROWS - 1), 40.);
        s.undo();
        assert_ne!(s.row_height(zcel_core::MAX_ROWS - 1), 40.);
        assert!(began.elapsed().as_secs() < 20, "{:?}", began.elapsed());
    }

    #[gpui::test]
    fn a_double_click_fits_every_column_selected(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let was = widths(&wb, vcx);
        wb.update(vcx, |wb, _| {
            wb.state.select_columns(1, false);
            wb.state.select_columns(3, true);
        });
        let at = edge(&wb, vcx, Axis::Cols, 1);
        for clicks in [1, 2] {
            vcx.simulate_event(gpui::MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::none(),
                click_count: clicks,
                first_mouse: false,
            });
            let_go(vcx, at);
        }
        let now = widths(&wb, vcx);
        assert!(now[1] > was[1], "{now:?}");
        assert!(now[2] < was[2] && now[2] < now[1], "{now:?}");
        assert_eq!(now[3], was[3], "an empty one keeps its width");
        wb.update(vcx, |wb, _| wb.state.undo());
        assert_eq!(widths(&wb, vcx), was, "one step");
    }

    #[test]
    fn the_tip_has_excels_numbers() {
        let mut s = crate::state::GridState::new(zcel_core::Book::new());
        s.set_digit_width(7.);
        assert_eq!(s.size_tip(Axis::Cols, 0), "Width: 8.43 (64 pixels)");
        assert_eq!(s.size_tip(Axis::Rows, 0), "Height: 15.00 (20 pixels)");
        s.set_col_width(0, 75.);
        assert_eq!(s.size_tip(Axis::Cols, 0), "Width: 10.00 (75 pixels)");
        s.set_row_height(0, 40.);
        assert_eq!(s.size_tip(Axis::Rows, 0), "Height: 30.00 (40 pixels)");
    }
}
