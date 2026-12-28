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

use gpui::accesskit::{HasPopup, Role, Toggled};
use gpui::{
    AnyElement, Bounds, Context, Div, ElementId, MouseButton, MouseDownEvent, Pixels, Rgba,
    SharedString, Stateful, Window, anchored, canvas, deferred, div, prelude::*, px,
};

use super::a11y_shell::{Access, Press, on_expand, on_press, widget_id};
use super::controls;
use super::dialog::{
    self, Adjust, ComboList, Extra, Pick, access_shortcut, combo_open, drop_access, field_name,
    focus_on_control, focusable, join_radios, pending_access, pressed, revealed, stop_with,
    typed_in,
};
use super::dialog_keys::{Key, Kind};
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

/// The closed part of a combo box, made and listed for the keyboard, and
/// what its list needs when it is open.
struct Combo {
    el: Stateful<Div>,
    /// The item lit in its list, while the list is open.
    lit: Option<usize>,
    pick: Pick,
}

/// What a combo box is besides its name: what it shows, as an element
/// and as a screen reader's value, the option selected and its list.
struct ComboParts {
    id: ElementId,
    name: SharedString,
    shown: AnyElement,
    value: SharedString,
    selected: Option<usize>,
    list: ComboList,
    width: f32,
    /// It is a button that drops a menu: it has no value for the arrows to
    /// step, and Up and Down open the menu.
    menu: bool,
}

/// Makes the closed part of a combo box: a stop of the keyboard whose
/// press opens the list and whose arrows step through the options.
fn combo_closed(parts: ComboParts, cx: &mut Context<Workbook>, pick: Pick) -> Combo {
    let ComboParts {
        id,
        name,
        shown,
        value,
        selected,
        list,
        width,
        menu,
    } = parts;
    let access = pending_access();
    // Where the keys start when none is selected.
    let start = (0..list.count)
        .find(|i| !list.skip.contains(i))
        .unwrap_or(0);
    // The press needs the id the stop is given, which is known after it.
    let stop_id: Rc<OnceCell<ElementId>> = Rc::new(OnceCell::new());
    let press: Press = {
        let (stop_id, pick, list) = (stop_id.clone(), pick.clone(), list.clone());
        Rc::new(move |this, _, cx| {
            if let Some(id) = stop_id.get() {
                this.toggle_combo(
                    id,
                    selected.unwrap_or(start),
                    list.clone(),
                    pick.clone(),
                    cx,
                );
            }
        })
    };
    let adjust: Adjust = {
        let (pick, press) = (pick.clone(), press.clone());
        Rc::new(move |this, forward, window, cx| {
            if menu {
                return press(this, window, cx);
            }
            let plain = ComboList {
                stride: 0,
                count: list.count - usize::from(list.more),
                ..list.clone()
            };
            let key = if forward { Key::Down } else { Key::Up };
            let to = match selected {
                None => start,
                Some(i) => plain.step(i, key),
            };
            if Some(to) != selected && to < plain.count && !plain.skip.contains(&to) {
                (pick.0)(this, to, window, cx);
            }
        })
    };
    let extra = Extra {
        access: None,
        adjust: Some(adjust),
    };
    let (focused, key) = stop_with(
        &id,
        if menu { Kind::Menu } else { Kind::Combo },
        false,
        press.clone(),
        extra,
    );
    stop_id.set(key.clone()).ok();
    let open = combo_open(&key);
    let el = match menu {
        true => Access::new(Role::Button, name).popup(HasPopup::Menu),
        false => Access::new(Role::ComboBox, name)
            .value(value)
            .popup(HasPopup::Listbox),
    };
    let el = el
        .expanded(open.is_some())
        .shortcut(access_shortcut(access))
        .current(focused && open.is_none())
        .apply(div().id(id));
    let el = on_expand(focusable(el, &key, cx), open.is_some(), cx, press.clone());
    let el = controls::combo_box(revealed(el, focused), shown, focused, open.is_some(), false)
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
    Combo {
        el,
        lit: open,
        pick,
    }
}

/// `el`, a combo box, with its open `list` under it, over everything
/// else in the window.
fn dropped(el: Stateful<Div>, list: Stateful<Div>) -> Stateful<Div> {
    el.child(
        div()
            .absolute()
            .left(px(-tokens::STROKE_THIN))
            .top(px(tokens::CONTROL_H - tokens::STROKE_THIN))
            .child(
                deferred(
                    anchored()
                        .snap_to_window_with_margin(px(tokens::SPACE_4))
                        .child(list.occlude()),
                )
                .with_priority(1),
            ),
    )
}

/// `row`, the `i`th item of an open combo box's list, chosen by a press
/// or a screen reader's Click: the list closes and `pick` runs.
fn chosen_by_press(
    row: Stateful<Div>,
    i: usize,
    pick: &Pick,
    cx: &mut Context<Workbook>,
) -> Stateful<Div> {
    let pick = pick.clone();
    let choose: Press = Rc::new(move |this, window, cx| {
        this.close_combo(cx);
        (pick.0)(this, i, window, cx);
    });
    on_press(row, cx, choose.clone()).on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            choose(this, window, cx);
        }),
    )
}

/// A combo box named `name` (a row's label, its colon dropped) that
/// shows the `selected` one of `options` and drops them as a list;
/// `pick` runs with the place of the option chosen. The arrows step
/// through the options while it is closed, as in Excel's dialogs. The
/// options at the places in `unavailable` are shown and cannot be chosen:
/// what Excel offers there and zcel has not. It is `width` wide, and so
/// is its list.
#[track_caller]
pub(super) fn combo(
    name: &str,
    options: &[SharedString],
    selected: Option<usize>,
    unavailable: &[usize],
    width: f32,
    cx: &mut Context<Workbook>,
    pick: impl Fn(&mut Workbook, usize, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let name = field_name(name);
    let id = widget_id(std::panic::Location::caller(), name.clone());
    let value = selected
        .and_then(|i| options.get(i))
        .cloned()
        .unwrap_or_default();
    let parts = ComboParts {
        id,
        name: name.clone(),
        shown: value.clone().into_any_element(),
        value,
        selected,
        list: ComboList {
            count: options.len(),
            skip: Rc::from(unavailable),
            stride: 0,
            more: false,
        },
        width,
        menu: false,
    };
    let Combo { el, lit, pick } = combo_closed(parts, cx, Pick(Rc::new(pick)));
    let Some(lit) = lit else {
        return el;
    };
    let rows = options.iter().enumerate().map(|(i, text)| {
        let off = unavailable.contains(&i);
        let row = Access::new(Role::ListBoxOption, text.clone())
            .selected(selected == Some(i))
            .disabled(off)
            .current(i == lit)
            .apply(div().id(i));
        let row = if off {
            controls::list_row(row, false, false).text_color(colors::fg_disabled())
        } else {
            controls::list_row(chosen_by_press(row, i, &pick, cx), i == lit, false)
        };
        row.h(px(tokens::CONTROL_H - 2.)).child(text.clone())
    });
    let list = Access::new(Role::ListBox, name).apply(div().id("list"));
    let list = controls::dropdown_list(list)
        .w(px(width))
        .max_h(px(DROPDOWN_MAX_H))
        .overflow_y_scroll()
        .children(rows);
    dropped(el, list)
}

/// A button named `name` (its label, with the access key's `&`) that drops
/// a menu of `items`, each with whether it is ticked and whether a line
/// is drawn over it. `pick` runs with the place of the item chosen.
#[track_caller]
pub(super) fn menu_button(
    name: &str,
    items: &[(&'static str, bool, bool)],
    width: f32,
    cx: &mut Context<Workbook>,
    pick: impl Fn(&mut Workbook, usize, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let shown = dialog::label(name);
    let name = field_name(&name.replace('&', ""));
    let parts = ComboParts {
        id: widget_id(std::panic::Location::caller(), name.clone()),
        name: name.clone(),
        shown: shown.into_any_element(),
        value: SharedString::default(),
        selected: None,
        list: ComboList {
            count: items.len(),
            skip: Rc::from([]),
            stride: 0,
            more: false,
        },
        width,
        menu: true,
    };
    let Combo { el, lit, pick } = combo_closed(parts, cx, Pick(Rc::new(pick)));
    let Some(lit) = lit else {
        return el;
    };
    let rows = items.iter().enumerate().map(|(i, (text, ticked, line))| {
        let row = Access::new(Role::MenuItemCheckBox, *text)
            .toggled(*ticked)
            .current(i == lit)
            .apply(div().id(i));
        let tick = div().w(px(tokens::SPACE_20)).flex_none();
        let tick = match ticked {
            true => tick.child(controls::glyph(controls::Glyph::Check, 10.)),
            false => tick,
        };
        controls::list_row(chosen_by_press(row, i, &pick, cx), i == lit, false)
            .h(px(tokens::CONTROL_H))
            .when(*line, |row| {
                row.border_t_1().border_color(colors::stroke1())
            })
            .child(tick)
            .child(*text)
    });
    let list = Access::new(Role::Menu, name).apply(div().id("list"));
    let list = controls::dropdown_list(list)
        .min_w(px(width))
        .children(rows);
    dropped(el, list)
}

/// A colour of a [`color_combo`]: its name and the document's colour.
pub(super) type Swatch = (SharedString, Rgba);

/// A combo box named `name` that shows a colour and drops a palette: the
/// item `automatic` (no colour of the cell's own: "Automatic", or "No
/// Color") and under it `colors`, `columns` to a row. `selected` is the
/// place of the current colour, 0 for `automatic` and from 1 on for
/// `colors`; one that is not in the palette (`None`) is shown as `other`.
/// Without an `automatic` ("") there are only the colours.
/// With `more` the last item is "More Colors…", at the place after the
/// colours'. `pick` runs with the place chosen.
#[track_caller]
#[allow(clippy::too_many_arguments)]
pub(super) fn color_combo(
    name: &str,
    automatic: &'static str,
    colors: &[Swatch],
    selected: Option<usize>,
    other: Option<Swatch>,
    columns: usize,
    more: bool,
    width: f32,
    cx: &mut Context<Workbook>,
    pick: impl Fn(&mut Workbook, usize, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let name = field_name(name);
    let id = widget_id(std::panic::Location::caller(), name.clone());
    let current = match selected {
        Some(0) => None,
        Some(i) => colors.get(i - 1).cloned(),
        None => other,
    };
    let shown = match &current {
        Some((_, color)) => div()
            .w_full()
            .h(px(tokens::SPACE_10))
            .mr_1()
            .border_1()
            .border_color(colors::stroke1())
            .bg(*color)
            .into_any_element(),
        None => automatic.into_any_element(),
    };
    let value = current.map_or(SharedString::new_static(automatic), |(name, _)| name);
    let parts = ComboParts {
        id,
        name: name.clone(),
        shown,
        value,
        selected,
        list: ComboList {
            count: colors.len() + 1 + usize::from(more),
            skip: if automatic.is_empty() {
                Rc::from([0])
            } else {
                Rc::from([])
            },
            stride: columns,
            more,
        },
        width,
        menu: false,
    };
    let Combo { el, lit, pick } = combo_closed(parts, cx, Pick(Rc::new(pick)));
    let Some(lit) = lit else {
        return el;
    };
    // A word of the list, a row of its own over or under the colours.
    let word = |text: &'static str, at: usize, cx: &mut Context<Workbook>| {
        let row = Access::new(Role::ListBoxOption, text)
            .selected(selected == Some(at))
            .current(lit == at)
            .apply(div().id(at));
        controls::list_row(chosen_by_press(row, at, &pick, cx), lit == at, false)
            .h(px(tokens::CONTROL_H))
            .child(text)
    };
    let first = (!automatic.is_empty()).then(|| word(automatic, 0, cx));
    let last = more.then(|| word("More Colors\u{2026}", colors.len() + 1, cx));
    let cells = colors.iter().enumerate().map(|(i, (label, color))| {
        let at = i + 1;
        let cell = Access::new(Role::ListBoxOption, label.clone())
            .selected(selected == Some(at))
            .current(lit == at)
            .apply(div().id(at));
        let cell = chosen_by_press(cell, at, &pick, cx);
        controls::tooltip(
            controls::swatch(cell, Some(*color), selected == Some(at), lit == at),
            label.clone(),
        )
    });
    let grid_w = columns as f32 * (controls::SWATCH + controls::SWATCH_GAP) - controls::SWATCH_GAP;
    let list = Access::new(Role::ListBox, name).apply(div().id("list"));
    let grid = div()
        .m_1()
        .w(px(grid_w))
        .flex()
        .flex_wrap()
        .gap(px(controls::SWATCH_GAP))
        .children(cells);
    let list = controls::dropdown_list(list)
        .children(first)
        .child(grid)
        .children(last);
    dropped(el, list)
}

/// One of a set drawn as a picture, not a circle with a label: a line
/// style among the line styles. It is a radio button named `name` to the
/// keyboard and to a screen reader; the caller joins the set
/// ([`super::dialog::join_radios`]).
#[track_caller]
pub(super) fn radio_cell(
    name: impl Into<SharedString>,
    chosen: bool,
    content: impl IntoElement,
    cx: &mut Context<Workbook>,
    pick: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let name: SharedString = name.into();
    let pick: Press = Rc::new(pick);
    let id = widget_id(std::panic::Location::caller(), name.clone());
    let kind = Kind::Radio {
        chosen,
        group: None,
    };
    let (focused, key) = stop_with(&id, kind, false, pick.clone(), Extra::default());
    let el = Access::new(Role::RadioButton, name)
        .toggled(chosen)
        .current(focused)
        .apply(div().id(id));
    let el = revealed(pressed(el, &key, cx, pick), focused);
    controls::gallery_cell(el, chosen, focused).child(content)
}

/// A button that stays down while what it stands for is on, drawn as a
/// picture: a border of the Border page. `label` names it, with `&`
/// before its access key; it is a checkbox to the keyboard and to a
/// screen reader.
#[track_caller]
pub(super) fn toggle(
    label: &str,
    on: bool,
    content: impl IntoElement,
    cx: &mut Context<Workbook>,
    press: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    tri_toggle(label, Some(on), content, cx, press)
}

/// A [`toggle`] that may be neither on nor off (`None`): of what it
/// stands for the selection has some.
#[track_caller]
pub(super) fn tri_toggle(
    label: &str,
    state: Option<bool>,
    content: impl IntoElement,
    cx: &mut Context<Workbook>,
    press: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let on = state == Some(true);
    let (text, key) = controls::access_label(label);
    let access = controls::access_key(&text, key);
    let press: Press = Rc::new(press);
    let id = widget_id(std::panic::Location::caller(), text.clone());
    let extra = Extra {
        access,
        adjust: None,
    };
    let (focused, stop_id) = stop_with(&id, Kind::Check, false, press.clone(), extra);
    let mut says = Access::new(Role::CheckBox, text.clone())
        .toggled(on)
        .shortcut(access_shortcut(access))
        .current(focused);
    if state.is_none() {
        says.toggled = Some(Toggled::Mixed);
    }
    let el = says.apply(div().id(id));
    let el = revealed(pressed(el, &stop_id, cx, press), focused);
    let look = controls::Button::Subtle { on };
    controls::tooltip(controls::button(el, look, focused, false), text)
        .border_color(colors::stroke_control())
        .child(content)
}

/// A [`toggle`] that cannot be pressed now.
#[track_caller]
pub(super) fn disabled_toggle(label: &str, content: impl IntoElement) -> Stateful<Div> {
    let (text, _) = controls::access_label(label);
    drop_access();
    let id = widget_id(std::panic::Location::caller(), text.clone());
    let el = Access::new(Role::CheckBox, text)
        .toggled(false)
        .disabled(true)
        .apply(div().id(id));
    controls::button(el, controls::Button::Subtle { on: false }, false, true)
        .border_color(colors::stroke1())
        .child(content)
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
    let enter: Press = Rc::new(enter);
    let (focused, key) = stop_with(&id, Kind::Spin, current, enter.clone(), extra);
    let el = Access::new(Role::SpinButton, label)
        .value(text.to_owned())
        .editable()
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
    controls::text_field(
        revealed(typed_in(el, &key, cx, enter), focused),
        current,
        false,
    )
    .w(px(width))
    .flex_none()
    .pr_0()
    .justify_between()
    .child(div().flex_1().overflow_hidden().child(content))
    .child(arrows)
}

/// The box over a list of a dialog, named as the list: a text field whose
/// Up and Down go through the list, which follows it ([`shown_row`]s).
/// The rest is as in [`spin`].
#[track_caller]
pub(super) fn list_field(
    label: &str,
    text: &str,
    content: impl IntoElement,
    current: bool,
    cx: &mut Context<Workbook>,
    enter: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
    step: impl Fn(&mut Workbook, bool, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let label = field_name(label);
    let id = widget_id(std::panic::Location::caller(), label.clone());
    let access = pending_access();
    let extra = Extra {
        access: None,
        adjust: Some(Rc::new(step)),
    };
    let enter: Press = Rc::new(enter);
    let (focused, key) = stop_with(&id, Kind::Spin, current, enter.clone(), extra);
    let el = Access::new(Role::EditableComboBox, label)
        .value(text.to_owned())
        .editable()
        .shortcut(access_shortcut(access))
        .current(current && !focus_on_control())
        .apply(div().id(id));
    controls::text_field(
        revealed(typed_in(el, &key, cx, enter), focused),
        current,
        false,
    )
    .child(content)
}

/// The `index`th row of the list under a [`list_field`], which has the
/// keyboard: a press chooses it.
pub(super) fn shown_row(
    index: usize,
    name: SharedString,
    selected: bool,
    cx: &mut Context<Workbook>,
    choose: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let choose: Press = Rc::new(choose);
    let el = Access::new(Role::ListBoxOption, name.clone())
        .selected(selected)
        .apply(div().id(index));
    let el = on_press(el, cx, choose.clone()).on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            choose(this, window, cx);
        }),
    );
    controls::list_row(el, selected, false).child(name)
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
#[allow(clippy::too_many_arguments)]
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

/// Scrolls a [`list_box`], `height` high, the least that shows its `row`th
/// row. The handle's own way to a row needs a frame drawn before.
pub(super) fn show_row(scroll: &gpui::ScrollHandle, height: f32, row: usize) {
    show_row_of(scroll, height, controls::LIST_ROW_H, row);
}

/// The same in a list whose rows are `row_h` high.
pub(super) fn show_row_of(scroll: &gpui::ScrollHandle, height: f32, row_h: f32, row: usize) {
    let shown = height - 4.;
    let row = row as f32 * row_h;
    let from = -f32::from(scroll.offset().y);
    let from = from.clamp((row + row_h - shown).max(0.), row);
    scroll.set_offset(gpui::point(px(0.), px(-from)));
}

/// The rows of a [`list_box`] of `count` that are to be made: those in
/// sight and a few round them, and the `selected` one with its neighbours,
/// from which the arrows go on. Thousands are too many for each frame.
pub(super) fn rows_to_draw(
    scroll: &gpui::ScrollHandle,
    height: f32,
    count: usize,
    selected: Option<usize>,
) -> Vec<usize> {
    const ROUND: usize = 4;
    let first = (-f32::from(scroll.offset().y) / controls::LIST_ROW_H).max(0.) as usize;
    let fit = (height / controls::LIST_ROW_H).ceil() as usize;
    // Names taken away may leave the list scrolled past its end.
    let first = first.min(count.saturating_sub(fit));
    let seen = first.saturating_sub(ROUND)..(first + fit + ROUND).min(count);
    let near = selected.map_or(0..0, |i| i.saturating_sub(1)..(i + 2).min(count));
    let before = near.clone().filter(|i| *i < seen.start);
    let after = near.filter(|i| *i >= seen.end);
    before.chain(seen.clone()).chain(after).collect()
}

/// `rows` with room for those left out between them and after them, up to
/// `count`.
pub(super) fn with_room(rows: Vec<(usize, Stateful<Div>)>, count: usize) -> Vec<gpui::AnyElement> {
    let room = |rows: usize| {
        let high = px(rows as f32 * controls::LIST_ROW_H);
        div().flex_none().h(high).into_any_element()
    };
    let mut out = Vec::with_capacity(rows.len() + 3);
    let mut next = 0;
    for (i, row) in rows {
        if i > next {
            out.push(room(i - next));
        }
        out.push(row.into_any_element());
        next = i + 1;
    }
    if count > next {
        out.push(room(count - next));
    }
    out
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
        .child(controls::row_text(name))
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

/// A cell of a row or grid `columns` wide, named `name`, that the caller
/// draws: a column's heading, a place between two characters. The arrows
/// reach it, and Space or a press runs `pick`.
#[track_caller]
pub(super) fn text_cell(
    name: impl Into<SharedString>,
    selected: bool,
    columns: usize,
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
    let el = Access::new(Role::ListBoxOption, name)
        .selected(selected)
        .current(focused)
        .apply(div().id(id));
    controls::focus_ring(revealed(pressed(el, &key, cx, pick), focused), focused).cursor_pointer()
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

/// A chart named `label` of more cells than are drawn, whose keys the
/// dialog follows (`Kind::Chart`) and which the caller fills; Space runs
/// `press`. Returns it and whether it has the focus.
#[track_caller]
pub(super) fn chart(
    label: &'static str,
    cx: &mut Context<Workbook>,
    press: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> (Stateful<Div>, bool) {
    let id = widget_id(std::panic::Location::caller(), label);
    let (focused, key) = stop_with(&id, Kind::Chart, false, Rc::new(press), Extra::default());
    let el = Access::new(Role::ListBox, label).apply(div().id(id));
    let el = revealed(focusable(el, &key, cx), focused);
    (controls::focus_ring(el, focused), focused)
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
