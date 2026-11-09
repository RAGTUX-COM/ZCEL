//! Sorting from the Data menu, and the AutoFilter: dropdown buttons on its
//! headings and the menu of a column's values they open.

use std::ops::Range;

use gpui::{
    Context, Div, MouseButton, MouseDownEvent, SharedString, Window, div, prelude::*, px,
    uniform_list,
};
use zcel_core::{ColumnFilter, SheetId};

use super::document::Notice;
use super::{HEADER_H, HEADER_W, Workbook, colors};

const BUTTON_W: f32 = 16.;
const MENU_W: f32 = 220.;
const ITEM_H: f32 = 22.;
/// Height of the scrolling list of values.
const LIST_H: f32 = 198.;

/// The open value menu of one filter column. Ticks change only this
/// until OK applies them.
pub(super) struct FilterMenu {
    sheet: SheetId,
    col: u32,
    values: Vec<String>,
    checked: Vec<bool>,
    /// Whether empty cells show; `None` when the column has none.
    blanks: Option<bool>,
    /// The condition the column is filtered by, when it is one rather
    /// than a list of values.
    criteria: Option<String>,
}

impl FilterMenu {
    fn all_checked(&self) -> bool {
        self.checked.iter().all(|c| *c) && self.blanks.unwrap_or(true)
    }

    fn set_all(&mut self, on: bool) {
        self.checked.iter_mut().for_each(|c| *c = on);
        if let Some(b) = &mut self.blanks {
            *b = on;
        }
    }

    /// The filter the ticks describe, `None` when everything shows.
    fn filter(&self) -> Option<ColumnFilter> {
        (!self.all_checked()).then(|| ColumnFilter {
            values: self
                .values
                .iter()
                .zip(&self.checked)
                .filter(|(_, c)| **c)
                .map(|(v, _)| v.clone())
                .collect(),
            blanks: self.blanks.unwrap_or(false),
            criteria: None,
        })
    }
}

impl Workbook {
    /// Data > Sort: by the active cell's column.
    pub(super) fn sort(&mut self, descending: bool, cx: &mut Context<Self>) {
        let mut result = Ok(());
        self.update(cx, |s| result = s.sort_by_active(descending));
        self.report(result);
    }

    /// Data > Filter: turns the AutoFilter on or off.
    pub(super) fn toggle_filter(&mut self, cx: &mut Context<Self>) {
        self.filter_menu = None;
        let mut result = Ok(());
        self.update(cx, |s| result = s.toggle_filter());
        self.report(result);
    }

    fn report(&mut self, result: Result<(), &'static str>) {
        if let Err(e) = result {
            self.notice = Some(Notice::error(e));
        }
    }

    /// Dropdown buttons over the filter's headings, if `row` holds them.
    pub(super) fn filter_buttons(
        &self,
        row: u32,
        cols: &[u32],
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let Some(filter) = self.state.auto_filter().filter(|f| f.header_row() == row) else {
            return Vec::new();
        };
        let (first, last) = (filter.range.start.col, filter.range.end.col);
        let row_h = self.state.row_height(row);
        cols.iter()
            .copied()
            .filter(|col| (first..=last).contains(col))
            .map(|col| {
                let filtered = filter.columns.contains_key(&col);
                let right = self.state.col_offset(col) + self.state.col_width(col);
                div()
                    .absolute()
                    .top(px((row_h - BUTTON_W) / 2.))
                    .left(px(HEADER_W + right - BUTTON_W - 3.))
                    .size(px(BUTTON_W))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_sm()
                    .border_1()
                    .border_color(colors::header_border())
                    .bg(if filtered {
                        colors::header_active_bg()
                    } else {
                        colors::header_bg()
                    })
                    .text_xs()
                    .text_color(if filtered {
                        colors::accent()
                    } else {
                        colors::muted()
                    })
                    .cursor_pointer()
                    .occlude()
                    .child(if filtered { "\u{25bc}" } else { "\u{25be}" })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.focus(&this.focus);
                            this.open_filter_menu(col, cx);
                        }),
                    )
            })
            .collect()
    }

    fn open_filter_menu(&mut self, col: u32, cx: &mut Context<Self>) {
        if !self.state.commit() {
            return;
        }
        let (values, has_blanks) = self.state.filter_values(col);
        let current = self
            .state
            .auto_filter()
            .and_then(|f| f.columns.get(&col))
            .cloned();
        let checked = values
            .iter()
            .map(|v| current.as_ref().is_none_or(|f| f.matches(Some(v))))
            .collect();
        let blanks = has_blanks.then(|| current.as_ref().is_none_or(|f| f.blanks));
        let criteria = current
            .as_ref()
            .and_then(|f| f.criteria.as_ref())
            .map(ToString::to_string);
        self.filter_menu = Some(FilterMenu {
            sheet: self.state.sheet(),
            col,
            values,
            checked,
            blanks,
            criteria,
        });
        cx.notify();
    }

    fn close_filter_menu(&mut self, cx: &mut Context<Self>) {
        self.filter_menu = None;
        cx.notify();
    }

    fn edit_filter_menu(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut FilterMenu)) {
        if let Some(menu) = &mut self.filter_menu {
            edit(menu);
            cx.notify();
        }
    }

    /// The open filter menu, under its heading, over a backdrop that closes
    /// it when clicked.
    pub(super) fn render_filter_menu(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let filter = self.state.auto_filter();
        let still_open = self.filter_menu.as_ref().is_some_and(|m| {
            m.sheet == self.state.sheet() && filter.is_some_and(|f| f.range.contains_col(m.col))
        });
        if !still_open {
            self.filter_menu = None;
            return None;
        }
        let menu = self.filter_menu.as_ref()?;
        let col = menu.col;
        let header = filter?.header_row();

        let viewport = window.viewport_size();
        let left = (HEADER_W + self.state.col_offset(col))
            .clamp(0., (f32::from(viewport.width) - MENU_W).max(0.));
        // Below the bars above the grid, the column headers, and the
        // heading row, wherever frozen and hidden rows put it.
        let top = self.bar_height()
            + self.find.height()
            + self.conditional.height()
            + HEADER_H
            + self.row_y(header + 1);

        let action = |label: &'static str, descending: bool, cx: &mut Context<Self>| {
            Self::menu_item(cx).child(label).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.filter_menu = None;
                    let mut result = Ok(());
                    this.update(cx, |s| result = s.sort_filter_column(col, descending));
                    this.report(result);
                }),
            )
        };
        let all = Self::checkbox(
            "(Select All)",
            menu.all_checked(),
            |m| m.set_all(!m.all_checked()),
            cx,
        );
        let list = uniform_list(
            "filter-values",
            menu.values.len(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                let Some(menu) = &this.filter_menu else {
                    return Vec::new();
                };
                range
                    .map(|i| {
                        let label = menu.values[i].clone();
                        Self::checkbox(
                            label,
                            menu.checked[i],
                            move |m| m.checked[i] = !m.checked[i],
                            cx,
                        )
                    })
                    .collect()
            }),
        )
        .h(px(LIST_H.min(ITEM_H * menu.values.len() as f32)));
        let blanks = menu.blanks.map(|on| {
            Self::checkbox(
                "(Blanks)",
                on,
                |m| {
                    if let Some(b) = &mut m.blanks {
                        *b = !*b;
                    }
                },
                cx,
            )
        });
        let ok = Self::filter_button("OK", cx, |this, cx| {
            let Some(menu) = this.filter_menu.take() else {
                return;
            };
            let filter = menu.filter();
            this.update(cx, |s| s.set_column_filter(menu.col, filter));
        });
        let cancel = Self::filter_button("Cancel", cx, Self::close_filter_menu);
        // A filter by a condition, which the list cannot show: say what it
        // is and offer to clear it.
        let criteria = menu.criteria.clone().map(|text| {
            div()
                .px_2()
                .py_1()
                .text_xs()
                .text_color(colors::muted())
                .child(SharedString::from(format!("Filtered: {text}")))
        });
        let clear = menu.criteria.is_some().then(|| {
            Self::menu_item(cx).child("Clear Filter").on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.filter_menu = None;
                    this.update(cx, |s| s.set_column_filter(col, None));
                }),
            )
        });

        let separator = || div().my_1().h(px(1.)).bg(colors::header_border());
        let panel = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(MENU_W))
            .py_1()
            .flex()
            .flex_col()
            .bg(colors::surface())
            .border_1()
            .border_color(colors::header_border())
            .rounded_md()
            .shadow_lg()
            .occlude()
            .child(action("Sort Ascending", false, cx))
            .child(action("Sort Descending", true, cx))
            .child(separator())
            .children(criteria)
            .children(clear)
            .child(all)
            .child(list)
            .children(blanks)
            .child(separator())
            .child(
                div()
                    .px_2()
                    .py_1()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(ok)
                    .child(cancel),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
            );
        let backdrop = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.close_filter_menu(cx);
                }),
            );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(backdrop)
                .child(panel),
        )
    }

    fn filter_button(
        label: &'static str,
        cx: &mut Context<Self>,
        press: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Div {
        div()
            .px_3()
            .py(px(2.))
            .rounded_sm()
            .border_1()
            .border_color(colors::header_border())
            .cursor_pointer()
            .hover(|d| d.bg(colors::header_active_bg()))
            .child(label)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    press(this, cx);
                }),
            )
    }

    fn menu_item(_: &mut Context<Self>) -> Div {
        div()
            .h(px(ITEM_H))
            .px_2()
            .flex()
            .items_center()
            .cursor_pointer()
            .hover(|d| d.bg(colors::header_active_bg()))
    }

    /// A ticked or unticked row of the menu; clicking runs `toggle`.
    fn checkbox(
        label: impl Into<SharedString>,
        checked: bool,
        toggle: impl Fn(&mut FilterMenu) + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        let tick = div()
            .size(px(12.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_sm()
            .border_1()
            .border_color(if checked {
                colors::accent()
            } else {
                colors::muted()
            })
            .text_xs()
            .when(checked, |d| {
                d.bg(colors::accent())
                    .text_color(colors::on_accent())
                    .child("\u{2713}")
            });
        Self::menu_item(cx)
            .gap_2()
            .child(tick)
            .child(
                div()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(label.into()),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.edit_filter_menu(cx, &toggle);
                }),
            )
    }
}
