use gpui::{Entity, TestAppContext, VisualTestContext, size};
use zcel_core::Book;
use zcel_core::shape::gallery::by_label;

use super::*;
use crate::state::Rect;
use crate::workbook::a11y_shell::seen;
use crate::workbook::key_bindings;

fn window(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
    vcx.simulate_resize(size(px(1280.), px(1000.)));
    wb.update_in(vcx, |wb, window, cx| {
        let focus = wb.focus.clone();
        window.focus(&focus, cx);
        wb.update(cx, |s| {
            let rect = Rect {
                x: 20.,
                y: 40.,
                w: 96.,
                h: 48.,
            };
            s.insert_shape(by_label("Rectangle").unwrap(), rect, (false, false));
        });
    });
    (wb, vcx)
}

fn open(vcx: &mut VisualTestContext, page: FormatPage) {
    vcx.dispatch_action(FormatObjectOn { page });
    vcx.run_until_parked();
}

/// The controls of the last frame with this role.
fn of(role: Role) -> Vec<Access> {
    let mut all = seen::last_frame();
    all.retain(|a| a.role == role);
    all
}

fn named(role: Role, label: &str) -> Access {
    let all = of(role);
    let found = all.iter().find(|a| a.label.as_ref() == label);
    found
        .unwrap_or_else(|| panic!("no {label} in {all:?}"))
        .clone()
}

/// Tab until the control called `label` has the keyboard.
pub(super) fn tab_to(vcx: &mut VisualTestContext, role: Role, label: &str) {
    for _ in 0..60 {
        let on = seen::last_frame()
            .iter()
            .any(|a| a.current && a.role == role && a.label.as_ref() == label);
        if on {
            return;
        }
        vcx.simulate_keystrokes("tab");
        vcx.run_until_parked();
    }
    panic!("Tab does not come to {label}");
}

#[gpui::test]
fn the_key_for_a_format_is_the_selected_objects(cx: &mut TestAppContext) {
    let (wb, vcx) = window(cx);
    vcx.simulate_keystrokes(crate::workbook::primary("1"));
    vcx.run_until_parked();
    named(Role::Pane, "Format Shape");
    wb.read_with(vcx, |wb, _| assert!(!wb.is_modal()));
}

#[gpui::test]
fn the_pane_has_excels_tabs_pages_and_sections(cx: &mut TestAppContext) {
    let (wb, vcx) = window(cx);
    open(vcx, FormatPage::FillLine);
    named(Role::Pane, "Format Shape");
    let tabs: Vec<_> = of(Role::Tab).iter().map(|a| a.label.to_string()).collect();
    for name in [
        "Shape Options",
        "Text Options",
        "Fill & Line",
        "Effects",
        "Size & Properties",
    ] {
        assert!(tabs.iter().any(|t| t == name), "{name} in {tabs:?}");
    }
    assert_eq!(named(Role::Tab, "Fill & Line").selected, Some(true));
    assert_eq!(named(Role::Button, "Fill").expanded, Some(true));
    assert_eq!(named(Role::Button, "Line").expanded, Some(false));
    assert_eq!(named(Role::RadioButton, "Solid fill").label, "Solid fill");
    // A section opens with Enter, and is open when the page is again.
    tab_to(vcx, Role::Button, "Line");
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert_eq!(named(Role::Button, "Line").expanded, Some(true));
    named(Role::SpinButton, "Width");
    open(vcx, FormatPage::Size);
    assert_eq!(named(Role::Button, "Size").expanded, Some(true));
    open(vcx, FormatPage::FillLine);
    assert_eq!(named(Role::Button, "Line").expanded, Some(true));
    // With the cells selected its controls are off.
    wb.update_in(vcx, |wb, _, cx| wb.update(cx, |s| s.select_drawing(None)));
    vcx.run_until_parked();
    assert!(named(Role::RadioButton, "Solid fill").disabled);
}

#[gpui::test]
fn a_number_is_typed_stepped_and_taken_back(cx: &mut TestAppContext) {
    let (wb, vcx) = window(cx);
    open(vcx, FormatPage::Size);
    tab_to(vcx, Role::SpinButton, "Height");
    vcx.simulate_input("2");
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    let height = || named(Role::SpinButton, "Height").value.unwrap();
    assert_eq!(height(), "2\"");
    vcx.simulate_keystrokes("up");
    vcx.run_until_parked();
    assert_eq!(height(), "2.1\"");
    // Tab sets it too, and goes on to the next box.
    vcx.simulate_input("1");
    vcx.simulate_keystrokes("tab");
    vcx.run_until_parked();
    assert_eq!(height(), "1\"");
    assert!(named(Role::SpinButton, "Width").current);
    // Escape takes back what is typed; a second one leaves the pane.
    vcx.simulate_input("7");
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert_eq!(named(Role::SpinButton, "Width").value.unwrap(), "1\"");
    assert!(wb.update_in(vcx, |wb, window, _| wb.task_pane_has_keyboard(window)));
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert!(!wb.update_in(vcx, |wb, window, _| wb.task_pane_has_keyboard(window)));
    // Three numbers, three steps.
    wb.update_in(vcx, |wb, _, cx| {
        wb.update(cx, |s| {
            for _ in 0..3 {
                s.undo();
            }
        });
    });
    vcx.run_until_parked();
    assert_eq!(height(), "0.5\"");
}

#[gpui::test]
fn choices_are_made_with_the_keyboard(cx: &mut TestAppContext) {
    let (_wb, vcx) = window(cx);
    open(vcx, FormatPage::FillLine);
    tab_to(vcx, Role::RadioButton, "Solid fill");
    vcx.simulate_keystrokes("down");
    vcx.run_until_parked();
    assert!(named(Role::RadioButton, "Gradient fill").toggled.is_some());
    named(Role::RadioGroup, "Gradient stops");
    named(Role::SpinButton, "Brightness");
    named(Role::Slider, "Position");
    tab_to(vcx, Role::ComboBox, "Type");
    vcx.simulate_keystrokes("down");
    vcx.run_until_parked();
    assert_eq!(named(Role::ComboBox, "Type").value.unwrap(), "Radial");
    assert!(named(Role::SpinButton, "Angle").disabled);
}

/// Every page is drawn with its sections open, each control named and with
/// what it shows, and nothing it draws has a panic in it.
#[gpui::test]
fn every_page_is_drawn_whole(cx: &mut TestAppContext) {
    let (wb, vcx) = window(cx);
    let pages = [
        FormatPage::FillLine,
        FormatPage::Effects,
        FormatPage::Size,
        FormatPage::TextFill,
        FormatPage::TextEffects,
        FormatPage::TextBox,
    ];
    for page in pages {
        wb.update_in(vcx, |wb, _, _| {
            let ui = &mut wb.task_panes.format;
            let sections = wb.state.format_sections(page, &ui.memory);
            ui.turned
                .extend(sections.iter().skip(1).map(|s| (page, s.title)));
        });
        open(vcx, page);
        for section in wb.update_in(vcx, |wb, _, _| {
            wb.state.format_sections(page, &wb.task_panes.format.memory)
        }) {
            assert_eq!(named(Role::Button, section.title).expanded, Some(true));
        }
        for access in seen::last_frame() {
            assert!(!access.label.is_empty(), "{page:?}: {access:?}");
        }
    }
}

/// A number typed and not yet set when another object is selected is set
/// for the object it was typed for, as Excel does, and not let go of.
#[gpui::test]
fn a_number_typed_is_set_for_its_object_when_another_is_selected(cx: &mut TestAppContext) {
    let (wb, vcx) = window(cx);
    let first = wb.read_with(vcx, |wb, _| wb.state.selected_drawings()[0]);
    wb.update_in(vcx, |wb, _, cx| {
        wb.update(cx, |s| {
            let rect = Rect {
                x: 220.,
                y: 40.,
                w: 96.,
                h: 48.,
            };
            s.insert_shape(by_label("Oval").unwrap(), rect, (false, false));
            s.select_drawing(Some(first));
        });
    });
    open(vcx, FormatPage::Size);
    tab_to(vcx, Role::SpinButton, "Height");
    vcx.simulate_input("2");
    // A press on the other object: it is selected, and the grid has the
    // keyboard.
    let other = wb.update_in(vcx, |wb, window, cx| {
        let other = wb.state.drawings().map(|d| d.id).find(|id| *id != first);
        wb.update(cx, |s| s.select_drawing(other));
        let focus = wb.focus.clone();
        window.focus(&focus, cx);
        other.unwrap()
    });
    vcx.run_until_parked();
    wb.read_with(vcx, |wb, _| {
        assert_eq!(wb.state.selected_drawings(), [other]);
        let height = |id| {
            let drawing = wb.state.book.drawing(wb.state.sheet(), id).unwrap();
            wb.state.anchor_rect(&drawing.anchor).h
        };
        assert_eq!((height(first), height(other)), (192., 48.));
    });
    // One step, which takes it back.
    wb.update_in(vcx, |wb, _, cx| wb.update(cx, |s| s.undo()));
    wb.read_with(vcx, |wb, _| {
        let drawing = wb.state.book.drawing(wb.state.sheet(), first).unwrap();
        assert_eq!(wb.state.anchor_rect(&drawing.anchor).h, 48.);
    });
}
