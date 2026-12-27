//! Data > Subtotal: Excel's dialog over the list the selection is in.
//! The grid works the rows out and makes them (`state/data_tools.rs`).

use gpui::{Context, Div, PromptLevel, ScrollHandle, SharedString, Window, actions, div};
use gpui::{prelude::*, px};
use zcel_core::{CellRange, SheetId, Subtotal, SubtotalFunction};

use super::data_tools::{DataDialog, tick_list};
use super::document::Notice;
use super::{Cancel, Confirm, Workbook, dialog, dialog_field, widgets};

actions!(zcel, [SubtotalDialog]);

/// Excel's dialog is 263 wide inside its frame, its fields 252.
const WIDTH: f32 = 278.;
const FIELD_W: f32 = 252.;
const LIST_H: f32 = 150.;

/// Excel's question when the list's first row does not read as headings.
const LABELS_MESSAGE: &str = "zcel cannot determine which row in your list or selection \
                              contains column labels, which are required for this command.";
const LABELS_DETAIL: &str = "\u{2022} If you want the first row of the selection or list used \
                             as labels and not as data, click OK.\n\u{2022} If you selected a \
                             subset of cells in error, select a single cell, and try the \
                             command again.\n\u{2022} To create column labels, click Cancel, \
                             and enter a text label at the top of each column of data.";

/// The dialog's fields.
#[derive(Debug, Clone)]
pub(super) struct SubtotalForm {
    sheet: SheetId,
    list: CellRange,
    columns: Vec<SharedString>,
    ticked: Vec<bool>,
    options: Subtotal,
    error: Option<String>,
    scroll: ScrollHandle,
}

impl SubtotalForm {
    /// What the dialog asks for.
    fn subtotal(&self) -> Subtotal {
        Subtotal {
            totals: (0u32..)
                .zip(&self.ticked)
                .filter_map(|(col, ticked)| ticked.then_some(col))
                .collect(),
            ..self.options.clone()
        }
    }
}

impl Workbook {
    pub(super) fn on_subtotal_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &SubtotalDialog, window, cx| {
            this.subtotal_command(window, cx);
        }))
    }

    fn subtotal_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || window.has_active_prompt() || !self.state.commit() {
            cx.notify();
            return;
        }
        let (list, headed) = match self.state.subtotal_list() {
            Ok(found) => found,
            Err(e) => {
                self.notice = Some(Notice::error(e.to_owned()));
                cx.notify();
                return;
            }
        };
        if headed {
            self.open_subtotal(list, window, cx);
            return;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            LABELS_MESSAGE,
            Some(LABELS_DETAIL),
            &["OK", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update_in(cx, |wb, window, cx| wb.open_subtotal(list, window, cx));
            }
        })
        .detach();
    }

    /// Opens the dialog on `list`. One that has subtotals starts from the
    /// choices they were made with, as Excel's does; any other from the
    /// first column, and the total of the last.
    fn open_subtotal(&mut self, list: CellRange, window: &mut Window, cx: &mut Context<Self>) {
        let sheet = self.state.sheet();
        let columns: Vec<SharedString> = (list.start.col..=list.end.col)
            .map(|col| self.state.tool_column(list, col, true).into())
            .collect();
        let last = self.data_ui.subtotal.as_ref().filter(|last| {
            last.sheet == sheet
                && last.list.start == list.start
                && last.columns == columns
                && self.state.book.has_subtotals(sheet, list)
        });
        let form = match last {
            Some(last) => SubtotalForm {
                list,
                options: Subtotal {
                    replace: true,
                    ..last.options.clone()
                },
                error: None,
                scroll: ScrollHandle::new(),
                ..last.clone()
            },
            None => {
                let mut ticked = vec![false; columns.len()];
                if let Some(last) = ticked.last_mut() {
                    *last = true;
                }
                SubtotalForm {
                    sheet,
                    list,
                    columns,
                    ticked,
                    options: Subtotal {
                        group_by: 0,
                        function: if self.state.list_ends_in_numbers(list) {
                            SubtotalFunction::Sum
                        } else {
                            SubtotalFunction::Count
                        },
                        totals: Vec::new(),
                        replace: true,
                        page_breaks: false,
                        below: true,
                    },
                    error: None,
                    scroll: ScrollHandle::new(),
                }
            }
        };
        self.open_data_dialog(DataDialog::Subtotal(form), window, cx);
    }

    fn subtotal_form(&mut self) -> Option<&mut SubtotalForm> {
        match self.data_ui.dialog.as_mut()? {
            DataDialog::Subtotal(d) => Some(d),
            _ => None,
        }
    }

    fn change_subtotal(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut SubtotalForm)) {
        if let Some(d) = self.subtotal_form() {
            d.error = None;
            change(d);
        }
        cx.notify();
    }

    /// OK, or with `remove` the Remove All button. A refusal stays in the
    /// dialog.
    fn confirm_subtotal(&mut self, remove: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.subtotal_form().map(|d| d.clone()) else {
            return;
        };
        let mut result = Ok(());
        self.apply(cx, |s| {
            result = if remove {
                s.remove_subtotals(form.list)
            } else {
                s.subtotal(form.list, &form.subtotal())
            };
        });
        match result {
            Ok(()) => {
                if !remove {
                    self.data_ui.subtotal = Some(form);
                }
                self.close_data_dialog(window, cx);
            }
            Err(e) => {
                if let Some(d) = self.subtotal_form() {
                    d.error = Some(e);
                }
                cx.notify();
            }
        }
    }

    pub(super) fn render_subtotal(
        &self,
        d: &SubtotalForm,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let functions: Vec<SharedString> = SubtotalFunction::ALL
            .iter()
            .map(|f| SharedString::new_static(f.name()))
            .collect();
        let function = SubtotalFunction::ALL
            .iter()
            .position(|f| *f == d.options.function);
        let group_by = div()
            .child(dialog::label("&At each change in:"))
            .child(widgets::combo(
                "At each change in:",
                &d.columns,
                usize::try_from(d.options.group_by).ok(),
                &[],
                FIELD_W,
                cx,
                |this, at, _, cx| {
                    this.change_subtotal(cx, |d| d.options.group_by = at as u32);
                },
            ));
        let function = div()
            .mt_2()
            .child(dialog::label("&Use function:"))
            .child(widgets::combo(
                "Use function:",
                &functions,
                function,
                &[],
                FIELD_W,
                cx,
                |this, at, _, cx| {
                    if let Some(f) = SubtotalFunction::ALL.get(at) {
                        this.change_subtotal(cx, |d| d.options.function = *f);
                    }
                },
            ));
        let totals = div()
            .mt_2()
            .child(dialog::label("A&dd subtotal to:"))
            .child(
                tick_list(
                    "Add subtotal to",
                    LIST_H,
                    &d.columns,
                    &d.ticked,
                    &d.scroll,
                    cx,
                    |this, at, _, cx| {
                        this.change_subtotal(cx, |d| d.ticked[at] = !d.ticked[at]);
                    },
                )
                .w(px(FIELD_W)),
            );
        let replace = dialog::checkbox(
            "Replace &current subtotals",
            d.options.replace,
            cx,
            |this, _, cx| this.change_subtotal(cx, |d| d.options.replace = !d.options.replace),
        );
        let breaks = dialog::checkbox(
            "&Page break between groups",
            d.options.page_breaks,
            cx,
            |this, _, cx| {
                this.change_subtotal(cx, |d| d.options.page_breaks = !d.options.page_breaks);
            },
        );
        let below = dialog::checkbox("&Summary below data", d.options.below, cx, |this, _, cx| {
            this.change_subtotal(cx, |d| d.options.below = !d.options.below);
        });
        let panel = dialog::panel("Subtotal", WIDTH, self.bar_height() + 24., window, cx)
            .child(group_by.mt_1())
            .child(function)
            .child(totals)
            .child(
                div()
                    .mt_2()
                    .flex()
                    .flex_col()
                    .items_start()
                    .child(replace)
                    .child(breaks)
                    .child(below),
            )
            .children(dialog_field::error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::button("&Remove All", cx, |this, window, cx| {
                    this.confirm_subtotal(true, window, cx);
                }),
                dialog::default_button("OK", cx, |this, window, cx| {
                    this.confirm_subtotal(false, window, cx);
                }),
                dialog::button("Cancel", cx, Self::close_data_dialog),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_subtotal(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_data_dialog(window, cx);
            }));
        self.data_dialog_layer(panel, cx)
    }
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::Role;
    use gpui::{TestAppContext, VisualTestContext};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn open<'a>(
        cx: &'a mut TestAppContext,
        cells: &[(&str, &str)],
    ) -> (gpui::Entity<Workbook>, &'a mut VisualTestContext) {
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
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn text(wb: &Workbook, at: &str) -> String {
        wb.state
            .display(at.parse::<CellRef>().unwrap())
            .unwrap_or_default()
    }

    fn press(vcx: &mut VisualTestContext, keys: &str) {
        vcx.simulate_keystrokes(keys);
        vcx.run_until_parked();
    }

    const LIST: [(&str, &str); 8] = [
        ("A1", "Region"),
        ("B1", "Amount"),
        ("A2", "East"),
        ("B2", "1"),
        ("A3", "East"),
        ("B3", "2"),
        ("A4", "West"),
        ("B4", "4"),
    ];

    #[gpui::test]
    fn the_dialog_subtotals_keeps_its_choices_and_removes(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, &LIST);
        vcx.dispatch_action(SubtotalDialog);
        vcx.run_until_parked();
        let frame = seen::last_frame();
        let find = |role: Role, label: &str| {
            frame
                .iter()
                .find(|a| a.role == role && a.label == label)
                .unwrap_or_else(|| panic!("no {label}"))
                .clone()
        };
        find(Role::Dialog, "Subtotal");
        assert_eq!(
            find(Role::ComboBox, "At each change in").value.as_deref(),
            Some("Region")
        );
        assert_eq!(
            find(Role::ComboBox, "Use function").value.as_deref(),
            Some("Sum")
        );
        let ticks = ["Region", "Amount"].map(|c| find(Role::CheckBox, c).toggled);
        assert_eq!(
            ticks,
            [Some(gpui::Toggled::False), Some(gpui::Toggled::True)]
        );
        for (label, key) in [
            ("Replace current subtotals", "Alt+C"),
            ("Page break between groups", "Alt+P"),
            ("Summary below data", "Alt+S"),
        ] {
            assert_eq!(find(Role::CheckBox, label).shortcut.as_deref(), Some(key));
        }
        // Summaries above the rows they are of.
        press(vcx, "alt-s enter");
        wb.read_with(vcx, |wb, _| {
            assert!(wb.data_ui.dialog.is_none());
            assert_eq!(text(wb, "A2"), "Grand Total");
            assert_eq!(text(wb, "A3"), "East Total");
            assert_eq!(text(wb, "B3"), "3");
        });
        // Opened again, it starts where it was left.
        vcx.dispatch_action(SubtotalDialog);
        vcx.run_until_parked();
        let below = seen::last_frame()
            .iter()
            .find(|a| a.label == "Summary below data")
            .and_then(|a| a.toggled);
        assert_eq!(below, Some(gpui::Toggled::False));
        press(vcx, "alt-r");
        wb.read_with(vcx, |wb, _| {
            assert!(wb.data_ui.dialog.is_none());
            assert_eq!(text(wb, "A2"), "East");
            assert_eq!(text(wb, "A4"), "West");
            assert_eq!(text(wb, "A5"), "");
        });
    }

    #[gpui::test]
    fn a_table_takes_no_subtotals(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, &LIST);
        wb.update(vcx, |wb, cx| {
            let list = CellRange::new(CellRef::new(0, 0), CellRef::new(3, 1));
            wb.update(cx, |s| {
                s.insert_table(list, true).unwrap();
                s.select(CellRef::new(1, 0), false);
            });
        });
        vcx.dispatch_action(SubtotalDialog);
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(wb.data_ui.dialog.is_none());
            assert!(wb.notice.is_some());
            assert_eq!(text(wb, "A4"), "West");
        });
    }

    #[gpui::test]
    fn nothing_ticked_is_refused_in_the_dialog(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, &LIST);
        vcx.dispatch_action(SubtotalDialog);
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            wb.change_subtotal(cx, |d| d.ticked.fill(false))
        });
        press(vcx, "enter");
        wb.update(vcx, |wb, _| {
            assert!(wb.subtotal_form().unwrap().error.is_some());
            assert_eq!(text(wb, "A4"), "West");
            assert!(!wb.state.can_undo());
        });
        press(vcx, "escape");
        assert!(wb.read_with(vcx, |wb, _| wb.data_ui.dialog.is_none()));
    }

    #[gpui::test]
    fn a_list_without_headings_is_asked_about(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, &LIST[2..]);
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| s.select(CellRef::new(1, 0), false))
        });
        vcx.dispatch_action(SubtotalDialog);
        vcx.run_until_parked();
        assert!(vcx.has_pending_prompt());
        vcx.simulate_prompt_answer("OK");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.data_ui.dialog.is_some()));
    }
}
