//! Widgets the dialogs share: a backdrop that keeps clicks off the grid,
//! buttons, one-of-a-set choices and checkboxes.

use gpui::{Context, Div, MouseButton, MouseDownEvent, SharedString, Window, div, prelude::*, px};

use super::{Workbook, colors};

/// A full-window layer that swallows clicks, running `on_click`.
pub(super) fn backdrop(
    cx: &mut Context<Workbook>,
    on_click: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                on_click(this, window, cx);
            }),
        )
}

/// The dialog's panel: centred near the top, over a backdrop.
pub(super) fn panel(width: f32, top: f32, window: &Window) -> Div {
    let viewport = window.viewport_size();
    let left = ((f32::from(viewport.width) - width) / 2.).max(0.);
    div()
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(width))
        .p_3()
        .flex()
        .flex_col()
        .bg(colors::surface())
        .border_1()
        .border_color(colors::header_border())
        .rounded_md()
        .shadow_lg()
        .occlude()
        .text_xs()
}

/// A dialog's title line.
pub(super) fn title(text: impl Into<SharedString>) -> Div {
    div()
        .text_sm()
        .font_weight(gpui::FontWeight::BOLD)
        .child(text.into())
}

/// A section heading inside a dialog.
pub(super) fn section(text: &'static str) -> Div {
    div()
        .mt_2()
        .pb_1()
        .border_b_1()
        .border_color(colors::header_border())
        .font_weight(gpui::FontWeight::BOLD)
        .child(text)
}

pub(super) fn button(
    label: impl Into<SharedString>,
    cx: &mut Context<Workbook>,
    press: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Div {
    div()
        .px_3()
        .py(px(2.))
        .rounded_sm()
        .border_1()
        .border_color(colors::header_border())
        .cursor_pointer()
        .hover(|d| d.bg(colors::header_active_bg()))
        .child(label.into())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                press(this, window, cx);
            }),
        )
}

/// One of a set of options, highlighted when chosen.
pub(super) fn choice(
    label: impl Into<SharedString>,
    chosen: bool,
    cx: &mut Context<Workbook>,
    pick: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Div {
    div()
        .px_2()
        .py(px(2.))
        .rounded_sm()
        .border_1()
        .border_color(if chosen {
            colors::accent()
        } else {
            colors::header_border()
        })
        .when(chosen, |d| {
            d.bg(colors::header_active_bg())
                .text_color(colors::accent())
        })
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|d| d.bg(colors::header_active_bg()))
        .child(label.into())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                pick(this, window, cx);
            }),
        )
}

/// A labelled checkbox.
pub(super) fn checkbox(
    label: impl Into<SharedString>,
    checked: bool,
    cx: &mut Context<Workbook>,
    toggle: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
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
        .when(checked, |d| {
            d.bg(colors::accent())
                .text_color(colors::on_accent())
                .child("\u{2713}")
        });
    div()
        .flex()
        .items_center()
        .gap_1()
        .cursor_pointer()
        .child(tick)
        .child(label.into())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                toggle(this, window, cx);
            }),
        )
}
