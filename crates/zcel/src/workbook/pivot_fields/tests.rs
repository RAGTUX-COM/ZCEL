//! Tests for the PivotTable Fields pane (`../pivot_fields.rs`): what a
//! screen reader is told of it, what its controls do to the table, and
//! when it shows.

use gpui::accesskit::Role;
use gpui::{Entity, TestAppContext, Toggled, VisualTestContext, size};
use zcel_core::{Book, CellRange, CellRef, PivotField, PivotSource};

use super::*;
use crate::workbook::a11y_shell::{Access as Seen, seen};
use crate::workbook::key_bindings;

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

/// A workbook in a headless window, its grid with the keyboard: sales
/// in A1:D8 and a pivot table of them at H3 with no fields, the active
/// cell in it.
fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
    vcx.simulate_resize(size(px(1280.), px(800.)));
    vcx.update(|window, cx| {
        wb.update(cx, |wb, cx| {
            let rows = [
                ["Region", "Product", "Qty", "Amount"],
                ["North", "Apples", "3", "10"],
                ["North", "Pears", "7", "20"],
                ["South", "Apples", "1", "5"],
                ["South", "Figs", "4", "8"],
                ["East", "Pears", "2", "12"],
                ["East", "Apples", "5", "30"],
                ["North", "Figs", "6", "7"],
            ];
            let state = &mut wb.state;
            for (r, line) in rows.iter().enumerate() {
                for (c, text) in line.iter().enumerate() {
                    state.select(CellRef::new(r as u32, c as u32), false);
                    state.type_text(text);
                    state.commit();
                }
            }
            let mut pivot = PivotTable::new("PT1", state.sheet(), at("H3"));
            pivot.source = PivotSource {
                sheet: None,
                range: Some(CellRange::new(at("A1"), at("D8"))),
                name: None,
            };
            pivot.fields = rows[0]
                .map(|name| PivotField {
                    name: name.to_owned(),
                    subtotal: true,
                    ..PivotField::default()
                })
                .to_vec();
            let index = state.book.add_pivot_table(pivot);
            state.book.refresh_pivot(index).unwrap();
            state.select(at("H3"), false);
            let focus = wb.focus.clone();
            window.focus(&focus, cx);
            cx.notify();
        });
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
            .map(|a| a.label)
            .collect();
        panic!("no {role:?} named {name}; there are {names:?}")
    })
}

/// The names of the fields in each area: filters, columns, rows, values.
fn areas(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> [Vec<String>; 4] {
    wb.read_with(vcx, |wb, _| {
        let pivot = &wb.state.book.pivot_tables()[0];
        FieldArea::ALL.map(|area| {
            chips(pivot, area)
                .into_iter()
                .map(|c| chip_name(pivot, c))
                .collect()
        })
    })
}

fn shown(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, cell: &str) -> String {
    wb.read_with(vcx, |wb, _| {
        wb.state
            .book
            .display(wb.state.sheet(), at(cell))
            .unwrap_or_default()
    })
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|n| (*n).to_owned()).collect()
}

#[gpui::test]
fn the_pane_shows_with_the_selection_and_leaves_the_grid_the_keyboard(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    // The active cell is in the table: the pane is there, the grid has
    // the keyboard and is not held.
    find(Role::Pane, "PivotTable Fields");
    let grid = wb.update_in(vcx, |wb, window, _| {
        (wb.focus.is_focused(window), wb.is_modal())
    });
    assert_eq!(grid, (true, false));
    // What Excel's pane has, by name.
    find(Role::Button, "Tools");
    find(Role::TextInput, "Type field name to search for");
    let region = find(Role::CheckBox, "Region");
    assert_eq!(region.toggled, Some(Toggled::False));
    for area in ["Filters", "Columns", "Rows", "Values"] {
        find(Role::Group, area);
    }
    assert_eq!(
        find(Role::CheckBox, "Defer Layout Update")
            .shortcut
            .as_deref(),
        Some("Alt+D")
    );
    assert_eq!(find(Role::Button, "Update").disabled, true);
    // Typing in the grid goes to the grid.
    wb.update_in(vcx, |wb, _, cx| wb.apply(cx, |s| s.select(at("F1"), false)));
    vcx.run_until_parked();
    assert!(try_find(Role::Pane, "PivotTable Fields").is_none());
    vcx.simulate_input("x");
    vcx.simulate_keystrokes("enter");
    assert_eq!(shown(&wb, vcx, "F1"), "x");
    // Back in the table it shows again.
    wb.update_in(vcx, |wb, _, cx| wb.apply(cx, |s| s.select(at("H4"), false)));
    vcx.run_until_parked();
    find(Role::Pane, "PivotTable Fields");
    // Closed, it stays closed until Field List shows it.
    wb.update_in(vcx, |wb, window, cx| {
        wb.close_task_pane(PaneId::PivotFields, window, cx);
    });
    vcx.run_until_parked();
    assert!(try_find(Role::Pane, "PivotTable Fields").is_none());
    wb.update_in(vcx, |wb, _, cx| wb.apply(cx, |s| s.select(at("H5"), false)));
    vcx.run_until_parked();
    assert!(try_find(Role::Pane, "PivotTable Fields").is_none());
    wb.update_in(vcx, |wb, window, cx| wb.toggle_field_list(window, cx));
    vcx.run_until_parked();
    find(Role::Pane, "PivotTable Fields");
    wb.update_in(vcx, |wb, window, cx| wb.toggle_field_list(window, cx));
    vcx.run_until_parked();
    assert!(try_find(Role::Pane, "PivotTable Fields").is_none());
}

#[gpui::test]
fn ticks_and_menus_change_the_table_a_step_each(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    for field in [0, 2, 3] {
        wb.update_in(vcx, |wb, _, cx| wb.toggle_listed_field(field, cx));
    }
    vcx.run_until_parked();
    assert_eq!(
        areas(&wb, vcx),
        [
            vec![],
            names(&["Values"]),
            names(&["Region"]),
            names(&["Sum of Qty", "Sum of Amount"])
        ]
    );
    assert_eq!(shown(&wb, vcx, "H4"), "East");
    assert_eq!(shown(&wb, vcx, "J7"), "92");
    // The pane tells what the table has: the ticks, and each area's
    // fields as buttons with menus.
    assert_eq!(find(Role::CheckBox, "Region").toggled, Some(Toggled::True));
    assert_eq!(
        find(Role::CheckBox, "Product").toggled,
        Some(Toggled::False)
    );
    let chip = find(Role::Button, "Sum of Qty");
    assert_eq!(chip.expanded, Some(false));
    find(Role::Button, "\u{03a3} Values");
    // A field's menu: Move to Column Labels on Region.
    wb.update_in(vcx, |wb, _, cx| {
        wb.open_chip_menu(FieldArea::Rows, 0, true, cx);
    });
    vcx.run_until_parked();
    assert_eq!(find(Role::Button, "Region").expanded, Some(true));
    let items: Vec<String> = seen::last_frame()
        .into_iter()
        .filter(|a| a.role == Role::MenuItem)
        .map(|a| a.label.to_string())
        .collect();
    for item in [
        "Move Up",
        "Move to End",
        "Move to Report Filter",
        "Move to Column Labels",
        "Move to Values",
        "Remove Field",
        "Field Settings\u{2026}",
    ] {
        assert!(items.iter().any(|i| i == item), "{item} in {items:?}");
    }
    assert_eq!(find(Role::MenuItem, "Move Up").disabled, true);
    assert_eq!(find(Role::MenuItem, "Move to Row Labels").disabled, true);
    assert_eq!(
        find(Role::MenuItem, "Move to Column Labels").disabled,
        false
    );
    vcx.dispatch_action(MovePivotField {
        area: FieldArea::Rows,
        at: 0,
        change: ChipMove::To(FieldArea::Columns),
    });
    vcx.run_until_parked();
    // It goes last there, after the values.
    assert_eq!(areas(&wb, vcx)[1], names(&["Values", "Region"]));
    assert_eq!(areas(&wb, vcx)[2], Vec::<String>::new());
    // Each change was one step.
    wb.update_in(vcx, |wb, _, cx| wb.apply(cx, |s| s.undo()));
    assert_eq!(areas(&wb, vcx)[2], names(&["Region"]));
    wb.update_in(vcx, |wb, _, cx| wb.apply(cx, |s| s.undo()));
    assert_eq!(areas(&wb, vcx)[3], names(&["Sum of Qty"]));
    // Dropped on an area a field goes there; dragged off, it leaves.
    wb.update_in(vcx, |wb, _, cx| {
        wb.drop_field(Dragged::Field(1), FieldArea::Filters, 0, cx);
        wb.drop_field_off(Dragged::Chip(FieldArea::Rows, 0), cx);
    });
    assert_eq!(
        areas(&wb, vcx),
        [names(&["Product"]), vec![], vec![], names(&["Sum of Qty"])]
    );
}

#[gpui::test]
fn the_keyboard_reaches_the_list_and_space_ticks(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    // F6 from the grid: the pane, on its Tools button.
    wb.update_in(vcx, |wb, window, cx| wb.focus_task_pane(window, cx));
    vcx.run_until_parked();
    assert!(find(Role::Button, "Tools").current);
    // Tab: the search box, then the list, where Down moves and Space
    // ticks.
    vcx.simulate_keystrokes("tab");
    vcx.run_until_parked();
    vcx.simulate_input("o");
    vcx.run_until_parked();
    // "o" is in Region and Product, and in Amount.
    assert!(try_find(Role::CheckBox, "Qty").is_none());
    find(Role::CheckBox, "Product");
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    find(Role::CheckBox, "Qty");
    assert!(wb.update_in(vcx, |wb, window, _| wb.task_pane_has_keyboard(window)));
    vcx.simulate_keystrokes("tab");
    vcx.run_until_parked();
    assert!(find(Role::CheckBox, "Region").current);
    vcx.simulate_keystrokes("down");
    vcx.run_until_parked();
    assert!(find(Role::CheckBox, "Product").current);
    vcx.simulate_keystrokes("space");
    vcx.run_until_parked();
    assert_eq!(areas(&wb, vcx)[2], names(&["Product"]));
    assert_eq!(find(Role::CheckBox, "Product").toggled, Some(Toggled::True));
    // Tab again: the field in the Rows area, a button.
    vcx.simulate_keystrokes("tab");
    vcx.run_until_parked();
    assert!(find(Role::Button, "Product").current);
    // Escape gives the grid the keyboard; the pane stays.
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert!(wb.update_in(vcx, |wb, window, _| wb.focus.is_focused(window)));
    find(Role::Pane, "PivotTable Fields");
}

#[gpui::test]
fn defer_layout_update_holds_changes_for_update(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    wb.update_in(vcx, |wb, _, cx| {
        wb.toggle_defer_layout(cx);
        wb.toggle_listed_field(0, cx);
        wb.toggle_listed_field(2, cx);
    });
    vcx.run_until_parked();
    // The pane shows what is held back; the table has none of it.
    assert_eq!(find(Role::CheckBox, "Region").toggled, Some(Toggled::True));
    find(Role::Button, "Sum of Qty");
    assert_eq!(find(Role::Button, "Update").disabled, false);
    assert!(wb.read_with(vcx, |wb, _| wb.fields_pending()));
    assert_eq!(areas(&wb, vcx)[2], Vec::<String>::new());
    assert_eq!(shown(&wb, vcx, "H4"), "");
    // Update gives the table both changes in one step.
    wb.update_in(vcx, |wb, _, cx| wb.update_fields(cx));
    vcx.run_until_parked();
    assert_eq!(shown(&wb, vcx, "I7"), "28");
    assert!(!wb.read_with(vcx, |wb, _| wb.fields_pending()));
    wb.update_in(vcx, |wb, _, cx| wb.apply(cx, |s| s.undo()));
    assert_eq!(areas(&wb, vcx)[2], Vec::<String>::new());
    assert_eq!(areas(&wb, vcx)[3], Vec::<String>::new());
    // Turning it off gives the table what is held back.
    wb.update_in(vcx, |wb, _, cx| {
        wb.toggle_listed_field(1, cx);
        wb.toggle_defer_layout(cx);
    });
    assert_eq!(areas(&wb, vcx)[2], names(&["Product"]));
}

#[gpui::test]
fn the_tools_menu_lays_the_pane_out_and_orders_the_list(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    wb.update_in(vcx, |wb, _, cx| wb.open_tools_menu(true, cx));
    vcx.run_until_parked();
    assert_eq!(
        find(
            Role::MenuItemCheckBox,
            "Fields Section and Areas Section Stacked"
        )
        .toggled,
        Some(Toggled::True)
    );
    assert_eq!(find(Role::MenuItem, "Expand All").disabled, true);
    vcx.dispatch_action(PivotPaneLayout {
        layout: PaneLayout::FieldsOnly,
    });
    vcx.run_until_parked();
    find(Role::CheckBox, "Region");
    assert!(try_find(Role::Group, "Rows").is_none());
    vcx.dispatch_action(PivotPaneLayout {
        layout: PaneLayout::AreasOneByFour,
    });
    vcx.run_until_parked();
    assert!(try_find(Role::CheckBox, "Region").is_none());
    find(Role::Group, "Rows");
    vcx.dispatch_action(PivotPaneLayout {
        layout: PaneLayout::Stacked,
    });
    vcx.dispatch_action(SortPivotFieldsAZ);
    vcx.run_until_parked();
    let order: Vec<String> = seen::last_frame()
        .into_iter()
        .filter(|a| a.role == Role::CheckBox && a.label != "Defer Layout Update")
        .map(|a| a.label.to_string())
        .collect();
    assert_eq!(order, ["Amount", "Product", "Qty", "Region"]);
}
