//! Mark as Final (File > Info): asks, marks the workbook and saves it.
//! While it is marked, a bar above the sheet says so and Edit Anyway
//! takes the mark off; what refuses changes is `state/final_mark.rs`.

use gpui::accesskit::Role;
use gpui::{Context, Div, PromptLevel, Window, actions, div, prelude::*, px};

use super::a11y_shell::Access;
use super::tokens::{self, TokenStyle};
use super::{Workbook, colors, dialog};

actions!(zcel, [MarkAsFinal]);

/// Excel's message bar is 26.5 high.
const BAR_H: f32 = 27.;
const BAR_BUTTON_H: f32 = 21.;

impl Workbook {
    pub(super) fn final_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &MarkAsFinal, window, cx| {
            this.mark_as_final(window, cx);
        }))
    }

    /// Marks the workbook and saves it, once the person agrees; one that
    /// is marked loses the mark.
    pub(super) fn mark_as_final(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() || self.modal_dialog_open() || !self.state.commit() {
            cx.notify();
            return;
        }
        if self.state.is_final() {
            self.edit_anyway(cx);
            return;
        }
        let answer = window.prompt(
            PromptLevel::Info,
            "Mark this workbook as final and save it?",
            Some(
                "A final workbook opens to be read: it can\u{2019}t be changed until someone \
                 chooses Edit Anyway. The mark is a request, not protection.",
            ),
            &["OK", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if !matches!(answer.await, Ok(0)) {
                return;
            }
            let Ok(saved) = this.update_in(cx, |wb, window, cx| {
                wb.close_backstage(window, cx);
                wb.final_bar_closed = false;
                wb.apply(cx, |s| s.set_final(true));
                wb.save(false, window, cx)
            }) else {
                return;
            };
            if !saved.await {
                // Nothing was saved, so the workbook is not marked either.
                let _ = this.update(cx, |wb, cx| {
                    wb.apply(cx, |s| {
                        if s.is_final() {
                            s.undo();
                        }
                    });
                });
            }
        })
        .detach();
    }

    /// Whether Save has nothing to do and is disabled, as Excel has it in
    /// a workbook marked as final. One whose mark is not in its file yet
    /// (put back by Redo) can still be saved; Save As always can.
    pub(super) fn final_and_saved(&self) -> bool {
        self.state.is_final() && self.path.is_some() && !self.is_dirty()
    }

    /// Edit Anyway: the mark comes off.
    fn edit_anyway(&mut self, cx: &mut Context<Self>) {
        self.apply(cx, |s| s.set_final(false));
    }

    /// The bar that says the workbook is final, until it is closed.
    pub(super) fn render_final_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.state.is_final() || self.final_bar_closed {
            return None;
        }
        let edit = dialog::button("Edit Anyway", cx, |this, _, cx| this.edit_anyway(cx));
        let close = dialog::button("Close", cx, |this, _, cx| {
            this.final_bar_closed = true;
            cx.notify();
        });
        const TITLE: &str = "Marked as Final";
        const TEXT: &str = "An author has marked this workbook as final to discourage editing.";
        Some(
            Access::new(Role::Alert, format!("{TITLE}. {TEXT}"))
                .apply(div().id("final-bar"))
                .h(px(BAR_H))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(tokens::SPACE_12))
                .px(px(tokens::SPACE_12))
                .bg(colors::bg4())
                .border_b_1()
                .border_color(colors::stroke1())
                .type_body()
                .text_color(colors::fg1())
                .child(div().flex_none().semibold().child(TITLE))
                .child(div().min_w_0().truncate().child(TEXT))
                .child(edit.h(px(BAR_BUTTON_H)).flex_none())
                .child(div().flex_1())
                .child(close.h(px(BAR_BUTTON_H)).flex_none()),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use zcel_core::{Book, CellRef, DocProperties};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn said() -> Vec<String> {
        seen::last_frame()
            .iter()
            .map(|a| a.label.to_string())
            .collect()
    }

    #[gpui::test]
    fn a_final_workbook_says_so_until_it_is_edited_anyway(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        book.set_properties(DocProperties {
            is_final: true,
            ..DocProperties::default()
        });
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        let bar = |said: &[String]| said.iter().any(|s| s.starts_with("Marked as Final. "));
        assert!(bar(&said()), "{:?}", said());
        vcx.simulate_input("5");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let first = CellRef::new(0, 0);
        assert!(wb.read_with(vcx, |wb, _| wb.state.input(first).is_none()));
        vcx.dispatch_action(MarkAsFinal);
        vcx.run_until_parked();
        assert!(!bar(&said()));
        assert!(!wb.read_with(vcx, |wb, _| wb.state.is_final()));
    }

    #[gpui::test]
    fn a_final_workbook_is_neither_calculated_nor_saved_again(cx: &mut TestAppContext) {
        let mut book = Book::new();
        book.set_properties(DocProperties {
            is_final: true,
            ..DocProperties::default()
        });
        let sheet = book.first_sheet();
        let at = CellRef::new(0, 0);
        book.set_input(sheet, at, "=RAND()").unwrap();
        let file = std::path::PathBuf::from("final.xlsx");
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, Some(file), None, cx));
        let shown = |wb: &Workbook| wb.state.book.get(sheet, at).cloned();
        let before = wb.read_with(vcx, |wb, _| shown(wb));
        wb.update(vcx, |wb, cx| {
            wb.update(cx, crate::state::GridState::calculate_now);
            wb.update(cx, crate::state::GridState::calculate_all);
            assert!(wb.final_and_saved());
            assert!(!wb.control_enabled(crate::workbook::shell_keys::Control::Save));
        });
        assert_eq!(wb.read_with(vcx, |wb, _| shown(wb)), before);
        wb.update(vcx, |wb, cx| {
            wb.edit_anyway(cx);
            assert!(!wb.final_and_saved());
            wb.update(cx, crate::state::GridState::calculate_now);
        });
        assert_ne!(wb.read_with(vcx, |wb, _| shown(wb)), before);
    }

    #[gpui::test]
    fn a_save_that_is_cancelled_leaves_no_mark(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(MarkAsFinal);
        vcx.run_until_parked();
        assert!(vcx.has_pending_prompt());
        vcx.simulate_prompt_answer("OK");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.state.is_final()));
        vcx.simulate_new_path_selection(|_| None);
        vcx.run_until_parked();
        assert!(!wb.read_with(vcx, |wb, _| wb.state.is_final()));
    }

    /// Whatever the ribbon runs, its menus and the default button of the
    /// dialogs it opens included, a final workbook saves as it was.
    #[gpui::test]
    fn nothing_on_the_ribbon_changes_a_final_workbook(cx: &mut TestAppContext) {
        // These open windows or files, are the mark itself, or are let be
        // as in Excel: panes freeze.
        const APART: [&str; 6] = [
            "NewWindow",
            "Print",
            "Save",
            "Open",
            "MarkAsFinal",
            "Freeze",
        ];
        // What else there is to do to a chart that is selected.
        const ON_CHART: [&str; 4] = ["home.", "page_layout.arrange", "chart_", "review."];
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for row in 0..6 {
            for col in 0..3 {
                let text = match row {
                    0 => format!("h{col}"),
                    _ => (row * 7 % 5 + col).to_string(),
                };
                book.set_input(sheet, CellRef::new(row, col), &text)
                    .unwrap();
            }
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        let range = zcel_core::CellRange::new(CellRef::new(0, 0), CellRef::new(5, 2));
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.insert_table(range, true).unwrap();
                s.insert_chart(zcel_core::chart::ChartType::Column).unwrap();
                s.set_final(true);
            });
        });
        let marked = wb.read_with(vcx, |wb, _| wb.state.book.clone());
        let folder = crate::test_folder::Folder::new("final");
        let file = folder.join("Book.xlsx");
        let saved = |book: &Book| {
            zcel_io::save(book, sheet, &file).unwrap();
            let bytes = std::fs::read(&file).unwrap();
            let _ = std::fs::remove_file(&file);
            bytes
        };
        // A save says the second it was made in: two that differ may only
        // be of different ones.
        let as_marked = |book: &Book| (0..5).any(|_| saved(book) == saved(&marked));
        let chart = wb.read_with(vcx, |wb, _| wb.state.drawings().next().map(|d| d.id));
        let mut changed = Vec::new();
        for on_chart in [false, true] {
            // Of one control's like actions (a colour, a function) the first
            // stands for all.
            let mut tried = std::collections::HashSet::new();
            for (id, action) in crate::ribbon::group_off::every_action() {
                let name = action.name();
                if APART.iter().any(|a| name.contains(a))
                    || on_chart && !ON_CHART.iter().any(|tab| id.starts_with(tab))
                    || !tried.insert((id, name))
                {
                    continue;
                }
                let revision = wb.update(vcx, |wb, cx| {
                    wb.update(cx, |s| {
                        s.select(CellRef::new(1, 1), false);
                        s.select_drawing(chart.filter(|_| on_chart));
                    });
                    wb.state.revision()
                });
                vcx.update(|window, cx| window.dispatch_action(action, cx));
                vcx.run_until_parked();
                if wb.read_with(vcx, |wb, _| wb.is_modal()) {
                    vcx.simulate_keystrokes("enter");
                }
                vcx.simulate_keystrokes("escape escape");
                vcx.run_until_parked();
                if wb.read_with(vcx, |wb, _| wb.state.revision()) != revision
                    && !wb.read_with(vcx, |wb, _| as_marked(&wb.state.book))
                {
                    changed.push(format!("{id}: {name}"));
                    wb.update(vcx, |wb, cx| {
                        wb.update(cx, |s| s.book = marked.clone());
                    });
                }
            }
        }
        assert!(changed.is_empty(), "{changed:#?}");
    }
}
