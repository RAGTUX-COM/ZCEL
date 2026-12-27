//! Several areas selected, in the window: Ctrl+click and Ctrl+drag on
//! the cells and the headers, Shift+F8, and a refusal said.

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px};
use zcel_core::Book;

use super::*;

fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
    vcx.run_until_parked();
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    (wb, vcx)
}

/// The middle of `cell`, in the window.
fn middle(
    wb: &Entity<Workbook>,
    vcx: &mut VisualTestContext,
    cell: &str,
) -> gpui::Point<gpui::Pixels> {
    let at: CellRef = cell.parse().unwrap();
    wb.read_with(vcx, |wb, _| {
        let (header_w, header_h) = wb.header_size();
        point(
            px(wb.grid_left() + header_w + wb.col_x(at.col) + wb.state.col_width(at.col) / 2.),
            px(wb.grid_top() + header_h + wb.row_y(at.row) + wb.state.row_height(at.row) / 2.),
        )
    })
}

/// The areas selected, as Excel writes them.
fn selected(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> String {
    wb.read_with(vcx, |wb, _| {
        let areas = wb.state.areas();
        let names: Vec<String> = areas
            .iter()
            .map(|a| {
                if a.is_single() {
                    a.start.to_string()
                } else {
                    a.to_string()
                }
            })
            .collect();
        names.join(",")
    })
}

#[gpui::test]
fn ctrl_click_and_ctrl_drag_select_several_areas(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    let ctrl = Modifiers::control();
    let b2 = middle(&wb, vcx, "B2");
    vcx.simulate_click(b2, Modifiers::none());
    let d4 = middle(&wb, vcx, "D4");
    vcx.simulate_click(d4, ctrl);
    vcx.run_until_parked();
    assert_eq!(selected(&wb, vcx), "B2,D4");
    // A drag with Ctrl held adds a block.
    let (f2, g3) = (middle(&wb, vcx, "F2"), middle(&wb, vcx, "G3"));
    vcx.simulate_mouse_down(f2, MouseButton::Left, ctrl);
    vcx.simulate_mouse_move(g3, Some(MouseButton::Left), ctrl);
    vcx.simulate_mouse_up(g3, MouseButton::Left, ctrl);
    vcx.run_until_parked();
    assert_eq!(selected(&wb, vcx), "B2,D4,F2:G3");
    // On a cell already selected, it takes the cell out.
    vcx.simulate_click(f2, ctrl);
    vcx.run_until_parked();
    assert_eq!(selected(&wb, vcx), "B2,D4,G2,F3:G3");
    // A column's header with Ctrl adds the column.
    let header = wb.read_with(vcx, |wb, _| {
        let (header_w, header_h) = wb.header_size();
        let x = wb.grid_left() + header_w + wb.col_x(8) + 20.;
        point(px(x), px(wb.grid_top() + header_h / 2.))
    });
    vcx.simulate_click(header, ctrl);
    vcx.run_until_parked();
    assert_eq!(selected(&wb, vcx), "B2,D4,G2,F3:G3,I:I");
    // A plain click leaves one cell selected.
    vcx.simulate_click(b2, Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(selected(&wb, vcx), "B2");
}

#[gpui::test]
fn shift_f8_adds_to_the_selection_and_the_status_bar_says_so(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    vcx.simulate_keystrokes("shift-down shift-f8");
    vcx.run_until_parked();
    wb.read_with(vcx, |wb, _| {
        assert_eq!(wb.state.mode_label(), "Add or Remove Selection");
    });
    vcx.simulate_keystrokes("right right shift-down");
    vcx.run_until_parked();
    assert_eq!(selected(&wb, vcx), "A1:A2,C1:C2");
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    wb.read_with(vcx, |wb, _| assert_eq!(wb.state.mode_label(), "Ready"));
    assert_eq!(selected(&wb, vcx), "A1:A2,C1:C2");
    // What is typed with Ctrl+Enter fills both, and Delete clears both.
    vcx.simulate_keystrokes("7");
    vcx.simulate_keystrokes(crate::workbook::primary("enter"));
    vcx.run_until_parked();
    let shown = |vcx: &mut VisualTestContext, cell: &str| {
        wb.read_with(vcx, |wb, _| wb.state.display(cell.parse().unwrap()))
    };
    assert_eq!(shown(vcx, "A2").as_deref(), Some("7"));
    assert_eq!(shown(vcx, "C1").as_deref(), Some("7"));
    assert_eq!(shown(vcx, "B1"), None);
    vcx.simulate_keystrokes("delete");
    vcx.run_until_parked();
    assert_eq!((shown(vcx, "A2"), shown(vcx, "C2")), (None, None));
}

#[gpui::test]
fn a_command_excel_refuses_for_several_areas_says_excels_words(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    let ctrl = Modifiers::control();
    let (a1, c3) = (middle(&wb, vcx, "A1"), middle(&wb, vcx, "C3"));
    vcx.simulate_click(a1, Modifiers::none());
    vcx.simulate_keystrokes("shift-down");
    vcx.simulate_click(c3, ctrl);
    vcx.run_until_parked();
    assert_eq!(selected(&wb, vcx), "A1:A2,C3");
    vcx.dispatch_action(Cut);
    vcx.run_until_parked();
    wb.read_with(vcx, |wb, _| {
        let notice = wb.notice.as_ref().map(|n| n.text.as_str());
        assert_eq!(notice, Some(crate::state::MULTIPLE_SELECTIONS));
        assert!(wb.state.clip().is_none());
    });
}

#[gpui::test]
fn the_status_bar_sums_cells_picked_one_by_one(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    vcx.simulate_keystrokes("4 enter 5 enter");
    let (a1, a2) = (middle(&wb, vcx, "A1"), middle(&wb, vcx, "A2"));
    vcx.simulate_click(a1, Modifiers::none());
    vcx.simulate_click(a2, Modifiers::control());
    vcx.run_until_parked();
    assert_eq!(selected(&wb, vcx), "A1,A2");
    let texts = wb.read_with(vcx, |wb, _| wb.stat_texts());
    assert!(texts.iter().any(|t| t.contains("Sum: 9")), "{texts:?}");
}

#[gpui::test]
fn a_right_click_on_any_selected_header_keeps_the_selection(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    let header = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext, col: u32| {
        wb.read_with(vcx, |wb, _| {
            let (header_w, header_h) = wb.header_size();
            let x = wb.grid_left() + header_w + wb.col_x(col) + 20.;
            point(px(x), px(wb.grid_top() + header_h / 2.))
        })
    };
    let (a, c) = (header(&wb, vcx, 0), header(&wb, vcx, 2));
    vcx.simulate_click(a, Modifiers::none());
    vcx.simulate_click(c, Modifiers::control());
    vcx.simulate_mouse_down(a, MouseButton::Right, Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(selected(&wb, vcx), "A:A,C:C");
}

#[gpui::test]
fn ctrl_on_the_selections_edge_copies_what_is_dragged(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    vcx.simulate_keystrokes("7 enter");
    let a1 = middle(&wb, vcx, "A1");
    vcx.simulate_click(a1, Modifiers::none());
    vcx.run_until_parked();
    let half = wb.read_with(vcx, |wb, _| wb.state.row_height(0) / 2.);
    let edge = point(a1.x, a1.y - px(half - 1.));
    let c5 = middle(&wb, vcx, "C5");
    let ctrl = Modifiers::control();
    vcx.simulate_mouse_down(edge, MouseButton::Left, ctrl);
    vcx.simulate_mouse_move(c5, Some(MouseButton::Left), ctrl);
    vcx.simulate_mouse_up(c5, MouseButton::Left, ctrl);
    vcx.run_until_parked();
    let shown = |vcx: &mut VisualTestContext, cell: &str| {
        wb.read_with(vcx, |wb, _| wb.state.display(cell.parse().unwrap()))
    };
    assert_eq!(shown(vcx, "A1").as_deref(), Some("7"));
    assert_eq!(shown(vcx, "C5").as_deref(), Some("7"));
}
