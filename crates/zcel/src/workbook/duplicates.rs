//! Remove Duplicates, from Data and from Table Design: Excel's dialog of
//! the columns to compare, and its message of how many rows went. The
//! grid does the work (`state/data_tools.rs`).

use gpui::{Context, Div, PromptLevel, ScrollHandle, SharedString, Window, actions, div};
use gpui::{prelude::*, px};
use zcel_core::CellRange;

use super::data_tools::{DataDialog, tick_list};
use super::document::Notice;
use super::sort_warning::Asking;
use super::{Cancel, Confirm, Workbook, dialog, dialog_field};

actions!(zcel, [RemoveDuplicatesDialog]);

use crate::state::SortScope;

/// Excel's dialog is 342 wide inside its frame, its list 125 high with
/// the heading over it.
const WIDTH: f32 = 358.;
const LIST_H: f32 = 125.;

/// The dialog's fields.
#[derive(Debug, Clone)]
pub(super) struct DuplicatesForm {
    list: CellRange,
    ticked: Vec<bool>,
    headed: bool,
    /// The headings are no choice: a table's, or those over the cells
    /// selected.
    fixed: bool,
    error: Option<String>,
    scroll: ScrollHandle,
}

impl Workbook {
    pub(super) fn on_duplicates_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &RemoveDuplicatesDialog, window, cx| {
            this.duplicates_command(window, cx);
        }))
    }

    fn duplicates_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || window.has_active_prompt() || !self.state.commit() {
            cx.notify();
            return;
        }
        if !self.asks_to_expand(Asking::RemoveDuplicates, window, cx) {
            self.show_duplicates(false, window, cx);
        }
    }

    /// Shows the dialog for the cells selected, or with `expand` for the
    /// data around them.
    pub(super) fn show_duplicates(
        &mut self,
        expand: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.state.duplicates_list(expand) {
            Ok(SortScope {
                range: list,
                header: headed,
                above,
            }) => {
                let form = DuplicatesForm {
                    list,
                    ticked: vec![true; list.cols() as usize],
                    headed,
                    fixed: above
                        || self
                            .state
                            .book
                            .table_at(self.state.sheet(), self.state.active())
                            .is_some(),
                    error: None,
                    scroll: ScrollHandle::new(),
                };
                self.open_data_dialog(DataDialog::Duplicates(form), window, cx);
            }
            Err(e) => {
                self.notice = Some(Notice::error(e.to_owned()));
                cx.notify();
            }
        }
    }

    fn change_duplicates(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut DuplicatesForm),
    ) {
        if let Some(DataDialog::Duplicates(d)) = self.data_ui.dialog.as_mut() {
            d.error = None;
            change(d);
        }
        cx.notify();
    }

    fn confirm_duplicates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(DataDialog::Duplicates(form)) = &self.data_ui.dialog else {
            return;
        };
        let form = form.clone();
        let columns: Vec<u32> = (0u32..)
            .zip(&form.ticked)
            .filter_map(|(col, ticked)| ticked.then_some(col))
            .collect();
        let mut result = Ok((0, 0));
        self.apply(cx, |s| {
            result = s.remove_duplicates(form.list, &columns, form.headed);
        });
        match result {
            Ok((removed, remain)) => {
                self.close_data_dialog(window, cx);
                let message = if removed == 0 {
                    "No duplicate values found.".to_owned()
                } else {
                    format!(
                        "{removed} duplicate values found and removed; {remain} unique values \
                         remain. Note that counts may include empty cells, spaces, etc."
                    )
                };
                let answer = window.prompt(PromptLevel::Info, &message, None, &["OK"], cx);
                cx.spawn(async move |_, _| {
                    let _ = answer.await;
                })
                .detach();
            }
            Err(e) => self.change_duplicates(cx, |d| d.error = Some(e)),
        }
    }

    pub(super) fn render_duplicates(
        &self,
        d: &DuplicatesForm,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let columns: Vec<SharedString> = (d.list.start.col..=d.list.end.col)
            .map(|col| self.state.tool_column(d.list, col, d.headed).into())
            .collect();
        let choices = div()
            .mt_2()
            .flex()
            .items_center()
            .gap_2()
            .child(dialog::button("Select &All", cx, |this, _, cx| {
                this.change_duplicates(cx, |d| d.ticked.fill(true));
            }))
            .child(dialog::button("&Unselect All", cx, |this, _, cx| {
                this.change_duplicates(cx, |d| d.ticked.fill(false));
            }))
            .child(if d.fixed {
                dialog::disabled_checkbox("&My data has headers", d.headed)
            } else {
                dialog::checkbox("&My data has headers", d.headed, cx, |this, _, cx| {
                    this.change_duplicates(cx, |d| d.headed = !d.headed);
                })
            });
        let list = tick_list(
            "Columns",
            LIST_H,
            &columns,
            &d.ticked,
            &d.scroll,
            cx,
            |this, at, _, cx| this.change_duplicates(cx, |d| d.ticked[at] = !d.ticked[at]),
        );
        let panel = dialog::panel(
            "Remove Duplicates",
            WIDTH,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .child(div().mt_1().child(
            "To delete duplicate values, select one or more columns that contain duplicates.",
        ))
        .child(choices)
        .child(div().mt_2().child("Columns"))
        .child(list.w_full().max_w(px(WIDTH)))
        .children(dialog_field::error_line(d.error.as_deref()))
        .child(dialog::buttons([
            dialog::default_button("OK", cx, Self::confirm_duplicates),
            dialog::button("Cancel", cx, Self::close_data_dialog),
        ]))
        .on_action(cx.listener(|this, _: &Confirm, window, cx| {
            this.confirm_duplicates(window, cx);
        }))
        .on_action(cx.listener(|this, _: &Cancel, window, cx| {
            this.close_data_dialog(window, cx);
        }));
        self.data_dialog_layer(panel, cx)
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use gpui::accesskit::Role;
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    #[gpui::test]
    fn the_dialog_takes_the_columns_and_says_how_many_went(cx: &mut TestAppContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (at, input) in [
            ("A1", "Region"),
            ("B1", "Amount"),
            ("A2", "East"),
            ("B2", "1"),
            ("A3", "East"),
            ("B3", "2"),
        ] {
            book.set_input(sheet, at.parse().unwrap(), input).unwrap();
        }
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        let open = |vcx: &mut gpui::VisualTestContext| {
            vcx.dispatch_action(RemoveDuplicatesDialog);
            vcx.run_until_parked();
        };
        let checks = || -> Vec<(String, bool)> {
            seen::last_frame()
                .iter()
                .filter(|a| a.role == Role::CheckBox)
                .map(|a| (a.label.to_string(), a.toggled == Some(gpui::Toggled::True)))
                .collect()
        };
        let named = |names: &[(&str, bool)]| -> Vec<(String, bool)> {
            names.iter().map(|(n, on)| ((*n).to_owned(), *on)).collect()
        };
        open(vcx);
        assert_eq!(
            checks(),
            named(&[
                ("My data has headers", true),
                ("Region", true),
                ("Amount", true)
            ])
        );
        // Without headers the columns go by their letters, and every row
        // is different in both columns.
        vcx.simulate_keystrokes("alt-m");
        vcx.run_until_parked();
        assert_eq!(checks()[1].0, "Column A");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(vcx.has_pending_prompt());
        vcx.simulate_prompt_answer("OK");
        vcx.run_until_parked();
        assert!(!wb.read_with(vcx, |wb, _| wb.state.can_undo()));
        // No column is refused in the dialog; the first alone finds one.
        open(vcx);
        vcx.simulate_keystrokes("alt-u tab enter");
        vcx.run_until_parked();
        assert!(!vcx.has_pending_prompt());
        assert!(wb.read_with(vcx, |wb, _| wb.data_ui.dialog.is_some()));
        wb.update(vcx, |wb, cx| {
            assert!(matches!(
                &wb.data_ui.dialog,
                Some(DataDialog::Duplicates(d)) if d.error.is_some()
            ));
            wb.change_duplicates(cx, |d| d.ticked[0] = true)
        });
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let (message, _) = vcx.pending_prompt().unwrap();
        assert!(
            message.starts_with(
                "1 duplicate values found and removed; 1 unique values \
             remain."
            ),
            "{message}"
        );
        vcx.simulate_prompt_answer("OK");
        wb.read_with(vcx, |wb, _| {
            assert!(wb.state.display(CellRef::new(2, 0)).is_none());
            assert!(wb.state.can_undo());
        });
    }
}
