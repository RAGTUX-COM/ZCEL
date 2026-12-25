//! A chart sheet in the window: where a worksheet has its headers and
//! cells, the chart alone, as large as the window has room for in the
//! proportions of its page. Its chart is edited as an embedded one is.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, MenuItem, MouseButton, MouseDownEvent, Window, div, prelude::*, px,
};
use zcel_core::DrawingKind;

use super::Workbook;
use super::a11y_shell::Access;
use super::drawings::placeholder;
use super::theme::colors;
use crate::state::Rect;

/// What is left free around the chart, in pixels.
const ROOM: f32 = 12.;

impl Workbook {
    /// The chart sheet shown, `room` wide and high.
    pub(super) fn render_chart_sheet(
        &mut self,
        room: (f32, f32),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let sheet = self.state.sheet();
        let (w, h) = self.state.book.chart_sheet_size(sheet);
        let zoom = ((room.0 - 2. * ROOM) / w)
            .min((room.1 - 2. * ROOM) / h)
            .max(0.05);
        let drawing = self
            .state
            .selected_drawing()
            .or_else(|| self.state.drawings().next())
            .cloned();
        let content = drawing.as_ref().map(|drawing| match &drawing.kind {
            DrawingKind::Chart(chart) => {
                self.chart_element(drawing.id, chart, (w, h), zoom, window)
            }
            _ => placeholder(drawing).into_any_element(),
        });
        // The parts of the chart, selected as on an embedded one.
        self.drawings.chart_sheet_at = Some(((w, h), zoom));
        let parts = drawing.as_ref().and_then(|drawing| match &drawing.kind {
            DrawingKind::Chart(chart) if self.state.selected_chart().is_some() => {
                Some(self.chart_part_layer(drawing.id, chart, (w, h), zoom, window, cx))
            }
            _ => None,
        });
        let buttons = drawing.as_ref().map(|drawing| {
            let at = Rect {
                x: (room.0 - w * zoom) / 2. - self.state.header_width(),
                y: (room.1 - h * zoom) / 2. - self.state.header_height(),
                w: w * zoom,
                h: h * zoom,
            };
            self.chart_field_buttons(drawing.id, at, zoom, cx)
        });
        let name = self.state.book.sheet_name(sheet).to_owned();
        let title = drawing.as_ref().and_then(|d| match &d.kind {
            DrawingKind::Chart(chart) => Some(chart.title_input()).filter(|t| !t.is_empty()),
            _ => None,
        });
        let described = title.map_or_else(|| "Chart".to_owned(), |t| format!("Chart: {t}"));
        Access::new(Role::Group, name)
            .description(described)
            .current(true)
            .apply(div().id("chart-sheet"))
            .flex_1()
            .min_h_0()
            .w(px(room.0))
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .bg(colors::bg3())
            .child(
                div()
                    .relative()
                    .w(px(w * zoom))
                    .h(px(h * zoom))
                    .flex_none()
                    .border_1()
                    .border_color(colors::grid_selection())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            if this.is_modal() {
                                return;
                            }
                            window.focus(&this.focus, cx);
                            this.close_menu(cx);
                            // As on an embedded chart.
                            if event.click_count == 2 && this.state.selected_chart().is_some() {
                                this.ribbon_opened_drawing(cx);
                                this.open_chart_dialog(window, cx);
                            } else if let Some((id, _)) = this.state.selected_chart() {
                                this.press_chart_part(id, true, event, window, cx);
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if this.is_modal() || this.state.selected_chart().is_none() {
                                return;
                            }
                            this.open_menu(
                                vec![MenuItem::action(
                                    "Edit Chart\u{2026}",
                                    super::charts::EditChart,
                                )],
                                event.position,
                                cx,
                            );
                        }),
                    )
                    .children(content)
                    .children(buttons.into_iter().flatten())
                    .children(parts.into_iter().flatten()),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::ribbon::model::Context as RibbonContext;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    #[gpui::test]
    fn f11_shows_a_chart_sheet_whose_chart_is_edited_as_any(cx: &mut TestAppContext) {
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
        vcx.simulate_keystrokes("f11");
        vcx.run_until_parked();
        let shown = |role: Role, name: &str| {
            seen::last_frame()
                .iter()
                .find(|a| a.role == role && a.label == name)
                .cloned()
        };
        // The chart is there instead of cells, and holds the keyboard.
        let chart = shown(Role::Group, "Chart1").expect("the chart sheet");
        assert_eq!(chart.description.as_deref(), Some("Chart"));
        assert!(chart.current);
        assert!(shown(Role::Tab, "Chart1").is_some());
        assert!(!seen::last_frame().iter().any(|a| a.role == Role::ScrollBar));
        let facts = wb.read_with(vcx, |wb, _| crate::ribbon::facts::Facts::read(&wb.state));
        assert_eq!(facts.contexts, [RibbonContext::Chart]);
        // Typing enters nothing: there is no cell to take it.
        vcx.simulate_keystrokes("5");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| assert!(wb.state.editor().is_none()));
        vcx.dispatch_action(super::super::charts::EditChart);
        vcx.run_until_parked();
        assert!(shown(Role::Dialog, "Edit Chart").is_some());
    }
}
