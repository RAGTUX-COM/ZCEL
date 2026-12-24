use gpui::TestAppContext;
use zcel_core::Book;

use super::*;
use crate::ribbon::facts::{self as st, Facts};
use crate::state::GridState;
use crate::workbook::key_bindings;
use crate::workbook::windows::NewWindowOnBook;

/// Where Excel 365 put its windows on a screen of 3840 by 2076 free
/// pixels at 175%, the active window first.
#[test]
fn windows_go_where_excel_puts_them() {
    let area = Place {
        x: 0,
        y: 0,
        w: 3840,
        h: 2076,
    };
    let check = |how, places: &[(i32, i32, i32, i32)]| {
        let ours: Vec<_> = arranged(how, area, places.len(), 1.75)
            .into_iter()
            .map(|p| (p.x, p.y, p.w, p.h))
            .collect();
        assert_eq!(ours, places, "{how:?} of {}", places.len());
    };
    use Arrangement::{Cascade, Horizontal, Tiled, Vertical};
    for how in [Tiled, Horizontal, Vertical, Cascade] {
        check(how, &[(-1, -1, 3842, 2078)]);
    }
    check(
        Tiled,
        &[
            (-1, -1, 1920, 2078),
            (1919, -1, 1922, 1039),
            (1919, 1038, 1922, 1039),
        ],
    );
    check(
        Tiled,
        &[
            (-1, -1, 1280, 2078),
            (1279, -1, 1280, 1039),
            (1279, 1038, 1280, 1039),
            (2559, -1, 1282, 1039),
            (2559, 1038, 1282, 1039),
        ],
    );
    check(Tiled, &[(-1, -1, 1920, 2078), (1919, -1, 1922, 2078)]);
    check(Horizontal, &[(-1, -1, 3842, 1038), (-1, 1037, 3842, 1040)]);
    check(
        Horizontal,
        &[
            (-1, -1, 3842, 415),
            (-1, 414, 3842, 415),
            (-1, 829, 3842, 415),
            (-1, 1244, 3842, 415),
            (-1, 1659, 3842, 418),
        ],
    );
    check(
        Vertical,
        &[
            (-1, -1, 960, 2078),
            (959, -1, 960, 2078),
            (1919, -1, 960, 2078),
            (2879, -1, 962, 2078),
        ],
    );
    check(
        Cascade,
        &[
            (69, 79, 3772, 1998),
            (34, 39, 3772, 1998),
            (-1, -1, 3772, 1998),
        ],
    );
}

#[test]
fn a_cascade_of_many_windows_stays_on_the_screen() {
    let area = Place {
        x: 0,
        y: 0,
        w: 1280,
        h: 700,
    };
    for p in arranged(Arrangement::Cascade, area, 60, 1.) {
        assert!(p.w > 600 && p.h > 300, "{p:?}");
        assert!(p.x + p.w <= 1281 && p.y + p.h <= 701, "{p:?}");
    }
}

/// A window on a book of its own, the workbook's keys bound.
fn window(cx: &mut TestAppContext) -> WindowHandle<Workbook> {
    let handle = cx.add_window(|window, cx| {
        let wb = Workbook::new(Book::new(), None, None, cx);
        window.focus(&wb.focus, cx);
        wb
    });
    activate(handle, cx);
    handle
}

fn activate(handle: WindowHandle<Workbook>, cx: &mut TestAppContext) {
    handle
        .update(cx, |_, window, cx| {
            window.activate_window();
            cx.notify();
        })
        .unwrap();
    cx.run_until_parked();
}

fn run(handle: WindowHandle<Workbook>, action: impl gpui::Action, cx: &mut TestAppContext) {
    handle
        .update(cx, |_, window, cx| {
            window.dispatch_action(Box::new(action), cx);
        })
        .unwrap();
    cx.run_until_parked();
}

fn facts(handle: WindowHandle<Workbook>, cx: &mut TestAppContext) -> Facts {
    handle
        .update(cx, |_, _, cx| cx.notify())
        .and_then(|()| {
            cx.run_until_parked();
            handle.read_with(cx, |wb, _| Facts {
                windows: wb.window_facts.clone(),
                ..Facts::default()
            })
        })
        .unwrap()
}

fn put(cx: &mut TestAppContext) -> Vec<WindowId> {
    cx.update(|cx| {
        let put = &cx.default_global::<Desk>().put;
        put.iter().map(|(w, _)| *w).collect()
    })
}

#[gpui::test]
fn arrange_all_takes_the_windows_by_last_use(cx: &mut TestAppContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let one = window(cx);
    let two = window(cx);
    let three = window(cx);
    activate(one, cx);
    run(one, ArrangeAll, cx);
    cx.simulate_keystrokes(one.into(), "alt-c enter");
    cx.run_until_parked();
    let ids = [one, three, two].map(|w| w.window_id());
    assert_eq!(put(cx), ids);
    let front = cx.update(|cx| cx.default_global::<Desk>().put[0].1);
    assert_eq!((front.x, front.y), (39, 45), "the active one is in front");
    // Only the windows of this book.
    run(one, ArrangeAll, cx);
    cx.simulate_keystrokes(one.into(), "alt-w enter");
    cx.run_until_parked();
    assert_eq!(put(cx), [one.window_id()]);
}

#[gpui::test]
fn a_window_is_hidden_and_unhidden(cx: &mut TestAppContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let one = window(cx);
    let two = window(cx);
    assert!(st::place_windows(&facts(two, cx)).enabled);
    assert!(!st::unhide_window(&facts(two, cx)).enabled);
    run(two, HideWindow, cx);
    let after = facts(one, cx);
    assert!(st::unhide_window(&after).enabled);
    assert!(!st::side_by_side(&after).enabled, "one window is left");
    assert_eq!(after.windows.shown.len(), 1);
    // A hidden window is not arranged.
    run(one, ArrangeAll, cx);
    cx.simulate_keystrokes(one.into(), "enter");
    cx.run_until_parked();
    assert_eq!(put(cx), [one.window_id()]);
    run(one, UnhideWindow, cx);
    let listed = one
        .read_with(cx, |wb, _| match &wb.forms.dialog {
            Some(Form::PickWindow(d)) => d.windows.iter().map(|(_, w)| *w).collect(),
            _ => Vec::new(),
        })
        .unwrap();
    assert_eq!(listed, [two]);
    cx.simulate_keystrokes(one.into(), "enter");
    cx.run_until_parked();
    assert_eq!(facts(one, cx).windows.shown.len(), 2);

    // Hiding the last one leaves an empty workbook to unhide from.
    run(one, HideWindow, cx);
    run(two, HideWindow, cx);
    let open = cx.update(|cx| workbooks(cx));
    assert_eq!(open.len(), 3);
    assert!(cx.update(|cx| is_hidden(one, cx) && is_hidden(two, cx)));
    assert!(st::unhide_window(&facts(open[2], cx)).enabled);
}

#[gpui::test]
fn two_windows_side_by_side_scroll_together(cx: &mut TestAppContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let one = window(cx);
    assert!(!st::side_by_side(&facts(one, cx)).enabled);
    run(one, NewWindowOnBook, cx);
    let two = cx.update(|cx| workbooks(cx))[1];
    activate(two, cx);
    run(two, ViewSideBySide, cx);
    assert_eq!(put(cx), [two, one].map(|w| w.window_id()));
    let now = facts(two, cx);
    assert_eq!(st::side_by_side(&now).toggled, Some(true));
    assert_eq!(st::scroll_together(&now).toggled, Some(true));
    let scroll = |w: WindowHandle<Workbook>, row: u32, cx: &mut TestAppContext| {
        w.update(cx, |wb, _, cx| {
            wb.state.scroll_to(Axis::Rows, row);
            cx.notify();
        })
        .unwrap();
        cx.run_until_parked();
    };
    let top = |w: WindowHandle<Workbook>, cx: &mut TestAppContext| {
        w.read_with(cx, |wb, _| wb.state.origin().row).unwrap()
    };
    scroll(two, 10, cx);
    assert_eq!(top(one, cx), 10);
    scroll(one, 4, cx);
    assert_eq!(top(two, cx), 4);
    // The zoom goes with it.
    two.update(cx, |wb, _, cx| wb.update(cx, |s| s.set_zoom(0.5)))
        .unwrap();
    cx.run_until_parked();
    assert_eq!(one.read_with(cx, |wb, _| wb.state.zoom()).unwrap(), 0.5);
    // Without Synchronous Scrolling they part, and switching it on again
    // moves neither until one is scrolled.
    run(two, SynchronousScrolling, cx);
    scroll(two, 30, cx);
    assert_eq!(top(one, cx), 4);
    run(two, SynchronousScrolling, cx);
    assert_eq!((top(one, cx), top(two, cx)), (4, 30));
    // They stay as far apart as they were then, and are again after the
    // top of the sheet stopped one of them, as in Excel.
    scroll(two, 45, cx);
    assert_eq!(top(one, cx), 19);
    scroll(two, 10, cx);
    assert_eq!(top(one, cx), 0);
    scroll(two, 45, cx);
    assert_eq!(top(one, cx), 19);
    scroll(one, 20, cx);
    assert_eq!(top(two, cx), 46);
    // Reset puts the active one on top.
    run(one, ResetWindowPosition, cx);
    assert_eq!(put(cx), [one, two].map(|w| w.window_id()));
    run(one, ViewSideBySide, cx);
    let now = facts(one, cx);
    assert_eq!(st::side_by_side(&now).toggled, Some(false));
    assert!(!st::scroll_together(&now).enabled);
    // Closing one of a pair ends it too.
    run(one, ViewSideBySide, cx);
    two.update(cx, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    cx.update(window_closed);
    assert!(!facts(one, cx).windows.paired);
}

/// Each window's ribbon names the others without making their workbooks
/// its own: what one does later is done in its own window.
#[gpui::test]
fn a_workbook_keeps_its_window(cx: &mut TestAppContext) {
    let one = window(cx);
    let two = window(cx);
    activate(one, cx);
    for handle in [one, two] {
        assert_eq!(facts(handle, cx).windows.shown.len(), 2);
        let own = handle.root(cx).unwrap().entity_id();
        let found =
            cx.update(|cx| cx.with_window(own, |window, _| window.window_handle().window_id()));
        assert_eq!(found, Some(handle.window_id()));
    }
}

#[gpui::test]
fn a_book_read_again_is_in_both_windows(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("zcel-read-again-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Book.xlsx");
    let write = |input: &str| {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, CellRef::new(0, 0), input).unwrap();
        zcel_io::save_as(&book, sheet, &path, None).unwrap();
    };
    write("1");
    let one = window(cx);
    let read = |cx: &mut TestAppContext| {
        one.update(cx, |wb, window, cx| {
            wb.load_in_place(path.clone(), window, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    read(cx);
    run(one, NewWindowOnBook, cx);
    let two = cx.update(|cx| workbooks(cx))[1];
    // Neither was edited, so only that it was read tells them apart.
    write("2");
    read(cx);
    let shown = |w: WindowHandle<Workbook>, cx: &mut TestAppContext| {
        w.read_with(cx, |wb, _| {
            assert!(!wb.is_dirty());
            wb.state.display(CellRef::new(0, 0))
        })
        .unwrap()
    };
    assert_eq!(shown(one, cx).as_deref(), Some("2"));
    assert_eq!(shown(two, cx).as_deref(), Some("2"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn hiding_a_window_enters_what_is_typed_in_it(cx: &mut TestAppContext) {
    let one = window(cx);
    run(one, NewWindowOnBook, cx);
    let two = cx.update(|cx| workbooks(cx))[1];
    activate(two, cx);
    let type_text = |text: &'static str, cx: &mut TestAppContext| {
        two.update(cx, |wb, _, cx| wb.apply(cx, |s| s.type_text(text)))
            .unwrap();
    };
    // What cannot be entered keeps the window to be corrected in.
    type_text("=1+", cx);
    run(two, HideWindow, cx);
    assert!(!cx.update(|cx| is_hidden(two, cx)));
    two.update(cx, |wb, _, cx| wb.apply(cx, GridState::cancel))
        .unwrap();
    type_text("7", cx);
    run(two, HideWindow, cx);
    assert!(cx.update(|cx| is_hidden(two, cx)));
    let shown = one
        .read_with(cx, |wb, _| wb.state.display(CellRef::new(0, 0)))
        .unwrap();
    assert_eq!(shown.as_deref(), Some("7"));
}

#[gpui::test]
fn a_save_from_the_second_window_keeps_the_view_of_the_first(cx: &mut TestAppContext) {
    let one = window(cx);
    run(one, NewWindowOnBook, cx);
    let two = cx.update(|cx| workbooks(cx))[1];
    one.update(cx, |wb, _, cx| wb.update(cx, |s| s.set_zoom(0.7)))
        .unwrap();
    two.update(cx, |wb, _, cx| {
        wb.update(cx, |s| {
            s.toggle_headings();
            s.type_text("7");
            s.confirm(true);
        });
        let book = wb.book_to_save(cx);
        let sheet = book.first_sheet();
        assert_eq!(book.sheet_zoom(sheet), Some(70));
        assert!(book.show_headings(sheet));
        assert!(book.get(sheet, CellRef::new(0, 0)).is_some());
        assert!(!wb.state.show_headings());
    })
    .unwrap();
}
