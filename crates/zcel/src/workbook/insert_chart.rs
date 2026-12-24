//! The Insert Chart dialog: Excel's All Charts page, with the list of
//! chart types at the left, the type's subtypes in a gallery above, and
//! a preview of the chart the selection would make. It offers the types
//! zcel draws; OK inserts the one chosen (`state/drawings.rs`).

use std::rc::Rc;

use gpui::{
    AnyElement, Context, Div, FocusHandle, MouseButton, MouseDownEvent, Window, actions, div,
    prelude::*, px,
};
use zcel_core::chart::{ChartType, Mark};

use super::dialog_field::{column, row};
use super::document::Notice;
use super::drawings::{chart_canvas, chart_line};
use super::{Cancel, Confirm, Workbook, colors, dialog, widgets};
use crate::workbook::tokens::TokenStyle;

actions!(zcel, [InsertChartDialog]);

/// Excel's Insert Chart is 634 wide: its list of types 113 wide, a
/// subtype's cell 56 square, and a preview 225 by 138, which zcel draws
/// once, larger, since each type has the one subtype.
const DIALOG_W: f32 = 634.;
const TYPES_W: f32 = 113.;
const BODY_H: f32 = 372.;
const CELL: f32 = 56.;
const PREVIEW: (f32, f32) = (450., 276.);
const DIALOG_CONTEXT: &str = "InsertChart";

/// The types in the order of Excel's list, with its names for them and
/// for the subtype zcel draws of each.
const TYPES: [(ChartType, &str, &str); 6] = [
    (ChartType::Column, "Column", "Clustered Column"),
    (ChartType::Line, "Line", "Line"),
    (ChartType::Pie, "Pie", "Pie"),
    (ChartType::Bar, "Bar", "Clustered Bar"),
    (ChartType::Area, "Area", "Area"),
    (ChartType::Scatter, "X Y (Scatter)", "Scatter"),
];

pub(super) struct InsertChartUi {
    /// The type chosen, while the dialog is open.
    pub(super) dialog: Option<ChartType>,
    pub(super) focus: FocusHandle,
}

impl InsertChartUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
        }
    }
}

impl Workbook {
    pub(super) fn insert_chart_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InsertChartDialog, window, cx| {
            this.open_insert_chart(window, cx);
        }))
    }

    fn open_insert_chart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        // With a chart selected it is Change Chart Type, as Excel's
        // Chart Design opens it: on the chart's own type.
        let kind = self
            .state
            .selected_chart()
            .and_then(|(_, c)| c.chart_type());
        self.insert_chart_ui.dialog = Some(kind.unwrap_or(ChartType::Column));
        window.focus(&self.insert_chart_ui.focus, cx);
        cx.notify();
    }

    /// Excel's name for the dialog: Change Chart Type over a chart.
    fn insert_chart_title(&self) -> &'static str {
        if self.state.selected_chart().is_some() {
            "Change Chart Type"
        } else {
            "Insert Chart"
        }
    }

    fn close_insert_chart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.insert_chart_ui.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// OK: makes the chart of the selection, in one step, and closes; a
    /// selection that cannot be charted is said in the status bar.
    fn confirm_insert_chart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.insert_chart_ui.dialog else {
            return;
        };
        self.close_insert_chart(window, cx);
        let mut result = Ok(());
        if let Some((id, chart)) = self.state.selected_chart() {
            let mut chart = (*chart).clone();
            chart.set_type(kind);
            self.apply(cx, |s| {
                if !s.edit_chart(id, chart) {
                    result = Err("The chart could not be changed");
                }
            });
        } else {
            self.apply(cx, |s| result = s.insert_chart(kind));
        }
        if let Err(why) = result {
            self.notice = Some(Notice::error(why));
            cx.notify();
        }
    }

    /// The marks of the chart the selection would make as a `kind`,
    /// `size` large; `None` when the selection cannot be charted.
    fn chart_preview(
        &self,
        kind: ChartType,
        size: (f32, f32),
        window: &Window,
    ) -> Option<Rc<[Mark]>> {
        let (book, sheet) = (&self.state.book, self.state.sheet());
        let chart = book.chart_from_areas(sheet, &self.state.chart_areas(), kind)?;
        let chart = zcel_io::chart_in_its_style(&chart, book, sheet);
        let data = book.chart_data(sheet, &chart);
        let measure = |text: &str, size: f32, bold: bool| {
            f32::from(chart_line(window, text, size, bold, 0).width)
        };
        Some(zcel_core::chart::layout(&chart, &data, size, &measure).into())
    }

    pub(super) fn render_insert_chart(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let kind = self.insert_chart_ui.dialog?;
        let (_, _, subtype) = TYPES.into_iter().find(|(k, ..)| *k == kind)?;
        // Excel's dialog has a Recommended Charts tab before this one;
        // zcel recommends none.
        let title = self.insert_chart_title();
        let strip = widgets::tabs(title, [widgets::tab("All Charts", true, cx, |_, _, _| {})]);
        let rows = TYPES.into_iter().enumerate().map(|(i, (k, name, _))| {
            let chosen = k == kind;
            widgets::row(i, name, chosen, chosen, cx, move |this, _, cx| {
                this.insert_chart_ui.dialog = Some(k);
                cx.notify();
            })
        });
        let types = widgets::list_box("Chart Types", BODY_H)
            .w(px(TYPES_W))
            .flex_none()
            .children(rows);
        // The subtypes of the type: one cell, a small drawing of it.
        let small = self.chart_preview(kind, PREVIEW, window);
        let scale = (CELL - 8.) / PREVIEW.0;
        let cell: AnyElement = match small.clone() {
            Some(marks) => div()
                .w(px(PREVIEW.0 * scale))
                .h(px(PREVIEW.1 * scale))
                .child(chart_canvas(marks, scale))
                .into_any_element(),
            None => div().child(subtype).into_any_element(),
        };
        let subtypes = widgets::gallery("Subtypes", || {
            vec![
                widgets::gallery_cell(
                    subtype,
                    true,
                    1,
                    div()
                        .size(px(CELL))
                        .flex()
                        .items_center()
                        .justify_center()
                        .overflow_hidden()
                        .child(cell),
                    cx,
                    |_, _, _| {},
                )
                .into_any_element(),
            ]
        });
        let preview: AnyElement = match small {
            Some(marks) => div()
                .w(px(PREVIEW.0))
                .h(px(PREVIEW.1))
                // The sheet's ground, which a chart is drawn on.
                .bg(colors::cell_bg())
                .border_1()
                .border_color(colors::stroke1())
                .child(chart_canvas(marks, 1.))
                .into_any_element(),
            None => div()
                .w(px(PREVIEW.0))
                .text_color(colors::fg3())
                .child("Select the numbers to chart, with their headings if they have them")
                .into_any_element(),
        };
        let right = column()
            .gap_2()
            .child(subtypes)
            .child(div().type_body_strong().child(subtype))
            .child(preview);
        let body = row().gap_3().items_start().child(types).child(right);
        let panel = dialog::panel(title, DIALOG_W, self.bar_height() + 24., window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.insert_chart_ui.focus)
            .child(strip)
            .child(widgets::page().p_2p5().child(body))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_insert_chart),
                dialog::button("Cancel", cx, Self::close_insert_chart),
            ]))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.insert_chart_ui.focus, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_insert_chart(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_insert_chart(window, cx);
            }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::backdrop(cx, Self::close_insert_chart))
                .child(panel),
        )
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
    fn insert_chart_lists_excels_types_and_ok_inserts_the_one_chosen(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, _| {
            for (r, (name, n)) in [("Item", "Qty"), ("pear", "3"), ("fig", "1")]
                .iter()
                .enumerate()
            {
                wb.state.set_cell(CellRef::new(r as u32, 0), name).unwrap();
                wb.state.set_cell(CellRef::new(r as u32, 1), n).unwrap();
            }
            wb.state.select(CellRef::new(0, 0), false);
        });
        vcx.dispatch_action(InsertChartDialog);
        vcx.run_until_parked();
        let frame = seen::last_frame();
        let has = |role: Role, name: &str| frame.iter().any(|a| a.role == role && a.label == name);
        assert!(has(Role::Dialog, "Insert Chart"));
        assert!(has(Role::Tab, "All Charts"));
        assert!(has(Role::ListBox, "Chart Types"));
        let types: Vec<&str> = frame
            .iter()
            .skip_while(|a| !(a.role == Role::ListBox && a.label == "Chart Types"))
            .filter(|a| a.role == Role::ListBoxOption)
            .map(|a| a.label.as_str())
            .take(6)
            .collect();
        assert_eq!(
            types,
            ["Column", "Line", "Pie", "Bar", "Area", "X Y (Scatter)"]
        );
        // It opens on Column, whose subtype is Clustered Column.
        assert!(has(Role::ListBox, "Subtypes"));
        assert!(frame.iter().any(|a| a.label == "Clustered Column"));
        // Choosing Pie shows its subtype, and OK inserts a pie chart.
        wb.update(vcx, |wb, cx| {
            wb.insert_chart_ui.dialog = Some(ChartType::Pie);
            cx.notify();
        });
        vcx.run_until_parked();
        // The type's row and its subtype's cell.
        let pies = seen::last_frame()
            .iter()
            .filter(|a| a.label == "Pie")
            .count();
        assert_eq!(pies, 2);
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let (open, kind) = wb.read_with(vcx, |wb, _| {
            (
                wb.insert_chart_ui.dialog.is_some(),
                wb.state.selected_chart().and_then(|(_, c)| c.chart_type()),
            )
        });
        assert!(!open);
        assert_eq!(kind, Some(ChartType::Pie));
        // One step: undo takes the chart away.
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
        assert!(wb.read_with(vcx, |wb, _| wb.state.selected_chart().is_none()));
        // Escape inserts nothing.
        vcx.dispatch_action(InsertChartDialog);
        vcx.run_until_parked();
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        let none = wb.read_with(vcx, |wb, _| {
            wb.insert_chart_ui.dialog.is_none() && wb.state.selected_chart().is_none()
        });
        assert!(none);
    }

    /// Chart Design's Change Chart Type opens this dialog, as Excel's
    /// does: on the selected chart's type, named Change Chart Type, and OK
    /// changes that chart, as one step, rather than adding one.
    #[gpui::test]
    fn over_a_chart_it_changes_the_charts_type(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, _| {
            for (r, (name, n)) in [("Item", "Qty"), ("pear", "3"), ("fig", "1")]
                .iter()
                .enumerate()
            {
                wb.state.set_cell(CellRef::new(r as u32, 0), name).unwrap();
                wb.state.set_cell(CellRef::new(r as u32, 1), n).unwrap();
            }
            wb.state.select(CellRef::new(0, 0), false);
            wb.state.insert_chart(ChartType::Line).unwrap();
        });
        let charts = |wb: &gpui::Entity<Workbook>, vcx: &mut gpui::VisualTestContext| {
            wb.read_with(vcx, |wb, _| wb.state.drawings().count())
        };
        assert_eq!(charts(&wb, vcx), 1);
        vcx.dispatch_action(InsertChartDialog);
        vcx.run_until_parked();
        let frame = seen::last_frame();
        assert!(
            frame
                .iter()
                .any(|a| a.role == Role::Dialog && a.label == "Change Chart Type")
        );
        assert_eq!(
            wb.read_with(vcx, |wb, _| wb.insert_chart_ui.dialog),
            Some(ChartType::Line)
        );
        wb.update(vcx, |wb, _| {
            wb.insert_chart_ui.dialog = Some(ChartType::Pie)
        });
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(charts(&wb, vcx), 1, "no chart added");
        let kind = wb.read_with(vcx, |wb, _| {
            wb.state.selected_chart().and_then(|(_, c)| c.chart_type())
        });
        assert_eq!(kind, Some(ChartType::Pie));
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
        let kind = wb.read_with(vcx, |wb, _| {
            wb.state.drawings().find_map(|d| match &d.kind {
                zcel_core::DrawingKind::Chart(c) => c.chart_type(),
                _ => None,
            })
        });
        assert_eq!(kind, Some(ChartType::Line), "one step");
    }
}
