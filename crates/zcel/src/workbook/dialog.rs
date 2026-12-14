//! Widgets the dialogs share: a backdrop that keeps clicks off the grid,
//! buttons, one-of-a-set choices and checkboxes. Each says what it is to a
//! screen reader (see `a11y_shell.rs`): the panel is a modal Dialog named
//! by its title, and the widgets are named by their labels.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    Context, Div, MouseButton, MouseDownEvent, SharedString, Stateful, Window, div, prelude::*, px,
};

use super::a11y_shell::{Access, Press, on_press, widget_id};
use super::{Workbook, colors};
use crate::workbook::tokens::{self, TokenStyle};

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

/// The dialog's panel: centred near the top, over a backdrop. `name` is
/// its title, as a screen reader names the dialog; the panel takes the
/// keyboard, so the dialog has the focus while it is open.
pub(super) fn panel(
    name: impl Into<SharedString>,
    width: f32,
    top: f32,
    window: &Window,
) -> Stateful<Div> {
    let name: SharedString = name.into();
    let viewport = window.viewport_size();
    let left = ((f32::from(viewport.width) - width) / 2.).max(0.);
    let panel = div().id(SharedString::from(format!("dialog: {name}")));
    Access::new(Role::Dialog, name)
        .modal()
        .apply(panel)
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(width))
        .p_3()
        .flex()
        .flex_col()
        .bg(colors::bg1())
        .border_1()
        .border_color(colors::stroke1())
        .radius_xlarge()
        .elevation(tokens::SHADOW64)
        .occlude()
        .type_body()
        .text_color(colors::fg1())
}

/// A dialog's title line.
pub(super) fn title(text: impl Into<SharedString>) -> Div {
    div().type_body_strong().child(text.into())
}

/// A section heading inside a dialog.
pub(super) fn section(text: &'static str) -> Div {
    div()
        .mt_2()
        .pb_1()
        .border_b_1()
        .border_color(colors::stroke1())
        .semibold()
        .child(text)
}

#[track_caller]
pub(super) fn button(
    label: impl Into<SharedString>,
    cx: &mut Context<Workbook>,
    press: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let press: Press = Rc::new(press);
    let el = div().id(widget_id(std::panic::Location::caller(), label.clone()));
    let el = Access::new(Role::Button, label.clone()).apply(el);
    pressed(el, cx, press)
        .h(px(tokens::CONTROL_H))
        .px_3()
        .flex()
        .items_center()
        .radius_medium()
        .bg(colors::bg1())
        .border_1()
        .border_color(colors::stroke_control())
        .cursor_pointer()
        .hover(|d| d.bg(colors::bg1_hover()))
        .active(|d| d.bg(colors::bg1_pressed()))
        .child(label)
}

/// `el` run by a press of the mouse or a screen reader's Click.
fn pressed(el: Stateful<Div>, cx: &mut Context<Workbook>, press: Press) -> Stateful<Div> {
    let el = on_press(el, cx, press.clone());
    el.on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            press(this, window, cx);
        }),
    )
}

/// One of a set of options, highlighted when chosen: a radio button.
#[track_caller]
pub(super) fn choice(
    label: impl Into<SharedString>,
    chosen: bool,
    cx: &mut Context<Workbook>,
    pick: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let el = div().id(widget_id(std::panic::Location::caller(), label.clone()));
    let el = Access::new(Role::RadioButton, label.clone())
        .toggled(chosen)
        .apply(el);
    pressed(el, cx, Rc::new(pick))
        .h(px(tokens::CONTROL_H))
        .px_2()
        .flex()
        .items_center()
        .radius_medium()
        .border_1()
        .border_color(if chosen {
            colors::stroke_accessible()
        } else {
            colors::stroke_control()
        })
        .when(chosen, |d| d.bg(colors::bg1_selected()))
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|d| d.bg(colors::bg1_hover()))
        .child(label)
}

/// A labelled checkbox.
#[track_caller]
pub(super) fn checkbox(
    label: impl Into<SharedString>,
    checked: bool,
    cx: &mut Context<Workbook>,
    toggle: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let at = std::panic::Location::caller();
    let tick = div()
        .size(px(tokens::SPACE_12))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .radius_small()
        .border_1()
        .border_color(if checked {
            colors::brand_bg()
        } else {
            colors::stroke_accessible()
        })
        .when(checked, |d| {
            d.bg(colors::brand_bg())
                .text_color(colors::fg_on_brand())
                .child("\u{2713}")
        });
    let el = div().id(widget_id(at, label.clone()));
    let el = Access::new(Role::CheckBox, label.clone())
        .toggled(checked)
        .apply(el);
    pressed(el, cx, Rc::new(toggle))
        .flex()
        .items_center()
        .gap_1()
        .cursor_pointer()
        .child(tick)
        .child(label)
}

/// Says what a dialog's text field `el` is: a text input named `label`
/// (a row's label, its colon dropped) with `text` as its value, or with
/// `secret` a password field whose text is not told. The current field,
/// the one with the caret while the dialog has the keyboard, claims the
/// focus, so a screen reader follows Tab from field to field.
#[track_caller]
pub(super) fn field(
    el: Div,
    label: &str,
    text: &str,
    secret: bool,
    current: bool,
) -> Stateful<Div> {
    let label = field_name(label);
    let el = el.id(widget_id(std::panic::Location::caller(), label.clone()));
    let access = if secret {
        Access::new(Role::PasswordInput, label)
    } else {
        Access::new(Role::TextInput, label).value(text.to_owned())
    };
    access.current(current).apply(el)
}

/// A list in a dialog, named `label`, whose rows are [`option`]s.
pub(super) fn list(label: &'static str) -> Stateful<Div> {
    Access::new(Role::ListBox, label).apply(div().id(label))
}

/// The `index`th row of a dialog's [`list`], read as `name`. The selected
/// row has the focus while the dialog has the keyboard and no field is
/// current (pass `current`).
pub(super) fn option(
    el: Div,
    index: usize,
    name: impl Into<SharedString>,
    selected: bool,
    current: bool,
) -> Stateful<Div> {
    Access::new(Role::ListBoxOption, name)
        .selected(selected)
        .current(current)
        .apply(el.id(index))
}

/// A row's label as a field's name: "Refers to:" names the field "Refers
/// to".
pub(super) fn field_name(label: &str) -> SharedString {
    SharedString::from(
        label
            .trim()
            .trim_end_matches([':', '\u{2026}'])
            .trim_end()
            .to_owned(),
    )
}
