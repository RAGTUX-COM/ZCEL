//! The controls of a dialog that `dialog.rs` does not already make: the
//! tab strip, the combo box with its list, the spin box, the slider, the
//! list drawn as one, and the grids of colour swatches and of gallery
//! cells. Each is listed for the keyboard as it is made ([`stop_with`]),
//! says what it is to a screen reader, and is drawn by `controls.rs`.
//!
//! The set is whole, so a control may wait here for the first surface
//! that uses it.
#![allow(dead_code)]

use std::cell::{Cell, OnceCell};
use std::rc::Rc;

use gpui::accesskit::{HasPopup, Role};
use gpui::{
    AnyElement, Bounds, Context, Div, ElementId, MouseButton, MouseDownEvent, Pixels, Rgba,
    SharedString, Stateful, Window, anchored, canvas, deferred, div, prelude::*, px,
};

use super::a11y_shell::{Access, Press, on_expand, on_press, widget_id};
use super::controls;
use super::dialog::{
    Adjust, Extra, Pick, access_shortcut, combo_open, drop_access, field_name, focus_on_control,
    focusable, join_radios, pending_access, pressed, revealed, stop_with,
};
use super::dialog_keys::Kind;
use super::{Workbook, colors};
use crate::workbook::tokens;

/// A tab of a dialog's tab strip, which shows its page when chosen. Tabs
/// are put in a [`tabs`] strip, where the arrows go from one to the next.
#[track_caller]
pub(super) fn tab(
    label: impl Into<SharedString>,
    selected: bool,
    cx: &mut Context<Workbook>,
    show: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let show: Press = Rc::new(show);
    let id = widget_id(std::panic::Location::caller(), label.clone());
    let kind = Kind::Radio {
        chosen: selected,
        group: None,
    };
    let (focused, stop_id) = stop_with(&id, kind, false, show.clone(), Extra::default());
    let el = Access::new(Role::Tab, label.clone())
        .selected(selected)
        .current(focused)
        .apply(div().id(id));
    let el = revealed(pressed(el, &stop_id, cx, show), focused);
    controls::tab(el, selected, focused).child(label)
}

/// The strip of a dialog's `tabs`, named `label` for a screen reader: a
/// tab list, one stop of the keyboard.
pub(super) fn tabs(
    label: impl Into<SharedString>,
    tabs: impl IntoIterator<Item = Stateful<Div>>,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let mut tabs: Vec<_> = tabs.into_iter().collect();
    let ids: Vec<ElementId> = tabs
        .iter_mut()
        .filter_map(|t| t.interactivity().element_id.clone())
        .collect();
    join_radios(&ids);
    let el = div().id(SharedString::from(format!("tabs: {label}")));
    controls::tab_strip(Access::new(Role::TabList, label).apply(el)).children(tabs)
}

/// The page under a [`tabs`] strip.
pub(super) fn page() -> Div {
    controls::tab_page(div())
}

/// A combo box named `name` (a row's label, its colon dropped) that
/// shows the `selected` one of `options` and drops them as a list;
/// `pick` runs with the place of the option chosen. The arrows step
/// through the options while it is closed, as in Excel's dialogs. It is
/// `width` wide, and so is its list.
#[track_caller]
pub(super) fn combo(
    name: &str,
    options: &[SharedString],
    selected: Option<usize>,
    width: f32,
    cx: &mut Context<Workbook>,
    pick: impl Fn(&mut Workbook, usize, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let name = field_name(name);
    let id = widget_id(std::panic::Location::caller(), name.clone());
    let pick = Pick(Rc::new(pick));
    let count = options.len();
    let access = pending_access();
    // The press needs the id the stop is given, which is known after it.
    let stop_id: Rc<OnceCell<ElementId>> = Rc::new(OnceCell::new());
    let press: Press = {
        let (stop_id, pick) = (stop_id.clone(), pick.clone());
        Rc::new(move |this, _, cx| {
            if let Some(id) = stop_id.get() {
                this.toggle_combo(id, selected.unwrap_or(0), count, pick.clone(), cx);
            }
        })
    };
    let adjust: Adjust = {
        let pick = pick.clone();
        Rc::new(move |this, forward, window, cx| {
            let to = match (selected, forward) {
                (None, _) => 0,
                (Some(i), true) => (i + 1).min(count.max(1) - 1),
                (Some(i), false) => i.saturating_sub(1),
            };
            if Some(to) != selected && to < count {
                (pick.0)(this, to, window, cx);
            }
        })
    };
    let extra = Extra {
        access: None,
        adjust: Some(adjust),
    };
    let (focused, key) = stop_with(&id, Kind::Combo, false, press.clone(), extra);
    stop_id.set(key.clone()).ok();
    let open = combo_open(&key);
    let value = selected
        .and_then(|i| options.get(i))
        .cloned()
        .unwrap_or_default();
    let el = Access::new(Role::ComboBox, name.clone())
        .value(value.clone())
        .popup(HasPopup::Listbox)
        .expanded(open.is_some())
        .shortcut(access_shortcut(access))
        .current(focused && open.is_none())
        .apply(div().id(id));
    let el = on_expand(focusable(el, &key, cx), open.is_some(), cx, press.clone());
    let el = controls::combo_box(revealed(el, focused), value, focused, open.is_some(), false)
        .relative()
        .w(px(width))
        .flex_none()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.focus_stop_by_id(&key, window, cx);
                press(this, window, cx);
            }),
        );
    let Some(lit) = open else {
        return el;
    };
    let rows = options.iter().enumerate().map(|(i, text)| {
        let row = Access::new(Role::ListBoxOption, text.clone())
            .selected(selected == Some(i))
            .current(i == lit)
            .apply(div().id(i));
        let choose: Press = {
            let pick = pick.clone();
            Rc::new(move |this, window, cx| {
                this.close_combo(cx);
                (pick.0)(this, i, window, cx);
            })
        };
        controls::list_row(on_press(row, cx, choose.clone()), i == lit, false)
            .h(px(tokens::CONTROL_H - 2.))
            .child(text.clone())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    choose(this, window, cx);
                }),
            )
    });
    let list = Access::new(Role::ListBox, name).apply(div().id("list"));
    let list = controls::dropdown_list(list)
        .w(px(width))
        .max_h(px(DROPDOWN_MAX_H))
        .overflow_y_scroll()
        .occlude()
        .children(rows);
    el.child(
        div()
            .absolute()
            .left(px(-tokens::STROKE_THIN))
            .top(px(tokens::CONTROL_H - tokens::STROKE_THIN))
            .child(
                deferred(
                    anchored()
                        .snap_to_window_with_margin(px(tokens::SPACE_4))
                        .child(list),
                )
                .with_priority(1),
            ),
    )
}

/// The most a combo box's list shows before it scrolls.
const DROPDOWN_MAX_H: f32 = 240.;

/// A combo box that cannot be changed now, showing `value`: what Excel
/// shows greyed. It is no stop of the keyboard.
#[track_caller]
pub(super) fn disabled_combo(
    name: &str,
    value: impl Into<SharedString>,
    width: f32,
) -> Stateful<Div> {
    let (name, value) = (field_name(name), value.into());
    drop_access();
    let id = widget_id(std::panic::Location::caller(), name.clone());
    let el = Access::new(Role::ComboBox, name)
        .value(value.clone())
        .disabled(true)
        .apply(div().id(id));
    controls::combo_box(el, value, false, false, true)
        .w(px(width))
        .flex_none()
}

/// A spin box named `label` showing `text`: a text field (see
/// [`super::dialog::field`]) with a pair of arrows that step its value,
/// as Up and Down do; `step` runs with whether the value goes up.
/// `content` is the field's text as the dialog draws it, with the caret
/// when it is `current`, and `enter` makes it the dialog's current field.
#[track_caller]
#[allow(clippy::too_many_arguments)]
pub(super) fn spin(
    label: &str,
    text: &str,
    content: impl IntoElement,
    current: bool,
    width: f32,
    cx: &mut Context<Workbook>,
    enter: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
    step: impl Fn(&mut Workbook, bool, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let label = field_name(label);
    let id = widget_id(std::panic::Location::caller(), label.clone());
    let access = pending_access();
    let step: Adjust = Rc::new(step);
    let extra = Extra {
        access: None,
        adjust: Some(step.clone()),
    };
    let (focused, key) = stop_with(&id, Kind::Spin, current, Rc::new(enter), extra);
    let el = Access::new(Role::SpinButton, label)
        .value(text.to_owned())
        .shortcut(access_shortcut(access))
        .current(current && !focus_on_control())
        .apply(div().id(id));
    let arrow = |name: &'static str, up: bool, cx: &mut Context<Workbook>| {
        let step = step.clone();
        div().id(name).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                step(this, up, window, cx);
                cx.notify();
            }),
        )
    };
    let arrows = controls::spin_arrows(arrow("up", true, cx), arrow("down", false, cx), false);
    controls::text_field(revealed(focusable(el, &key, cx), focused), current, false)
        .w(px(width))
        .flex_none()
        .pr_0()
        .justify_between()
        .child(div().flex_1().overflow_hidden().child(content))
        .child(arrows)
}

/// A spin box that cannot be changed now, showing `text`.
#[track_caller]
pub(super) fn disabled_spin(
    label: &str,
    text: impl Into<SharedString>,
    width: f32,
) -> Stateful<Div> {
    let (label, text) = (field_name(label), text.into());
    drop_access();
    let id = widget_id(std::panic::Location::caller(), label.clone());
    let el = Access::new(Role::SpinButton, label)
        .value(text.clone())
        .disabled(true)
        .apply(div().id(id));
    let arrows = controls::spin_arrows(div().id("up"), div().id("down"), true);
    controls::text_field(el, false, true)
        .w(px(width))
        .flex_none()
        .pr_0()
        .justify_between()
        .child(div().flex_1().overflow_hidden().child(text))
        .child(arrows)
}

/// A slider named `name` at `value` between `min` and `max`: the arrows
/// move it by `step` and a press of the mouse puts the thumb under the
/// pointer; `set` runs with the new value.
///
/// No dialog has one yet: the zoom slider of the status bar is the
/// shell's, and Excel's dialogs that have sliders (Fill Effects) are not
/// built.
#[allow(dead_code, clippy::too_many_arguments)]
#[track_caller]
pub(super) fn slider(
    name: &str,
    value: f32,
    (min, max): (f32, f32),
    step: f32,
    width: f32,
    cx: &mut Context<Workbook>,
    set: impl Fn(&mut Workbook, f32, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let name = field_name(name);
    let id = widget_id(std::panic::Location::caller(), name.clone());
    let access = pending_access();
    let set = Rc::new(set);
    let adjust: Adjust = {
        let set = set.clone();
        Rc::new(move |this, forward, window, cx| {
            let to = slider_step(value, (min, max), step, forward);
            if to != value {
                set(this, to, window, cx);
            }
        })
    };
    let extra = Extra {
        access: None,
        adjust: Some(adjust),
    };
    let nothing: Press = Rc::new(|_, _, _| {});
    let (focused, key) = stop_with(&id, Kind::Slider, false, nothing, extra);
    let el = Access::new(Role::Slider, name)
        .value(format!("{value}"))
        .shortcut(access_shortcut(access))
        .current(focused)
        .apply(div().id(id));
    let span = (max - min).max(f32::EPSILON);
    // Where the slider is, for a press to find the value under it.
    let bounds: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    let measure = {
        let bounds = bounds.clone();
        canvas(move |at, _, _| bounds.set(at), |_, (), _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full()
    };
    let el = revealed(focusable(el, &key, cx), focused);
    controls::slider(el, (value - min) / span, width, focused)
        .child(measure)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.focus_stop_by_id(&key, window, cx);
                let at = bounds.get();
                let along =
                    f32::from(event.position.x - at.left()) / f32::from(at.size.width).max(1.);
                let to = slider_at(along, (min, max), step);
                set(this, to, window, cx);
                cx.notify();
            }),
        )
}

/// The value one `step` on from `value`, kept between `min` and `max`.
fn slider_step(value: f32, (min, max): (f32, f32), step: f32, forward: bool) -> f32 {
    let to = if forward { value + step } else { value - step };
    to.clamp(min, max)
}

/// The value `along` the slider (0 to 1), on the nearest `step`.
fn slider_at(along: f32, (min, max): (f32, f32), step: f32) -> f32 {
    let raw = min + along.clamp(0., 1.) * (max - min);
    let stepped = if step > 0. {
        min + ((raw - min) / step).round() * step
    } else {
        raw
    };
    stepped.clamp(min, max)
}

/// A list drawn as one: the box of [`super::dialog::list`], `height`
/// high, its rows [`row`]s.
pub(super) fn list_box(label: &'static str, height: f32) -> Stateful<Div> {
    super::dialog::new_set();
    controls::list_box(super::dialog::list(label))
        .h(px(height))
        .overflow_y_scroll()
}

/// The `index`th row of a [`list_box`], showing `name` (see
/// [`super::dialog::option`]).
pub(super) fn row(
    index: usize,
    name: impl Into<SharedString>,
    selected: bool,
    current: bool,
    cx: &mut Context<Workbook>,
    select: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let name: SharedString = name.into();
    let select: Press = Rc::new(select);
    let choose = select.clone();
    let el = super::dialog::option(
        div(),
        index,
        name.clone(),
        selected,
        current,
        cx,
        move |wb, w, cx| select(wb, w, cx),
    );
    controls::list_row(on_press(el, cx, choose.clone()), selected, false)
        .child(name)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                choose(this, window, cx);
            }),
        )
}

/// A colour swatch named `name` (the colour's name, which its tooltip
/// shows) in a grid `columns` wide: a cell the arrows reach, which Space
/// or a press chooses with `pick`. `color` is the document's colour, or
/// `None` for the swatch of no colour.
#[track_caller]
pub(super) fn swatch(
    name: impl Into<SharedString>,
    color: Option<Rgba>,
    chosen: bool,
    columns: usize,
    cx: &mut Context<Workbook>,
    pick: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let name: SharedString = name.into();
    let pick: Press = Rc::new(pick);
    let id = widget_id(std::panic::Location::caller(), name.clone());
    let kind = Kind::Cell {
        chosen,
        grid: 0,
        columns,
    };
    let (focused, key) = stop_with(&id, kind, false, pick.clone(), Extra::default());
    let el = Access::new(Role::ListBoxOption, name.clone())
        .selected(chosen)
        .current(focused)
        .apply(div().id(id));
    let el = revealed(pressed(el, &key, cx, pick), focused);
    controls::tooltip(controls::swatch(el, color, chosen, focused), name)
}

/// A grid of [`swatch`]es `columns` wide, named `label` for a screen
/// reader: one stop of the keyboard. Call it before making its swatches'
/// neighbours of another grid.
pub(super) fn swatches(
    label: impl Into<SharedString>,
    columns: usize,
    cells: impl FnOnce() -> Vec<Stateful<Div>>,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    super::dialog::new_set();
    let cells = cells();
    let width = columns as f32 * (controls::SWATCH + controls::SWATCH_GAP) - controls::SWATCH_GAP;
    let el = div().id(SharedString::from(format!("swatches: {label}")));
    Access::new(Role::ListBox, label)
        .apply(el)
        .w(px(width))
        .flex()
        .flex_none()
        .flex_wrap()
        .gap(px(controls::SWATCH_GAP))
        .children(cells)
}

/// A cell of a gallery `columns` wide, named `name`, showing `content`
/// (a preview of a style): a cell the arrows reach, which Space or a
/// press chooses with `pick`.
#[track_caller]
pub(super) fn gallery_cell(
    name: impl Into<SharedString>,
    selected: bool,
    columns: usize,
    content: impl IntoElement,
    cx: &mut Context<Workbook>,
    pick: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let name: SharedString = name.into();
    let pick: Press = Rc::new(pick);
    let id = widget_id(std::panic::Location::caller(), name.clone());
    let kind = Kind::Cell {
        chosen: selected,
        grid: 0,
        columns,
    };
    let (focused, key) = stop_with(&id, kind, false, pick.clone(), Extra::default());
    let el = Access::new(Role::ListBoxOption, name.clone())
        .selected(selected)
        .current(focused)
        .apply(div().id(id));
    let el = revealed(pressed(el, &key, cx, pick), focused);
    controls::tooltip(controls::gallery_cell(el, selected, focused), name).child(content)
}

/// A gallery of [`gallery_cell`]s made by `cells`, named `label` for a
/// screen reader: one stop of the keyboard.
pub(super) fn gallery(
    label: impl Into<SharedString>,
    cells: impl FnOnce() -> Vec<AnyElement>,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    super::dialog::new_set();
    let cells = cells();
    let el = div().id(SharedString::from(format!("gallery: {label}")));
    Access::new(Role::ListBox, label)
        .apply(el)
        .flex()
        .flex_wrap()
        .gap_1()
        .children(cells)
}

/// The text of a label for something that is not there to be changed.
pub(super) fn disabled_label(text: &str) -> Div {
    let (text, key) = controls::access_label(text);
    drop_access();
    div()
        .flex_none()
        .whitespace_nowrap()
        .text_color(colors::fg_disabled())
        .child(controls::underlined(&text, key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slider_steps_between_its_ends_and_lands_on_a_step() {
        assert_eq!(slider_step(50., (10., 400.), 10., true), 60.);
        assert_eq!(slider_step(50., (10., 400.), 10., false), 40.);
        assert_eq!(slider_step(400., (10., 400.), 10., true), 400.);
        assert_eq!(slider_step(10., (10., 400.), 10., false), 10.);
        assert_eq!(slider_at(0., (10., 400.), 10.), 10.);
        assert_eq!(slider_at(1., (10., 400.), 10.), 400.);
        assert_eq!(slider_at(2., (10., 400.), 10.), 400.);
        assert_eq!(slider_at(-1., (10., 400.), 10.), 10.);
        // Halfway is 205, which is not a step: the nearest is taken.
        let half = slider_at(0.5, (10., 400.), 10.);
        assert!(half == 200. || half == 210., "{half}");
        assert_eq!(slider_at(0.5, (0., 1.), 0.), 0.5);
    }
}
