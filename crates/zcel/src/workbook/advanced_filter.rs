//! Data > Sort & Filter: the Advanced Filter dialog, Clear and Reapply.
//! The grid does the work (`state/advanced_filter.rs`). The dialog's
//! boxes take cells pointed at on the grid.

use gpui::{Context, Div, PromptLevel, Stateful, Window, actions, div, prelude::*, px};
use zcel_core::{AdvancedFilterOptions, CellRange, SheetId, TextBuffer};

use super::data_tools::DataDialog;
use super::dialog_field::{column, disabled_field, error_line, framed, labelled, row};
use super::document::Notice;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, dialog};

actions!(zcel, [AdvancedFilterDialog, ClearFilter, ReapplyFilter]);

const WIDTH: f32 = 320.;
const LABEL_W: f32 = 104.;
const FIELD_W: f32 = 176.;

/// Excel's question when the records need more rows than were given.
const OVERFLOW: &str = "The destination range is not large enough to accommodate all the copied \
                        rows. Data below the destination range will be lost.";

/// What Excel says when the sheet ends before the records do.
const CUT_SHORT: &str = "Not all source records have been copied.";

/// The boxes of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    List,
    Criteria,
    CopyTo,
}

#[derive(Debug)]
pub(super) struct AdvancedForm {
    copy: bool,
    list: TextBuffer,
    criteria: TextBuffer,
    copy_to: TextBuffer,
    unique: bool,
    field: Field,
    error: Option<String>,
}

impl AdvancedForm {
    pub(super) fn buffer_mut(&mut self) -> &mut TextBuffer {
        match self.field {
            Field::List => &mut self.list,
            Field::Criteria => &mut self.criteria,
            Field::CopyTo => &mut self.copy_to,
        }
    }

    pub(super) fn buffer(&self) -> &TextBuffer {
        self.text_of(self.field)
    }

    fn text_of(&self, field: Field) -> &TextBuffer {
        match field {
            Field::List => &self.list,
            Field::Criteria => &self.criteria,
            Field::CopyTo => &self.copy_to,
        }
    }

    fn enter(&mut self, field: Field) {
        self.field = field;
        self.buffer_mut().select_all();
    }
}

impl Workbook {
    pub(super) fn on_advanced_filter_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &AdvancedFilterDialog, window, cx| {
            this.open_advanced_filter(window, cx);
        }))
        .on_action(cx.listener(|this, _: &ClearFilter, _, cx| {
            this.update(cx, |s| s.clear_filter());
        }))
        .on_action(cx.listener(|this, _: &ReapplyFilter, _, cx| {
            this.update(cx, |s| s.reapply_filter());
        }))
    }

    fn open_advanced_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ranges = match self.state.advanced_filter_ranges() {
            Ok(ranges) => ranges,
            Err(e) => {
                self.notice = Some(Notice::error(e));
                return cx.notify();
            }
        };
        let [list, criteria, copy_to] = ranges.map(|range| {
            TextBuffer::new(range.map_or_else(String::new, |r| self.absolute_reference(r, false)))
        });
        let mut form = AdvancedForm {
            copy: false,
            list,
            criteria,
            copy_to,
            unique: false,
            field: Field::List,
            error: None,
        };
        form.enter(Field::List);
        self.open_data_dialog(DataDialog::AdvancedFilter(Box::new(form)), window, cx);
    }

    fn change_advanced(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut AdvancedForm)) {
        if let Some(DataDialog::AdvancedFilter(d)) = &mut self.data_ui.dialog {
            d.error = None;
            f(d);
        }
        cx.notify();
    }

    /// What the dialog asks for, or the box that is wrong and why.
    fn advanced_options(&self, d: &AdvancedForm) -> Result<AdvancedFilterOptions, (Field, String)> {
        let cells = |field: Field| -> Result<(SheetId, CellRange), (Field, String)> {
            self.state
                .cells_named(d.text_of(field).text())
                .map_err(|e| (field, e))
        };
        let list = cells(Field::List)?;
        let criteria = if d.criteria.text().trim().is_empty() {
            None
        } else {
            Some(cells(Field::Criteria)?)
        };
        let copy_to = if d.copy {
            let (sheet, range) = cells(Field::CopyTo)?;
            if sheet != self.state.sheet() {
                let e = "You can only copy filtered data to the active sheet.";
                return Err((Field::CopyTo, e.to_owned()));
            }
            Some(range)
        } else {
            None
        };
        Ok(AdvancedFilterOptions {
            list,
            criteria,
            copy_to,
            unique: d.unique,
        })
    }

    fn confirm_advanced(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.data_dialog_home(cx);
        let Some(DataDialog::AdvancedFilter(d)) = &self.data_ui.dialog else {
            return;
        };
        let planned = self.advanced_options(d).and_then(|options| {
            let field = d.field;
            let plan = self.state.plan_advanced_filter(&options);
            plan.map_err(|e| (field, e)).map(|plan| (options, plan))
        });
        let (options, plan) = match planned {
            Ok(planned) => planned,
            Err((field, error)) => return self.refuse_advanced(field, error, cx),
        };
        if !plan.overflows {
            return self.run_advanced(&options, window, cx);
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            OVERFLOW,
            Some("Continue anyway?"),
            &["Yes", "No"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update_in(cx, |wb, window, cx| {
                    wb.run_advanced(&options, window, cx);
                });
            }
        })
        .detach();
    }

    fn refuse_advanced(&mut self, field: Field, error: String, cx: &mut Context<Self>) {
        self.change_advanced(cx, |d| {
            d.enter(field);
            d.error = Some(error);
        });
    }

    fn run_advanced(
        &mut self,
        options: &AdvancedFilterOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut result = Ok(false);
        self.apply(cx, |s| {
            result = s.plan_advanced_filter(options).and_then(|plan| {
                let cut_short = plan.cut_short;
                s.run_advanced_filter(plan).map(|()| cut_short)
            });
        });
        match result {
            Ok(cut_short) => {
                self.close_data_dialog(window, cx);
                if cut_short {
                    self.notice = Some(Notice::error(CUT_SHORT));
                }
            }
            Err(e) => self.refuse_advanced(Field::List, e, cx),
        }
    }

    #[track_caller]
    fn advanced_field(
        &self,
        d: &AdvancedForm,
        (name, field): (&'static str, Field),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.dialog_field(
            TextTarget::DataTool,
            name,
            d.text_of(field).text(),
            d.field == field,
            false,
            window,
            cx,
            move |this, _, cx| this.change_advanced(cx, |d| d.enter(field)),
        )
        .w(px(FIELD_W))
    }

    pub(super) fn render_advanced_filter(
        &self,
        d: &AdvancedForm,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut in_place =
            dialog::choice("&Filter the list, in-place", !d.copy, cx, |this, _, cx| {
                this.change_advanced(cx, |d| {
                    d.copy = false;
                    if d.field == Field::CopyTo {
                        d.enter(Field::List);
                    }
                });
            });
        let mut copy = dialog::choice("C&opy to another location", d.copy, cx, |this, _, cx| {
            this.change_advanced(cx, |d| d.copy = true);
        });
        dialog::join([&mut in_place, &mut copy]);
        let list = labelled(dialog::label("&List range:"), LABEL_W);
        let list = row().child(list).child(self.advanced_field(
            d,
            ("List range", Field::List),
            window,
            cx,
        ));
        let criteria = labelled(dialog::label("&Criteria range:"), LABEL_W);
        let criteria = row().child(criteria).child(self.advanced_field(
            d,
            ("Criteria range", Field::Criteria),
            window,
            cx,
        ));
        let to = labelled(dialog::label("Copy &to:"), LABEL_W);
        let to = if d.copy {
            row()
                .child(to)
                .child(self.advanced_field(d, ("Copy to", Field::CopyTo), window, cx))
        } else {
            row()
                .child(to)
                .child(disabled_field("Copy to", d.copy_to.text().to_owned()).w(px(FIELD_W)))
        };
        let unique = dialog::checkbox("Unique &records only", d.unique, cx, |this, _, cx| {
            this.change_advanced(cx, |d| d.unique = !d.unique);
        });
        let panel = dialog::panel(
            "Advanced Filter",
            WIDTH,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .child(framed("Action", column().child(in_place).child(copy)).mt_1())
        .child(
            div()
                .mt_2()
                .flex()
                .flex_col()
                .gap_1()
                .child(list)
                .child(criteria)
                .child(to),
        )
        .child(div().mt_2().child(unique))
        .children(error_line(d.error.as_deref()))
        .child(dialog::buttons([
            dialog::default_button("OK", cx, Self::confirm_advanced),
            dialog::button("Cancel", cx, Self::close_data_dialog),
        ]))
        .on_action(cx.listener(|this, _: &Confirm, window, cx| {
            this.confirm_advanced(window, cx);
        }))
        .on_action(cx.listener(|this, _: &Cancel, window, cx| {
            this.close_data_dialog(window, cx);
        }));
        self.data_dialog_layer(panel, cx)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (at, input) in [
            ("A1", "Fruit"),
            ("A2", "apple"),
            ("A3", "pear"),
            ("A4", "apple"),
            ("C1", "Fruit"),
            ("C2", "a"),
            ("E4", "old"),
        ] {
            book.set_input(sheet, at.parse().unwrap(), input).unwrap();
        }
        let other = book.add_sheet(Some("Other"), None).unwrap();
        for (at, input) in [("B2", "fruit"), ("B3", "pear")] {
            book.set_input(other, at.parse().unwrap(), input).unwrap();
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

    fn press(vcx: &mut VisualTestContext, keys: &str) {
        vcx.simulate_keystrokes(keys);
        vcx.run_until_parked();
    }

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn value(label: &str) -> Option<String> {
        let frame = seen::last_frame();
        let node = frame.iter().find(|n| n.label == label);
        node.and_then(|n| n.value.as_deref().map(str::to_owned))
    }

    #[gpui::test]
    fn a_list_is_filtered_by_criteria_pointed_at_and_cleared(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(AdvancedFilterDialog);
        vcx.run_until_parked();
        assert_eq!(value("List range").as_deref(), Some("$A$1:$A$4"));
        press(vcx, "alt-c");
        // On another sheet, dragged from its first cell to its last.
        wb.update_in(vcx, |wb, window, cx| {
            let other = wb.state.book.sheet_by_name("Other").unwrap();
            wb.point_data_sheet(other, window, cx);
            wb.point_data_dialog(at("B2"), false, window, cx);
            wb.point_data_dialog(at("B3"), true, window, cx);
        });
        vcx.run_until_parked();
        assert_eq!(value("Criteria range").as_deref(), Some("Other!$B$2:$B$3"));
        press(vcx, "enter");
        let hidden = |wb: &Workbook| {
            let rows = wb.state.book.hidden_rows(wb.state.sheet());
            rows.map(|r| r + 1).collect::<Vec<_>>()
        };
        wb.read_with(vcx, |wb, _| {
            assert!(wb.data_ui.dialog.is_none());
            assert_eq!(wb.state.book.sheet_name(wb.state.sheet()), "Sheet1");
            assert_eq!(hidden(wb), [2, 4]);
        });
        vcx.dispatch_action(ClearFilter);
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| hidden(wb).is_empty()));
    }

    #[gpui::test]
    fn records_the_sheet_has_no_room_for_are_told_of(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(AdvancedFilterDialog);
        vcx.run_until_parked();
        press(vcx, "alt-o alt-t");
        press(vcx, "g 1 0 4 8 5 7 5 enter");
        wb.read_with(vcx, |wb, _| {
            assert!(wb.data_ui.dialog.is_none());
            let last = wb.state.display(at("G1048576"));
            assert_eq!(last.as_deref(), Some("apple"));
            let notice = wb.notice.as_ref().map(|n| n.text.to_string());
            assert_eq!(notice.as_deref(), Some(CUT_SHORT));
        });
    }

    #[gpui::test]
    fn unique_records_are_copied_after_a_question(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(AdvancedFilterDialog);
        vcx.run_until_parked();
        press(vcx, "alt-o alt-t");
        press(vcx, "enter");
        let error = |wb: &Workbook| match &wb.data_ui.dialog {
            Some(DataDialog::AdvancedFilter(d)) => d.error.clone(),
            _ => None,
        };
        let said = wb.read_with(vcx, |wb, _| error(wb));
        assert_eq!(said.as_deref(), Some("Reference isn't valid."));
        // Two rows for the headings and two records.
        press(vcx, "e 1 : e 2 alt-r enter");
        assert!(vcx.has_pending_prompt());
        vcx.simulate_prompt_answer("Yes");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(wb.data_ui.dialog.is_none());
            let text = |cell: &str| wb.state.display(at(cell)).unwrap_or_default();
            assert_eq!(
                ["E1", "E2", "E3", "E4"].map(text),
                ["Fruit", "apple", "pear", ""]
            );
        });
    }
}
