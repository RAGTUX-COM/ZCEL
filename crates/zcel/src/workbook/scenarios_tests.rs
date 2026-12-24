use gpui::accesskit::Role;
use gpui::{Entity, TestAppContext, VisualTestContext};
use zcel_core::{Book, CellRef};

use super::*;
use crate::workbook::a11y_shell::seen;
use crate::workbook::key_bindings;

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn press(vcx: &mut VisualTestContext, keys: &str) {
    vcx.simulate_keystrokes(keys);
    vcx.run_until_parked();
}

/// What the last frame has of `role`, disabled or not as asked.
fn names(role: Role, disabled: bool) -> Vec<String> {
    seen::last_frame()
        .iter()
        .filter(|n| n.role == role && n.disabled == disabled)
        .map(|n| n.label.to_string())
        .collect()
}

fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (cell, input) in [("B1", "10"), ("B2", "5"), ("B3", "=B1*B2")] {
        book.set_input(sheet, at(cell), input).unwrap();
    }
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    vcx.dispatch_action(ScenarioManager);
    vcx.run_until_parked();
    (wb, vcx)
}

fn text(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, cell: &str) -> String {
    wb.read_with(vcx, |wb, _| wb.state.display(at(cell)).unwrap_or_default())
}

#[gpui::test]
fn scenarios_are_added_shown_edited_and_summarised_by_keyboard(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    let greyed = names(Role::Button, true);
    let ours = ["Delete", "Edit...", "Summary...", "Show"].map(str::to_owned);
    assert!(greyed.windows(4).any(|w| w == ours));

    // Add: a name, cells pointed at, then their values.
    press(vcx, "alt-a");
    press(vcx, "enter");
    wb.update(vcx, |wb, _| {
        assert!(wb.scenario_form().unwrap().error.is_some());
        assert!(!wb.data_takes_cells(), "the name takes none");
    });
    press(vcx, "b e s t alt-c");
    wb.update_in(vcx, |wb, window, cx| {
        assert!(wb.data_takes_cells());
        wb.point_data_dialog(at("B1"), false, window, cx);
        wb.point_data_dialog(at("B2"), true, window, cx);
    });
    press(vcx, "enter");
    let boxes = names(Role::TextInput, false);
    assert!(
        boxes.contains(&"$B$1".to_owned()) && boxes.contains(&"$B$2".to_owned()),
        "{boxes:?}"
    );
    // The first starts with what the cell holds; Tab goes to the next.
    press(vcx, "2 0 tab 6 alt-a");
    press(vcx, "w o r s t alt-c b 1 enter");
    press(vcx, "1 enter");
    assert_eq!(names(Role::ListBoxOption, false), ["best", "worst"]);

    // Enter shows the one chosen: the one just added.
    press(vcx, "enter");
    assert_eq!(text(&wb, vcx, "B3"), "5");
    wb.update(vcx, |wb, cx| {
        wb.change_scenarios(cx, |d| d.picked = Some(0));
    });
    press(vcx, "alt-s");
    assert_eq!(text(&wb, vcx, "B3"), "120");

    // Edit starts with what it has, and its comment says so.
    press(vcx, "alt-e");
    wb.update(vcx, |wb, _| {
        let form = wb.scenario_form().unwrap();
        let Page::Edit(e) = &form.page else {
            panic!("not editing");
        };
        assert_eq!(e.cells.text(), "$B$1:$B$2");
        let comment = e.comment.text();
        assert!(comment.starts_with("Created by ") && comment.contains("\nModified by "));
    });
    press(vcx, "enter");
    press(vcx, "3 0 enter");
    press(vcx, "enter");
    assert_eq!(text(&wb, vcx, "B3"), "180");

    // Summary: the PivotTable report is greyed, and its sheet shows.
    press(vcx, "alt-u");
    assert_eq!(
        names(Role::RadioButton, true),
        ["Scenario PivotTable report"]
    );
    press(vcx, "b 3 enter");
    wb.read_with(vcx, |wb, _| {
        assert!(wb.data_ui.dialog.is_none());
        let sheet = wb.state.sheet();
        assert_eq!(wb.state.book.sheet_name(sheet), "Scenario Summary");
    });
    let row = ["D9", "E9", "F9"].map(|c| text(&wb, vcx, c));
    assert_eq!(row, ["180", "180", "6"]);
}

#[gpui::test]
fn scenarios_are_merged_and_deleted_and_escape_goes_back(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    press(vcx, "alt-a o n e alt-c b 1 enter");
    press(vcx, "7 enter escape");
    wb.update(vcx, |wb, cx| {
        assert!(wb.data_ui.dialog.is_none());
        wb.update(cx, |s| s.add_sheet());
    });
    vcx.dispatch_action(ScenarioManager);
    vcx.run_until_parked();
    assert!(names(Role::ListBoxOption, false).is_empty());
    press(vcx, "alt-m");
    assert_eq!(names(Role::ListBoxOption, false), ["Sheet1"]);
    // Escape leaves Merge for the list.
    press(vcx, "escape");
    assert!(names(Role::Dialog, false).contains(&"Scenario Manager".to_owned()));
    press(vcx, "alt-m");
    press(vcx, "enter");
    assert_eq!(names(Role::ListBoxOption, false), ["one"]);
    press(vcx, "alt-d");
    assert!(names(Role::ListBoxOption, false).is_empty());
    press(vcx, "escape");
    wb.update(vcx, |wb, cx| wb.update(cx, |s| s.undo()));
    wb.read_with(vcx, |wb, _| {
        assert_eq!(wb.state.scenarios().list[0].cells, [(at("B1"), "7".into())]);
    });
}
