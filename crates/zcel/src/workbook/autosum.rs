//! AutoSum in the window: Alt+= and the commands of the AutoSum button's
//! list (Home > Editing and Formulas > Function Library), which propose
//! a formula in the active cell or write the totals of a selection
//! (`state/autosum.rs`).

use gpui::{Context, Div, KeyBinding, MenuItem, actions, prelude::*};
use zcel_core::autosum::AutoSumFunction;

use super::{CONTEXT, Workbook};

actions!(
    zcel,
    [
        AutoSum,
        AutoSumAverage,
        AutoSumCount,
        AutoSumMax,
        AutoSumMin
    ]
);

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    let ctx = Some(CONTEXT);
    let mut bindings = vec![KeyBinding::new("alt-=", AutoSum, ctx)];
    // Excel for Mac's AutoSum.
    if cfg!(target_os = "macos") {
        bindings.push(KeyBinding::new("cmd-shift-t", AutoSum, ctx));
    }
    bindings
}

/// The AutoSum button's list, in Excel's order and words.
pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::action("Sum", AutoSum),
        MenuItem::action("Average", AutoSumAverage),
        MenuItem::action("Count Numbers", AutoSumCount),
        MenuItem::action("Max", AutoSumMax),
        MenuItem::action("Min", AutoSumMin),
    ]
}

impl Workbook {
    fn auto_sum(&mut self, function: AutoSumFunction, cx: &mut Context<Self>) {
        self.refusable(cx, |s| s.auto_sum(function));
    }

    pub(super) fn on_autosum_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &AutoSum, _, cx| {
            this.auto_sum(AutoSumFunction::Sum, cx);
        }))
        .on_action(cx.listener(|this, _: &AutoSumAverage, _, cx| {
            this.auto_sum(AutoSumFunction::Average, cx);
        }))
        .on_action(cx.listener(|this, _: &AutoSumCount, _, cx| {
            this.auto_sum(AutoSumFunction::Count, cx);
        }))
        .on_action(cx.listener(|this, _: &AutoSumMax, _, cx| {
            this.auto_sum(AutoSumFunction::Max, cx);
        }))
        .on_action(cx.listener(|this, _: &AutoSumMin, _, cx| {
            this.auto_sum(AutoSumFunction::Min, cx);
        }))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::key_bindings;

    #[gpui::test]
    fn alt_equals_proposes_a_sum_and_enter_takes_it(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.apply(&[
            (sheet, CellRef::new(0, 0), "2".into()),
            (sheet, CellRef::new(1, 0), "3".into()),
        ]);
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        let vcx: &mut VisualTestContext = vcx;
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| s.select(CellRef::new(2, 0), false));
        });
        vcx.simulate_keystrokes("alt-=");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.editor().unwrap().buffer.text(), "=SUM(A1:A2)");
        });
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert_eq!(
                wb.state.input(CellRef::new(2, 0)).as_deref(),
                Some("=SUM(A1:A2)")
            );
        });
    }
}
