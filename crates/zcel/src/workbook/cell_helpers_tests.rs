use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point};
use zcel_core::Book;

use super::super::a11y_shell::seen;
use super::super::{Copy, Paste, key_bindings, primary};
use super::*;

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn open<'a>(
    cells: &[(&str, &str)],
    cx: &'a mut TestAppContext,
) -> (Entity<Workbook>, &'a mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (cell, input) in cells {
        book.set_input(sheet, at(cell), input).unwrap();
    }
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    vcx.run_until_parked();
    (wb, vcx)
}

/// A point in `cell`, `x` and `y` of its width and height in, and `dx`
/// and `dy` pixels on.
fn spot(
    wb: &Entity<Workbook>,
    vcx: &mut VisualTestContext,
    cell: &str,
    (x, y): (f32, f32),
    (dx, dy): (f32, f32),
) -> Point<Pixels> {
    let at = at(cell);
    wb.read_with(vcx, |wb, _| {
        let (header_w, header_h) = wb.header_size();
        let left = wb.grid_left() + header_w + wb.col_x(at.col);
        let top = wb.grid_top() + header_h + wb.row_y(at.row);
        point(
            px(left + wb.state.col_width(at.col) * x + dx),
            px(top + wb.state.row_height(at.row) * y + dy),
        )
    })
}

fn drag(
    vcx: &mut VisualTestContext,
    from: Point<Pixels>,
    to: Point<Pixels>,
    button: MouseButton,
    keys: Modifiers,
) {
    vcx.simulate_mouse_down(from, button, keys);
    vcx.run_until_parked();
    vcx.simulate_mouse_move(to, button, keys);
    vcx.run_until_parked();
    vcx.simulate_mouse_up(to, button, keys);
    vcx.run_until_parked();
}

fn select(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, a: &str, b: &str) {
    wb.update(vcx, |wb, cx| {
        wb.update(cx, |s| {
            s.select(at(a), false);
            s.select(at(b), true);
        });
    });
    vcx.run_until_parked();
}

fn inputs(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, cells: &[&str]) -> Vec<String> {
    wb.read_with(vcx, |wb, _| {
        let input = |c: &&str| wb.state.input(at(c)).unwrap_or_default().into_owned();
        cells.iter().map(input).collect()
    })
}

/// The button at the cells, if one shows, and whether its menu is open.
fn button() -> Option<(String, bool)> {
    let names = ["Paste Options", "AutoFill Options", "Insert Options"];
    seen::last_frame()
        .iter()
        .find(|n| n.role == Role::Button && names.contains(&n.label.as_ref()))
        .map(|n| (n.label.to_string(), n.expanded == Some(true)))
}

/// The items of the menu open, those that cannot be chosen in brackets.
fn items() -> Vec<String> {
    let roles = [Role::MenuItem, Role::MenuItemCheckBox];
    let frame = seen::last_frame();
    let items = frame.iter().filter(|n| roles.contains(&n.role));
    items
        .map(|n| match n.disabled {
            true => format!("[{}]", n.label),
            false => n.label.to_string(),
        })
        .collect()
}

fn keys(vcx: &mut VisualTestContext, keys: &str) {
    vcx.simulate_keystrokes(keys);
    vcx.run_until_parked();
}

#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn ctrl_opens_the_ways_to_paste(cx: &mut TestAppContext) {
    let (wb, vcx) = open(&[("A1", "1"), ("A2", "=A1+1")], cx);
    keys(vcx, "control");
    assert!(!wb.read_with(vcx, |wb, _| wb.menu_open()));
    select(&wb, vcx, "A2", "A2");
    vcx.dispatch_action(Copy);
    select(&wb, vcx, "C2", "C2");
    vcx.dispatch_action(Paste);
    vcx.run_until_parked();
    assert_eq!(inputs(&wb, vcx, &["C2"]), ["=C1+1"]);
    assert_eq!(button(), Some(("Paste Options".into(), false)));
    keys(vcx, "control");
    assert_eq!(button(), Some(("Paste Options".into(), true)));
    keys(vcx, "v");
    assert_eq!(inputs(&wb, vcx, &["C2"]), ["2"]);
    // The menu opens again, by Excel's key for such buttons too.
    keys(vcx, "alt-shift-f10");
    keys(vcx, "n");
    assert_eq!(inputs(&wb, vcx, &["C2"]), ["=$A$2"]);
    // One step in all.
    keys(vcx, primary("z"));
    assert_eq!(inputs(&wb, vcx, &["C2"]), [""]);
    assert_eq!(button(), None);
}

/// Ctrl pressed only once the mouse drags makes the fill a copy, and opens
/// nothing when it is let go after the button.
#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn ctrl_in_a_drag_opens_nothing(cx: &mut TestAppContext) {
    let (wb, vcx) = open(&[("A1", "1")], cx);
    select(&wb, vcx, "A1", "A1");
    vcx.dispatch_action(Copy);
    select(&wb, vcx, "C2", "C2");
    vcx.dispatch_action(Paste);
    vcx.run_until_parked();
    let (from, to) = (
        spot(&wb, vcx, "C5", (0.5, 0.5), (0., 0.)),
        spot(&wb, vcx, "D8", (0.5, 0.5), (0., 0.)),
    );
    let open = |vcx: &mut VisualTestContext| wb.read_with(vcx, |wb, _| wb.menu_open());
    vcx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    vcx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    vcx.simulate_modifiers_change(Modifiers::control());
    vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::control());
    vcx.simulate_modifiers_change(Modifiers::none());
    vcx.run_until_parked();
    assert!(button().is_some());
    assert!(!open(vcx));
    // The wheel anywhere in the window, and then Ctrl by itself.
    vcx.simulate_modifiers_change(Modifiers::control());
    vcx.simulate_event(gpui::ScrollEvent {
        position: gpui::point(gpui::px(300.), gpui::px(60.)),
        delta: gpui::ScrollDelta::Lines(gpui::point(0., 1.)),
        modifiers: Modifiers::control(),
        ..Default::default()
    });
    vcx.simulate_modifiers_change(Modifiers::none());
    vcx.run_until_parked();
    assert!(!open(vcx));
    vcx.simulate_modifiers_change(Modifiers::control());
    vcx.simulate_modifiers_change(Modifiers::none());
    vcx.run_until_parked();
    assert!(open(vcx));
}

#[gpui::test]
fn the_button_goes_when_something_is_typed_or_with_escape(cx: &mut TestAppContext) {
    let (wb, vcx) = open(&[("A1", "1")], cx);
    let paste = |vcx: &mut VisualTestContext| {
        select(&wb, vcx, "A1", "A1");
        vcx.dispatch_action(Copy);
        select(&wb, vcx, "C2", "C2");
        vcx.dispatch_action(Paste);
        vcx.run_until_parked();
        assert!(button().is_some());
    };
    paste(vcx);
    vcx.simulate_input("5");
    vcx.run_until_parked();
    assert_eq!(button(), None);
    keys(vcx, "enter");
    assert_eq!(button(), None);
    paste(vcx);
    keys(vcx, "escape");
    assert_eq!(button(), None);
    // Options leaves it off.
    paste(vcx);
    wb.update(vcx, |wb, cx| {
        wb.helpers.paste = false;
        cx.notify();
    });
    vcx.run_until_parked();
    assert_eq!(button(), None);
    keys(vcx, "control");
    assert!(!wb.read_with(vcx, |wb, _| wb.menu_open()));
}

#[gpui::test]
fn the_button_keeps_to_the_corner_of_the_cells(cx: &mut TestAppContext) {
    let (wb, vcx) = open(&[("A1", "1")], cx);
    let place = |vcx: &mut VisualTestContext, range: &str| {
        let (a, b) = range.split_once(':').unwrap();
        let range = CellRange::new(at(a), at(b));
        wb.read_with(vcx, |wb, _| {
            let place = wb.helper_place(range, (600., 400.));
            let corner = (
                wb.state.col_far_edge(range.end.col),
                wb.row_y(range.end.row) + wb.state.row_height(range.end.row),
            );
            place.map(|(x, y, side)| (x - corner.0, y - corner.1, side))
        })
    };
    let near = |place: Option<(f32, f32, f32)>, side: f32| {
        let (x, y, s) = place.unwrap();
        (x - BUTTON_GAP).abs() < 0.1 && (y - BUTTON_GAP).abs() < 0.1 && s == side
    };
    assert!(near(place(vcx, "B2:C4"), BUTTON));
    wb.update(vcx, |wb, cx| wb.update(cx, |s| s.scroll_by(2, 1)));
    vcx.run_until_parked();
    assert!(near(place(vcx, "B2:C4"), BUTTON));
    // Scrolled off the screen it is not there; past it, at its edge.
    assert_eq!(place(vcx, "B2:C2"), None);
    assert_eq!(place(vcx, "Z90:Z95"), None);
    let kept = wb.read_with(vcx, |wb, _| {
        wb.helper_place(CellRange::new(at("B2"), at("Z95")), (600., 400.))
    });
    assert_eq!(kept, Some((580., 380., BUTTON)));
    wb.update(vcx, |wb, cx| {
        wb.update(cx, |s| {
            s.scroll_by(-2, -1);
            s.zoom_by(1);
        });
    });
    vcx.run_until_parked();
    let zoom = wb.read_with(vcx, |wb, _| wb.state.zoom());
    assert!(zoom > 1. && near(place(vcx, "B2:C4"), BUTTON * zoom));
}

#[gpui::test]
fn the_handle_dragged_offers_the_ways_to_fill(cx: &mut TestAppContext) {
    let (wb, vcx) = open(&[("A1", "2026-01-30")], cx);
    let handle = spot(&wb, vcx, "A1", (1., 1.), (0., 0.));
    let to = spot(&wb, vcx, "A3", (0.5, 0.5), (0., 0.));
    drag(vcx, handle, to, MouseButton::Left, Modifiers::none());
    assert_eq!(button(), Some(("AutoFill Options".into(), false)));
    keys(vcx, "alt-shift-f10");
    assert_eq!(
        items(),
        [
            "Copy Cells",
            "\u{2713} Fill Series",
            "Fill Formatting Only",
            "Fill Without Formatting",
            "Fill Days",
            "Fill Weekdays",
            "Fill Months",
            "Fill Years",
            "Flash Fill",
        ]
    );
    keys(vcx, "m");
    let shown = |vcx: &mut VisualTestContext| {
        wb.read_with(vcx, |wb, _| {
            ["A2", "A3"].map(|c| wb.state.display(at(c)).unwrap_or_default())
        })
    };
    assert_eq!(shown(vcx), ["2/28/2026", "3/30/2026"]);
    // Ctrl let go after a click that used it opens nothing.
    keys(vcx, primary("z"));
    assert_eq!(shown(vcx), ["", ""]);
}

#[gpui::test]
fn the_right_button_asks_how_to_fill(cx: &mut TestAppContext) {
    let (wb, vcx) = open(&[("A1", "2")], cx);
    let handle = spot(&wb, vcx, "A1", (1., 1.), (0., 0.));
    let to = spot(&wb, vcx, "A3", (0.5, 0.5), (0., 0.));
    drag(vcx, handle, to, MouseButton::Right, Modifiers::none());
    assert_eq!(inputs(&wb, vcx, &["A2"]), [""]);
    assert_eq!(
        items(),
        [
            "Copy Cells",
            "Fill Series",
            "Fill Formatting Only",
            "Fill Without Formatting",
            "[Fill Days]",
            "[Fill Weekdays]",
            "[Fill Months]",
            "[Fill Years]",
            "Linear Trend",
            "[Growth Trend]",
            "Flash Fill",
            "Series\u{2026}",
        ]
    );
    keys(vcx, "s");
    assert_eq!(inputs(&wb, vcx, &["A2", "A3"]), ["3", "4"]);
    assert_eq!(button(), Some(("AutoFill Options".into(), false)));
    keys(vcx, primary("z"));
    // Series asks for its step, with the cells dragged over selected.
    drag(vcx, handle, to, MouseButton::Right, Modifiers::none());
    keys(vcx, "e");
    assert!(wb.read_with(vcx, |wb, _| wb.modal_dialog_open()));
    keys(vcx, "enter");
    assert_eq!(inputs(&wb, vcx, &["A2", "A3"]), ["3", "4"]);
}

#[gpui::test]
fn the_right_button_asks_how_to_drop(cx: &mut TestAppContext) {
    let (wb, vcx) = open(&[("A1", "=1+1"), ("C1", "x"), ("C2", "y")], cx);
    let edge = spot(&wb, vcx, "A1", (0.5, 0.), (0., 2.));
    let to = spot(&wb, vcx, "C1", (0.5, 0.), (0., 2.));
    drag(vcx, edge, to, MouseButton::Right, Modifiers::none());
    assert_eq!(
        items(),
        [
            "Move Here",
            "Copy Here",
            "Copy Here as Values Only",
            "Copy Here as Formats Only",
            "Link Here",
            "Create Hyperlink Here",
            "Shift Down and Copy",
            "Shift Right and Copy",
            "Shift Down and Move",
            "Shift Right and Move",
            "Cancel",
        ]
    );
    keys(vcx, "a");
    assert_eq!(inputs(&wb, vcx, &["A1", "C1"]), ["=1+1", "x"]);
    drag(vcx, edge, to, MouseButton::Right, Modifiers::none());
    keys(vcx, "s");
    assert_eq!(
        inputs(&wb, vcx, &["A1", "C1", "C2", "C3"]),
        ["=1+1", "=1+1", "x", "y"]
    );
    keys(vcx, primary("z"));
    select(&wb, vcx, "A1", "A1");
    let free = spot(&wb, vcx, "B3", (0.5, 0.), (0., 2.));
    drag(vcx, edge, free, MouseButton::Right, Modifiers::none());
    keys(vcx, "v");
    assert_eq!(inputs(&wb, vcx, &["A1", "B3"]), ["=1+1", "2"]);
    // Not dragged anywhere, the cells' own menu opens.
    select(&wb, vcx, "A1", "A1");
    drag(vcx, edge, edge, MouseButton::Right, Modifiers::none());
    assert!(
        items()
            .iter()
            .any(|item| item == "Pick From Drop-down List\u{2026}")
    );
}

#[gpui::test]
fn shift_puts_dragged_cells_between_others(cx: &mut TestAppContext) {
    let cells = [("A1", "a"), ("A2", "b"), ("A3", "c"), ("A4", "d")];
    let (wb, vcx) = open(&cells, cx);
    let column = ["A1", "A2", "A3", "A4", "A5"];
    let edge = spot(&wb, vcx, "A1", (0.5, 0.), (0., 2.));
    // The lower half of A3: under it.
    let to = spot(&wb, vcx, "A3", (0.5, 0.9), (0., 0.));
    let shift = Modifiers::shift();
    vcx.simulate_mouse_down(edge, MouseButton::Left, shift);
    vcx.simulate_mouse_move(to, MouseButton::Left, shift);
    vcx.run_until_parked();
    wb.read_with(vcx, |wb, _| assert!(wb.insertion_line().is_some()));
    vcx.simulate_mouse_up(to, MouseButton::Left, shift);
    vcx.run_until_parked();
    assert_eq!(inputs(&wb, vcx, &column), ["b", "c", "a", "d", ""]);
    keys(vcx, primary("z"));
    assert_eq!(inputs(&wb, vcx, &column), ["a", "b", "c", "d", ""]);
    // With Ctrl too, a copy.
    let both = Modifiers {
        control: true,
        ..shift
    };
    drag(vcx, edge, to, MouseButton::Left, both);
    assert_eq!(inputs(&wb, vcx, &column), ["a", "b", "c", "a", "d"]);
    // A click with Shift on the edge still only selects.
    select(&wb, vcx, "A1", "A3");
    let low = spot(&wb, vcx, "A2", (0., 0.5), (2., 0.));
    drag(vcx, low, low, MouseButton::Left, shift);
    let selected = wb.read_with(vcx, |wb, _| wb.state.selection().to_string());
    assert_eq!(selected, "A1:A2");
}

/// Escape in the middle gives the drag up, whichever button drags, and
/// letting the button go then does nothing.
#[gpui::test]
fn escape_gives_a_drag_up(cx: &mut TestAppContext) {
    let cells = [("A1", "1"), ("A2", "2"), ("A3", "3")];
    let (wb, vcx) = open(&cells, cx);
    let column = ["A1", "A2", "A3", "A4", "A5"];
    let edge = spot(&wb, vcx, "A1", (0.5, 0.), (0., 2.));
    let handle = spot(&wb, vcx, "A1", (1., 1.), (0., 0.));
    let to = spot(&wb, vcx, "A3", (0.5, 0.9), (0., 0.));
    for (from, button, held) in [
        (edge, MouseButton::Left, Modifiers::shift()),
        (edge, MouseButton::Left, Modifiers::none()),
        (edge, MouseButton::Right, Modifiers::none()),
        (handle, MouseButton::Left, Modifiers::none()),
        (handle, MouseButton::Right, Modifiers::none()),
    ] {
        vcx.simulate_mouse_down(from, button, held);
        vcx.simulate_mouse_move(to, button, held);
        vcx.run_until_parked();
        keys(vcx, "escape");
        wb.read_with(vcx, |wb, _| assert!(wb.insertion_line().is_none()));
        vcx.simulate_mouse_move(to, button, held);
        vcx.simulate_mouse_up(to, button, held);
        vcx.run_until_parked();
        assert_eq!(inputs(&wb, vcx, &column), ["1", "2", "3", "", ""]);
        assert!(
            !wb.read_with(vcx, |wb, _| wb.menu_open()),
            "{button:?} {held:?}"
        );
    }
}

#[gpui::test]
fn inserted_rows_offer_the_look_of_the_next(cx: &mut TestAppContext) {
    let (wb, vcx) = open(&[("A1", "1"), ("A2", "2")], cx);
    select(&wb, vcx, "A2", "A2");
    vcx.dispatch_action(super::super::InsertRows);
    vcx.run_until_parked();
    assert_eq!(button(), None, "nothing beside it has a format");
    keys(vcx, primary("z"));
    keys(vcx, primary("b"));
    vcx.dispatch_action(super::super::InsertRows);
    vcx.run_until_parked();
    assert_eq!(button(), Some(("Insert Options".into(), false)));
    // Ctrl is Paste Options' alone. On macOS it is bound to nothing.
    if cfg!(not(target_os = "macos")) {
        keys(vcx, "control");
    }
    assert!(!wb.read_with(vcx, |wb, _| wb.menu_open()));
    keys(vcx, "alt-shift-f10");
    assert_eq!(
        items(),
        [
            "\u{2713} Format Same As Above",
            "Format Same As Below",
            "Clear Formatting",
        ]
    );
    let bold =
        |vcx: &mut VisualTestContext| wb.read_with(vcx, |wb, _| wb.state.style_at(at("A2")).bold);
    assert!(!bold(vcx));
    keys(vcx, "down enter");
    assert!(bold(vcx));
    assert_eq!(inputs(&wb, vcx, &["A1", "A2", "A3"]), ["1", "", "2"]);
}

#[gpui::test]
fn a_picture_can_take_the_place_of_a_paste(cx: &mut TestAppContext) {
    let (wb, vcx) = open(&[("A1", "1")], cx);
    vcx.dispatch_action(Copy);
    select(&wb, vcx, "C2", "C2");
    vcx.dispatch_action(Paste);
    vcx.run_until_parked();
    let drawings =
        |vcx: &mut VisualTestContext| wb.read_with(vcx, |wb, _| wb.state.drawings().count());
    let choice = Choice::Paste(PasteChoice::Picture);
    vcx.dispatch_action(ChooseInstead { choice });
    vcx.run_until_parked();
    assert_eq!(
        (inputs(&wb, vcx, &["C2"]), drawings(vcx)),
        (vec![String::new()], 1)
    );
    let choice = Choice::Paste(PasteChoice::Values);
    vcx.dispatch_action(ChooseInstead { choice });
    vcx.run_until_parked();
    assert_eq!(
        (inputs(&wb, vcx, &["C2"]), drawings(vcx)),
        (vec!["1".into()], 0)
    );
}

#[gpui::test]
fn the_cells_menu_filters_sorts_and_picks(cx: &mut TestAppContext) {
    let cells = [
        ("A1", "Fruit"),
        ("A2", "pear"),
        ("A3", "fig"),
        ("A4", "pear"),
    ];
    let (wb, vcx) = open(&cells, cx);
    select(&wb, vcx, "A5", "A5");
    vcx.dispatch_action(PickFromList);
    vcx.run_until_parked();
    keys(vcx, "down down enter");
    assert_eq!(inputs(&wb, vcx, &["A5"]), ["pear"]);
    select(&wb, vcx, "A3", "A3");
    vcx.dispatch_action(FilterByCell {
        by: CellTrait::Value,
    });
    vcx.run_until_parked();
    let hidden = |vcx: &mut VisualTestContext| {
        wb.read_with(vcx, |wb, _| {
            (0..6)
                .filter(|r| wb.state.is_row_hidden(*r))
                .collect::<Vec<u32>>()
        })
    };
    assert_eq!(hidden(vcx), [1, 3, 4]);
    keys(vcx, primary("z"));
    assert!(hidden(vcx).is_empty());
    // A column with no text says so.
    select(&wb, vcx, "C1", "C1");
    vcx.dispatch_action(PickFromList);
    vcx.run_until_parked();
    assert!(wb.read_with(vcx, |wb, _| wb.notice.is_some()));
}
