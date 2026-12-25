use gpui::accesskit::Role;
use gpui::{Entity, TestAppContext, VisualTestContext};
use zcel_core::{Book, SolverResult};

use super::*;
use crate::workbook::a11y_shell::seen;
use crate::workbook::key_bindings;

const CELLS: [(&str, &str); 7] = [
    ("A1", "1"),
    ("A2", "1"),
    ("B1", "=3*A1+2*A2"),
    ("C1", "=A1+A2"),
    ("C2", "=A1-A2"),
    ("D1", "4"),
    ("D2", "2"),
];

fn open<'a>(
    cx: &'a mut TestAppContext,
    cells: &[(&str, &str)],
) -> (Entity<Workbook>, &'a mut VisualTestContext) {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (at, input) in cells {
        book.set_input(sheet, at.parse().unwrap(), input).unwrap();
    }
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    wb.update(vcx, |wb, cx| {
        wb.update(cx, |s| s.select("B1".parse().unwrap(), false));
    });
    vcx.dispatch_action(OpenSolver);
    vcx.run_until_parked();
    (wb, vcx)
}

fn press(vcx: &mut VisualTestContext, keys: &str) {
    vcx.simulate_keystrokes(keys);
    vcx.run_until_parked();
}

fn point(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, from: &str, to: &str) {
    wb.update_in(vcx, |wb, window, cx| {
        assert!(wb.data_takes_cells());
        wb.point_data_dialog(from.parse().unwrap(), false, window, cx);
        wb.point_data_dialog(to.parse().unwrap(), true, window, cx);
    });
    vcx.run_until_parked();
}

fn shown(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, at: &str) -> String {
    wb.read_with(vcx, |wb, _| {
        wb.state.display(at.parse().unwrap()).unwrap_or_default()
    })
}

fn dialog_open(name: &str) -> bool {
    seen::last_frame()
        .iter()
        .any(|n| n.role == Role::Dialog && n.label == name)
}

fn error(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Option<String> {
    wb.read_with(vcx, |wb, _| match &wb.data_ui.dialog {
        Some(DataDialog::Solver(d)) => d.error.clone(),
        _ => None,
    })
}

fn result(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Option<SolverResult> {
    wb.read_with(vcx, |wb, _| match &wb.data_ui.dialog {
        Some(DataDialog::Solver(d)) => match &d.page {
            Page::Results(r) => Some(r.answer.result),
            _ => None,
        },
        _ => None,
    })
}

/// Fills Solver Parameters with the model of `CELLS` by keys and by
/// pointing, solved by Simplex LP.
fn fill(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) {
    assert!(dialog_open("Solver Parameters"));
    press(vcx, "alt-b");
    point(wb, vcx, "A1", "A2");
    press(vcx, "alt-a");
    assert!(dialog_open("Add Constraint"));
    point(wb, vcx, "C1", "C2");
    press(vcx, "alt-n");
    point(wb, vcx, "D1", "D2");
    press(vcx, "enter");
    assert!(dialog_open("Solver Parameters"));
    wb.update(vcx, |wb, cx| {
        wb.change_solver(cx, |d| d.model.engine = SolverEngine::Simplex);
    });
    vcx.run_until_parked();
}

#[gpui::test]
fn a_model_is_entered_solved_and_kept_as_one_step(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, &CELLS);
    // The objective starts as the active cell; the variables are asked for.
    press(vcx, "enter");
    assert_eq!(
        error(&wb, vcx).as_deref(),
        Some("No Variable Cells were specified.")
    );
    fill(&wb, vcx);
    wb.read_with(vcx, |wb, _| {
        let Some(DataDialog::Solver(d)) = &wb.data_ui.dialog else {
            panic!("closed");
        };
        assert_eq!(d.model.constraints[0].to_string(), "$C$1:$C$2 <= $D$1:$D$2");
    });
    press(vcx, "enter");
    assert!(dialog_open("Solver Results"));
    assert_eq!(result(&wb, vcx), Some(SolverResult::Found));
    // The cells wait for OK.
    assert_eq!(shown(&wb, vcx, "A1"), "1");
    press(vcx, "enter");
    assert!(wb.read_with(vcx, |wb, _| wb.data_ui.dialog.is_none()));
    assert_eq!(shown(&wb, vcx, "A1"), "3");
    assert_eq!(shown(&wb, vcx, "B1"), "11");
    // Opened again, the model is there still.
    vcx.dispatch_action(OpenSolver);
    vcx.run_until_parked();
    assert!(
        seen::last_frame()
            .iter()
            .any(|n| n.label == "$C$1:$C$2 <= $D$1:$D$2")
    );
    press(vcx, "escape");
    wb.update(vcx, |wb, cx| {
        wb.update(cx, |s| {
            s.undo();
            assert!(!s.can_undo());
        });
    });
    assert_eq!(shown(&wb, vcx, "A1"), "1");
}

#[gpui::test]
fn the_values_are_restored_and_reports_and_scenarios_made(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, &CELLS);
    fill(&wb, vcx);
    press(vcx, "enter");
    press(vcx, "alt-s");
    assert!(dialog_open("Save Scenario"));
    press(vcx, "enter");
    assert!(error(&wb, vcx).is_some());
    press(vcx, "b e s t enter");
    assert!(dialog_open("Solver Results"));
    wb.update(vcx, |wb, cx| {
        wb.change_results(cx, |r| r.reports[0].1 = true);
    });
    press(vcx, "alt-r enter");
    assert_eq!(shown(&wb, vcx, "A1"), "1");
    wb.read_with(vcx, |wb, _| {
        let sheets = wb.state.book.sheet_ids();
        assert_eq!(wb.state.book.sheet_name(sheets[0]), "Answer Report 1");
        let scenario = &wb.state.scenarios().list[0];
        assert_eq!((scenario.name.as_str(), scenario.cells.len()), ("best", 2));
    });
}

#[gpui::test]
fn constraints_are_checked_changed_and_deleted(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, &CELLS);
    fill(&wb, vcx);
    press(vcx, "alt-c");
    assert!(dialog_open("Change Constraint"));
    press(vcx, "alt-n");
    press(vcx, "backspace enter");
    assert!(error(&wb, vcx).is_some_and(|e| e.starts_with("Constraint must be")));
    // Integer is for variable cells.
    wb.update(vcx, |wb, cx| {
        wb.change_constraint(cx, |c| c.relation = SolverRelation::Integer);
    });
    press(vcx, "enter");
    assert!(error(&wb, vcx).is_some_and(|e| e.starts_with("Integer, binary")));
    press(vcx, "escape alt-d");
    wb.read_with(vcx, |wb, _| {
        let Some(DataDialog::Solver(d)) = &wb.data_ui.dialog else {
            panic!("closed");
        };
        assert!(d.model.constraints.is_empty());
    });
}

#[gpui::test]
fn options_are_checked_and_kept(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, &CELLS);
    press(vcx, "alt-p");
    assert!(dialog_open("Options"));
    assert!(
        seen::last_frame()
            .iter()
            .any(|n| n.role == Role::TextInput && n.label == "Constraint Precision")
    );
    press(vcx, "x enter");
    assert!(error(&wb, vcx).is_some_and(|e| e.starts_with("Constraint Precision")));
    press(vcx, "alt-p 0 . 0 1 enter");
    press(vcx, "escape");
    wb.read_with(vcx, |wb, _| {
        assert_eq!(wb.state.solver_model().options.precision, 0.01);
    });
}

#[gpui::test]
fn a_model_is_saved_in_cells_and_all_is_reset(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, &CELLS);
    fill(&wb, vcx);
    press(vcx, "alt-l");
    assert!(dialog_open("Load/Save Model"));
    point(&wb, vcx, "F1", "F1");
    press(vcx, "alt-s");
    assert_eq!(shown(&wb, vcx, "F2"), "2");
    press(vcx, "alt-r enter");
    let constraints = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
        wb.read_with(vcx, |wb, _| match &wb.data_ui.dialog {
            Some(DataDialog::Solver(d)) => d.model.constraints.len(),
            _ => panic!("closed"),
        })
    };
    assert_eq!(constraints(&wb, vcx), 0);
    press(vcx, "alt-l");
    point(&wb, vcx, "F1", "F9");
    press(vcx, "alt-l");
    assert!(dialog_open("Solver Parameters"));
    assert_eq!(constraints(&wb, vcx), 1);
}

#[gpui::test]
fn a_run_can_be_stopped(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, &CELLS);
    fill(&wb, vcx);
    // Stopped before its thread has begun.
    wb.update_in(vcx, |wb, window, cx| {
        wb.run_solver(window, cx);
        wb.stop_solver(window, cx);
    });
    vcx.run_until_parked();
    assert_eq!(result(&wb, vcx), Some(SolverResult::Stopped));
    press(vcx, "escape");
    assert_eq!(shown(&wb, vcx, "A1"), "1");
}
