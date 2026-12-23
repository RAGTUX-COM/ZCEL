//! Data > Consolidate: Excel's dialog. The grid does the work
//! (`state/consolidate.rs`). The Reference box takes cells pointed at on
//! the grid, of any sheet.

use gpui::{Context, Div, SharedString, Window, actions, div, prelude::*, px};
use zcel_core::{Consolidation, SubtotalFunction, TextBuffer};

use super::data_tools::DataDialog;
use super::dialog_field::{column, error_line, framed};
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, dialog, widgets};

actions!(zcel, [ConsolidateDialog]);

const WIDTH: f32 = 400.;
const FIELD_W: f32 = 272.;
const FUNCTION_W: f32 = 150.;
const LIST_H: f32 = 96.;

#[derive(Debug)]
pub(super) struct ConsolidateForm {
    reference: TextBuffer,
    options: Consolidation,
    /// The one chosen in All references.
    picked: Option<usize>,
    error: Option<String>,
}

impl ConsolidateForm {
    pub(super) fn buffer_mut(&mut self) -> &mut TextBuffer {
        &mut self.reference
    }

    pub(super) fn buffer(&self) -> &TextBuffer {
        &self.reference
    }

    /// Lists `source`, once, and chooses it.
    fn list(&mut self, source: String) {
        let sources = &mut self.options.sources;
        let known = sources
            .iter()
            .position(|s| s.to_lowercase() == source.to_lowercase());
        self.picked = Some(known.unwrap_or_else(|| {
            sources.push(source);
            sources.len() - 1
        }));
    }
}

impl Workbook {
    pub(super) fn on_consolidate_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ConsolidateDialog, window, cx| {
            let form = ConsolidateForm {
                reference: TextBuffer::default(),
                options: this.state.consolidation(),
                picked: None,
                error: None,
            };
            this.open_data_dialog(DataDialog::Consolidate(Box::new(form)), window, cx);
        }))
    }

    fn consolidate_form(&mut self) -> Option<&mut ConsolidateForm> {
        match self.data_ui.dialog.as_mut()? {
            DataDialog::Consolidate(d) => Some(d),
            _ => None,
        }
    }

    fn change_consolidate(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut ConsolidateForm),
    ) {
        if let Some(d) = self.consolidate_form() {
            d.error = None;
            change(d);
        }
        cx.notify();
    }

    /// Add: lists the reference typed or pointed at. Whether it is one.
    fn add_reference(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(text) = self
            .consolidate_form()
            .map(|d| d.reference.text().to_owned())
        else {
            return false;
        };
        let source = self.state.consolidation_source(&text);
        let read = source.is_ok();
        self.change_consolidate(cx, |d| {
            match source {
                Ok(source) => d.list(source),
                Err(e) => d.error = Some(e),
            }
            d.reference.select_all();
        });
        read
    }

    /// Delete: takes the reference chosen off the list.
    fn delete_reference(&mut self, cx: &mut Context<Self>) {
        self.change_consolidate(cx, |d| {
            if let Some(at) = d.picked.take()
                && at < d.options.sources.len()
            {
                d.options.sources.remove(at);
                d.reference = TextBuffer::default();
            }
        });
    }

    fn confirm_consolidate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // One typed and not added counts too.
        let typed = self
            .consolidate_form()
            .is_some_and(|d| !d.reference.text().trim().is_empty());
        if typed && !self.add_reference(cx) {
            return;
        }
        self.data_dialog_home(cx);
        let Some(options) = self.consolidate_form().map(|d| d.options.clone()) else {
            return;
        };
        let name = self.display_name();
        let name = std::path::Path::new(&name)
            .file_stem()
            .map_or_else(|| name.clone(), |stem| stem.to_string_lossy().into_owned());
        let mut result = Ok(());
        self.apply(cx, |s| result = s.consolidate(&options, &name));
        match result {
            Ok(()) => self.close_data_dialog(window, cx),
            Err(e) => self.change_consolidate(cx, |d| d.error = Some(e)),
        }
    }

    pub(super) fn render_consolidate(
        &self,
        d: &ConsolidateForm,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let functions: Vec<SharedString> = SubtotalFunction::ALL
            .iter()
            .map(|f| SharedString::new_static(f.name()))
            .collect();
        let chosen = SubtotalFunction::ALL
            .iter()
            .position(|f| *f == d.options.function);
        let function = column()
            .child(dialog::label("&Function:"))
            .child(widgets::combo(
                "Function:",
                &functions,
                chosen,
                &[],
                FUNCTION_W,
                cx,
                |this, at, _, cx| {
                    if let Some(f) = SubtotalFunction::ALL.get(at) {
                        this.change_consolidate(cx, |d| d.options.function = *f);
                    }
                },
            ));
        let reference_label = dialog::label("&Reference:");
        let reference = self
            .dialog_field(
                TextTarget::DataTool,
                "Reference",
                d.reference.text(),
                true,
                false,
                window,
                cx,
                |_, _, _| {},
            )
            .w(px(FIELD_W));
        let list_label = dialog::label("All r&eferences:");
        let rows = d.options.sources.iter().enumerate().map(|(i, source)| {
            let source = SharedString::from(source.clone());
            let picked = d.picked == Some(i);
            widgets::row(i, source.clone(), picked, false, cx, move |this, _, cx| {
                let text = source.to_string();
                this.change_consolidate(cx, |d| {
                    d.picked = Some(i);
                    d.reference = TextBuffer::new(text);
                    d.reference.select_all();
                });
            })
        });
        let list = widgets::list_box("All references", LIST_H)
            .w(px(FIELD_W))
            .children(rows);
        let add = dialog::button("&Add", cx, |this, _, cx| {
            this.add_reference(cx);
        });
        let delete = if d.picked.is_some() {
            dialog::button("&Delete", cx, |this, _, cx| this.delete_reference(cx))
        } else {
            dialog::disabled_button("&Delete")
        };
        let top = dialog::checkbox("&Top row", d.options.top, cx, |this, _, cx| {
            this.change_consolidate(cx, |d| d.options.top = !d.options.top);
        });
        let left = dialog::checkbox("&Left column", d.options.left, cx, |this, _, cx| {
            this.change_consolidate(cx, |d| d.options.left = !d.options.left);
        });
        let links = dialog::checkbox(
            "Create links to &source data",
            d.options.links,
            cx,
            |this, _, cx| this.change_consolidate(cx, |d| d.options.links = !d.options.links),
        );
        let panel = dialog::panel("Consolidate", WIDTH, self.bar_height() + 24., window, cx)
            .child(function.mt_1())
            .child(
                div()
                    .mt_2()
                    .flex()
                    .items_end()
                    .justify_between()
                    .child(column().child(reference_label).child(reference))
                    .child(dialog::disabled_button("&Browse...")),
            )
            .child(
                div()
                    .mt_2()
                    .flex()
                    .justify_between()
                    .child(column().child(list_label).child(list))
                    .child(
                        div()
                            .mt_4()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(add)
                            .child(delete),
                    ),
            )
            .child(
                div()
                    .mt_2()
                    .flex()
                    .items_end()
                    .gap_4()
                    .child(framed("Use labels in", column().child(top).child(left)))
                    .child(links),
            )
            .children(error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_consolidate),
                dialog::button("Close", cx, Self::close_data_dialog),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_consolidate(window, cx);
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

    fn press(vcx: &mut VisualTestContext, keys: &str) {
        vcx.simulate_keystrokes(keys);
        vcx.run_until_parked();
    }

    #[gpui::test]
    fn ranges_of_two_sheets_are_added_and_consolidated_by_labels(cx: &mut TestAppContext) {
        let at = |s: &str| s.parse::<CellRef>().unwrap();
        let mut book = Book::new();
        let first = book.first_sheet();
        let other = book.add_sheet(Some("Other"), None).unwrap();
        for (sheet, cell, input) in [
            (first, "A1", "North"),
            (first, "B1", "1"),
            (first, "A2", "South"),
            (first, "B2", "2"),
            (other, "A1", "South"),
            (other, "B1", "10"),
        ] {
            book.set_input(sheet, at(cell), input).unwrap();
        }
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.select(at("D1"), false)));
        vcx.dispatch_action(ConsolidateDialog);
        vcx.run_until_parked();
        // Nothing listed is no reference.
        press(vcx, "enter");
        wb.update(vcx, |wb, _| {
            assert!(wb.consolidate_form().unwrap().error.is_some());
        });
        press(vcx, "a 1 : b 2 alt-a");
        wb.update_in(vcx, |wb, window, cx| {
            assert!(wb.data_takes_cells());
            wb.point_data_sheet(other, window, cx);
            wb.point_data_dialog(at("A1"), false, window, cx);
            wb.point_data_dialog(at("B1"), true, window, cx);
        });
        press(vcx, "alt-a");
        let listed: Vec<String> = seen::last_frame()
            .iter()
            .filter(|n| n.role == Role::ListBoxOption && n.label.contains('!'))
            .map(|n| n.label.to_string())
            .collect();
        assert_eq!(listed, ["Sheet1!$A$1:$B$2", "Other!$A$1:$B$1"]);
        // Taken off the list and typed again.
        press(vcx, "alt-d");
        wb.update(vcx, |wb, _| {
            assert_eq!(wb.consolidate_form().unwrap().options.sources.len(), 1);
        });
        press(vcx, "alt-l alt-r");
        press(vcx, "o t h e r ! a 1 : b 1 enter");
        wb.read_with(vcx, |wb, _| {
            assert!(wb.data_ui.dialog.is_none());
            assert_eq!(wb.state.sheet(), first);
            let text = |cell: &str| wb.state.display(at(cell)).unwrap_or_default();
            assert_eq!(
                ["D1", "E1", "D2", "E2"].map(text),
                ["North", "1", "South", "12"]
            );
            assert_eq!(wb.state.consolidation().sources.len(), 2);
        });
    }
}
