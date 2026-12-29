//! Excel's Sort Warning: whether the data beside the cells selected goes
//! with them, asked before a sort or Remove Duplicates that would tear the
//! rows of a list apart. `state/sort_warning.rs` knows when to ask.

use gpui::{Context, Div, Window, div, prelude::*};

use zcel_core::LookPart;

use super::data_tools::DataDialog;
use super::{Cancel, Confirm, Workbook, dialog};

/// Room for Excel's question in two lines.
const WIDTH: f32 = 420.;

/// The command that asked, which goes on with the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Asking {
    /// Data > Sort A to Z, or Z to A.
    Sort {
        descending: bool,
    },
    /// The cell menu's Put Selected Cell Color On Top, and the two after it.
    OnTop(LookPart),
    SortDialog,
    RemoveDuplicates,
}

/// The question, and the answer picked.
#[derive(Debug, Clone, Copy)]
pub(super) struct SortWarning {
    then: Asking,
    expand: bool,
}

impl Workbook {
    /// Asks whether to take in the data beside the selection before `then`,
    /// when Excel does. Says whether it asked; `then` goes on from the
    /// answer.
    pub(super) fn asks_to_expand(
        &mut self,
        then: Asking,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.is_modal() || !self.state.leaves_data_beside() {
            return false;
        }
        let ask = SortWarning { then, expand: true };
        self.open_data_dialog(DataDialog::SortWarning(ask), window, cx);
        true
    }

    fn answer_sort_warning(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(DataDialog::SortWarning(SortWarning { then, expand })) = self.data_ui.dialog
        else {
            return;
        };
        self.close_data_dialog(window, cx);
        match then {
            Asking::Sort { descending } => self.sort_cells(descending, expand, cx),
            Asking::OnTop(part) => self.put_cells_on_top(part, expand, cx),
            Asking::SortDialog => self.show_sort_dialog(expand, window, cx),
            Asking::RemoveDuplicates => self.show_duplicates(expand, window, cx),
        }
    }

    pub(super) fn render_sort_warning(
        &self,
        d: SortWarning,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let (title, text, go) = match d.then {
            Asking::RemoveDuplicates => (
                "Remove Duplicates Warning",
                "There is data next to the cells you selected. Because it is not selected, it \
                 will not be removed.",
                "&Remove Duplicates\u{2026}",
            ),
            then => (
                "Sort Warning",
                "There is data next to the cells you selected. Because it is not selected, it \
                 will not be sorted.",
                if then == Asking::SortDialog {
                    "&Sort\u{2026}"
                } else {
                    "&Sort"
                },
            ),
        };
        let pick = |expand: bool| {
            move |this: &mut Workbook, _: &mut Window, cx: &mut Context<Workbook>| {
                if let Some(DataDialog::SortWarning(d)) = &mut this.data_ui.dialog {
                    d.expand = expand;
                }
                cx.notify();
            }
        };
        let question = "What do you want to do?";
        let choices = dialog::group(
            question,
            [
                dialog::choice("&Expand the selection", d.expand, cx, pick(true)),
                dialog::choice(
                    "&Continue with the current selection",
                    !d.expand,
                    cx,
                    pick(false),
                )
                .debug_selector(|| "sort-warning-continue".to_owned()),
            ],
        )
        .flex_col()
        .items_start()
        .pl_2();
        let panel = dialog::panel(title, WIDTH, self.bar_height() + 24., window, cx)
            .child(div().mt_1().child(text))
            .child(div().mt_2().child(question))
            .child(div().mt_1().child(choices))
            .child(dialog::buttons([
                dialog::default_button(go, cx, Self::answer_sort_warning),
                dialog::button("Cancel", cx, Self::close_data_dialog),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.answer_sort_warning(window, cx);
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
    use gpui::{Entity, Modifiers, TestAppContext, Toggled, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::{Access, seen};
    use crate::workbook::duplicates::RemoveDuplicatesDialog;
    use crate::workbook::sort::SortDialog;
    use crate::workbook::{SortAscending, SortDescending, key_bindings};

    /// A window over a list of names, numbers and letters under headings,
    /// its names selected.
    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (row, text) in (0..).zip(["NSC", "d1v", "b2w", "e3x", "a4y", "c5z"]) {
            for (col, c) in (0..).zip(text.chars()) {
                let at = zcel_core::CellRef::new(row, col);
                book.set_input(sheet, at, &c.to_string()).unwrap();
            }
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        vcx.simulate_keystrokes("down shift-down shift-down shift-down shift-down");
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn cells(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> String {
        wb.read_with(vcx, |wb, _| {
            let cell = |row, col| wb.state.display(zcel_core::CellRef::new(row, col));
            let row = |row| (0..3).filter_map(|col| cell(row, col)).collect::<String>();
            (0..6).map(row).collect::<Vec<_>>().join(" ")
        })
    }

    fn all(role: Role) -> Vec<Access> {
        let mut frame = seen::last_frame();
        frame.retain(|a| a.role == role);
        frame
    }

    fn keys(vcx: &mut VisualTestContext, keys: &str) {
        vcx.simulate_keystrokes(keys);
        vcx.run_until_parked();
    }

    #[gpui::test]
    fn sorting_a_column_of_a_list_asks_and_takes_its_rows_along(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(SortAscending);
        vcx.run_until_parked();
        // It is read as a dialog with two radio buttons, the first on.
        assert_eq!(all(Role::Dialog)[0].label, "Sort Warning");
        assert_eq!(all(Role::RadioGroup)[0].label, "What do you want to do?");
        let radios: Vec<_> = all(Role::RadioButton)
            .iter()
            .map(|a| (a.label.to_string(), a.toggled == Some(Toggled::True)))
            .collect();
        assert_eq!(
            radios,
            [
                ("Expand the selection".to_owned(), true),
                ("Continue with the current selection".to_owned(), false)
            ]
        );
        assert_eq!(cells(&wb, vcx), "NSC d1v b2w e3x a4y c5z", "not yet");
        keys(vcx, "enter");
        assert!(all(Role::Dialog).is_empty());
        assert_eq!(cells(&wb, vcx), "NSC a4y b2w c5z d1v e3x");
        // One step, and the keyboard is back in the grid with the same
        // cells selected.
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.selection().to_string(), "A2:A6");
        });
        keys(vcx, crate::workbook::primary("z"));
        assert_eq!(cells(&wb, vcx), "NSC d1v b2w e3x a4y c5z");
        wb.read_with(vcx, |wb, _| assert!(!wb.state.can_undo()));
        // Escape sorts nothing.
        vcx.dispatch_action(SortDescending);
        vcx.run_until_parked();
        keys(vcx, "escape");
        assert_eq!(cells(&wb, vcx), "NSC d1v b2w e3x a4y c5z");
        assert!(all(Role::Dialog).is_empty());
    }

    #[gpui::test]
    fn the_selection_alone_is_sorted_by_keys_or_a_click(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        for by_click in [false, true] {
            vcx.dispatch_action(SortDescending);
            vcx.run_until_parked();
            if by_click {
                let radio = vcx.debug_bounds("sort-warning-continue").expect("shown");
                vcx.simulate_click(radio.center(), Modifiers::none());
                vcx.run_until_parked();
                assert_eq!(all(Role::RadioButton)[1].toggled, Some(Toggled::True));
                keys(vcx, "enter");
            } else {
                keys(vcx, "alt-c");
                keys(vcx, "alt-s");
            }
            assert_eq!(cells(&wb, vcx), "NSC e1v d2w c3x b4y a5z");
            keys(vcx, crate::workbook::primary("z"));
            assert_eq!(cells(&wb, vcx), "NSC d1v b2w e3x a4y c5z");
        }
        // Two columns are sorted without a word.
        keys(vcx, "shift-right");
        vcx.dispatch_action(SortAscending);
        vcx.run_until_parked();
        assert!(all(Role::Dialog).is_empty());
        assert_eq!(cells(&wb, vcx), "NSC a4v b2w c5x d1y e3z");
    }

    #[gpui::test]
    fn the_dialogs_open_on_what_was_answered(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let range = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                wb.sort_ui.dialog.as_ref().map(|d| d.cells().to_string())
            })
        };
        vcx.dispatch_action(SortDialog);
        vcx.run_until_parked();
        assert_eq!(range(&wb, vcx), None);
        keys(vcx, "enter");
        assert_eq!(range(&wb, vcx).as_deref(), Some("A1:C6"));
        assert_eq!(all(Role::Dialog)[0].label, "Sort");
        keys(vcx, "enter");
        assert_eq!(cells(&wb, vcx), "NSC a4y b2w c5z d1v e3x");
        keys(vcx, crate::workbook::primary("z"));
        // The heading over the cells names the column; without headings
        // only the cells selected are sorted.
        vcx.dispatch_action(SortDialog);
        vcx.run_until_parked();
        keys(vcx, "alt-c enter");
        assert_eq!(range(&wb, vcx).as_deref(), Some("A1:A6"));
        keys(vcx, "alt-h");
        assert_eq!(range(&wb, vcx).as_deref(), Some("A2:A6"));
        keys(vcx, "enter");
        assert_eq!(cells(&wb, vcx), "NSC a1v b2w c3x d4y e5z");
        keys(vcx, crate::workbook::primary("z"));

        vcx.dispatch_action(RemoveDuplicatesDialog);
        vcx.run_until_parked();
        assert_eq!(all(Role::Dialog)[0].label, "Remove Duplicates Warning");
        keys(vcx, "alt-r");
        let boxes = |of: Vec<Access>| -> Vec<(String, bool)> {
            of.iter()
                .map(|a| (a.label.to_string(), a.disabled))
                .collect()
        };
        assert_eq!(all(Role::Dialog)[0].label, "Remove Duplicates");
        assert_eq!(
            boxes(all(Role::CheckBox)),
            ["My data has headers", "N", "S", "C"].map(|n| (n.to_owned(), false))
        );
        keys(vcx, "escape");
        vcx.dispatch_action(RemoveDuplicatesDialog);
        vcx.run_until_parked();
        keys(vcx, "alt-c enter");
        assert_eq!(
            boxes(all(Role::CheckBox)),
            [
                ("My data has headers".to_owned(), true),
                ("N".to_owned(), false)
            ]
        );
    }
}
