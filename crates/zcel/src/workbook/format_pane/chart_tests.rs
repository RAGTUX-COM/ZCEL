//! The Format pane on the parts of a chart, in a window.

use gpui::{Entity, TestAppContext, VisualTestContext, size};
use zcel_core::chart::ChartType;
use zcel_core::{Book, CellRef};

use super::tests::tab_to;
use super::*;
use crate::workbook::a11y_shell::seen;
use crate::workbook::key_bindings;

fn window(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
    vcx.simulate_resize(size(px(1280.), px(1400.)));
    wb.update_in(vcx, |wb, window, cx| {
        let focus = wb.focus.clone();
        window.focus(&focus, cx);
        wb.update(cx, |s| {
            for (r, row) in ["M N", "Jan 10", "Feb 30"].iter().enumerate() {
                for (c, text) in row.split(' ').enumerate() {
                    s.set_cell(CellRef::new(r as u32, c as u32), text).unwrap();
                }
            }
            s.insert_chart(ChartType::Column).unwrap();
        });
    });
    (wb, vcx)
}

fn select(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, part: Part) {
    wb.update_in(vcx, |wb, _, cx| {
        wb.update(cx, |s| s.select_chart_part(Some(part)))
    });
    vcx.run_until_parked();
}

fn open(vcx: &mut VisualTestContext, page: FormatPage) {
    vcx.dispatch_action(FormatObjectOn { page });
    vcx.run_until_parked();
}

fn named(role: Role, label: &str) -> Access {
    let all = seen::last_frame();
    let found = all
        .iter()
        .find(|a| a.role == role && a.label.as_ref() == label);
    let labels = || -> Vec<_> { all.iter().map(|a| a.label.clone()).collect() };
    found
        .unwrap_or_else(|| panic!("no {label} in {:?}", labels()))
        .clone()
}

fn axis(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> (Option<f64>, Option<String>) {
    wb.read_with(vcx, |wb, _| {
        let (_, chart) = wb.state.selected_chart().unwrap();
        (chart.value_axis.max, chart.value_axis.format.clone())
    })
}

#[gpui::test]
fn the_pane_opens_on_the_options_of_the_part_and_follows_it(cx: &mut TestAppContext) {
    let (wb, vcx) = window(cx);
    select(&wb, vcx, Part::Axis(1));
    open(vcx, FormatPage::Options);
    named(Role::Pane, "Format Axis");
    // The list of the options and its page have the one name.
    assert_eq!(named(Role::Tab, "Axis Options").selected, Some(true));
    named(Role::Tab, "Text Options");
    named(Role::Button, "Tick Marks");
    select(&wb, vcx, Part::Series(0));
    named(Role::Pane, "Format Data Series");
    named(Role::Button, "Series Options");
    // A part without a page of its own shows its fill and line.
    select(&wb, vcx, Part::PlotArea);
    named(Role::Pane, "Format Plot Area");
    named(Role::Button, "Border");
}

#[gpui::test]
fn the_size_is_that_of_the_whole_chart(cx: &mut TestAppContext) {
    let (wb, vcx) = window(cx);
    select(&wb, vcx, Part::Legend);
    open(vcx, FormatPage::Size);
    named(Role::Pane, "Format Chart Area");
    assert_eq!(named(Role::Tab, "Size & Properties").selected, Some(true));
    let part = wb.read_with(vcx, |wb, _| wb.state.chart_part());
    assert_eq!(part, Some(Part::ChartArea));
}

#[gpui::test]
fn a_bound_and_a_format_are_typed_into_the_pane(cx: &mut TestAppContext) {
    let (wb, vcx) = window(cx);
    select(&wb, vcx, Part::Axis(1));
    open(vcx, FormatPage::Options);
    let enter = |vcx: &mut VisualTestContext, text: &str| {
        vcx.simulate_input(text);
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
    };
    tab_to(vcx, Role::SpinButton, "Maximum");
    enter(vcx, "50");
    assert_eq!(axis(&wb, vcx).0, Some(50.));
    tab_to(vcx, Role::Button, "Number");
    enter(vcx, "");
    tab_to(vcx, Role::TextInput, "Format Code");
    enter(vcx, "0.0");
    assert_eq!(axis(&wb, vcx).1.as_deref(), Some("0.0"));
    // What was typed for a part is set on it, though another is selected
    // before it is done.
    vcx.simulate_input("0.00");
    select(&wb, vcx, Part::Axis(0));
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    let (part, names) = wb.read_with(vcx, |wb, _| {
        let (_, chart) = wb.state.selected_chart().unwrap();
        (wb.state.chart_part(), chart.category_axis.format.clone())
    });
    assert_eq!((part, names), (Some(Part::Axis(0)), None));
    assert_eq!(axis(&wb, vcx), (Some(50.), Some("0.00".into())));
    // Each is one step.
    wb.update_in(vcx, |wb, _, cx| {
        wb.update(cx, |s| {
            s.undo();
        })
    });
    assert_eq!(axis(&wb, vcx), (Some(50.), Some("0.0".into())));
}
