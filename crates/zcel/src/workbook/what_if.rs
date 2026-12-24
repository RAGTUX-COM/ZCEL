//! Data > What-If Analysis: the Goal Seek dialog, the status it ends
//! with, and the Data Table dialog. The grid does the work
//! (`state/what_if.rs`). While one that asks for cells is open the grid
//! can be pressed, and the cell pressed goes into the current box.

use gpui::{Context, Div, MenuItem, SharedString, Stateful, Window, actions, div, prelude::*, px};
use zcel_core::{CellRef, CellValue, TextBuffer};

use super::dialog_field::{error_line, labelled, row};
use super::forms::Form;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, dialog};
use crate::state::GoalSeekRefusal;

actions!(zcel, [GoalSeek, DataTable]);

const GOAL_W: f32 = 270.;
const TABLE_W: f32 = 290.;
const FIELD_W: f32 = 110.;

/// What Excel says of a target that is no number.
const NOT_A_NUMBER: &str =
    "Your entry cannot be used. An integer or decimal number may be required.";

/// The boxes of Goal Seek.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goal {
    Set,
    To,
    By,
}

pub(super) struct GoalSeekDialog {
    set: TextBuffer,
    to: TextBuffer,
    by: TextBuffer,
    field: Goal,
    error: Option<String>,
}

impl GoalSeekDialog {
    pub(super) fn buffer(&mut self) -> &mut TextBuffer {
        match self.field {
            Goal::Set => &mut self.set,
            Goal::To => &mut self.to,
            Goal::By => &mut self.by,
        }
    }

    pub(super) fn buffer_ref(&self) -> &TextBuffer {
        match self.field {
            Goal::Set => &self.set,
            Goal::To => &self.to,
            Goal::By => &self.by,
        }
    }

    fn refuse(&mut self, field: Goal, error: String) {
        self.field = field;
        self.error = Some(error);
        self.buffer().select_all();
    }
}

/// How a Goal Seek ended: the value found is in its cell already, and
/// Cancel takes it out again.
pub(super) struct GoalStatus {
    cell: CellRef,
    found: bool,
    target: f64,
    current: String,
}

pub(super) struct DataTableDialog {
    row: TextBuffer,
    col: TextBuffer,
    /// Whether the column's box is the current one.
    in_col: bool,
    error: Option<String>,
}

impl DataTableDialog {
    pub(super) fn buffer(&mut self) -> &mut TextBuffer {
        if self.in_col {
            &mut self.col
        } else {
            &mut self.row
        }
    }

    pub(super) fn buffer_ref(&self) -> &TextBuffer {
        if self.in_col { &self.col } else { &self.row }
    }
}

/// The What-If Analysis button's list.
pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::action(
            "Scenario Manager\u{2026}",
            super::scenarios::ScenarioManager,
        ),
        MenuItem::action("Goal Seek\u{2026}", GoalSeek),
        MenuItem::action("Data Table\u{2026}", DataTable),
    ]
}

fn absolute(at: CellRef) -> String {
    format!("${}${}", zcel_core::column_name(at.col), at.row + 1)
}

impl Workbook {
    pub(super) fn on_what_if_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &GoalSeek, window, cx| {
            let mut set = TextBuffer::new(this.state.active().to_string());
            set.select_all();
            let form = Form::GoalSeek(GoalSeekDialog {
                set,
                to: TextBuffer::default(),
                by: TextBuffer::default(),
                field: Goal::Set,
                error: None,
            });
            this.open_form(form, window, cx);
        }))
        .on_action(cx.listener(|this, _: &DataTable, window, cx| {
            let form = Form::DataTable(DataTableDialog {
                row: TextBuffer::default(),
                col: TextBuffer::default(),
                in_col: false,
                error: None,
            });
            this.open_form(form, window, cx);
        }))
    }

    /// Whether a press on the grid writes a cell into the dialog open.
    pub(super) fn what_if_takes_cells(&self) -> bool {
        matches!(
            &self.forms.dialog,
            Some(Form::GoalSeek(_) | Form::DataTable(_) | Form::Control(_))
        )
    }

    /// A press on `cell` while such a dialog is open. The value to reach
    /// is typed, so it takes no cell.
    pub(super) fn point_what_if(
        &mut self,
        cell: CellRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.point_format_control(cell, cx);
        let text = TextBuffer::new(absolute(cell));
        match &mut self.forms.dialog {
            Some(Form::GoalSeek(d)) if d.field != Goal::To => {
                d.error = None;
                *d.buffer() = text;
            }
            Some(Form::DataTable(d)) => {
                d.error = None;
                *d.buffer() = text;
            }
            _ => {}
        }
        self.dialog_keys.enter_field();
        window.focus(&self.forms.focus, cx);
        cx.notify();
    }

    /// OK in Goal Seek: seeks, and shows how it ended.
    fn apply_goal_seek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let system = self.state.book.date_system();
        let Some(Form::GoalSeek(d)) = &mut self.forms.dialog else {
            return;
        };
        let target = match CellValue::parse_input_in(d.to.text().trim(), system) {
            Some((CellValue::Number(n), _)) => n,
            _ => {
                d.refuse(Goal::To, NOT_A_NUMBER.to_owned());
                cx.notify();
                return;
            }
        };
        let (set, by) = (d.set.text().to_owned(), d.by.text().to_owned());
        let mut ended = Ok(None);
        self.apply(cx, |s| ended = s.goal_seek(&set, target, &by));
        match ended {
            Err(refusal) => {
                if let Some(Form::GoalSeek(d)) = &mut self.forms.dialog {
                    match refusal {
                        GoalSeekRefusal::SetCell(e) => d.refuse(Goal::Set, e),
                        GoalSeekRefusal::ChangingCell(e) => d.refuse(Goal::By, e),
                    }
                }
                cx.notify();
            }
            // The sheet did not allow it, and says so itself.
            Ok(None) => self.close_form(window, cx),
            Ok(Some((cell, sought))) => {
                let status = Form::GoalStatus(GoalStatus {
                    cell,
                    found: sought.found,
                    target,
                    current: sought
                        .result
                        .map(zcel_core::format_general)
                        .or_else(|| self.state.display(cell))
                        .unwrap_or_default(),
                });
                self.show_form(status, None, window, cx);
            }
        }
    }

    /// Closes the status: OK keeps the value found, Cancel puts back what
    /// the cell held.
    fn end_goal_status(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.close_form(window, cx);
        if !keep {
            self.apply(cx, |s| s.undo());
        }
    }

    fn apply_data_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::DataTable(d)) = &self.forms.dialog else {
            return;
        };
        let (row, col) = (d.row.text().to_owned(), d.col.text().to_owned());
        let mut made = Ok(());
        self.apply(cx, |s| made = s.make_data_table(&row, &col));
        match made {
            Ok(()) => self.close_form(window, cx),
            Err(e) => {
                if let Some(Form::DataTable(d)) = &mut self.forms.dialog {
                    d.error = Some(e);
                    d.buffer().select_all();
                }
                cx.notify();
            }
        }
    }

    #[track_caller]
    fn goal_field(
        &self,
        d: &GoalSeekDialog,
        field: Goal,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (name, buffer) = match field {
            Goal::Set => ("Set cell", &d.set),
            Goal::To => ("To value", &d.to),
            Goal::By => ("By changing cell", &d.by),
        };
        self.dialog_field(
            TextTarget::Form,
            name,
            buffer.text(),
            d.field == field,
            false,
            window,
            cx,
            move |this, _, cx| {
                if let Some(Form::GoalSeek(d)) = &mut this.forms.dialog {
                    d.field = field;
                    d.buffer().select_all();
                    cx.notify();
                }
            },
        )
        .w(px(FIELD_W))
    }

    pub(super) fn goal_seek_panel(
        &self,
        d: &GoalSeekDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let label_w = GOAL_W - FIELD_W - 40.;
        let set = labelled(dialog::label("S&et cell:"), label_w);
        let set = row()
            .child(set)
            .child(self.goal_field(d, Goal::Set, window, cx));
        let to = labelled(dialog::label("To &value:"), label_w);
        let to = row()
            .child(to)
            .child(self.goal_field(d, Goal::To, window, cx));
        let by = labelled(dialog::label("By &changing cell:"), label_w);
        let by = row()
            .child(by)
            .child(self.goal_field(d, Goal::By, window, cx));
        self.form_panel("Goal Seek", GOAL_W, window, cx)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(set)
                    .child(to)
                    .child(by),
            )
            .children(error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_goal_seek),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.apply_goal_seek(window, cx)),
            )
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }

    pub(super) fn goal_status_panel(
        &self,
        d: &GoalStatus,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let said = format!(
            "Goal Seeking with Cell {} {}",
            d.cell,
            if d.found {
                "found a solution."
            } else {
                "may not have found a solution."
            }
        );
        let value = |name: &'static str, value: String| {
            row()
                .child(labelled(div().child(name), 110.))
                .child(SharedString::from(value))
        };
        self.form_panel("Goal Seek Status", GOAL_W, window, cx)
            .child(SharedString::from(said))
            .child(
                div()
                    .mt_2()
                    .child(value("Target value:", zcel_core::format_general(d.target)))
                    .child(value("Current value:", d.current.clone())),
            )
            .child(dialog::buttons([
                dialog::default_button("OK", cx, |this, window, cx| {
                    this.end_goal_status(true, window, cx);
                }),
                dialog::button("Cancel", cx, |this, window, cx| {
                    this.end_goal_status(false, window, cx);
                }),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.end_goal_status(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.end_goal_status(false, window, cx);
            }))
    }

    #[track_caller]
    fn data_table_field(
        &self,
        d: &DataTableDialog,
        in_col: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (name, buffer) = if in_col {
            ("Column input cell", &d.col)
        } else {
            ("Row input cell", &d.row)
        };
        self.dialog_field(
            TextTarget::Form,
            name,
            buffer.text(),
            d.in_col == in_col,
            false,
            window,
            cx,
            move |this, _, cx| {
                if let Some(Form::DataTable(d)) = &mut this.forms.dialog {
                    d.in_col = in_col;
                    d.buffer().select_all();
                    cx.notify();
                }
            },
        )
        .w(px(FIELD_W))
    }

    pub(super) fn data_table_panel(
        &self,
        d: &DataTableDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let label_w = TABLE_W - FIELD_W - 40.;
        let across = labelled(dialog::label("&Row input cell:"), label_w);
        let across = row()
            .child(across)
            .child(self.data_table_field(d, false, window, cx));
        let down = labelled(dialog::label("&Column input cell:"), label_w);
        let down = row()
            .child(down)
            .child(self.data_table_field(d, true, window, cx));
        self.form_panel("Data Table", TABLE_W, window, cx)
            .child(div().flex().flex_col().gap_1().child(across).child(down))
            .children(error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_data_table),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.apply_data_table(window, cx)),
            )
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::Role;
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn open<'a>(
        cx: &'a mut TestAppContext,
        cells: &[(&str, &str)],
        select: &str,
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
        let (from, to) = select.split_once(':').unwrap_or((select, select));
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.select(from.parse().unwrap(), false);
                s.select(to.parse().unwrap(), true);
            });
        });
        vcx.run_until_parked();
        (wb, vcx)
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

    fn press(vcx: &mut VisualTestContext, keys: &str) {
        vcx.simulate_keystrokes(keys);
        vcx.run_until_parked();
    }

    #[gpui::test]
    fn goal_seek_is_typed_found_and_can_be_put_back(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, &[("A1", "10"), ("A2", "=A1*2")], "A2");
        for keep in [false, true] {
            vcx.dispatch_action(GoalSeek);
            vcx.run_until_parked();
            assert!(dialog_open("Goal Seek"));
            // Set cell starts as the active cell; a target is asked for.
            press(vcx, "enter");
            wb.read_with(vcx, |wb, _| {
                let Some(Form::GoalSeek(d)) = &wb.forms.dialog else {
                    panic!("closed");
                };
                assert_eq!((d.field, d.set.text()), (Goal::To, "A2"));
                assert_eq!(d.error.as_deref(), Some(NOT_A_NUMBER));
            });
            press(vcx, "1 0 0 tab");
            // The changing cell is pointed at.
            wb.update_in(vcx, |wb, window, cx| {
                assert!(wb.what_if_takes_cells());
                wb.point_what_if("A1".parse().unwrap(), window, cx);
            });
            press(vcx, "enter");
            assert!(dialog_open("Goal Seek Status"));
            assert_ne!(shown(&wb, vcx, "A1"), "10");
            press(vcx, if keep { "enter" } else { "escape" });
            assert!(wb.read_with(vcx, |wb, _| wb.forms.dialog.is_none()));
            assert_eq!(shown(&wb, vcx, "A1") == "10", !keep);
        }
    }

    #[gpui::test]
    fn a_data_table_is_filled_from_its_dialog(cx: &mut TestAppContext) {
        let cells = [("A1", "2"), ("D2", "=A1*10"), ("C3", "3"), ("C4", "4")];
        let (wb, vcx) = open(cx, &cells, "C2:D4");
        vcx.dispatch_action(DataTable);
        vcx.run_until_parked();
        assert!(dialog_open("Data Table"));
        press(vcx, "enter");
        let error = wb.read_with(vcx, |wb, _| match &wb.forms.dialog {
            Some(Form::DataTable(d)) => d.error.clone(),
            _ => None,
        });
        assert_eq!(error.as_deref(), Some("Input cell reference is not valid."));
        press(vcx, "alt-c a 1 enter");
        assert!(wb.read_with(vcx, |wb, _| wb.forms.dialog.is_none()));
        assert_eq!(shown(&wb, vcx, "D3"), "30");
        assert_eq!(shown(&wb, vcx, "D4"), "40");
    }
}
