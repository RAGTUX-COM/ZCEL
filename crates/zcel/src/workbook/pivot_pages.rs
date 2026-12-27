//! PivotTable Analyze > Options > Show Report Filter Pages: the dialog
//! that asks which report filter to make the pages of. The grid makes
//! them (`state/pivot_pages.rs`).

use gpui::{Context, Div, MouseButton, MouseDownEvent, Stateful, Window, actions, div, prelude::*};

use super::dialog_field::column;
use super::forms::Form;
use super::{Cancel, Confirm, Workbook, controls, dialog, widgets};

actions!(zcel, [ShowReportFilterPages]);

const DIALOG_W: f32 = 300.;
const LIST_H: f32 = 112.;

pub(super) struct PivotPagesDialog {
    pivot: usize,
    /// The report filters, as the table calls them, each with its field.
    filters: Vec<(usize, String)>,
    picked: usize,
}

impl Workbook {
    pub(super) fn on_pivot_pages_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ShowReportFilterPages, window, cx| {
            this.open_pivot_pages(window, cx);
        }))
    }

    fn open_pivot_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let Some(pivot) = self.state.active_pivot() else {
            let none = "Select a cell in a PivotTable first".to_owned();
            self.pivot_notice(Err(none), cx);
            return;
        };
        let table = &self.state.book.pivot_tables()[pivot];
        let name = |field: usize| table.fields[field].shown_name().to_owned();
        let filters = table.filters.iter().map(|(f, _)| (*f, name(*f)));
        let filters: Vec<(usize, String)> = filters.collect();
        if filters.is_empty() {
            let none = "The PivotTable has no report filter to show pages of".to_owned();
            self.pivot_notice(Err(none), cx);
            return;
        }
        let form = Form::PivotPages(PivotPagesDialog {
            pivot,
            filters,
            picked: 0,
        });
        self.open_form(form, window, cx);
    }

    fn apply_pivot_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::PivotPages(d)) = &self.forms.dialog else {
            return;
        };
        let (pivot, field) = (d.pivot, d.filters[d.picked].0);
        self.close_form(window, cx);
        self.refusable(cx, |s| s.show_pivot_pages(pivot, field));
    }

    pub(super) fn pivot_pages_panel(
        &self,
        d: &PivotPagesDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        // Made before the rows it names, so that its key reaches the list.
        let label = dialog::label("&Show all report filter pages of:");
        let rows: Vec<_> = d
            .filters
            .iter()
            .enumerate()
            .map(|(i, (_, name))| {
                let picked = d.picked == i;
                let pick = move |this: &mut Self, cx: &mut Context<Self>| {
                    if let Some(Form::PivotPages(d)) = &mut this.forms.dialog {
                        d.picked = i;
                        cx.notify();
                    }
                };
                let option = dialog::option(
                    div(),
                    i,
                    name.clone(),
                    picked,
                    picked,
                    cx,
                    move |this, _, cx| pick(this, cx),
                );
                controls::list_row(option, picked, false)
                    .truncate()
                    .child(name.clone())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            pick(this, cx);
                            if event.click_count >= 2 {
                                this.apply_pivot_pages(window, cx);
                            }
                        }),
                    )
            })
            .collect();
        let list = widgets::list_box("Report filters", LIST_H).children(rows);
        self.form_panel("Show Report Filter Pages", DIALOG_W, window, cx)
            .child(column().gap_1().child(label).child(list))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_pivot_pages),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.apply_pivot_pages(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use gpui::accesskit::Role;
    use zcel_core::Book;

    use super::*;
    use crate::state::GridState;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    #[gpui::test]
    fn the_dialog_makes_the_pages_of_the_filter_picked(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut state = GridState::new(Book::new());
        for (cell, text) in [
            ("A1", "Region"),
            ("B1", "Kind"),
            ("C1", "Amount"),
            ("A2", "North"),
            ("B2", "old"),
            ("C2", "1"),
            ("A3", "South"),
            ("B3", "new"),
            ("C3", "2"),
        ] {
            state.set_cell(cell.parse().unwrap(), text).unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(state.book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, _| {
            wb.state.create_pivot_table("Sheet1!A1:C3", None).unwrap();
        });
        let notice = |vcx: &mut gpui::VisualTestContext| {
            wb.update(vcx, |wb, _| wb.notice.take().map(|n| n.text.clone()))
        };
        vcx.dispatch_action(ShowReportFilterPages);
        assert!(notice(vcx).is_some(), "there is no report filter yet");
        wb.update(vcx, |wb, _| {
            let arrange = |p: &mut zcel_core::PivotTable| {
                p.filters = vec![(0, None), (1, None)];
                p.fields[1].caption = Some("Sort of".to_owned());
            };
            wb.state.arrange_pivot(0, arrange).unwrap();
            let at = wb.state.book.pivot_tables()[0].range.start;
            wb.state.select(at, false);
        });
        vcx.dispatch_action(ShowReportFilterPages);
        vcx.run_until_parked();
        let options = || -> Vec<_> {
            let frame = seen::last_frame();
            let options = frame.iter().filter(|n| n.role == Role::ListBoxOption);
            options.map(|n| (n.label.to_string(), n.selected)).collect()
        };
        assert_eq!(options()[0], ("Region".to_owned(), Some(true)));
        vcx.simulate_keystrokes("alt-s down");
        vcx.run_until_parked();
        assert_eq!(options()[1], ("Sort of".to_owned(), Some(true)));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let tabs = |vcx: &mut gpui::VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let book = &wb.state.book;
                let ids = book.sheet_ids().into_iter();
                ids.map(|s| book.sheet_name(s).to_owned())
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(tabs(vcx), ["new", "old", "Sheet2", "Sheet1"]);
        vcx.simulate_keystrokes(crate::workbook::primary("z"));
        vcx.run_until_parked();
        assert_eq!(tabs(vcx), ["Sheet2", "Sheet1"]);
    }
}
