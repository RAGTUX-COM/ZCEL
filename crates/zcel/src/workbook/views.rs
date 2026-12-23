//! What the View tab's Show group turns on and off besides gridlines: the
//! formula bar, which is the program's, and the sheet's headings.

use gpui::{Context, Div, MenuItem, Window, actions, prelude::*};

use super::{Workbook, settings};
use crate::state::GridState;

actions!(zcel, [ToggleFormulaBar, ToggleHeadings]);

/// The View menu's items for them.
pub(super) fn menu_items() -> [MenuItem; 2] {
    [
        MenuItem::action("Formula Bar", ToggleFormulaBar),
        MenuItem::action("Headings", ToggleHeadings),
    ]
}

impl Workbook {
    pub(super) fn view_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ToggleFormulaBar, window, cx| {
            this.show_formula_bar(!this.formula_bar.shown, window, cx);
        }))
        .on_action(cx.listener(|this, _: &ToggleHeadings, _, cx| {
            this.update(cx, GridState::toggle_headings);
        }))
    }

    /// Shows or hides the formula bar, in every window as in Excel, and
    /// keeps the choice for the next run.
    pub(super) fn show_formula_bar(
        &mut self,
        show: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.formula_bar.shown == show {
            return;
        }
        self.formula_bar.shown = show;
        // The name box goes with the bar, and what was typed in it.
        if !show && self.name_box_focus.is_focused(window) {
            window.focus(&self.focus, cx);
        }
        settings::set_formula_bar(show, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    #[gpui::test]
    fn the_formula_bar_and_the_headings_give_their_room_to_the_cells(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let room = |vcx: &mut VisualTestContext| {
            vcx.run_until_parked();
            wb.read_with(vcx, |wb, _| {
                (wb.state.viewport_width(), wb.state.viewport_height())
            })
        };
        let bar = |name: &str| seen::last_frame().into_iter().any(|a| a.label == name);
        let before = room(vcx);
        assert!(bar("Insert Function"));
        vcx.dispatch_action(ToggleFormulaBar);
        let without_bar = room(vcx);
        assert_eq!(without_bar.0, before.0);
        assert_eq!(without_bar.1, before.1 + 38.);
        assert!(!bar("Insert Function"));
        // Typing in a cell goes on without the bar.
        vcx.simulate_input("12");
        vcx.simulate_keystrokes("enter");
        let shown = wb.read_with(vcx, |wb, _| wb.state.display("A1".parse().unwrap()));
        assert_eq!(shown.as_deref(), Some("12"));

        let header = wb.read_with(vcx, |wb, _| wb.header_size());
        vcx.dispatch_action(ToggleHeadings);
        let without_both = room(vcx);
        assert_eq!(without_both.0, without_bar.0 + header.0);
        assert_eq!(without_both.1, without_bar.1 + header.1);
        vcx.dispatch_action(ToggleHeadings);
        vcx.dispatch_action(ToggleFormulaBar);
        assert_eq!(room(vcx), before);
    }
}
