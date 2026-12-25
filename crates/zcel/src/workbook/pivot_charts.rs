//! PivotCharts in the window: the commands that make them, the PivotChart
//! Analyze tab's own, and the buttons on a chart for its table's fields,
//! which open what the buttons of the PivotTable do.

use std::rc::Rc;

use gpui::accesskit::{HasPopup, Role};
use gpui::{
    Action, Context, Div, MenuItem, MouseButton, MouseDownEvent, Stateful, Window, actions, div,
    prelude::*, px,
};
use zcel_core::chart::{ButtonKind, ButtonPlace, ButtonSet, FieldButton, FieldButtons};
use zcel_core::{CellRef, DrawingId};

use super::a11y_shell::{Access, Press, on_expand, on_press};
use super::document::Notice;
use super::pivot_settings::Makes;
use super::{Workbook, controls};
use crate::state::Rect;

actions!(
    zcel,
    [
        InsertPivotChart,
        ToggleAllFieldButtons,
        ExpandChartAxis,
        CollapseChartAxis
    ]
);

/// Shows or hides one of the sets of buttons a PivotChart has.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct ToggleFieldButtons {
    pub set: ButtonSet,
}

/// The menu of Field Buttons, what the chart shows ticked.
pub fn field_buttons_menu(on: Option<FieldButtons>) -> Vec<MenuItem> {
    let on = on.unwrap_or_default();
    let mut items = Vec::new();
    for set in ButtonSet::ALL {
        if set == ButtonSet::All {
            items.push(MenuItem::separator());
        }
        items.push(MenuItem::Action {
            name: set.label().into(),
            action: Box::new(ToggleFieldButtons { set }),
            os_action: None,
            checked: on.is_ticked(set),
            disabled: false,
        });
    }
    items
}

/// What a field's menu hangs from: the cell its button is in, or the
/// bottom left corner of a chart's button, from the corner of the cells.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Under {
    Cell(CellRef),
    Point(f32, f32),
}

impl Workbook {
    pub(super) fn pivot_chart_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InsertPivotChart, window, cx| {
            // In a PivotTable a kind is chosen, elsewhere the data of a
            // new one.
            if this.state.pivot_in_hand().is_some() {
                this.open_insert_chart(None, window, cx);
            } else {
                this.open_create_pivot(Makes::Chart, window, cx);
            }
        }))
        .on_action(cx.listener(|this, action: &ToggleFieldButtons, _, cx| {
            let set = action.set;
            this.make_chart(|s| s.toggle_field_buttons(set), cx);
        }))
        .on_action(cx.listener(|this, _: &ExpandChartAxis, _, cx| {
            this.expand_chart_axis(true, cx);
        }))
        .on_action(cx.listener(|this, _: &CollapseChartAxis, _, cx| {
            this.expand_chart_axis(false, cx);
        }))
        .on_action(cx.listener(|this, _: &ToggleAllFieldButtons, _, cx| {
            this.make_chart(|s| s.toggle_field_buttons(ButtonSet::All), cx);
        }))
    }

    fn expand_chart_axis(&mut self, expand: bool, cx: &mut Context<Self>) {
        if let Some(index) = self.state.chart_pivot() {
            self.expand_axis_of(index, expand, cx);
        }
    }

    fn expand_axis_of(&mut self, index: usize, expand: bool, cx: &mut Context<Self>) {
        if self.state.is_grouped() {
            self.notice = Some(Notice::error(super::sheet_group::NOT_IN_GROUP));
            cx.notify();
            return;
        }
        let mut result = Ok(());
        self.update(cx, |s| result = s.expand_pivot_axis(index, expand));
        if let Err(e) = result {
            self.notice = Some(Notice::error(e));
            cx.notify();
        }
    }

    /// Where a panel `size` large goes that opens under `under`, kept in
    /// the window.
    pub(super) fn panel_under(
        &self,
        under: Under,
        size: (f32, f32),
        window: &Window,
    ) -> (f32, f32) {
        let (x, y) = match under {
            Under::Cell(cell) => (self.col_x(cell.col), self.row_y(cell.row + 1)),
            Under::Point(x, y) => (x, y),
        };
        let viewport = window.viewport_size();
        let most = |size: gpui::Pixels, taken: f32| (f32::from(size) - taken).max(0.);
        (
            (self.grid_left() + self.state.header_width() + x)
                .clamp(0., most(viewport.width, size.0)),
            (self.grid_top() + self.state.header_height() + y)
                .clamp(0., most(viewport.height, size.1)),
        )
    }

    /// The buttons of chart drawing `id`, which is a PivotChart shown at
    /// `rect` of the cells, over where the chart draws them.
    pub(super) fn field_button_layer(
        &self,
        id: DrawingId,
        buttons: &[FieldButton],
        rect: Rect,
        zoom: f32,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let Some((index, _)) = self.state.pivot_chart_at(id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (i, button) in buttons.iter().enumerate() {
            let (x, y, w, h) = button.rect;
            let (x, y, w, h) = (x * zoom, y * zoom, w * zoom, h * zoom);
            let element = div()
                .id(("field-button", u64::from(id.0) << 16 | i as u64))
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .h(px(h));
            let spec = &button.spec;
            let filtered = if spec.filtered { "Filtered" } else { "" };
            let press: Press = match spec.kind {
                // A value field's button has nothing to open.
                ButtonKind::Values => continue,
                ButtonKind::Field(field) => {
                    let under = Under::Point(rect.x + x, rect.y + y + h);
                    let report = button.place == ButtonPlace::Filters;
                    Rc::new(move |this: &mut Self, window, cx| {
                        this.state.select_drawing(Some(id));
                        if report {
                            this.open_pivot_filter(index, field, under, window, cx);
                        } else {
                            this.open_field_menu(index, vec![field], under, window, cx);
                        }
                    })
                }
                ButtonKind::Expand | ButtonKind::Collapse => {
                    let expand = spec.kind == ButtonKind::Expand;
                    Rc::new(move |this: &mut Self, _, cx| {
                        this.expand_axis_of(index, expand, cx);
                    })
                }
            };
            let element = match spec.kind {
                ButtonKind::Field(_) => {
                    // The table's own button for the field is there too.
                    let name = match button.place {
                        ButtonPlace::Filters => format!("Filter {} on the chart", spec.text),
                        _ => format!("Sort and filter {} on the chart", spec.text),
                    };
                    let access = Access::new(Role::Button, name)
                        .description(filtered)
                        .popup(HasPopup::Dialog)
                        .expanded(false);
                    on_expand(access.apply(element), false, cx, press.clone())
                }
                _ => {
                    let name = match spec.kind {
                        ButtonKind::Expand => "Expand Entire Field",
                        _ => "Collapse Entire Field",
                    };
                    let access = Access::new(Role::Button, name);
                    controls::tooltip(on_press(access.apply(element), cx, press.clone()), name)
                }
            };
            out.push(element.cursor_pointer().occlude().on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if !this.is_modal() {
                        press(this, window, cx);
                    }
                }),
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext, size};
    use zcel_core::chart::ChartForm;
    use zcel_core::{Book, DrawingKind};

    use super::*;
    use crate::ribbon::facts::Facts;
    use crate::ribbon::model::Context as RibbonContext;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    /// A window on a list of sales, and a table of it by region on the
    /// sheet shown.
    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.simulate_resize(size(px(1280.), px(800.)));
        vcx.update(|window, cx| {
            wb.update(cx, |wb, cx| {
                for (r, row) in ["Region Amount", "North 1", "South 2", "East 4"]
                    .iter()
                    .enumerate()
                {
                    for (c, text) in row.split(' ').enumerate() {
                        let at = CellRef::new(r as u32, c as u32);
                        wb.state.set_cell(at, text).unwrap();
                    }
                }
                wb.state.insert_pivot_table().unwrap();
                let focus = wb.focus.clone();
                window.focus(&focus, cx);
                cx.notify();
            });
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn seen_names(role: Role) -> Vec<String> {
        let frame = seen::last_frame().into_iter();
        let of_role = frame.filter(|a| a.role == role);
        of_role.map(|a| a.label.to_string()).collect()
    }

    fn has(role: Role, name: &str) -> bool {
        seen_names(role).iter().any(|n| n == name)
    }

    fn values(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Vec<Vec<Option<f64>>> {
        wb.read_with(vcx, |wb, _| {
            let drawing = wb.state.drawings().next().unwrap();
            let DrawingKind::Chart(chart) = &drawing.kind else {
                panic!("a chart")
            };
            let data = wb.state.book.chart_data(wb.state.sheet(), chart);
            let series = data.plots.into_iter().flatten();
            series.map(|s| s.values).collect()
        })
    }

    #[gpui::test]
    fn a_pivot_chart_has_buttons_its_tab_and_its_fields(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        // In a PivotTable the command asks for a kind of chart.
        vcx.dispatch_action(InsertPivotChart);
        vcx.run_until_parked();
        assert!(has(Role::Dialog, "Insert Chart"));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(values(&wb, vcx), [[Some(4.), Some(1.), Some(2.)]]);
        let contexts = wb.read_with(vcx, |wb, _| Facts::read(&wb.state).contexts);
        assert_eq!(contexts, [RibbonContext::PivotChart, RibbonContext::Chart]);
        assert!(has(Role::Pane, "PivotChart Fields"));
        assert!(has(Role::Group, "Axis (Categories)"));
        assert!(has(Role::Button, "Sort and filter Region on the chart"));
        // The button opens the field's menu, whose OK filters both.
        let (_, press) = seen::presses()
            .into_iter()
            .find(|(name, _)| name == "Sort and filter Region on the chart")
            .unwrap();
        wb.update_in(vcx, |wb, window, cx| press(wb, window, cx));
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| wb.state.chart_pivot()), Some(0));
        assert!(has(Role::CheckBox, "North"));
        wb.update_in(vcx, |wb, window, cx| {
            wb.close_field_dialogs(window, cx);
            wb.apply(cx, |s| {
                s.hide_pivot_items(0, 0, vec!["North".into()]).unwrap()
            });
        });
        vcx.run_until_parked();
        assert_eq!(values(&wb, vcx), [[Some(4.), Some(2.)]]);
        let button = seen::last_frame()
            .into_iter()
            .find(|a| a.role == Role::Button && a.label == "Sort and filter Region on the chart")
            .unwrap();
        assert_eq!(button.description.as_deref(), Some("Filtered"));
        // Field Buttons hides them, and Undo brings them back.
        vcx.dispatch_action(ToggleAllFieldButtons);
        vcx.run_until_parked();
        assert!(!has(Role::Button, "Sort and filter Region on the chart"));
        wb.update_in(vcx, |wb, _, cx| {
            wb.apply(cx, |s| {
                s.undo();
            })
        });
        vcx.run_until_parked();
        assert!(has(Role::Button, "Sort and filter Region on the chart"));
    }

    #[gpui::test]
    fn away_from_a_pivot_table_the_data_of_a_new_one_is_asked_for(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update_in(vcx, |wb, _, cx| {
            wb.apply(cx, |s| {
                s.switch_sheet(s.book.sheet_by_name("Sheet1").unwrap());
                s.select(CellRef::new(1, 0), false);
            });
        });
        vcx.dispatch_action(InsertPivotChart);
        vcx.run_until_parked();
        assert!(has(Role::Dialog, "Create PivotChart"));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let of = wb.read_with(vcx, |wb, _| wb.state.chart_pivot());
        assert_eq!(of, Some(1));
        assert!(has(Role::Pane, "PivotChart Fields"));
    }

    #[gpui::test]
    fn a_kind_excel_has_no_pivot_charts_of_is_refused(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update_in(vcx, |wb, _, cx| wb.insert_chart(ChartForm::Bubble, cx));
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.drawings().count(), 0);
            assert!(wb.notice.is_some());
        });
    }
}
