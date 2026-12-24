//! Review > Workbook Statistics: how many cells, tables, formulas and
//! other things the sheet and the workbook hold. The counting is
//! `zcel_core`'s (`book/statistics.rs`).

use gpui::accesskit::Role;
use gpui::{Context, Div, FocusHandle, SharedString, Window, actions, div, prelude::*, px};
use zcel_core::{BookStatistics, SheetStatistics, StatisticLine};

use super::a11y_shell::Access;
use super::tokens::{self, TokenStyle};
use super::{Cancel, Confirm, Workbook, dialog};

actions!(zcel, [WorkbookStatistics]);

/// Excel's dialog is 263 wide.
const DIALOG_W: f32 = 263.;
const DIALOG_CONTEXT: &str = "StatisticsDialog";

pub(super) struct StatisticsUi {
    /// What was counted as the dialog opened: of the sheet, of the
    /// workbook, and whether it has macros.
    pub(super) dialog: Option<(SheetStatistics, BookStatistics, bool)>,
    pub(super) focus: FocusHandle,
}

impl StatisticsUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
        }
    }
}

/// A part of the dialog: its heading and a line for each count, the
/// number at the right.
fn section(name: &'static str, lines: Vec<StatisticLine>) -> Div {
    div()
        .mt_2()
        .flex()
        .flex_col()
        .gap(px(tokens::SPACE_4))
        .child(
            Access::new(Role::Heading, name)
                .apply(div().id(name))
                .type_body_strong()
                .child(name),
        )
        .children(lines.into_iter().map(|(label, count)| {
            Access::new(Role::Label, format!("{label}: {count}"))
                .apply(div().id(SharedString::from(format!("{name} {label}"))))
                .flex()
                .justify_between()
                .child(label)
                .child(SharedString::from(count))
        }))
}

impl Workbook {
    pub(super) fn statistics_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &WorkbookStatistics, window, cx| {
            if this.is_modal() || !this.state.commit() {
                cx.notify();
                return;
            }
            let (book, sheet) = (&this.state.book, this.state.sheet());
            let counted = (
                book.sheet_statistics(sheet),
                book.statistics(),
                this.has_macros(),
            );
            this.statistics_ui.dialog = Some(counted);
            window.focus(&this.statistics_ui.focus, cx);
            cx.notify();
        }))
    }

    fn close_statistics(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.statistics_ui.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn render_statistics(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let (sheet, book, macros) = self.statistics_ui.dialog.as_ref()?;
        let panel = dialog::panel(
            "Workbook Statistics",
            DIALOG_W,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .key_context(DIALOG_CONTEXT)
        .track_focus(&self.statistics_ui.focus)
        .child(section("Current Sheet", sheet.lines()))
        .child(section("Workbook", book.lines(*macros)))
        .child(dialog::buttons([dialog::default_button(
            "OK",
            cx,
            Self::close_statistics,
        )]))
        .on_action(cx.listener(|this, _: &Confirm, window, cx| {
            this.close_statistics(window, cx);
        }))
        .on_action(cx.listener(|this, _: &Cancel, window, cx| {
            this.close_statistics(window, cx);
        }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(panel),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    #[gpui::test]
    fn the_dialog_counts_the_sheet_and_the_workbook(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, "A1".parse().unwrap(), "2").unwrap();
        book.set_input(sheet, "C4".parse().unwrap(), "=A1*2")
            .unwrap();
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(WorkbookStatistics);
        vcx.run_until_parked();
        let said: Vec<String> = seen::last_frame()
            .iter()
            .map(|a| a.label.to_string())
            .collect();
        for line in [
            "Workbook Statistics",
            "Current Sheet",
            "End of sheet: C4",
            "Cells with data: 2",
            "Formulas: 1",
            "Sheets: 1",
        ] {
            assert!(said.iter().any(|s| s == line), "{line} in {said:?}");
        }
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.statistics_ui.dialog.is_none()));
    }
}
