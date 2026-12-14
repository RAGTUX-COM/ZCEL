use gpui::{Entity, TestAppContext, VisualTestContext, size};
use zcel_core::Book;

use super::*;
use crate::workbook::a11y_shell::{Access as Seen, seen};
use crate::workbook::key_bindings;

#[test]
fn a_pane_opens_at_excels_width_and_takes_it_off_the_sheet() {
    let mut dock = Dock::default();
    assert_eq!(dock.width(1280.), 0.);
    assert_eq!(dock.shown(), None);
    dock.open(PaneId::Comments);
    assert_eq!(dock.shown(), Some(PaneId::Comments));
    assert_eq!(dock.width(1280.), 320.);
    dock.close(PaneId::Comments);
    dock.open(PaneId::PivotFields);
    assert_eq!(dock.width(1280.), 350.);
    dock.close(PaneId::PivotFields);
    dock.open(PaneId::FormatChart);
    assert_eq!(dock.width(1280.), 285.);
}

#[test]
fn several_panes_show_one_at_a_time_beside_a_rail() {
    let mut dock = Dock::default();
    dock.open(PaneId::Comments);
    assert_eq!(dock.rail(), 0.);
    dock.open(PaneId::FormatChart);
    // The one opened last is shown; the tabs are in the order opened.
    assert_eq!(dock.shown(), Some(PaneId::FormatChart));
    assert_eq!(dock.panes(), [PaneId::Comments, PaneId::FormatChart]);
    assert_eq!(dock.rail(), RAIL_W);
    assert_eq!(dock.width(1280.), 285. + RAIL_W);
    dock.show(PaneId::Comments);
    assert_eq!(dock.width(1280.), 320. + RAIL_W);
    // Opening one that is open shows it and adds no tab.
    dock.open(PaneId::FormatChart);
    assert_eq!(dock.panes().len(), 2);
    assert_eq!(dock.shown(), Some(PaneId::FormatChart));
    // Closing the one shown shows the other, and the rail goes.
    dock.close(PaneId::FormatChart);
    assert_eq!(dock.shown(), Some(PaneId::Comments));
    assert_eq!(dock.width(1280.), 320.);
    // A pane that is not open cannot be shown.
    dock.show(PaneId::PivotFields);
    assert_eq!(dock.shown(), Some(PaneId::Comments));
    // Closing one behind keeps the one shown.
    dock.open(PaneId::PivotFields);
    dock.show(PaneId::Comments);
    dock.close(PaneId::PivotFields);
    assert_eq!(dock.shown(), Some(PaneId::Comments));
    dock.close(PaneId::Comments);
    assert_eq!((dock.shown(), dock.width(1280.)), (None, 0.));
}

#[test]
fn a_pane_is_resized_within_what_the_window_allows() {
    let mut dock = Dock::default();
    dock.open(PaneId::Comments);
    dock.set_width(400., 1280.);
    assert_eq!(dock.pane_width(1280.), 400.);
    // No narrower than its least.
    dock.set_width(50., 1280.);
    assert_eq!(dock.pane_width(1280.), MIN_W);
    // The sheet keeps its least.
    dock.set_width(5000., 1280.);
    assert_eq!(dock.pane_width(1280.), 1280. - MIN_SHEET);
    // A width is kept while the pane is closed, and each pane has its
    // own.
    dock.set_width(410., 1280.);
    dock.close(PaneId::Comments);
    dock.open(PaneId::PivotFields);
    assert_eq!(dock.pane_width(1280.), 350.);
    dock.open(PaneId::Comments);
    assert_eq!(dock.pane_width(1280.), 410.);
    // A window made smaller squeezes the pane without forgetting.
    assert_eq!(dock.pane_width(600.), 600. - MIN_SHEET - RAIL_W);
    assert_eq!(dock.pane_width(300.), MIN_W);
    assert_eq!(dock.pane_width(1280.), 410.);
}

#[test]
fn the_edge_follows_the_pointer_and_the_arrow_keys() {
    let mut dock = Dock::default();
    dock.open(PaneId::Comments);
    dock.drag_edge_to(900., 1280.);
    assert_eq!(dock.pane_width(1280.), 380.);
    dock.step_width(true, 1280.);
    assert_eq!(dock.pane_width(1280.), 396.);
    dock.step_width(false, 1280.);
    dock.step_width(false, 1280.);
    assert_eq!(dock.pane_width(1280.), 364.);
    // Beside the rail the edge is that much further left.
    dock.open(PaneId::FormatChart);
    dock.drag_edge_to(900., 1280.);
    assert_eq!(dock.pane_width(1280.), 380. - RAIL_W);
    assert_eq!(dock.width(1280.), 380.);
}

#[test]
fn a_pane_is_named_by_a_word() {
    assert_eq!(PaneId::from_word("comments"), Some(PaneId::Comments));
    assert_eq!(
        PaneId::from_word("PivotTableFields"),
        Some(PaneId::PivotFields)
    );
    assert_eq!(
        PaneId::from_word("formatchartarea"),
        Some(PaneId::FormatChart)
    );
    assert_eq!(PaneId::from_word("clipboard"), None);
}

fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
    vcx.simulate_resize(size(px(1280.), px(800.)));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    vcx.run_until_parked();
    (wb, vcx)
}

fn try_find(role: Role, name: &str) -> Option<Seen> {
    seen::last_frame()
        .into_iter()
        .find(|a| a.role == role && a.label == name)
}

fn find(role: Role, name: &str) -> Seen {
    try_find(role, name).unwrap_or_else(|| {
        let names: Vec<_> = seen::last_frame()
            .into_iter()
            .filter(|a| a.role == role)
            .map(|a| a.label.to_string())
            .collect();
        panic!("no {role:?} named {name:?} among {names:?}")
    })
}

fn sheet_width(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> f32 {
    wb.update_in(vcx, |wb, window, _| wb.sheet_width(window))
}

fn in_pane(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> bool {
    wb.update_in(vcx, |wb, window, _| wb.task_pane_has_keyboard(window))
}

/// A thread on B2 of the sheet shown.
fn comment(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) {
    wb.update_in(vcx, |wb, _, cx| {
        wb.apply(cx, |s| {
            s.select(CellRef::new(1, 1), false);
            s.start_thread("Is this right?").unwrap();
            s.select(CellRef::new(0, 0), false);
        });
    });
    vcx.run_until_parked();
}

#[gpui::test]
fn the_comments_pane_docks_and_the_grid_narrows(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    comment(&wb, vcx);
    assert_eq!(sheet_width(&wb, vcx), 1280.);
    let cells = wb.read_with(vcx, |wb, _| wb.state.viewport_width());
    vcx.dispatch_action(ShowComments);
    vcx.run_until_parked();
    assert!(wb.read_with(vcx, |wb, _| wb.task_pane_open(PaneId::Comments)));
    // The sheet gives the pane its width: the cells' area is that much
    // narrower, and nothing of it is under the pane.
    assert_eq!(sheet_width(&wb, vcx), 960.);
    assert_eq!(
        wb.read_with(vcx, |wb, _| wb.state.viewport_width()),
        cells - 320.
    );
    // The pane reads as a pane with a title and a Close button, and the
    // keyboard is in it, on its first control.
    assert_eq!(find(Role::Pane, "Comments").role, Role::Pane);
    assert_eq!(find(Role::Heading, "Comments").role, Role::Heading);
    assert_eq!(find(Role::Button, "Close pane").role, Role::Button);
    assert_eq!(
        find(Role::Slider, "Pane width").value.as_deref(),
        Some("320")
    );
    assert!(in_pane(&wb, vcx));
    assert!(find(Role::Button, "New Comment").current);
    // No rail for one pane.
    assert!(try_find(Role::TabList, "Pane Tabs").is_none());
    // The thread is listed, with its commands and a box to reply in.
    assert_eq!(find(Role::Label, "1 item").role, Role::Label);
    assert!(
        seen::last_frame()
            .iter()
            .any(|a| a.role == Role::Group && a.label.starts_with("Comment thread at B2"))
    );
    assert_eq!(find(Role::Button, "Go to B2").role, Role::Button);
    assert_eq!(
        find(Role::Button, "Resolve thread at B2").role,
        Role::Button
    );
    assert_eq!(find(Role::Button, "Delete thread at B2").role, Role::Button);
    assert_eq!(find(Role::TextInput, "Reply to B2").role, Role::TextInput);
    // The command again closes it, and the sheet has the window.
    vcx.dispatch_action(ShowComments);
    vcx.run_until_parked();
    assert!(!wb.read_with(vcx, |wb, _| wb.task_pane_open(PaneId::Comments)));
    assert_eq!(sheet_width(&wb, vcx), 1280.);
    assert!(try_find(Role::Pane, "Comments").is_none());
    assert!(!in_pane(&wb, vcx));
}

#[gpui::test]
fn f6_reaches_the_pane_and_escape_leaves_it_open(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    vcx.dispatch_action(ShowComments);
    vcx.run_until_parked();
    vcx.simulate_keystrokes("escape");
    assert!(!in_pane(&wb, vcx));
    assert!(wb.read_with(vcx, |wb, _| wb.task_pane_open(PaneId::Comments)));
    // The ring left with the keyboard.
    assert!(!find(Role::Button, "New Comment").current);
    // F6 from the grid stops at the pane first, then goes on.
    vcx.simulate_keystrokes("f6");
    assert!(in_pane(&wb, vcx));
    assert!(find(Role::Button, "New Comment").current);
    // Tab walks the pane: the title row's Close, then its edge, which
    // the arrows move.
    vcx.simulate_keystrokes("tab");
    assert!(find(Role::Button, "Close pane").current);
    vcx.simulate_keystrokes("tab");
    assert!(find(Role::Slider, "Pane width").current);
    vcx.simulate_keystrokes("right");
    assert_eq!(sheet_width(&wb, vcx), 1280. - 336.);
    vcx.simulate_keystrokes("left left");
    assert_eq!(sheet_width(&wb, vcx), 1280. - 304.);
    vcx.simulate_keystrokes("f6");
    assert!(!in_pane(&wb, vcx));
    assert!(!find(Role::Slider, "Pane width").current);
    // Shift+F6 comes back to it from the status bar.
    vcx.simulate_keystrokes("shift-f6");
    assert!(in_pane(&wb, vcx));
    // Close, by the keyboard: the width is the pane's when it opens
    // again.
    vcx.simulate_keystrokes("tab enter");
    assert!(!wb.read_with(vcx, |wb, _| wb.task_pane_open(PaneId::Comments)));
    assert!(wb.update_in(vcx, |wb, window, _| wb.focus.is_focused(window)));
    vcx.dispatch_action(ShowComments);
    vcx.run_until_parked();
    assert_eq!(sheet_width(&wb, vcx), 1280. - 304.);
}

#[gpui::test]
fn several_panes_stack_behind_tabs(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    for pane in [PaneId::Comments, PaneId::FormatChart] {
        wb.update_in(vcx, |wb, window, cx| wb.open_task_pane(pane, window, cx));
        vcx.run_until_parked();
    }
    assert_eq!(sheet_width(&wb, vcx), 1280. - 285. - RAIL_W);
    assert_eq!(find(Role::Pane, "Format Chart Area").role, Role::Pane);
    assert!(try_find(Role::Pane, "Comments").is_none());
    assert_eq!(find(Role::TabList, "Pane Tabs").role, Role::TabList);
    let tab = find(Role::Tab, "Comments");
    assert_eq!((tab.selected, tab.place), (Some(false), Some((1, 2))));
    assert_eq!(find(Role::Tab, "Format Chart Area").selected, Some(true));
    // The tab shows its pane, and the dock is as wide as that one.
    wb.update_in(vcx, |wb, window, cx| {
        wb.show_task_pane(PaneId::Comments, window, cx)
    });
    vcx.run_until_parked();
    assert_eq!(find(Role::Pane, "Comments").role, Role::Pane);
    assert_eq!(sheet_width(&wb, vcx), 1280. - 320. - RAIL_W);
    // Closing it leaves the other, without a rail.
    wb.update_in(vcx, |wb, window, cx| {
        wb.close_task_pane(PaneId::Comments, window, cx)
    });
    vcx.run_until_parked();
    assert_eq!(find(Role::Pane, "Format Chart Area").role, Role::Pane);
    assert!(try_find(Role::TabList, "Pane Tabs").is_none());
    assert_eq!(sheet_width(&wb, vcx), 1280. - 285.);
}

#[gpui::test]
fn a_reply_typed_in_a_card_is_one_undo_step(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    comment(&wb, vcx);
    vcx.dispatch_action(ShowComments);
    vcx.run_until_parked();
    let replies = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
        wb.read_with(vcx, |wb, _| {
            let sheet = wb.state.sheet();
            wb.state
                .book
                .note_at(sheet, CellRef::new(1, 1))
                .map(|n| (n.replies.len(), n.done))
        })
    };
    assert_eq!(replies(&wb, vcx), Some((0, false)));
    // The reply box takes the typing and Enter posts it.
    wb.update_in(vcx, |wb, _, cx| {
        wb.dialog_keys.enter_field();
        wb.enter_reply(CellRef::new(1, 1), cx);
    });
    vcx.run_until_parked();
    vcx.simulate_input("Yes");
    assert_eq!(
        find(Role::TextInput, "Reply to B2").value.as_deref(),
        Some("Yes")
    );
    vcx.simulate_keystrokes("enter");
    assert_eq!(replies(&wb, vcx), Some((1, false)));
    // The card's cell is the active one, and the box is empty again.
    assert_eq!(
        wb.read_with(vcx, |wb, _| wb.state.active()),
        CellRef::new(1, 1)
    );
    assert_eq!(
        find(Role::TextInput, "Reply to B2").value.as_deref(),
        Some("")
    );
    wb.update_in(vcx, |wb, _, cx| wb.apply(cx, |s| s.undo()));
    vcx.run_until_parked();
    assert_eq!(replies(&wb, vcx), Some((0, false)));
    // Resolve closes the thread to replies; Delete takes it away.
    wb.update_in(vcx, |wb, _, cx| {
        wb.on_thread(CellRef::new(1, 1), cx, |s| {
            s.toggle_thread_done().map(|_| ())
        });
    });
    vcx.run_until_parked();
    assert_eq!(replies(&wb, vcx), Some((0, true)));
    assert!(try_find(Role::TextInput, "Reply to B2").is_none());
    assert_eq!(find(Role::Button, "Reopen thread at B2").role, Role::Button);
    wb.update_in(vcx, |wb, _, cx| {
        wb.on_thread(CellRef::new(1, 1), cx, |s| s.delete_thread_comment(0));
    });
    vcx.run_until_parked();
    assert_eq!(replies(&wb, vcx), None);
    assert_eq!(
        find(Role::Label, "No comments on this sheet").role,
        Role::Label
    );
}

#[gpui::test]
fn a_pane_that_loses_the_keyboard_gives_up_its_ring_in_that_frame(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    comment(&wb, vcx);
    vcx.dispatch_action(ShowComments);
    vcx.run_until_parked();
    assert!(find(Role::Button, "New Comment").current);
    // A click on a cell or a sheet tab gives the grid the keyboard. The
    // frame drawn next has one current part, the grid's cell: a ring
    // left on the pane as well would have two claim the screen reader's
    // focus, which GPUI's debug builds stop on.
    wb.update_in(vcx, |wb, window, cx| {
        let focus = wb.focus.clone();
        window.focus(&focus, cx);
        cx.notify();
    });
    vcx.run_until_parked();
    assert!(!in_pane(&wb, vcx));
    assert!(seen::last_frame().iter().all(|a| !a.current));
}

#[gpui::test]
fn a_screen_reader_moving_to_a_pane_control_gives_the_pane_the_keyboard(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    comment(&wb, vcx);
    vcx.dispatch_action(ShowComments);
    vcx.run_until_parked();
    // The keyboard goes back to the grid, the pane still open.
    wb.update_in(vcx, |wb, window, cx| {
        let focus = wb.focus.clone();
        window.focus(&focus, cx);
        cx.notify();
    });
    vcx.run_until_parked();
    assert!(!in_pane(&wb, vcx));
    // UI Automation's SetFocus on a button of the pane (Narrator's
    // cursor, or a tool that sets the focus before it invokes) puts the
    // ring there; the keyboard follows it into the pane rather than
    // staying in the grid, where both would claim the screen reader's
    // focus.
    wb.update_in(vcx, |wb, window, cx| {
        wb.focus_stop_by_id(&ElementId::from("comments-new"), window, cx);
    });
    vcx.run_until_parked();
    assert!(in_pane(&wb, vcx));
    assert!(find(Role::Button, "New Comment").current);
    let currents = seen::last_frame().iter().filter(|a| a.current).count();
    assert_eq!(currents, 1);
}

#[gpui::test]
fn a_click_on_the_grid_leaves_the_keys_with_pivottable_fields(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    wb.update_in(vcx, |wb, window, cx| {
        let rows = [["Region", "Amount"], ["North", "10"], ["South", "5"]];
        let state = &mut wb.state;
        for (r, line) in rows.iter().enumerate() {
            for (c, text) in line.iter().enumerate() {
                state.select(CellRef::new(r as u32, c as u32), false);
                state.type_text(text);
                state.commit();
            }
        }
        state.select(CellRef::new(1, 0), false);
        state.insert_pivot_table().unwrap();
        wb.open_pivot_fields(window, cx);
    });
    vcx.run_until_parked();
    assert!(wb.read_with(vcx, |wb, _| wb.pivot_fields_docked()));
    assert!(in_pane(&wb, vcx));
    // A press on the grid gives it the focus (its cells refuse the
    // selection while the fields are arranged).
    wb.update_in(vcx, |wb, window, cx| {
        let focus = wb.focus.clone();
        window.focus(&focus, cx);
        cx.notify();
    });
    vcx.run_until_parked();
    // The keys stay with the fields: Escape cancels them.
    assert!(in_pane(&wb, vcx));
    vcx.simulate_keystrokes("escape");
    assert!(!wb.read_with(vcx, |wb, _| wb.pivot_fields_docked()));
}
