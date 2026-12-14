//! Widgets the dialogs share: a backdrop that keeps clicks off the grid,
//! buttons, one-of-a-set choices and checkboxes. Each says what it is to a
//! screen reader (see `a11y_shell.rs`): the panel is a modal Dialog named
//! by its title, and the widgets are named by their labels.
//!
//! The keyboard: the panel keeps GPUI's focus while the dialog is open,
//! and the dialog's controls share it as Excel's do. Each control made
//! here is listed as it is made, with its kind and what a press of it
//! runs ([`Stop`]); the workbook keeps the list of the frame last drawn
//! and which control has the focus ([`Keys`]). The panel takes Tab,
//! Shift+Tab, the arrows and Enter before the dialog's own handlers, and
//! `dialog_keys.rs` says what each does; Space arrives as typing (see
//! `text_input.rs`). The focused control draws [`focus_ring`] and claims
//! the focus for a screen reader. How a control looks is apart from all
//! of this: a control takes part by calling [`stop`] with its id.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::accesskit::{Action as A11yAction, Role};
use gpui::{
    App, Bounds, BoxShadow, Context, Div, ElementId, KeyDownEvent, MouseButton, MouseDownEvent,
    Pixels, ScrollHandle, SharedString, Stateful, Window, canvas, div, prelude::*, px,
};

use zcel_core::TextBuffer;

use super::a11y_shell::{Access, Press, on_press, widget_id};
use super::dialog_keys::{self, Key, Kind, Outcome};
use super::text_input::TextTarget;
use super::{Confirm, MoveDown, MoveLeft, MoveRight, MoveUp, TabNext, TabPrev, Workbook, colors};
use crate::workbook::tokens::{self, TokenStyle};

/// A control of a dialog as the keyboard sees it.
#[derive(Clone)]
pub(super) struct Stop {
    /// Which control it is, from one frame to the next.
    id: ElementId,
    /// The id its element was made with. Two controls made at one place
    /// with one label (the rows of a repeated block) share it, and their
    /// `id`s tell them apart by their order.
    made: ElementId,
    kind: Kind,
    /// What a press of it runs; for a text field, what makes it the
    /// dialog's current field.
    press: Press,
    /// Whether the dialog itself holds it current: the field with the
    /// caret, or the selected row of a list that has the keyboard. The
    /// focus starts there when the dialog opens.
    home: bool,
}

/// The keyboard's place in the dialogs of one workbook window.
#[derive(Default)]
pub(super) struct Keys {
    /// The control Tab or an arrow moved the focus to, and whether it is
    /// a text field. `None` leaves the focus where the dialog has it.
    focus: Option<(ElementId, bool)>,
    /// The controls of each dialog the last frame drew, in the order they
    /// were made.
    dialogs: Vec<Vec<Stop>>,
    /// Whether a key has just moved the focus, so that the next frame
    /// scrolls the control into view where the dialog's body scrolls.
    reveal: bool,
}

impl Keys {
    /// Whether the focus is on a control that is not a text field, so
    /// that typing and a field's editing keys are not the field's.
    pub(super) fn on_control(&self) -> bool {
        matches!(self.focus, Some((_, false)))
    }

    /// Gives the focus back to the dialog's current text field: for a
    /// button that opens a form to type in, as New… of the Name Manager.
    pub(super) fn enter_field(&mut self) {
        self.focus = None;
    }

    /// The dialog and place of the control with the focus.
    fn focused(&self) -> Option<(usize, usize)> {
        let (id, _) = self.focus.as_ref()?;
        self.dialogs.iter().enumerate().find_map(|(d, stops)| {
            let at = stops.iter().position(|s| s.id == *id)?;
            Some((d, at))
        })
    }

    /// The control of `dialog` the keys start from: the focused one, or
    /// the dialog's current field or row. A focused field the dialog has
    /// since left for another gives way to that one.
    fn current(&self, dialog: usize) -> Option<usize> {
        let stops = self.dialogs.get(dialog)?;
        let home = stops.iter().position(|s| s.home);
        match self.focused() {
            Some((d, at)) if d == dialog => {
                let stale = stops[at].kind == Kind::Field && !stops[at].home && home.is_some();
                if stale { home } else { Some(at) }
            }
            _ => home,
        }
    }

    /// Where the focus goes when the control that had it, in `before`
    /// (the controls of the frame before), is no longer drawn but its
    /// dialog is: a button the press took away, as Delete of the Name
    /// Manager once nothing is selected. The dialog's current field or
    /// row takes it when there is one; otherwise the next control still
    /// there that Tab stops at, or else the one before.
    fn successor(&self, before: &[Vec<Stop>]) -> Option<(ElementId, bool)> {
        let (id, _) = self.focus.as_ref()?;
        let (dialog, at) = before.iter().enumerate().find_map(|(d, stops)| {
            let at = stops.iter().position(|s| s.id == *id)?;
            Some((d, at))
        })?;
        let now = self.dialogs.get(dialog)?;
        if now.is_empty() || now.iter().any(|s| s.home) {
            return None;
        }
        let kinds: Vec<Kind> = now.iter().map(|s| s.kind).collect();
        let old = &before[dialog];
        old[at + 1..]
            .iter()
            .chain(old[..at].iter().rev())
            .filter_map(|s| now.iter().position(|n| n.id == s.id))
            .find(|i| dialog_keys::is_tab_stop(&kinds, *i))
            .map(|i| (now[i].id.clone(), now[i].kind == Kind::Field))
    }
}

/// The controls being listed for the frame being drawn.
#[derive(Default)]
struct Frame {
    focus: Option<(ElementId, bool)>,
    dialogs: Vec<Vec<Stop>>,
    /// The dialogs being drawn now, innermost last.
    open: Vec<usize>,
    /// How many sets of radio buttons and lists the frame has so far.
    sets: usize,
    /// Whether the focused control is to be scrolled into view.
    reveal: bool,
    /// The scrolling body of the dialog being drawn, while its controls
    /// are made (see [`scrolled`]).
    scroll: Option<ScrollHandle>,
}

thread_local! {
    static FRAME: RefCell<Frame> = RefCell::new(Frame::default());
}

/// Starts listing the controls of a frame of `keys`' window.
pub(super) fn begin_frame(keys: &Keys) {
    FRAME.with(|f| {
        *f.borrow_mut() = Frame {
            focus: keys.focus.clone(),
            reveal: keys.reveal,
            ..Frame::default()
        };
    });
}

/// Makes the controls of a dialog's body that scrolls with `handle`, with
/// `build`: the one a key moves the focus to is scrolled into view.
pub(super) fn scrolled<T>(handle: &ScrollHandle, build: impl FnOnce() -> T) -> T {
    FRAME.with(|f| f.borrow_mut().scroll = Some(handle.clone()));
    let built = build();
    FRAME.with(|f| f.borrow_mut().scroll = None);
    built
}

/// `el`, a control, scrolled into view when a key has just moved the
/// focus to it (`focused`) inside a body that scrolls. Where it is is
/// known once it is laid out, so the body moves on the next frame.
fn revealed(el: Stateful<Div>, focused: bool) -> Stateful<Div> {
    let scroll = FRAME.with(|f| {
        let f = f.borrow();
        f.scroll.clone().filter(|_| focused && f.reveal)
    });
    let Some(scroll) = scroll else {
        return el;
    };
    let measure = canvas(
        move |bounds, window, _| scroll_into_view(&scroll, bounds, window),
        |_, _, _, _| {},
    );
    el.relative()
        .child(measure.absolute().top_0().left_0().size_full())
}

/// Scrolls the body `scroll` the least that shows `control` whole, or its
/// top when it is taller than the body.
fn scroll_into_view(scroll: &ScrollHandle, control: Bounds<Pixels>, window: &mut Window) {
    let view = scroll.bounds();
    let by = if control.top() < view.top() {
        view.top() - control.top()
    } else if control.bottom() > view.bottom() {
        -(control.bottom() - view.bottom()).min(control.top() - view.top())
    } else {
        return;
    };
    let mut offset = scroll.offset();
    offset.y = (offset.y + by).clamp(-scroll.max_offset().y, px(0.));
    scroll.set_offset(offset);
    window.on_next_frame(|window, _| window.refresh());
}

/// Draws one dialog with `draw`: the controls made meanwhile are that
/// dialog's, and its panel's keys move among them.
pub(super) fn scope<T>(draw: impl FnOnce() -> T) -> T {
    FRAME.with(|f| {
        let mut f = f.borrow_mut();
        let index = f.dialogs.len();
        f.dialogs.push(Vec::new());
        f.open.push(index);
    });
    let drawn = draw();
    FRAME.with(|f| f.borrow_mut().open.pop());
    drawn
}

/// Lists a control of the dialog being drawn: `press` is what a press of
/// it runs and `home` whether the dialog itself holds it current. Returns
/// whether the keyboard's focus is on it, for it to draw [`focus_ring`]
/// and tell a screen reader, and the id that tells it from the controls
/// made alike. Outside a dialog nothing is listed.
pub(super) fn stop(id: &ElementId, kind: Kind, home: bool, press: Press) -> (bool, ElementId) {
    FRAME.with(|f| {
        let mut f = f.borrow_mut();
        let Some(&dialog) = f.open.last() else {
            return (false, id.clone());
        };
        let kind = match kind {
            // The rows of a list follow one another.
            Kind::Row { selected, .. } => {
                let list = match f.dialogs[dialog].last().map(|s| s.kind) {
                    Some(Kind::Row { list, .. }) => list,
                    _ => {
                        f.sets += 1;
                        f.sets
                    }
                };
                Kind::Row { selected, list }
            }
            kind => kind,
        };
        let before = f.dialogs[dialog].iter().filter(|s| s.made == *id).count();
        let made = id.clone();
        let id = match before {
            0 => made.clone(),
            n => ElementId::NamedChild(std::sync::Arc::new(made.clone()), n.to_string().into()),
        };
        let focused = f.focus.as_ref().is_some_and(|(focus, _)| *focus == id);
        f.dialogs[dialog].push(Stop {
            id: id.clone(),
            made,
            kind,
            press,
            home,
        });
        (focused, id)
    })
}

/// Whether the frame being drawn has the focus on a control that is not a
/// text field: the dialog's current field or row does not claim it then.
fn focus_on_control() -> bool {
    FRAME.with(|f| matches!(f.borrow().focus, Some((_, false))))
}

/// Makes the radio buttons whose elements were made with `ids` one set:
/// Tab goes to it once and the arrows move within it. Of buttons made
/// alike, the latest not yet in a set is meant.
fn join_radios(ids: &[ElementId]) {
    FRAME.with(|f| {
        let mut f = f.borrow_mut();
        let Some(&dialog) = f.open.last() else {
            return;
        };
        f.sets += 1;
        let set = f.sets;
        for id in ids {
            let free = f.dialogs[dialog]
                .iter_mut()
                .rev()
                .find(|s| s.made == *id && matches!(s.kind, Kind::Radio { group: None, .. }));
            if let Some(stop) = free
                && let Kind::Radio { chosen, .. } = stop.kind
            {
                stop.kind = Kind::Radio {
                    chosen,
                    group: Some(set),
                };
            }
        }
    });
}

/// The focus indicator of a control the keyboard is on: a ring just
/// inside its edge, so nothing moves and what the control shows stays
/// readable. (A shadow outside the box is painted under the whole of it,
/// and a control with no fill of its own would be covered.)
pub(super) fn focus_ring<E: Styled>(el: E, focused: bool) -> E {
    if !focused {
        return el;
    }
    el.shadow(vec![
        BoxShadow::new(px(0.), px(0.), colors::stroke_focus().into())
            .spread_radius(px(tokens::STROKE_THICK))
            .inset(),
    ])
}

impl Workbook {
    /// Ends the frame: keeps its dialogs' controls for the keys, and
    /// moves a focus whose control is gone: dropped when its dialog
    /// closed, so the dialog's own current field has it again, or passed
    /// on to a control still there (see [`Keys::successor`]). Either way
    /// the window is drawn once more to show it.
    pub(super) fn end_dialog_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let drawn = FRAME.with(|f| std::mem::take(&mut f.borrow_mut().dialogs));
        let before = std::mem::replace(&mut self.dialog_keys.dialogs, drawn);
        self.dialog_keys.reveal = false;
        if self.dialog_keys.focus.is_some() && self.dialog_keys.focused().is_none() {
            self.dialog_keys.focus = self.dialog_keys.successor(&before);
            cx.defer_in(window, |_, _, cx| cx.notify());
        }
    }

    /// The kinds of the controls of the open dialog, in the order they
    /// were made, and the place of the one the keys start from.
    #[cfg(test)]
    pub(super) fn dialog_stops(&self) -> (Vec<Kind>, Option<usize>) {
        let dialogs = &self.dialog_keys.dialogs;
        let Some(dialog) = dialogs.iter().position(|stops| !stops.is_empty()) else {
            return (Vec::new(), None);
        };
        let kinds = dialogs[dialog].iter().map(|s| s.kind).collect();
        (kinds, self.dialog_keys.current(dialog))
    }

    /// Puts the keyboard's focus on the control `at` of `dialog`; a text
    /// field becomes the dialog's current one, its text selected as Excel
    /// selects it, so that what is typed next replaces it.
    fn focus_stop(
        &mut self,
        dialog: usize,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(stop) = self.dialog_keys.dialogs.get(dialog).and_then(|d| d.get(at)) else {
            return;
        };
        let (field, enter) = (stop.kind == Kind::Field, stop.press.clone());
        self.dialog_keys.focus = Some((stop.id.clone(), field));
        self.dialog_keys.reveal = true;
        if field {
            enter(self, window, cx);
            if let Some(target) = self.focused_text(window)
                && target != TextTarget::Cell
            {
                self.edit_text_of(target, cx, TextBuffer::select_all);
            }
        }
        cx.notify();
    }

    /// Puts the focus on the control `id` (as [`stop`] tells them apart),
    /// as a screen reader asks.
    fn focus_stop_by_id(&mut self, id: &ElementId, window: &mut Window, cx: &mut Context<Self>) {
        let found = self
            .dialog_keys
            .dialogs
            .iter()
            .enumerate()
            .find_map(|(d, stops)| Some((d, stops.iter().position(|s| s.id == *id)?)));
        if let Some((dialog, at)) = found {
            self.focus_stop(dialog, at, window, cx);
        }
    }

    /// Runs what a press of the control `at` of `dialog` runs.
    fn press_stop(
        &mut self,
        dialog: usize,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let press = self
            .dialog_keys
            .dialogs
            .get(dialog)
            .and_then(|d| d.get(at))
            .map(|s| s.press.clone());
        if let Some(press) = press {
            press(self, window, cx);
        }
        cx.notify();
    }

    /// A key in `dialog`, before the dialog's own handlers: moves the
    /// focus or presses the focused control, or passes the key on to the
    /// dialog (Enter to its default button, a field's keys to the field).
    fn dialog_key(&mut self, dialog: usize, key: Key, window: &mut Window, cx: &mut Context<Self>) {
        let kinds: Vec<Kind> = match self.dialog_keys.dialogs.get(dialog) {
            Some(stops) => stops.iter().map(|s| s.kind).collect(),
            None => Vec::new(),
        };
        match dialog_keys::press(&kinds, self.dialog_keys.current(dialog), key) {
            Outcome::Pass => cx.propagate(),
            Outcome::Nothing => {}
            Outcome::Focus(at) => self.focus_stop(dialog, at, window, cx),
            Outcome::Choose(at) => {
                self.focus_stop(dialog, at, window, cx);
                self.press_stop(dialog, at, window, cx);
            }
            Outcome::Press(at) => self.press_stop(dialog, at, window, cx),
        }
    }

    /// Space typed while the focus is on a control that is not a text
    /// field: presses it, as Excel does.
    pub(super) fn dialog_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((dialog, at)) = self.dialog_keys.focused() else {
            return;
        };
        let kinds: Vec<Kind> = self.dialog_keys.dialogs[dialog]
            .iter()
            .map(|s| s.kind)
            .collect();
        if dialog_keys::press(&kinds, Some(at), Key::Space) == Outcome::Press(at) {
            self.press_stop(dialog, at, window, cx);
        }
    }
}

/// The keys the controls of `dialog` share, on its `panel`. They come
/// before the handlers the dialog adds, and pass on what is the dialog's.
/// A press of the mouse in the panel gives the focus back to the dialog's
/// current field, where a click leaves it.
fn keyed(panel: Stateful<Div>, dialog: usize, cx: &mut Context<Workbook>) -> Stateful<Div> {
    macro_rules! keys {
        ($el:expr, { $($action:ty => $key:expr),* $(,)? }) => {
            $el$(.on_action(cx.listener(move |this, _: &$action, window, cx| {
                this.dialog_key(dialog, $key, window, cx);
            })))*
        };
    }
    let panel = keys!(panel, {
        TabNext => Key::Tab,
        TabPrev => Key::BackTab,
        MoveUp => Key::Up,
        MoveDown => Key::Down,
        MoveLeft => Key::Left,
        MoveRight => Key::Right,
        Confirm => Key::Enter,
    });
    // Space has no binding: it is typing. A dialog without a text field
    // takes no typing at all, so the key itself is taken here, before it
    // would be typed (see also `replace_text_in_range`).
    let panel = panel.on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
        let plain = event.keystroke.key == "space" && !event.keystroke.modifiers.modified();
        if plain && this.dialog_keys.on_control() {
            cx.stop_propagation();
            this.dialog_space(window, cx);
        }
    }));
    let unfocus = cx.listener(|this, _: &MouseDownEvent, _, cx| {
        if this.dialog_keys.focus.take().is_some() {
            cx.notify();
        }
    });
    panel.capture_any_mouse_down(move |event, window, cx: &mut App| unfocus(event, window, cx))
}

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
/// keyboard, so the dialog has the focus while it is open, and its
/// controls share the keys (see the top of this file).
pub(super) fn panel(
    name: impl Into<SharedString>,
    width: f32,
    top: f32,
    window: &Window,
    cx: &mut Context<Workbook>,
) -> Stateful<Div> {
    let name: SharedString = name.into();
    let viewport = window.viewport_size();
    let left = ((f32::from(viewport.width) - width) / 2.).max(0.);
    let panel = div().id(SharedString::from(format!("dialog: {name}")));
    let panel = match FRAME.with(|f| f.borrow().open.last().copied()) {
        Some(dialog) => keyed(panel, dialog, cx),
        None => panel,
    };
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
    let id = widget_id(std::panic::Location::caller(), label.clone());
    let (focused, key) = stop(&id, Kind::Button, false, press.clone());
    let el = Access::new(Role::Button, label.clone())
        .current(focused)
        .apply(div().id(id));
    revealed(focus_ring(pressed(el, &key, cx, press), focused), focused)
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

/// `el`, the control `id` (as [`stop`] tells them apart), run by a press
/// of the mouse or a screen reader's Click, and given the keyboard's
/// focus when a reader asks.
fn pressed(
    el: Stateful<Div>,
    id: &ElementId,
    cx: &mut Context<Workbook>,
    press: Press,
) -> Stateful<Div> {
    let el = on_press(focusable(el, id, cx), cx, press.clone());
    el.on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            press(this, window, cx);
        }),
    )
}

/// Lets a screen reader put the keyboard's focus on `el`, the control
/// `id` as [`stop`] tells them apart (UI Automation's SetFocus).
fn focusable(el: Stateful<Div>, id: &ElementId, cx: &mut Context<Workbook>) -> Stateful<Div> {
    let id = id.clone();
    let focus = cx.listener(move |this, _: &(), window, cx| this.focus_stop_by_id(&id, window, cx));
    el.on_a11y_action(A11yAction::Focus, move |_, window, cx: &mut App| {
        focus(&(), window, cx)
    })
}

/// One of a set of options, highlighted when chosen: a radio button.
/// Choices of one set are put in a [`group`], which the keyboard treats
/// as Excel does a set of option buttons; one by itself is a stop of its
/// own.
#[track_caller]
pub(super) fn choice(
    label: impl Into<SharedString>,
    chosen: bool,
    cx: &mut Context<Workbook>,
    pick: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let pick: Press = Rc::new(pick);
    let id = widget_id(std::panic::Location::caller(), label.clone());
    let kind = Kind::Radio {
        chosen,
        group: None,
    };
    let (focused, key) = stop(&id, kind, false, pick.clone());
    let el = Access::new(Role::RadioButton, label.clone())
        .toggled(chosen)
        .current(focused)
        .apply(div().id(id));
    revealed(focus_ring(pressed(el, &key, cx, pick), focused), focused)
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

/// A row of `choices` that are one set, named `label` for a screen
/// reader: a radio group.
pub(super) fn group(
    label: impl Into<SharedString>,
    choices: impl IntoIterator<Item = Stateful<Div>>,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let mut choices: Vec<_> = choices.into_iter().collect();
    let ids: Vec<ElementId> = choices
        .iter_mut()
        .filter_map(|c| c.interactivity().element_id.clone())
        .collect();
    join_radios(&ids);
    let el = div().id(SharedString::from(format!("group: {label}")));
    Access::new(Role::RadioGroup, label)
        .apply(el)
        .flex()
        .gap_1()
        .children(choices)
}

/// Makes `choices` one set where they are not drawn side by side (a
/// field between them, say), so no [`group`] holds them.
pub(super) fn join<const N: usize>(choices: [&mut Stateful<Div>; N]) {
    let ids: Vec<ElementId> = choices
        .into_iter()
        .filter_map(|c| c.interactivity().element_id.clone())
        .collect();
    join_radios(&ids);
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
    let toggle: Press = Rc::new(toggle);
    let id = widget_id(std::panic::Location::caller(), label.clone());
    let (focused, key) = stop(&id, Kind::Check, false, toggle.clone());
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
    let el = Access::new(Role::CheckBox, label.clone())
        .toggled(checked)
        .current(focused)
        .apply(div().id(id));
    revealed(focus_ring(pressed(el, &key, cx, toggle), focused), focused)
        .radius_medium()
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
/// focus, so a screen reader follows Tab from field to field. `enter`
/// makes it the dialog's current field, as Tab does on reaching it.
#[track_caller]
pub(super) fn field(
    el: Div,
    label: &str,
    text: &str,
    secret: bool,
    current: bool,
    cx: &mut Context<Workbook>,
    enter: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let label = field_name(label);
    let id = widget_id(std::panic::Location::caller(), label.clone());
    let (focused, key) = stop(&id, Kind::Field, current, Rc::new(enter));
    let access = if secret {
        Access::new(Role::PasswordInput, label)
    } else {
        Access::new(Role::TextInput, label).value(text.to_owned())
    };
    let el = access
        .current(current && !focus_on_control())
        .apply(el.id(id));
    revealed(focusable(el, &key, cx), focused)
}

/// A list in a dialog, named `label`, whose rows are [`option`]s.
pub(super) fn list(label: &'static str) -> Stateful<Div> {
    Access::new(Role::ListBox, label).apply(div().id(label))
}

/// The `index`th row of a dialog's [`list`], read as `name`; `select`
/// selects it, as Up and Down do on reaching it. The selected row has the
/// focus while the dialog has the keyboard and no field is current (pass
/// `current`). Rows made one after another are one list.
pub(super) fn option(
    el: Div,
    index: usize,
    name: impl Into<SharedString>,
    selected: bool,
    current: bool,
    cx: &mut Context<Workbook>,
    select: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let id = ElementId::from(index);
    let kind = Kind::Row { selected, list: 0 };
    let (focused, key) = stop(&id, kind, current, Rc::new(select));
    let el = Access::new(Role::ListBoxOption, name)
        .selected(selected)
        .current(focused || (current && !focus_on_control()))
        .apply(el.id(id));
    revealed(focus_ring(focusable(el, &key, cx), focused), focused)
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

#[cfg(test)]
mod tests {
    use gpui::accesskit::Toggled;
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::calc::CalculationOptions;
    use crate::workbook::key_bindings;
    use crate::workbook::names::NameManager;
    use crate::workbook::sizes::RowHeightDialog;
    use crate::workbook::sort::SortDialog;

    /// A workbook in a headless window, its grid with the keyboard.
    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    /// The names of what the last frame told a screen reader has the
    /// focus: one control at most.
    fn focused() -> Vec<String> {
        seen::last_frame()
            .into_iter()
            .filter(|a| a.current)
            .map(|a| a.label.to_string())
            .collect()
    }

    /// Presses `key` and says where the focus is then.
    fn after(vcx: &mut VisualTestContext, key: &str) -> String {
        vcx.simulate_keystrokes(key);
        vcx.run_until_parked();
        let focused = focused();
        assert_eq!(focused.len(), 1, "one control has the focus: {focused:?}");
        focused[0].clone()
    }

    #[gpui::test]
    fn tab_goes_round_every_control_of_a_dialog_and_shift_tab_back(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(CalculationOptions);
        vcx.run_until_parked();
        // No field, so nothing has the focus yet but the dialog.
        assert!(focused().is_empty());
        let (kinds, current) = wb.read_with(vcx, |wb, _| wb.dialog_stops());
        assert_eq!(current, None);
        assert_eq!(kinds.len(), 2 + 1 + 5 + 5 + 2);
        let round = [
            "Automatic",
            "Enable iterative calculation",
            "100",
            "0.001",
            "Cancel",
            "OK",
            "Automatic",
        ];
        for name in round {
            assert_eq!(after(vcx, "tab"), name);
        }
        for name in round.iter().rev().skip(1) {
            assert_eq!(after(vcx, "shift-tab"), *name);
        }
        // Escape cancels from any control.
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.calc_ui.dialog.is_none()));
        assert!(focused().is_empty());
    }

    #[gpui::test]
    fn arrows_choose_within_a_set_and_space_and_enter_press(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let settings = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| wb.calc_ui.dialog.unwrap())
        };
        vcx.dispatch_action(CalculationOptions);
        vcx.run_until_parked();
        assert_eq!(after(vcx, "tab"), "Automatic");
        // Right chooses Manual and the focus goes with it; again, round to
        // Automatic.
        assert_eq!(after(vcx, "right"), "Manual");
        assert!(!settings(&wb, vcx).automatic);
        assert_eq!(after(vcx, "down"), "Automatic");
        assert_eq!(after(vcx, "up"), "Manual");
        // Space ticks the box, and does nothing to the grid behind.
        assert_eq!(after(vcx, "tab"), "Enable iterative calculation");
        vcx.simulate_keystrokes("space");
        assert!(settings(&wb, vcx).iterative);
        vcx.simulate_keystrokes("space");
        assert!(!settings(&wb, vcx).iterative);
        vcx.simulate_keystrokes("space");
        vcx.simulate_input(" x");
        assert!(wb.read_with(vcx, |wb, _| wb.state.editor().is_none()));
        // The arrows do not leave a set, nor move from a box.
        assert_eq!(after(vcx, "down"), "Enable iterative calculation");
        assert_eq!(after(vcx, "tab"), "100");
        assert_eq!(after(vcx, "left"), "10");
        assert_eq!(settings(&wb, vcx).max_iterations, 10);
        // Enter on a choice is the default button's: OK applies.
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.calc_ui.dialog.is_none()));
        let applied = wb.read_with(vcx, |wb, _| wb.state.calc_settings());
        assert!(!applied.automatic && applied.iterative);
        assert_eq!(applied.max_iterations, 10);

        // Enter on Cancel presses Cancel: nothing is applied.
        vcx.dispatch_action(CalculationOptions);
        vcx.run_until_parked();
        assert!(focused().is_empty(), "a new dialog starts afresh");
        assert_eq!(after(vcx, "tab"), "Manual");
        assert_eq!(after(vcx, "left"), "Automatic");
        assert_eq!(after(vcx, "shift-tab"), "OK");
        assert_eq!(after(vcx, "shift-tab"), "Cancel");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.calc_ui.dialog.is_none()));
        assert!(!wb.read_with(vcx, |wb, _| wb.state.calc_settings().automatic));
    }

    #[gpui::test]
    fn a_field_gives_up_typing_while_a_button_has_the_focus(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let text = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                wb.size_ui.buffer_ref().unwrap().text().to_owned()
            })
        };
        vcx.dispatch_action(RowHeightDialog);
        vcx.run_until_parked();
        // The field has the focus as the dialog opens, and takes typing.
        assert_eq!(focused(), ["Row height"]);
        vcx.simulate_input("30");
        assert_eq!(text(&wb, vcx), "30");
        // On OK nothing typed, deleted or pasted reaches the field.
        assert_eq!(after(vcx, "tab"), "OK");
        assert!(wb.read_with(vcx, |wb, _| wb.dialog_keys.on_control()));
        vcx.simulate_input("7");
        vcx.simulate_keystrokes("backspace left delete");
        assert_eq!(text(&wb, vcx), "30");
        assert_eq!(after(vcx, "tab"), "Cancel");
        // Back in the field, its text is selected and typing replaces it.
        assert_eq!(after(vcx, "tab"), "Row height");
        vcx.simulate_input("5");
        assert_eq!(text(&wb, vcx), "5");
        // Space on Cancel presses it.
        assert_eq!(after(vcx, "shift-tab"), "Cancel");
        vcx.simulate_keystrokes("space");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.size_ui.dialog.is_none()));
        assert!(!wb.read_with(vcx, |wb, _| wb.dialog_keys.on_control()));
    }

    #[gpui::test]
    fn a_press_of_the_mouse_gives_the_focus_back_to_the_field(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(RowHeightDialog);
        vcx.run_until_parked();
        assert_eq!(after(vcx, "tab"), "OK");
        wb.update(vcx, |wb, cx| {
            wb.dialog_keys.focus = None;
            cx.notify();
        });
        vcx.run_until_parked();
        assert_eq!(focused(), ["Row height"]);
        // Enter in the field is the default button's.
        vcx.simulate_input("31");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.size_ui.dialog.is_none()));
    }

    #[gpui::test]
    fn up_and_down_move_a_lists_selection(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        for (name, at) in [("Alpha", "A1"), ("Beta", "B2"), ("Gamma", "C3")] {
            wb.update(vcx, |wb, cx| {
                wb.apply(cx, |s| {
                    s.define_name(name, None, &format!("=Sheet1!{at}")).unwrap();
                });
            });
        }
        vcx.dispatch_action(NameManager);
        vcx.run_until_parked();
        // The place of the row the last frame drew selected.
        let selected = || {
            seen::last_frame()
                .into_iter()
                .filter(|a| a.role == Role::ListBoxOption)
                .position(|a| a.selected == Some(true))
        };
        // Nothing is selected as the dialog opens. Tab enters the list and
        // selects its first row; Down and Up move the selection and stop
        // at the ends.
        assert_eq!(selected(), None);
        assert!(after(vcx, "tab").starts_with("Alpha"));
        assert_eq!(selected(), Some(0));
        assert!(after(vcx, "down").starts_with("Beta"));
        assert!(after(vcx, "down").starts_with("Gamma"));
        assert!(after(vcx, "down").starts_with("Gamma"));
        assert_eq!(selected(), Some(2));
        assert!(after(vcx, "up").starts_with("Beta"));
        // Tab leaves the list for the buttons and comes back to the
        // selected row.
        assert_eq!(after(vcx, "tab"), "New\u{2026}");
        assert!(after(vcx, "shift-tab").starts_with("Beta"));
    }

    #[gpui::test]
    fn a_screen_reader_focuses_the_one_of_controls_made_alike_it_asks_for(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (at, text) in [("A1", "Item"), ("B1", "Size"), ("A2", "x"), ("B2", "2")] {
            book.set_input(sheet, at.parse().unwrap(), text).unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(SortDialog);
        vcx.run_until_parked();
        // A second level, whose controls are made where the first's are.
        assert_eq!(after(vcx, "shift-tab"), "OK");
        assert_eq!(after(vcx, "shift-tab"), "Cancel");
        assert_eq!(after(vcx, "shift-tab"), "Add Level");
        vcx.simulate_keystrokes("space");
        vcx.run_until_parked();
        let descending: Vec<ElementId> = wb.read_with(vcx, |wb, _| {
            wb.dialog_keys
                .dialogs
                .iter()
                .flatten()
                .filter(
                    |s| matches!(&s.made, ElementId::NamedChild(_, label) if label == "Descending"),
                )
                .map(|s| s.id.clone())
                .collect()
        });
        assert_eq!(descending.len(), 2);
        // A reader's SetFocus on the second level's Descending puts the
        // focus there, and Space chooses it, not the first level's.
        wb.update_in(vcx, |wb, window, cx| {
            wb.focus_stop_by_id(&descending[1], window, cx)
        });
        vcx.run_until_parked();
        assert_eq!(focused(), ["Descending"]);
        vcx.simulate_keystrokes("space");
        vcx.run_until_parked();
        let chosen: Vec<Option<Toggled>> = seen::last_frame()
            .into_iter()
            .filter(|a| a.role == Role::RadioButton && a.label.as_ref() == "Descending")
            .map(|a| a.toggled)
            .collect();
        assert_eq!(chosen, [Some(Toggled::False), Some(Toggled::True)]);
    }

    #[gpui::test]
    fn tab_into_a_field_selects_its_text_so_typing_replaces_it(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(NameManager);
        vcx.run_until_parked();
        assert_eq!(after(vcx, "tab"), "New\u{2026}");
        vcx.simulate_keystrokes("space");
        vcx.run_until_parked();
        vcx.simulate_input("Total");
        // Refers to holds the selection's address; Tab selects it, and
        // what is typed takes its place. So does Shift+Tab back.
        assert_eq!(after(vcx, "tab"), "Refers to");
        vcx.simulate_input("=Sheet1!B2");
        assert_eq!(after(vcx, "shift-tab"), "Name");
        vcx.simulate_input("Sum");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let names: Vec<(String, String)> = wb.read_with(vcx, |wb, _| {
            wb.state
                .name_list()
                .into_iter()
                .map(|n| (n.name, n.formula))
                .collect()
        });
        assert_eq!(names, [("Sum".to_owned(), "Sheet1!B2".to_owned())]);
    }

    #[gpui::test]
    fn a_button_its_press_takes_away_passes_the_focus_on(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        for (name, at) in [("Alpha", "A1"), ("Beta", "B2")] {
            wb.update(vcx, |wb, cx| {
                wb.apply(cx, |s| {
                    s.define_name(name, None, &format!("=Sheet1!{at}")).unwrap();
                });
            });
        }
        vcx.dispatch_action(NameManager);
        vcx.run_until_parked();
        assert!(after(vcx, "tab").starts_with("Alpha"));
        assert_eq!(after(vcx, "tab"), "New\u{2026}");
        assert_eq!(after(vcx, "tab"), "Edit\u{2026}");
        assert_eq!(after(vcx, "tab"), "Delete");
        // Delete leaves nothing selected, so Edit and Delete go; the focus
        // goes on to Close rather than to nothing.
        vcx.simulate_keystrokes("space");
        vcx.run_until_parked();
        let names = wb.read_with(vcx, |wb, _| wb.state.book.names().len());
        assert_eq!(names, 1);
        assert_eq!(focused(), ["Close"]);
        assert!(wb.read_with(vcx, |wb, _| wb.dialog_keys.on_control()));
        // And the keys go on from there.
        assert!(after(vcx, "tab").starts_with("Beta"));
    }

    #[gpui::test]
    fn a_button_that_opens_a_form_gives_the_focus_to_its_first_field(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(NameManager);
        vcx.run_until_parked();
        // With no names the first stop is New…; Space opens the form, and
        // what is typed next is the name.
        assert_eq!(after(vcx, "tab"), "New\u{2026}");
        vcx.simulate_keystrokes("space");
        vcx.run_until_parked();
        assert!(!wb.read_with(vcx, |wb, _| wb.dialog_keys.on_control()));
        vcx.simulate_input("Total");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| {
            wb.state.book.names().iter().any(|n| n.name() == "Total")
        }));
    }
}
