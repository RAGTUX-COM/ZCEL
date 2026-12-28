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
//! `dialog_keys.rs` says what each does; Enter never reaches the dialog's
//! own handler of `Confirm`, nor the grid behind. Space arrives as typing (see
//! `text_input.rs`). The focused control draws [`focus_ring`] and claims
//! the focus for a screen reader. How a control looks is apart from all
//! of this: a control takes part by calling [`stop`] with its id, and is
//! drawn by `controls.rs`.
//!
//! The frame: [`panel`] gives every dialog its title row with the
//! dialog's name and a close button, by which it is dragged about the
//! window, and [`buttons`] its row of buttons, of which
//! [`default_button`] is the one Enter presses: it is drawn in the brand
//! colour and listed as the default ([`Kind::Default`]) by that one call,
//! so the button drawn and the button Enter presses are one. A control whose label
//! has an access key (`&` before the letter, see [`label`]) is reached
//! with Alt and that letter.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::accesskit::{Action as A11yAction, Role};
use gpui::{
    App, Bounds, Context, DispatchPhase, Div, ElementId, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollHandle, SharedString, Stateful, Window,
    canvas, div, point, prelude::*, px,
};

use zcel_core::{Direction, TextBuffer};

use super::a11y_shell::{Access, Made, Press, on_press, on_set, widget_id};
use super::controls::{self, Button, Glyph};
use super::dialog_keys::{self, Key, Kind, Outcome};
use super::formula_aids::ToggleAbsolute;
use super::keyboard::{self, Part};
use super::range_pick::{self, Offer, Shown};
use super::text_input::TextTarget;
use super::validation::ShowListChoices;
use super::{
    Cancel, Confirm, MoveDown, MoveLeft, MoveRight, MoveUp, TabNext, TabPrev, Workbook, colors,
};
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
    /// The letter Alt reaches it with, lower case.
    access: Option<char>,
    /// Whether the letter is in its own label, not that of a label made
    /// before it: a radio button's own key chooses it.
    own_access: bool,
    /// What an arrow that steps its value runs: a combo box, a spin box,
    /// a slider.
    adjust: Option<Adjust>,
}

/// What stepping a control's value runs, forward (`true`) or back.
pub(super) type Adjust = Rc<dyn Fn(&mut Workbook, bool, &mut Window, &mut Context<Workbook>)>;

/// What a control is to the keyboard besides its kind and its press.
#[derive(Default)]
pub(super) struct Extra {
    /// The control's own access key, when its label has one; without, it
    /// takes the key of the [`label`] made just before it.
    pub access: Option<char>,
    pub adjust: Option<Adjust>,
}

/// A combo box whose list is open: which one, how many items it has and
/// the item lit in the list.
#[derive(Clone, PartialEq)]
pub(super) struct OpenCombo {
    pub id: ElementId,
    pub lit: usize,
    list: ComboList,
    /// What choosing the item at a place runs.
    pick: Pick,
}

/// The list of a combo box as the keys move over it: how many items it
/// has, which of them cannot be chosen, and, when its items after the
/// first stand in rows (a palette under "Automatic"), how many a row has.
#[derive(Clone, PartialEq, Default)]
pub(super) struct ComboList {
    pub count: usize,
    pub skip: Rc<[usize]>,
    pub stride: usize,
    /// The last item opens a dialog (More Colors) and is no value: the
    /// arrows do not step onto it while the list is closed.
    pub more: bool,
}

impl ComboList {
    /// The item `key` moves the highlight to from `lit`: the next or the
    /// one before with Right and Left, and with Down and Up too in a
    /// plain list; in rows, Down and Up go a row down or up, the first
    /// item being a row of its own. Items that cannot be chosen are
    /// passed over, and the ends stop.
    pub(super) fn step(&self, lit: usize, key: Key) -> usize {
        let last = self.count.saturating_sub(1);
        let rows = self.stride > 1;
        let (forward, by) = match key {
            Key::Down if rows && lit == 0 => (true, 1),
            Key::Down if rows => (true, self.stride),
            Key::Up if rows && lit <= self.stride => (false, lit),
            Key::Up if rows => (false, self.stride),
            Key::Down | Key::Right => (true, 1),
            Key::Up | Key::Left => (false, 1),
            _ => return lit,
        };
        let mut to = lit;
        loop {
            let next = if forward {
                (to + by).min(last)
            } else {
                to.saturating_sub(by)
            };
            if next == to {
                // The end, with nothing to choose on the way: stay.
                return if self.skip.contains(&to) { lit } else { to };
            }
            to = next;
            if !self.skip.contains(&to) {
                return to;
            }
        }
    }
}

/// What choosing an item of a combo box runs, by its place in the list.
#[derive(Clone)]
pub(super) struct Pick(pub Rc<PickFn>);

type PickFn = dyn Fn(&mut Workbook, usize, &mut Window, &mut Context<Workbook>);

impl PartialEq for Pick {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// A dialog being dragged by its title row: where the pointer took it,
/// how far it had been moved then, and the room it has each way from
/// where it opens (left, up, right, down).
#[derive(Clone)]
struct Drag {
    name: SharedString,
    from: Point<Pixels>,
    moved: Point<Pixels>,
    room: [f32; 4],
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
    /// The topmost of them that lies over a layer keeping clicks off
    /// what is under it ([`backdrop`]).
    covering: Option<usize>,
    /// The names of the panels under that one.
    covered: Vec<SharedString>,
    /// The panels drawn, and in which dialog.
    panels: Vec<Shown>,
    /// Whether a key has just moved the focus, so that the next frame
    /// scrolls the control into view where the dialog's body scrolls.
    reveal: bool,
    /// How far each dialog on screen has been dragged from where it
    /// opens, by its name. A dialog that closes is forgotten.
    moved: HashMap<SharedString, Point<Pixels>>,
    drag: Option<Drag>,
    /// The combo box whose list is open.
    combo: Option<OpenCombo>,
    /// The combo box whose list the press of the mouse being handled has
    /// just closed.
    closed_by_press: Option<ElementId>,
}

impl Keys {
    /// Whether the focus is on a control that is not a text field, so
    /// that typing and a field's editing keys are not the field's.
    pub(super) fn on_control(&self) -> bool {
        matches!(self.focus, Some((_, false)))
    }

    /// The control with the focus, for a dialog opened over this one to
    /// give back with [`Keys::hold`] when it closes.
    pub(super) fn held(&self) -> Option<(ElementId, bool)> {
        self.focus.clone()
    }

    /// Puts the focus back on a control [`Keys::held`] named.
    pub(super) fn hold(&mut self, held: Option<(ElementId, bool)>) {
        self.focus = held;
    }

    /// The panel of `dialog` the last frame drew.
    pub(super) fn shown(&self, dialog: Option<usize>) -> Option<Shown> {
        let mut panels = self.panels.iter();
        panels.rfind(|p| Some(p.dialog) == dialog).cloned()
    }

    /// Gives the focus back to the dialog's current text field: for a
    /// button that opens a form to type in, as New… of the Name Manager.
    pub(super) fn enter_field(&mut self) {
        self.focus = None;
    }

    /// Puts the focus on the control `id` of a dialog that has just
    /// opened, where it starts on a control that is no text field.
    pub(super) fn start_on(&mut self, id: ElementId) {
        self.focus = Some((id, false));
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
                let stale = stops[at].kind.is_field() && !stops[at].home && home.is_some();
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
            .map(|i| (now[i].id.clone(), now[i].kind.is_field()))
    }

    /// The combo box whose list is open, for it to draw the list.
    #[allow(dead_code)]
    pub(super) fn open_combo(&self) -> Option<&OpenCombo> {
        self.combo.as_ref()
    }
}

/// The controls being listed for the frame being drawn.
#[derive(Default)]
struct Frame {
    focus: Option<(ElementId, bool)>,
    dialogs: Vec<Vec<Stop>>,
    /// The dialogs being drawn now, innermost last.
    open: Vec<usize>,
    /// The last of them to have a [`backdrop`], the panels of each, and
    /// those another one covered in the frame before.
    covering: Option<usize>,
    panels: Vec<Shown>,
    /// The current box of the dialog being drawn, when it takes cells.
    offer: Option<Offer>,
    /// The part of the window the sheet and its tabs have, while a box
    /// takes the cells picked there: from the top, and up to the right.
    in_reach: Option<(f32, f32)>,
    covered: Vec<SharedString>,
    /// How many sets of radio buttons and lists the frame has so far.
    sets: usize,
    /// Whether the focused control is to be scrolled into view.
    reveal: bool,
    /// Whether the next row or cell starts a list or a grid (see
    /// [`new_set`]).
    new_set: bool,
    /// The scrolling body of the dialog being drawn, while its controls
    /// are made (see [`scrolled`]).
    scroll: Option<ScrollHandle>,
    /// The access key of the [`label`] made last, for the control made
    /// next.
    pending_access: Option<char>,
    /// The first control of a set (a list's rows, a grid's cells, radio
    /// buttons) that left the pending access key for the chosen one of
    /// the set: it takes the key if none of them is chosen.
    held: Option<(usize, usize)>,
    /// How far each dialog has been dragged, and the one being dragged.
    moved: HashMap<SharedString, Point<Pixels>>,
    dragged: Option<SharedString>,
    /// The names of the dialogs the frame has drawn.
    drawn: Vec<SharedString>,
    /// The height of the title bar zcel draws, which dialogs stay below.
    title_bar: f32,
    /// The combo box whose list is open.
    combo: Option<OpenCombo>,
}

impl Frame {
    /// Gives the pending access key to the first control of the set that
    /// held it back, none of the set being chosen.
    fn settle_access(&mut self) {
        if let Some((dialog, at)) = self.held.take()
            && let Some(key) = self.pending_access.take()
            && let Some(stop) = self.dialogs.get_mut(dialog).and_then(|d| d.get_mut(at))
        {
            stop.access = Some(key);
        }
    }
}

thread_local! {
    static FRAME: RefCell<Frame> = RefCell::new(Frame::default());
}

/// Starts listing the controls of a frame of `keys`' window, whose own
/// title bar is `title_bar` high; `in_reach` is what a dialog leaves in
/// reach of the mouse (see [`Frame::in_reach`]).
pub(super) fn begin_frame(keys: &Keys, title_bar: f32, in_reach: Option<(f32, f32)>) {
    FRAME.with(|f| {
        *f.borrow_mut() = Frame {
            title_bar,
            in_reach,
            focus: keys.focus.clone(),
            reveal: keys.reveal,
            moved: keys.moved.clone(),
            dragged: keys.drag.as_ref().map(|d| d.name.clone()),
            combo: keys.combo.clone(),
            covered: keys.covered.clone(),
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

/// A part of a dialog that scrolls with `scroll` once it is `high`, so
/// that the buttons under it stay in the window. Its controls are made
/// inside [`scrolled`].
pub(super) fn scrolling(id: &'static str, scroll: &ScrollHandle, high: f32) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .flex()
        .flex_col()
        .max_h(px(high))
        .overflow_y_scroll()
        .track_scroll(scroll)
}

/// `el`, a control, scrolled into view when a key has just moved the
/// focus to it (`focused`) inside a body that scrolls. Where it is is
/// known once it is laid out, so the body moves on the next frame.
pub(super) fn revealed(el: Stateful<Div>, focused: bool) -> Stateful<Div> {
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
    scope_as(Part::Dialog, draw)
}

/// [`scope`] for a surface that shares the dialogs' keys but is another
/// part of the window to the keyboard (`keyboard.rs`): the backstage
/// view, a task pane.
pub(super) fn scope_as<T>(part: Part, draw: impl FnOnce() -> T) -> T {
    FRAME.with(|f| {
        let mut f = f.borrow_mut();
        let index = f.dialogs.len();
        f.dialogs.push(Vec::new());
        f.open.push(index);
    });
    let drawn = keyboard::drawing(part, draw);
    FRAME.with(|f| f.borrow_mut().open.pop());
    drawn
}

/// Which dialog is being drawn now, for a control made in it to know
/// later whether another covers it ([`Workbook::is_covered`]).
pub(super) fn drawn_now() -> Option<usize> {
    FRAME.with(|f| f.borrow().open.last().copied())
}

/// Says that the current box of the dialog being drawn takes the cells
/// picked on the sheet.
pub(super) fn offer(offer: Offer) {
    FRAME.with(|f| f.borrow_mut().offer = Some(offer));
}

/// Lists a control of the dialog being drawn: `press` is what a press of
/// it runs and `home` whether the dialog itself holds it current. Returns
/// whether the keyboard's focus is on it, for it to draw [`focus_ring`]
/// and tell a screen reader, and the id that tells it from the controls
/// made alike. Outside a dialog nothing is listed.
pub(super) fn stop(id: &ElementId, kind: Kind, home: bool, press: Press) -> (bool, ElementId) {
    stop_with(id, kind, home, press, Extra::default())
}

/// [`stop`] for a control with an access key of its own or a value the
/// arrows step.
pub(super) fn stop_with(
    id: &ElementId,
    kind: Kind,
    home: bool,
    press: Press,
    extra: Extra,
) -> (bool, ElementId) {
    FRAME.with(|f| {
        let mut f = f.borrow_mut();
        let Some(&dialog) = f.open.last() else {
            f.pending_access = None;
            return (false, id.clone());
        };
        // A label before a list, a grid or a set of radio buttons names
        // the set: its key goes to the one chosen, not to the first made.
        let (in_set, chosen) = match kind {
            Kind::Row { selected, .. } => (true, selected),
            Kind::Cell { chosen, .. } | Kind::Radio { chosen, .. } | Kind::Comb { chosen, .. } => {
                (true, chosen)
            }
            _ => (false, false),
        };
        let pending = if in_set && !chosen && extra.access.is_none() {
            if f.pending_access.is_some() && f.held.is_none() {
                f.held = Some((dialog, f.dialogs[dialog].len()));
            }
            None
        } else {
            if in_set && chosen {
                f.held = None;
            } else {
                f.settle_access();
            }
            f.pending_access.take()
        };
        let kind = match kind {
            // The cells of a grid follow one another, as a list's rows do.
            Kind::Cell {
                chosen, columns, ..
            } => {
                let grid = match f.dialogs[dialog].last().map(|s| s.kind) {
                    Some(Kind::Cell { grid, .. }) if !f.new_set => grid,
                    _ => {
                        f.sets += 1;
                        f.sets
                    }
                };
                f.new_set = false;
                Kind::Cell {
                    chosen,
                    grid,
                    columns,
                }
            }
            kind => kind,
        };
        let kind = match kind {
            // The rows of a list follow one another.
            Kind::Row { selected, .. } => {
                let list = match f.dialogs[dialog].last().map(|s| s.kind) {
                    Some(Kind::Row { list, .. }) if !f.new_set => list,
                    _ => {
                        f.sets += 1;
                        f.sets
                    }
                };
                f.new_set = false;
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
            own_access: extra.access.is_some(),
            access: extra.access.or(pending),
            adjust: extra.adjust,
        });
        (focused, id)
    })
}

/// Makes the rows or cells made next a list or a grid of their own,
/// where two are made one after the other (the theme colours and the
/// standard ones, say).
pub(super) fn new_set() {
    FRAME.with(|f| f.borrow_mut().new_set = true);
}

/// Whether the list of the combo box `id` is open, and the item lit in
/// it.
pub(super) fn combo_open(id: &ElementId) -> Option<usize> {
    FRAME.with(|f| {
        let f = f.borrow();
        f.combo.as_ref().filter(|c| c.id == *id).map(|c| c.lit)
    })
}

/// Whether the frame being drawn has the focus on a control that is not a
/// text field: the dialog's current field or row does not claim it then.
pub(super) fn focus_on_control() -> bool {
    FRAME.with(|f| matches!(f.borrow().focus, Some((_, false))))
}

/// Makes the radio buttons whose elements were made with `ids` one set:
/// Tab goes to it once and the arrows move within it. Of buttons made
/// alike, the latest not yet in a set is meant.
pub(super) fn join_radios(ids: &[ElementId]) {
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

pub(super) use controls::focus_ring;

impl Workbook {
    /// Ends the frame: keeps its dialogs' controls for the keys, and
    /// moves a focus whose control is gone: dropped when its dialog
    /// closed, so the dialog's own current field has it again, or passed
    /// on to a control still there (see [`Keys::successor`]). Either way
    /// the window is drawn once more to show it.
    pub(super) fn end_dialog_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (drawn, names, covering, panels, offer) = FRAME.with(|f| {
            let mut f = f.borrow_mut();
            (
                std::mem::take(&mut f.dialogs),
                std::mem::take(&mut f.drawn),
                f.covering.take(),
                std::mem::take(&mut f.panels),
                f.offer.take(),
            )
        });
        self.dialog_keys.covering = covering;
        let under = panels.iter().filter(|p| Some(p.dialog) < covering);
        let covered: Vec<SharedString> = under.map(|p| p.title.clone()).collect();
        self.dialog_keys.panels = panels;
        // Drawn again, for the sheet to come into reach or go out of it.
        let offer = offer.filter(|o| o.dialog >= covering);
        if self.range_pick.set_offer(offer) {
            cx.defer_in(window, |_, _, cx| cx.notify());
        }
        if covered != self.dialog_keys.covered {
            // Drawn again, for the panels to know (see `panel`).
            self.dialog_keys.covered = covered;
            cx.defer_in(window, |_, _, cx| cx.notify());
        }
        let before = std::mem::replace(&mut self.dialog_keys.dialogs, drawn);
        self.dialog_keys.reveal = false;
        self.dialog_keys.closed_by_press = None;
        // A dialog that is gone opens where it opens next time, and a
        // list whose combo box is gone is closed.
        let folded = self.range_pick.is_folded();
        self.dialog_keys
            .moved
            .retain(|name, _| folded || names.contains(name));
        if self
            .dialog_keys
            .drag
            .as_ref()
            .is_some_and(|d| !names.contains(&d.name))
        {
            self.dialog_keys.drag = None;
        }
        if let Some(combo) = &self.dialog_keys.combo
            && !self
                .dialog_keys
                .dialogs
                .iter()
                .flatten()
                .any(|s| s.id == combo.id)
        {
            self.dialog_keys.combo = None;
        }
        debug_assert!(
            self.dialog_keys.dialogs.iter().all(|stops| stops
                .iter()
                .filter(|s| s.kind == Kind::Default)
                .count()
                <= 1),
            "a dialog has one default button at most"
        );
        if self.dialog_keys.focus.is_some() && self.dialog_keys.focused().is_none() {
            self.dialog_keys.focus = self.dialog_keys.successor(&before);
            cx.defer_in(window, |_, _, cx| cx.notify());
        }
    }

    /// The kinds of the controls of the open dialog, in the order they
    /// were made, and the place of the one the keys start from: of the
    /// dialog on top, made last, where one opens over another.
    #[cfg(test)]
    pub(super) fn dialog_stops(&self) -> (Vec<Kind>, Option<usize>) {
        let dialogs = &self.dialog_keys.dialogs;
        let Some(dialog) = dialogs.iter().rposition(|stops| !stops.is_empty()) else {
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
        let (field, enter) = (stop.kind.is_field(), stop.press.clone());
        self.dialog_keys.focus = Some((stop.id.clone(), field));
        self.dialog_keys.reveal = true;
        self.dialog_keys.combo = None;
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
    /// as a screen reader asks. False when no dialog has it.
    pub(super) fn focus_stop_by_id(
        &mut self,
        id: &ElementId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let found = self
            .dialog_keys
            .dialogs
            .iter()
            .enumerate()
            .find_map(|(d, stops)| Some((d, stops.iter().position(|s| s.id == *id)?)));
        if let Some((dialog, at)) = found {
            self.focus_stop(dialog, at, window, cx);
        }
        found.is_some()
    }

    /// Whether another dialog is open over `dialog`, one of the frame
    /// last drawn, and keeps the mouse off it.
    pub(super) fn is_covered(&self, dialog: Option<usize>) -> bool {
        dialog.is_some() && dialog < self.dialog_keys.covering
    }

    /// The panels another dialog lies over.
    #[cfg(test)]
    pub(super) fn covered_panels(&self) -> &[SharedString] {
        &self.dialog_keys.covered
    }

    /// Every control of every dialog the last frame drew, for a test to
    /// put the focus on as a screen reader does.
    #[cfg(test)]
    pub(super) fn stop_ids(&self) -> Vec<ElementId> {
        let dialogs = self.dialog_keys.dialogs.iter();
        dialogs.flatten().map(|s| s.id.clone()).collect()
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
        if self.combo_key(key, window, cx) {
            return;
        }
        // In a box that takes a reference the arrows pick cells.
        let dir = match key {
            Key::Up => Some(Direction::Up),
            Key::Down => Some(Direction::Down),
            Key::Left => Some(Direction::Left),
            Key::Right => Some(Direction::Right),
            _ => None,
        };
        if dir.is_some_and(|dir| self.pick_key(dir, false, false, window, cx)) {
            return;
        }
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
            Outcome::Adjust(at, forward) => {
                let adjust = self
                    .dialog_keys
                    .dialogs
                    .get(dialog)
                    .and_then(|d| d.get(at))
                    .and_then(|s| s.adjust.clone());
                if let Some(adjust) = adjust {
                    adjust(self, forward, window, cx);
                }
                cx.notify();
            }
        }
    }

    /// A key while a combo box's list is open: Up and Down move down the
    /// list, Enter and Space choose the item lit, and Tab closes the list
    /// and goes on. Whether the key was the list's.
    fn combo_key(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(combo) = &mut self.dialog_keys.combo else {
            return false;
        };
        match key {
            Key::Down | Key::Right | Key::Up | Key::Left => {
                combo.lit = combo.list.step(combo.lit, key)
            }
            Key::Enter | Key::Space => {
                let (pick, lit) = (combo.pick.clone(), combo.lit);
                self.dialog_keys.combo = None;
                (pick.0)(self, lit, window, cx);
            }
            Key::Tab | Key::BackTab => {
                self.dialog_keys.combo = None;
                return false;
            }
        }
        cx.notify();
        true
    }

    /// Opens the list of the combo box `id` with the item `lit` lit, or
    /// closes it when it is open; `pick` is what choosing an item runs.
    pub(super) fn toggle_combo(
        &mut self,
        id: &ElementId,
        lit: usize,
        list: ComboList,
        pick: Pick,
        cx: &mut Context<Self>,
    ) {
        let open = self.dialog_keys.combo.as_ref().is_some_and(|c| c.id == *id)
            || self.dialog_keys.closed_by_press.take().as_ref() == Some(id);
        self.dialog_keys.combo = (!open && list.count > 0).then(|| OpenCombo {
            id: id.clone(),
            lit: lit.min(list.count - 1),
            list,
            pick,
        });
        cx.notify();
    }

    /// Closes the list of a combo box, if one is open; whether one was.
    pub(super) fn close_combo(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.dialog_keys.combo.take().is_some();
        if open {
            cx.notify();
        }
        open
    }

    /// Alt and the letter `c` in `dialog`: the control with that access
    /// key takes the focus, and is pressed when it is a button, a box or
    /// one of a set, as Windows has it. Whether a control has the key.
    fn dialog_access(
        &mut self,
        dialog: usize,
        c: char,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let found = self.dialog_keys.dialogs.get(dialog).and_then(|stops| {
            let at = stops.iter().position(|s| s.access == Some(c))?;
            Some((at, stops[at].kind, stops[at].own_access))
        });
        let Some((at, kind, own)) = found else {
            return false;
        };
        self.focus_stop(dialog, at, window, cx);
        // A button, a box, a radio button of its own or one reached by
        // the key in its own label is pressed; the chosen one of a set a
        // label names, a field or a list only takes the focus.
        let lone = matches!(kind, Kind::Radio { group: None, .. });
        let keyed = own && matches!(kind, Kind::Radio { .. });
        if matches!(
            kind,
            Kind::Button | Kind::Default | Kind::Check | Kind::Menu
        ) || lone
            || keyed
        {
            self.press_stop(dialog, at, window, cx);
        }
        true
    }

    /// Moves the dialog being dragged with the pointer, now at `to`: it
    /// stays inside the window.
    fn drag_dialog(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = &self.dialog_keys.drag else {
            return;
        };
        let [left, up, right, down] = drag.room;
        let x = (f32::from(drag.moved.x + to.x - drag.from.x)).clamp(-left, right.max(-left));
        let y = (f32::from(drag.moved.y + to.y - drag.from.y)).clamp(-up, down.max(-up));
        self.dialog_keys
            .moved
            .insert(drag.name.clone(), point(px(x), px(y)));
        cx.notify();
    }

    /// How far the dialog called `name` has been dragged.
    #[cfg(test)]
    pub(super) fn dialog_moved(&self, name: &str) -> Option<Point<Pixels>> {
        self.dialog_keys.moved.get(name).copied()
    }

    /// Alt+Down or F4: chooses the lit item of the combo box whose list
    /// is open, or opens the list of the focused combo box; whether there
    /// was one.
    fn drop_combo(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.dialog_keys.combo.is_some() {
            return self.combo_key(Key::Enter, window, cx);
        }
        let Some((dialog, at)) = self.dialog_keys.focused() else {
            return false;
        };
        if !matches!(
            self.dialog_keys.dialogs[dialog][at].kind,
            Kind::Combo | Kind::Menu
        ) {
            return false;
        }
        self.press_stop(dialog, at, window, cx);
        true
    }

    /// What the control with the keyboard's focus is, if one has it.
    pub(super) fn focused_stop_kind(&self) -> Option<Kind> {
        let (dialog, at) = self.dialog_keys.focused()?;
        Some(self.dialog_keys.dialogs.get(dialog)?.get(at)?.kind)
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
    // Alt+Down and F4, which are the grid's list of choices and a
    // reference's $ signs, open a combo box's list, and choose in it when
    // it is open, as in Windows.
    let panel = panel
        .on_action(cx.listener(|this, _: &ShowListChoices, window, cx| {
            if !this.drop_combo(window, cx) {
                cx.propagate();
            }
        }))
        .on_action(cx.listener(|this, _: &ToggleAbsolute, window, cx| {
            if !this.drop_combo(window, cx) {
                cx.propagate();
            }
        }));
    let panel = range_pick::keys(panel, false, cx);
    // Escape closes the list of a combo box before it cancels the dialog.
    let panel = panel.on_action(cx.listener(|this, _: &Cancel, _, cx| {
        if !this.close_combo(cx) {
            cx.propagate();
        }
    }));
    // Space has no binding: it is typing. A dialog without a text field
    // takes no typing at all, so the key itself is taken here, before it
    // would be typed (see also `replace_text_in_range`). Alt and a letter
    // is the access key of a control.
    let panel = panel.on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
        let keystroke = &event.keystroke;
        let plain = keystroke.key == "space" && !keystroke.modifiers.modified();
        if plain && this.combo_key(Key::Space, window, cx) {
            cx.stop_propagation();
            return;
        }
        if plain && this.dialog_keys.on_control() {
            cx.stop_propagation();
            this.dialog_space(window, cx);
            return;
        }
        let m = &keystroke.modifiers;
        let mut letters = keystroke.key.chars();
        if m.alt
            && !m.control
            && !m.platform
            && let (Some(c), None) = (letters.next(), letters.next())
            && c.is_alphanumeric()
            && this.dialog_access(dialog, c.to_lowercase().next().unwrap_or(c), window, cx)
        {
            cx.stop_propagation();
        }
    }));
    // The press also closes the list of a combo box, whatever it lands
    // on: a row of the list still runs, and the combo box itself is told
    // (`closed_by_press`), so that it does not open again.
    let unfocus = cx.listener(|this, _: &MouseDownEvent, _, cx| {
        let combo = this.dialog_keys.combo.take().map(|c| c.id);
        let focus = this.dialog_keys.focus.take();
        if combo.is_some() || focus.is_some() {
            cx.notify();
        }
        this.dialog_keys.closed_by_press = combo;
    });
    panel.capture_any_mouse_down(move |event, window, cx: &mut App| unfocus(event, window, cx))
}

/// The full-window layer under a dialog, which keeps clicks off the
/// window behind it. A click outside the dialog does nothing, as Excel's
/// dialogs are modal: only its buttons and keys close it. While the
/// dialog's current box takes a reference, the sheet and its tabs are left
/// in reach (`range_pick.rs`).
pub(super) fn modal_backdrop(cx: &mut Context<Workbook>) -> Div {
    let Some((top, right)) = FRAME.with(|f| f.borrow().in_reach) else {
        return backdrop(cx, |_, _, _| {});
    };
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(backdrop(cx, |_, _, _| {}).h(px(top)))
        .child(backdrop(cx, |_, _, _| {}).left(px(right)))
}

/// A full-window layer that swallows clicks, running `on_click`: under a
/// popup that a click outside closes, such as a list. A dialog has a
/// [`modal_backdrop`].
pub(super) fn backdrop(
    cx: &mut Context<Workbook>,
    on_click: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Div {
    FRAME.with(|f| {
        let mut f = f.borrow_mut();
        f.covering = f.covering.max(f.open.last().copied());
    });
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

/// The dialog's panel: centred near the top, over a backdrop, with its
/// title row. `name` is its title, as the row shows it and a screen
/// reader names the dialog; the panel takes the keyboard, so the dialog
/// has the focus while it is open, and its controls share the keys (see
/// the top of this file). It is drawn as `docs/design.md` 3.13 decides:
/// `bg1`, radius 8, `shadow64`, and no scrim behind it. The title row
/// drags it about the window, where it stays below zcel's title bar; in a
/// window too low for it, it scrolls, so its buttons can still be reached.
pub(super) fn panel(
    name: impl Into<SharedString>,
    width: f32,
    top: f32,
    window: &Window,
    cx: &mut Context<Workbook>,
) -> Stateful<Div> {
    let name: SharedString = name.into();
    let viewport = window.viewport_size();
    let (wide, high) = (f32::from(viewport.width), f32::from(viewport.height));
    let (moved, dragged, floor, covered) = FRAME.with(|f| {
        let mut f = f.borrow_mut();
        f.drawn.push(name.clone());
        if let Some(&dialog) = f.open.last() {
            f.panels.push(Shown {
                dialog,
                title: name.clone(),
                width,
                top,
            });
        }
        let covered = f.covered.contains(&name);
        (
            f.moved.get(&name).copied().unwrap_or_default(),
            f.dragged.as_ref() == Some(&name),
            f.title_bar,
            covered,
        )
    });
    let Placed {
        x,
        y,
        room,
        high: most,
    } = place(wide, high, width, top, moved, floor);
    let panel = div().id(SharedString::from(format!("dialog: {name}")));
    let panel = match FRAME.with(|f| f.borrow().open.last().copied()) {
        Some(dialog) => keyed(panel, dialog, cx),
        None => panel,
    };
    // GPUI gives a panel the keyboard when a screen reader asks, unless
    // something here answers: under another dialog, nothing happens.
    let panel = if covered {
        panel.on_a11y_action(A11yAction::Focus, |_, _, _| {})
    } else {
        panel
    };
    Access::new(Role::Dialog, name.clone())
        .modal()
        .apply(panel)
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(width))
        .max_h(px(most))
        .overflow_y_scroll()
        .px_3()
        .pb_3()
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
        .child(title_row(name, moved, room, dragged, cx))
}

/// Where a dialog's panel goes, and how far it can be dragged.
#[derive(Debug, PartialEq)]
struct Placed {
    x: f32,
    y: f32,
    /// How far it can go left, up, right and down from where it opens,
    /// with its title row still in the window and below the title bar.
    room: [f32; 4],
    /// The most it can be high, to end at the window's bottom.
    high: f32,
}

/// Places a panel `width` wide, which opens `top` from the top of a window
/// `wide` by `high` and has been dragged by `moved`: centred, and below
/// the title bar zcel draws, which is `floor` high.
fn place(wide: f32, high: f32, width: f32, top: f32, moved: Point<Pixels>, floor: f32) -> Placed {
    let left = ((wide - width) / 2.).max(0.);
    let top = top.max(floor);
    let lowest = (high - controls::TITLE_H).max(floor);
    let room = [
        left,
        top - floor,
        (wide - width - left).max(0.),
        (lowest - top).max(0.),
    ];
    let x = (left + f32::from(moved.x)).clamp(0., (wide - width).max(0.));
    let y = (top + f32::from(moved.y)).clamp(floor, lowest);
    Placed {
        x,
        y,
        room,
        high: (high - y).max(controls::TITLE_H),
    }
}

/// A surface that is no floating panel yet shares the dialogs' keyboard:
/// the backstage view and a task pane. Drawn inside a [`scope`], the
/// controls made in it are its own, and Tab, the arrows, Space, Enter and
/// Alt with an access key move among them as in a [`panel`]; how it looks
/// and where it lies is the caller's.
pub(super) fn surface(id: impl Into<ElementId>, cx: &mut Context<Workbook>) -> Stateful<Div> {
    let el = div().id(id.into());
    match FRAME.with(|f| f.borrow().open.last().copied()) {
        Some(dialog) => keyed(el, dialog, cx),
        None => el,
    }
}

/// The title row of a dialog: its name in `type_body_strong` and a close
/// button, which cancels the dialog as Escape does. A press on the row
/// starts dragging the dialog.
fn title_row(
    name: SharedString,
    moved: Point<Pixels>,
    room: [f32; 4],
    dragged: bool,
    cx: &mut Context<Workbook>,
) -> Stateful<Div> {
    let start = {
        let name = name.clone();
        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
            this.dialog_keys.drag = Some(Drag {
                name: name.clone(),
                from: event.position,
                moved,
                room,
            });
            cx.notify();
        })
    };
    let cancel: Press = Rc::new(|_, window, cx| window.dispatch_action(Box::new(Cancel), cx));
    let close = Access::new(Role::Button, "Close").apply(div().id("dialog-close"));
    let close = on_press(close, cx, cancel.clone());
    let close = controls::button(close, Button::Subtle { on: false }, false, false)
        .text_color(colors::fg2())
        .child(controls::glyph(Glyph::Close, 10.))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                cancel(this, window, cx);
            }),
        );
    div()
        .id("dialog-title")
        .h(px(controls::TITLE_H))
        .mx(px(-tokens::SPACE_12))
        .pl_3()
        .pr(px(TITLE_PAD))
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .type_body_strong()
        .child(div().whitespace_nowrap().overflow_hidden().child(name))
        .child(controls::tooltip(close, "Close"))
        .on_mouse_down(MouseButton::Left, start)
        .when(dragged, |row| row.child(drag_listener(cx)))
}

/// What is left at the right of the title row beside its close button:
/// the button is 24 high in a row of 30.
const TITLE_PAD: f32 = (controls::TITLE_H - tokens::CONTROL_H) / 2.;

/// Follows the pointer wherever it goes in the window while a dialog is
/// dragged, and ends the drag when the button is let go.
fn drag_listener(cx: &mut Context<Workbook>) -> impl IntoElement + use<> {
    let workbook = cx.entity().downgrade();
    canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            let moving = workbook.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    moving
                        .update(cx, |wb, cx| wb.drag_dialog(event.position, cx))
                        .ok();
                }
            });
            let ending = workbook.clone();
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    ending
                        .update(cx, |wb, cx| {
                            wb.dialog_keys.drag = None;
                            cx.notify();
                        })
                        .ok();
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size(px(tokens::STROKE_THIN))
}

/// A dialog's row of buttons, at its bottom right: each at least 78
/// wide, 10 apart (`docs/design.md` 3.13).
pub(super) fn buttons(buttons: impl IntoIterator<Item = Stateful<Div>>) -> Div {
    div()
        .mt_3()
        .flex()
        .flex_none()
        .justify_end()
        .gap(px(controls::BUTTON_GAP))
        .children(
            buttons
                .into_iter()
                .map(|button| button.min_w(px(controls::BUTTON_W))),
        )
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

/// A line of text that names the control made after it, as "&Horizontal:"
/// names a combo box: `&` comes before its access key, which is
/// underlined and which Alt reaches that control with.
pub(super) fn label(written: &str) -> Div {
    let (text, key) = controls::access_label(written);
    FRAME.with(|f| {
        let mut f = f.borrow_mut();
        f.settle_access();
        f.pending_access = controls::access_key(&text, key);
    });
    div()
        .flex_none()
        .whitespace_nowrap()
        .child(controls::underlined(&text, key))
}

/// Forgets the access key of the [`label`] made last: the control it
/// names is disabled, and takes no key.
pub(super) fn drop_access() {
    FRAME.with(|f| {
        let mut f = f.borrow_mut();
        f.settle_access();
        f.pending_access = None;
    });
}

/// What a screen reader is told a control's access key is.
pub(super) fn access_shortcut(key: Option<char>) -> Option<String> {
    key.map(|c| format!("Alt+{}", c.to_uppercase()))
}

/// The access key the control made next has of the [`label`] before it,
/// when its own label has none: read without taking it.
pub(super) fn pending_access() -> Option<char> {
    FRAME.with(|f| f.borrow().pending_access)
}

/// A button. `&` in `label` comes before its access key.
#[track_caller]
pub(super) fn button(
    label: impl Into<SharedString>,
    cx: &mut Context<Workbook>,
    press: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let at = std::panic::Location::caller();
    push_button(label.into(), Button::Standard, at, cx, Rc::new(press))
}

/// The default button of a dialog, the one Enter presses, drawn in the
/// brand colour: the one declaration of both (see [`Kind::Default`]). A
/// dialog has one at most.
#[track_caller]
pub(super) fn default_button(
    label: impl Into<SharedString>,
    cx: &mut Context<Workbook>,
    press: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let at = std::panic::Location::caller();
    push_button(label.into(), Button::Brand, at, cx, Rc::new(press))
}

fn push_button(
    label: SharedString,
    look: Button,
    at: &'static std::panic::Location<'static>,
    cx: &mut Context<Workbook>,
    press: Press,
) -> Stateful<Div> {
    let (text, key) = controls::access_label(&label);
    let access = controls::access_key(&text, key);
    let id = widget_id(at, text.clone());
    let extra = Extra {
        access,
        adjust: None,
    };
    let kind = match look {
        Button::Brand => Kind::Default,
        _ => Kind::Button,
    };
    let (focused, stop_id) = stop_with(&id, kind, false, press.clone(), extra);
    let el = Access::new(Role::Button, text.clone())
        .shortcut(access_shortcut(access))
        .current(focused)
        .apply(div().id(id));
    let el = revealed(pressed(el, &stop_id, cx, press), focused);
    controls::button(el, look, focused, false).child(controls::underlined(&text, key))
}

/// A button that cannot be pressed now: what Excel shows greyed. It is
/// no stop of the keyboard.
#[track_caller]
pub(super) fn disabled_button(label: impl Into<SharedString>) -> Stateful<Div> {
    let label: SharedString = label.into();
    let (text, key) = controls::access_label(&label);
    drop_access();
    let id = widget_id(std::panic::Location::caller(), text.clone());
    let el = Access::new(Role::Button, text.clone())
        .disabled(true)
        .apply(div().id(id));
    controls::button(el, Button::Standard, false, true).child(controls::underlined(&text, key))
}

/// `el`, the control `id` (as [`stop`] tells them apart), run by a press
/// of the mouse or a screen reader's Click, and given the keyboard's
/// focus when a reader asks.
pub(super) fn pressed(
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
pub(super) fn focusable(
    el: Stateful<Div>,
    id: &ElementId,
    cx: &mut Context<Workbook>,
) -> Stateful<Div> {
    let id = id.clone();
    let made = Made::now();
    let focus = cx.listener(move |this, _: &(), window, cx| {
        if !this.is_out_of_reach(made, window) {
            this.focus_stop_by_id(&id, window, cx);
        }
    });
    let focus = Rc::new(move |window: &mut Window, cx: &mut App| {
        focus(&(), window, cx);
    });
    #[cfg(test)]
    super::a11y_shell::seen::record_focus(&(focus.clone() as super::a11y_shell::seen::Focus));
    el.on_a11y_action(A11yAction::Focus, move |_, window, cx: &mut App| {
        focus(window, cx)
    })
}

/// Lets a screen reader put the focus on the text field `el`, the control
/// `id` (see [`focusable`]), and set its text. A field that is in no
/// dialog, a bar's, is entered with `enter`.
pub(super) fn typed_in(
    el: Stateful<Div>,
    id: &ElementId,
    cx: &mut Context<Workbook>,
    enter: Press,
) -> Stateful<Div> {
    let el = focusable(el, id, cx);
    let id = id.clone();
    on_set(
        el,
        cx,
        Rc::new(move |this, text, window, cx| {
            if !this.focus_stop_by_id(&id, window, cx) {
                enter(this, window, cx);
            }
            this.set_focused_text(text, window, cx);
        }),
    )
}

/// One of a set of options: a radio button, its circle filled when
/// chosen. Choices of one set are put in a [`group`], which the keyboard
/// treats as Excel does a set of option buttons; one by itself is a stop
/// of its own. `&` in `label` comes before its access key.
#[track_caller]
pub(super) fn choice(
    label: impl Into<SharedString>,
    chosen: bool,
    cx: &mut Context<Workbook>,
    pick: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let (text, key) = controls::access_label(&label);
    let access = controls::access_key(&text, key);
    let pick: Press = Rc::new(pick);
    let id = widget_id(std::panic::Location::caller(), text.clone());
    let kind = Kind::Radio {
        chosen,
        group: None,
    };
    let extra = Extra {
        access,
        adjust: None,
    };
    let (focused, stop_id) = stop_with(&id, kind, false, pick.clone(), extra);
    let el = Access::new(Role::RadioButton, text.clone())
        .toggled(chosen)
        .shortcut(access_shortcut(access))
        .current(focused)
        .apply(div().id(id));
    let el = revealed(pressed(el, &stop_id, cx, pick), focused);
    controls::marked(
        el,
        controls::radio_mark(chosen, false),
        controls::underlined(&text, key),
        focused,
        false,
    )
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
        .items_center()
        .gap_x_3()
        .gap_y_0p5()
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

/// A labelled checkbox. `&` in `label` comes before its access key.
#[track_caller]
pub(super) fn checkbox(
    label: impl Into<SharedString>,
    checked: bool,
    cx: &mut Context<Workbook>,
    toggle: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    checkbox_of(
        controls::access_label(&label),
        Some(checked),
        cx,
        Rc::new(toggle),
    )
}

/// A [`checkbox`] that may be neither ticked nor clear (`None`): of what
/// it stands for the selection has some.
#[track_caller]
pub(super) fn tri_checkbox(
    label: impl Into<SharedString>,
    state: Option<bool>,
    cx: &mut Context<Workbook>,
    toggle: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    checkbox_of(controls::access_label(&label), state, cx, Rc::new(toggle))
}

/// A checkbox whose label is the document's own words, a column's
/// heading: an `&` in it is itself.
#[track_caller]
pub(super) fn plain_checkbox(
    label: impl Into<SharedString>,
    checked: bool,
    cx: &mut Context<Workbook>,
    toggle: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    checkbox_of(
        (label.to_string(), None),
        Some(checked),
        cx,
        Rc::new(toggle),
    )
}

#[track_caller]
fn checkbox_of(
    (text, key): (String, Option<usize>),
    state: Option<bool>,
    cx: &mut Context<Workbook>,
    toggle: Press,
) -> Stateful<Div> {
    let checked = state == Some(true);
    let access = controls::access_key(&text, key);
    let id = widget_id(std::panic::Location::caller(), text.clone());
    let extra = Extra {
        access,
        adjust: None,
    };
    let (focused, stop_id) = stop_with(&id, Kind::Check, false, toggle.clone(), extra);
    let mut says = Access::new(Role::CheckBox, text.clone())
        .toggled(checked)
        .shortcut(access_shortcut(access))
        .current(focused);
    if state.is_none() {
        says.toggled = Some(gpui::accesskit::Toggled::Mixed);
    }
    let el = says.apply(div().id(id));
    let el = revealed(pressed(el, &stop_id, cx, toggle), focused);
    controls::marked(
        el,
        controls::check_mark(checked, false).when(state.is_none(), |d| {
            d.child(div().size(px(6.)).bg(colors::fg2()))
        }),
        controls::underlined(&text, key),
        focused,
        false,
    )
}

/// A checkbox that cannot be ticked now: what Excel shows greyed. It is
/// no stop of the keyboard.
#[track_caller]
pub(super) fn disabled_checkbox(label: impl Into<SharedString>, checked: bool) -> Stateful<Div> {
    let label: SharedString = label.into();
    let (text, key) = controls::access_label(&label);
    drop_access();
    let id = widget_id(std::panic::Location::caller(), text.clone());
    let el = Access::new(Role::CheckBox, text.clone())
        .toggled(checked)
        .disabled(true)
        .apply(div().id(id));
    controls::marked(
        el,
        controls::check_mark(checked, true),
        controls::underlined(&text, key),
        false,
        true,
    )
}

/// Says what a dialog's text field `el` is: a text input named `label`
/// (a row's label, its colon dropped) with `text` as its value, or with
/// `secret` a password field whose length is told and not its text. The current field,
/// the one with the caret while the dialog has the keyboard, claims the
/// focus, so a screen reader follows Tab from field to field. `enter`
/// makes it the dialog's current field, as Tab does on reaching it. Alt
/// with the access key of the [`label`] before it goes to it.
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
    field_of(Kind::Field, el, label, text, secret, current, cx, enter)
}

/// [`field`] of a `kind` of text field: one line, or [`Kind::Lines`].
#[track_caller]
#[allow(clippy::too_many_arguments)]
pub(super) fn field_of(
    kind: Kind,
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
    let access = pending_access();
    let enter: Press = Rc::new(enter);
    let (focused, key) = stop(&id, kind, current, enter.clone());
    let access = if secret {
        Access::new(Role::PasswordInput, label).value("\u{2022}".repeat(text.chars().count()))
    } else {
        Access::new(Role::TextInput, label).value(text.to_owned())
    }
    .shortcut(access_shortcut(access));
    let el = access
        .editable()
        .current(current && !focus_on_control())
        .apply(el.id(id));
    revealed(typed_in(el, &key, cx, enter), focused)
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
        // The two choices, the box, the two limits and the two buttons:
        // what is shown disabled is no stop.
        assert_eq!(kinds.len(), 2 + 1 + 2 + 2);
        let round = [
            "Automatic",
            "Enable iterative calculation",
            "Maximum Iterations",
            "Maximum Change",
            "OK",
            "Cancel",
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
            wb.read_with(vcx, |wb, _| wb.calc_ui.dialog.as_ref().unwrap().settings)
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
        // The box ticked, the limits are fields: what is typed takes the
        // place of the number selected.
        assert_eq!(after(vcx, "tab"), "Maximum Iterations");
        vcx.simulate_input("10");
        // Enter in a field is the default button's: OK applies.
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
            seen::last_frame_but_previews()
                .into_iter()
                .filter(|a| a.role == Role::ListBoxOption)
                .position(|a| a.selected == Some(true))
        };
        // The first is selected as the dialog opens, and the keys start in
        // the list; Down and Up move the selection and stop at the ends.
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
        assert_eq!(after(vcx, "tab"), "Add Level");
        vcx.simulate_keystrokes("space");
        vcx.run_until_parked();
        let orders: Vec<ElementId> = wb.read_with(vcx, |wb, _| {
            wb.dialog_keys
                .dialogs
                .iter()
                .flatten()
                .filter(|s| matches!(&s.made, ElementId::NamedChild(_, label) if label == "Order"))
                .map(|s| s.id.clone())
                .collect()
        });
        assert_eq!(orders.len(), 2);
        // A reader's SetFocus on the second level's Order puts the focus
        // there, and Down steps it, not the first level's.
        wb.update_in(vcx, |wb, window, cx| {
            wb.focus_stop_by_id(&orders[1], window, cx)
        });
        vcx.run_until_parked();
        assert_eq!(focused(), ["Order"]);
        vcx.simulate_keystrokes("down");
        vcx.run_until_parked();
        let chosen: Vec<Option<SharedString>> = seen::last_frame()
            .into_iter()
            .filter(|a| a.role == Role::ComboBox && a.label.as_ref() == "Order")
            .map(|a| a.value)
            .collect();
        assert_eq!(chosen, [Some("A to Z".into()), Some("Z to A".into())]);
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
        assert_eq!(after(vcx, "tab"), "Scope");
        assert_eq!(after(vcx, "tab"), "Comment");
        assert_eq!(after(vcx, "tab"), "Refers to");
        vcx.simulate_input("=Sheet1!B2");
        assert_eq!(after(vcx, "shift-tab"), "Comment");
        assert_eq!(after(vcx, "shift-tab"), "Scope");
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
        assert_eq!(after(vcx, "tab"), "New\u{2026}");
        assert_eq!(after(vcx, "tab"), "Edit\u{2026}");
        assert_eq!(after(vcx, "tab"), "Delete");
        // While a name is left Delete stays. Without one Edit and Delete
        // go, and the focus goes on to Filter rather than to nothing.
        vcx.simulate_keystrokes("space");
        vcx.simulate_prompt_answer("OK");
        vcx.run_until_parked();
        assert_eq!(focused(), ["Delete"]);
        vcx.simulate_keystrokes("space");
        vcx.simulate_prompt_answer("OK");
        vcx.run_until_parked();
        let names = wb.read_with(vcx, |wb, _| wb.state.book.names().len());
        assert_eq!(names, 0);
        assert_eq!(focused(), ["Filter"]);
        assert!(wb.read_with(vcx, |wb, _| wb.dialog_keys.on_control()));
        // And the keys go on from there.
        assert_eq!(after(vcx, "tab"), "Close");
    }

    #[gpui::test]
    fn undo_typed_in_the_find_bar_leaves_the_sheet_as_it_is(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.simulate_input("5");
        vcx.simulate_keystrokes("enter");
        let a1 = "A1".parse().unwrap();
        let shown = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| wb.state.display(a1))
        };
        let undo = crate::workbook::primary("z");
        assert_eq!(shown(&wb, vcx).as_deref(), Some("5"));
        vcx.dispatch_action(crate::workbook::Find);
        vcx.run_until_parked();
        vcx.simulate_input("x");
        vcx.simulate_keystrokes(undo);
        vcx.run_until_parked();
        assert_eq!(
            shown(&wb, vcx).as_deref(),
            Some("5"),
            "Undo in the find bar undid the sheet"
        );
        vcx.simulate_keystrokes("escape");
        vcx.simulate_keystrokes(undo);
        vcx.run_until_parked();
        assert_ne!(shown(&wb, vcx).as_deref(), Some("5"));
    }

    #[gpui::test]
    fn a_screen_readers_press_reaches_nothing_behind_an_open_dialog(cx: &mut TestAppContext) {
        use std::cell::Cell;

        use crate::workbook::a11y_shell::{Press, guarded};
        let (wb, vcx) = open(cx);
        let ran = Rc::new(Cell::new(0));
        let counter = |ran: &Rc<Cell<i32>>| -> Press {
            let ran = ran.clone();
            Rc::new(move |_, _, _| ran.set(ran.get() + 1))
        };
        // A control of the title bar, the ribbon or the status bar.
        let behind = guarded(counter(&ran));
        let press = |vcx: &mut VisualTestContext, p: &Press| {
            let p = p.clone();
            vcx.update(|window, cx| wb.update(cx, |wb, cx| p(wb, window, cx)));
        };
        press(vcx, &behind);
        assert_eq!(ran.get(), 1);
        vcx.dispatch_action(RowHeightDialog);
        vcx.run_until_parked();
        press(vcx, &behind);
        assert_eq!(ran.get(), 1, "the press behind the dialog waits");
        let own = seen::presses().into_iter().find(|(l, _)| l == "Cancel");
        press(vcx, &own.unwrap().1);
        vcx.run_until_parked();
        let open = wb.read_with(vcx, |wb, _| !wb.dialog_stops().0.is_empty());
        assert!(!open, "the dialog's own control is pressed");
        press(vcx, &behind);
        assert_eq!(ran.get(), 2);
    }

    #[test]
    fn a_dialog_opens_and_is_dragged_below_the_title_bar_and_fits_a_low_window() {
        let still = Point::default();
        // Asked to open over the 49 px title bar, it opens below it, and
        // cannot be dragged up over it.
        let placed = place(1000., 700., 400., 46., still, 49.);
        assert_eq!((placed.x, placed.y), (300., 49.));
        assert_eq!(placed.room[1], 0.);
        let up = place(1000., 700., 400., 100., point(px(0.), px(-500.)), 49.);
        assert_eq!(up.y, 49.);
        // Dragged down it keeps its title row in the window.
        let down = place(1000., 700., 400., 100., point(px(0.), px(5000.)), 49.);
        assert_eq!(down.y, 700. - controls::TITLE_H);
        // In a window 171 high it is no higher than what is left below
        // the title bar, and scrolls to its buttons.
        let low = place(400., 171., 360., 62., still, 49.);
        assert_eq!((low.y, low.high), (62., 109.));
        // Where the system draws the title bar, the dialog may go to the
        // top.
        assert_eq!(
            place(1000., 700., 400., 100., point(px(0.), px(-500.)), 0.).y,
            0.
        );
    }

    #[gpui::test]
    fn a_dialog_has_a_title_row_with_a_close_button_and_is_dragged_inside_the_window(
        cx: &mut TestAppContext,
    ) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(RowHeightDialog);
        vcx.run_until_parked();
        let frame = seen::last_frame();
        assert!(
            frame
                .iter()
                .any(|a| a.role == Role::Dialog && a.label == "Row Height" && a.modal)
        );
        // The close button is a button by name, and no stop of Tab: the
        // round is the field and the two buttons, OK first.
        assert!(
            frame
                .iter()
                .any(|a| a.role == Role::Button && a.label == "Close")
        );
        assert_eq!(after(vcx, "tab"), "OK");
        assert_eq!(after(vcx, "tab"), "Cancel");
        assert_eq!(after(vcx, "tab"), "Row height");
        // Dragged by its title row it follows the pointer, and stops with
        // the row still in the window.
        assert_eq!(
            wb.read_with(vcx, |wb, _| wb.dialog_moved("Row Height")),
            None
        );
        let from = point(px(500.), px(100.));
        wb.update(vcx, |wb, cx| {
            wb.dialog_keys.drag = Some(Drag {
                name: "Row Height".into(),
                from,
                moved: Point::default(),
                room: [300., 80., 300., 400.],
            });
            wb.drag_dialog(point(px(540.), px(130.)), cx);
        });
        vcx.run_until_parked();
        let moved = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| wb.dialog_moved("Row Height"))
        };
        assert_eq!(moved(&wb, vcx), Some(point(px(40.), px(30.))));
        wb.update(vcx, |wb, cx| {
            wb.drag_dialog(point(px(-2000.), px(-2000.)), cx)
        });
        assert_eq!(moved(&wb, vcx), Some(point(px(-300.), px(-80.))));
        wb.update(vcx, |wb, cx| {
            wb.drag_dialog(point(px(9000.), px(9000.)), cx)
        });
        assert_eq!(moved(&wb, vcx), Some(point(px(300.), px(400.))));
        // A dialog that closes opens in its place the next time.
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert_eq!(moved(&wb, vcx), None);
        assert!(wb.read_with(vcx, |wb, _| wb.dialog_keys.drag.is_none()));
    }

    #[gpui::test]
    fn every_dialog_draws_one_default_button_and_enter_presses_it(cx: &mut TestAppContext) {
        walk_every_dialog(cx, false);
    }

    /// Prints every dialog's controls as a screen reader is given them
    /// (role, name, access key, whether disabled, value), in the order
    /// drawn, for reading beside Excel's dialogs as
    /// `tools/excel_dialogs/` writes them down:
    /// `cargo test -p zcel print_every_dialog -- --ignored --nocapture`.
    #[gpui::test]
    #[ignore = "a tool: prints zcel's dialogs for comparing with Excel's"]
    fn print_every_dialog(cx: &mut TestAppContext) {
        walk_every_dialog(cx, true);
    }

    /// The dialogs whose default button is disabled as they open here,
    /// so that none is drawn as the default: Show with no scenario, OK
    /// with no other workbook to merge from, OK with no address.
    const DEFAULT_DISABLED: [&str; 3] = ["Scenario Manager", "Merge Styles", "Insert Hyperlink"];

    /// What a PNG at one dot to the inch says after its header.
    const PER_INCH: &[u8] = b"\0\0\0\tpHYs\0\0\0'\0\0\0'\x01*\t\x91O";

    /// The text fields drawn before a dialog that are not its own: those
    /// of the PivotTable Fields pane, of Page Layout view and of the dialog
    /// it opens over.
    const BEHIND: [(&str, &str); 19] = [
        ("Value Field Settings", "Type field name to search for"),
        ("Number Format", "Type field name to search for"),
        ("Number Format", "Custom Name"),
        ("Field Settings", "Type field name to search for"),
        ("PivotTable Options", "Type field name to search for"),
        ("Insert Calculated Field", "Type field name to search for"),
        ("Insert Calculated Item", "Type field name to search for"),
        ("Grouping", "Type field name to search for"),
        ("Show Report Filter Pages", "Type field name to search for"),
        ("Format Picture", "Left header"),
        ("Format Picture", "Center header"),
        ("Format Picture", "Right header"),
        ("Format Picture", "Left footer"),
        ("Format Picture", "Center footer"),
        ("Format Picture", "Right footer"),
        ("Format Picture", "Left Margin"),
        ("Format Picture", "Right Margin"),
        ("Format Picture", "Top Margin"),
        ("Format Picture", "Bottom Margin"),
    ];

    /// Opens every dialog in turn and checks its default button; with
    /// `print`, writes its controls to the standard output too.
    fn walk_every_dialog(cx: &mut TestAppContext, print: bool) {
        use crate::workbook::{
            calc, charts, clipboard, conditional, custom_views, edit_ranges, format_cells,
            pivot_dialogs, pivots, print, protection, sizes, sparkline_dialog, sparkline_edit,
            tables, validation, zoom_dialog,
        };
        /// A step towards a dialog: an action, keys pressed in the
        /// dialog open (for a dialog of a dialog), a change to the grid,
        /// or a text file to import.
        enum Open {
            Act(Box<dyn gpui::Action>),
            Press(&'static str),
            Grid(fn(&mut crate::state::GridState)),
            TextFile,
        }
        use Open::{Act, Grid, Press, TextFile};
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (at, text) in [
            ("A1", "Item"),
            ("B1", "Size"),
            ("C1", "Cost"),
            ("A2", "x"),
            ("B2", "2"),
            ("C2", "3"),
            ("A3", "y"),
            ("B3", "4"),
            ("C3", "5"),
        ] {
            book.set_input(sheet, at.parse().unwrap(), text).unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        fn select(s: &mut crate::state::GridState, from: &str, to: &str) {
            s.select(from.parse().unwrap(), false);
            s.select(to.parse().unwrap(), true);
        }
        let dialogs: Vec<(&str, Vec<Open>)> = vec![
            (
                "Calculation Options",
                vec![Act(Box::new(calc::CalculationOptions))],
            ),
            (
                "Format Cells",
                vec![Act(Box::new(format_cells::FormatCells))],
            ),
            ("Name Manager", vec![Act(Box::new(NameManager))]),
            ("New Name", vec![Act(Box::new(NameManager)), Press("alt-n")]),
            ("Row Height", vec![Act(Box::new(RowHeightDialog))]),
            (
                "Workbook Statistics",
                vec![Act(Box::new(
                    crate::workbook::statistics::WorkbookStatistics,
                ))],
            ),
            (
                "Spelling: English (United States)",
                vec![
                    Grid(|s| {
                        s.type_text("helo");
                        assert!(s.commit());
                    }),
                    Act(Box::new(crate::workbook::spelling::CheckSpelling)),
                ],
            ),
            (
                "Document Inspector",
                vec![Act(Box::new(crate::workbook::inspect::InspectDocument))],
            ),
            (
                "Compatibility Checker",
                vec![Act(Box::new(
                    crate::workbook::compatibility::CheckCompatibility,
                ))],
            ),
            (
                "Column Width",
                vec![Act(Box::new(sizes::ColumnWidthDialog))],
            ),
            ("Sort", vec![Act(Box::new(SortDialog))]),
            (
                "Data Analysis",
                vec![Act(Box::new(crate::workbook::toolpak::DataAnalysis))],
            ),
            (
                "Anova: Single Factor",
                vec![
                    Act(Box::new(crate::workbook::toolpak::DataAnalysis)),
                    Press("enter"),
                ],
            ),
            ("Zoom", vec![Act(Box::new(zoom_dialog::OpenZoom))]),
            (
                "Custom Views",
                vec![Act(Box::new(custom_views::OpenCustomViews))],
            ),
            (
                "Add View",
                vec![Act(Box::new(custom_views::OpenCustomViews)), Press("alt-a")],
            ),
            (
                "Sort Options",
                vec![Act(Box::new(SortDialog)), Press("alt-o")],
            ),
            (
                "Paste Special",
                vec![Act(Box::new(clipboard::PasteSpecialDialog))],
            ),
            (
                "Copy Picture",
                vec![Act(Box::new(crate::workbook::copy_picture::CopyAsPicture))],
            ),
            (
                "Format Picture",
                vec![
                    Grid(|s| {
                        s.set_view_mode(zcel_core::SheetViewMode::PageLayout);
                        let sheet = s.sheet();
                        let mut setup = s.book.page_setup(sheet).clone();
                        let bytes = include_bytes!("../../../zcel_io/examples/data/dot.png");
                        let dot = zcel_core::Picture::from_bytes(
                            // At one dot to the inch it has room for crops.
                            [&bytes[..33], PER_INCH, &bytes[33..]].concat(),
                            Some("png"),
                        );
                        let slot = zcel_core::print::HeaderSlot {
                            section: 1,
                            ..Default::default()
                        };
                        let picture = zcel_core::print::HeaderPicture::new(
                            std::sync::Arc::new(dot.unwrap()),
                            "dot".into(),
                        );
                        setup.header_footer.odd_header = "&C&G".into();
                        setup.header_footer.pictures.insert(slot, picture);
                        s.book.set_page_setup(sheet, setup);
                    }),
                    Act(Box::new(crate::workbook::page_layout::InsertHeaderFooter)),
                    Act(Box::new(
                        crate::workbook::header_picture::FormatHeaderPicture,
                    )),
                ],
            ),
            (
                "Page Setup",
                vec![
                    Grid(|s| s.set_view_mode(zcel_core::SheetViewMode::Normal)),
                    Act(Box::new(print::OpenPageSetup)),
                ],
            ),
            (
                "Header",
                vec![
                    Act(Box::new(print::PageSetupOn {
                        page: print::Tab::HeaderFooter,
                    })),
                    Press("alt-c"),
                ],
            ),
            (
                "Protect Sheet",
                vec![Act(Box::new(protection::ProtectSheet))],
            ),
            (
                "Protect Workbook",
                vec![Act(Box::new(protection::ProtectWorkbook))],
            ),
            (
                "Allow Edit Ranges",
                vec![Act(Box::new(edit_ranges::AllowEditRanges))],
            ),
            (
                "Data Validation",
                vec![Act(Box::new(validation::ValidateData))],
            ),
            (
                "Rules Manager",
                vec![Act(Box::new(conditional::ManageRules))],
            ),
            (
                "Advanced Filter",
                vec![
                    Grid(|s| select(s, "A1", "C3")),
                    Act(Box::new(
                        crate::workbook::advanced_filter::AdvancedFilterDialog,
                    )),
                ],
            ),
            (
                "Remove Duplicates",
                vec![Act(Box::new(
                    crate::workbook::duplicates::RemoveDuplicatesDialog,
                ))],
            ),
            (
                "Text to Columns",
                vec![
                    Grid(|s| select(s, "A1", "A3")),
                    Act(Box::new(
                        crate::workbook::text_to_columns::TextToColumnsWizard,
                    )),
                ],
            ),
            (
                "Consolidate",
                vec![Act(Box::new(
                    crate::workbook::consolidate::ConsolidateDialog,
                ))],
            ),
            (
                "Subtotal",
                vec![
                    Grid(|s| select(s, "A1", "A1")),
                    Act(Box::new(crate::workbook::subtotal::SubtotalDialog)),
                ],
            ),
            (
                "Group",
                vec![
                    Grid(|s| select(s, "B2", "B2")),
                    Act(Box::new(crate::workbook::outline::GroupLines)),
                ],
            ),
            (
                "Settings",
                vec![Act(Box::new(crate::workbook::outline::OutlineSettings))],
            ),
            (
                "Goal Seek",
                vec![Act(Box::new(crate::workbook::what_if::GoalSeek))],
            ),
            (
                "Data Table",
                vec![Act(Box::new(crate::workbook::what_if::DataTable))],
            ),
            (
                "Scenario Manager",
                vec![Act(Box::new(crate::workbook::scenarios::ScenarioManager))],
            ),
            (
                "Solver Parameters",
                vec![Act(Box::new(crate::workbook::solver::OpenSolver))],
            ),
            (
                "Series",
                vec![Act(Box::new(crate::workbook::series_dialog::FillSeries))],
            ),
            (
                "Go To Special",
                vec![Act(Box::new(crate::workbook::special_dialog::GoToSpecial))],
            ),
            ("Go To", vec![Act(Box::new(crate::workbook::GoTo))]),
            (
                "Arrange Windows",
                vec![Act(Box::new(crate::workbook::arrange::ArrangeAll))],
            ),
            (
                "Move or Copy",
                vec![Act(Box::new(crate::workbook::commands::MoveOrCopySheet))],
            ),
            (
                "Create Names from Selection",
                vec![
                    Grid(|s| select(s, "A1", "C3")),
                    Act(Box::new(crate::workbook::create_names::CreateFromSelection)),
                ],
            ),
            (
                "Apply Names",
                vec![
                    Grid(|s| s.define_name("Rate", None, "0.5").unwrap()),
                    Act(Box::new(crate::workbook::apply_names::ApplyNames)),
                ],
            ),
            (
                "Custom Lists",
                vec![Act(Box::new(
                    crate::workbook::custom_lists::EditCustomLists,
                ))],
            ),
            (
                "Choose a SmartArt Graphic",
                vec![Act(Box::new(crate::workbook::diagrams::InsertSmartArt))],
            ),
            (
                "SmartArt Text",
                vec![
                    Grid(|s| {
                        let layout = zcel_io::diagrams::OwnLayout::Steps;
                        s.insert_diagram(layout, "One\nTwo").unwrap();
                    }),
                    Act(Box::new(crate::workbook::diagrams::EditSmartArt)),
                ],
            ),
            (
                "Insert Function",
                vec![
                    Grid(|s| select(s, "E5", "E5")),
                    Act(Box::new(crate::workbook::function_dialogs::InsertFunction)),
                ],
            ),
            (
                "Style",
                vec![Act(Box::new(crate::workbook::cell_styles::NewCellStyle))],
            ),
            (
                "Merge Styles",
                vec![Act(Box::new(crate::workbook::cell_styles::MergeCellStyles))],
            ),
            (
                "Create New Theme Colors",
                vec![Act(Box::new(
                    crate::workbook::book_themes::CustomizeThemeColors,
                ))],
            ),
            (
                "Create New Theme Fonts",
                vec![Act(Box::new(
                    crate::workbook::book_themes::CustomizeThemeFonts,
                ))],
            ),
            (
                "Symbol",
                vec![Act(Box::new(crate::workbook::symbol::InsertSymbol))],
            ),
            (
                "New Formatting Rule",
                vec![Act(Box::new(conditional::NewRule))],
            ),
            (
                "New Table Style",
                vec![Act(Box::new(crate::workbook::table_styles::NewTableStyle))],
            ),
            (
                "Insert Chart",
                vec![
                    Grid(|s| select(s, "A1", "B3")),
                    Act(Box::new(crate::workbook::insert_chart::InsertChartDialog)),
                ],
            ),
            (
                "Insert Hyperlink",
                vec![
                    Grid(|s| select(s, "E5", "E5")),
                    Act(Box::new(crate::workbook::links::InsertHyperlink)),
                ],
            ),
            (
                "Options",
                vec![Act(Box::new(crate::workbook::options::OpenOptions))],
            ),
            (
                "Sparkline Options",
                vec![
                    Grid(|s| {
                        select(s, "B2", "C3");
                        s.insert_sparklines(zcel_core::SparklineKind::Line).unwrap();
                        s.select("D2".parse().unwrap(), false);
                    }),
                    Act(Box::new(sparkline_dialog::SparklineOptions)),
                ],
            ),
            (
                "Edit Sparklines",
                vec![Act(Box::new(sparkline_edit::EditSparklineData))],
            ),
            (
                "Edit Chart",
                vec![
                    Grid(|s| {
                        select(s, "A1", "B3");
                        s.insert_chart(zcel_core::chart::ChartType::Column).unwrap();
                    }),
                    Act(Box::new(charts::EditChart)),
                ],
            ),
            ("Text Import", vec![TextFile]),
            (
                "Create Table",
                vec![
                    Grid(|s| select(s, "A1", "C3")),
                    Act(Box::new(tables::InsertTable)),
                ],
            ),
            (
                "Rename Table",
                vec![
                    Act(Box::new(tables::InsertTable)),
                    Press("enter"),
                    Act(Box::new(tables::RenameTable)),
                ],
            ),
            ("Resize Table", vec![Act(Box::new(tables::ResizeTable))]),
            (
                "PivotTable from table or range",
                vec![Act(Box::new(pivots::InsertPivotTable))],
            ),
            // Last: they are on a table on a sheet of its own.
            (
                "Value Field Settings",
                vec![
                    Act(Box::new(pivots::InsertPivotTable)),
                    Press("enter"),
                    Grid(|s| {
                        let index = s.active_pivot().unwrap();
                        s.arrange_pivot(index, |p| {
                            p.rows = vec![0, 1];
                            p.data = vec![zcel_core::DataField {
                                field: 2,
                                name: "Sum of Cost".to_owned(),
                                ..Default::default()
                            }];
                        })
                        .unwrap();
                    }),
                    Act(Box::new(pivot_dialogs::PivotValueSettings)),
                ],
            ),
            (
                "Number Format",
                vec![
                    Act(Box::new(pivot_dialogs::PivotValueSettings)),
                    Press("alt-n"),
                ],
            ),
            (
                "Field Settings",
                vec![Act(Box::new(pivots::PivotFieldSettings))],
            ),
            (
                "PivotTable Options",
                vec![Act(Box::new(pivots::PivotOptions))],
            ),
            (
                "Insert Calculated Field",
                vec![Act(Box::new(pivot_dialogs::PivotCalculatedField))],
            ),
            (
                "Insert Calculated Item",
                vec![
                    Grid(|s| s.select("A4".parse().unwrap(), false)),
                    Act(Box::new(pivot_dialogs::PivotCalculatedItem)),
                ],
            ),
            ("Grouping", vec![Act(Box::new(pivot_dialogs::PivotGroup))]),
            (
                "Show Report Filter Pages",
                vec![
                    Grid(|s| {
                        let index = s.active_pivot().unwrap();
                        s.arrange_pivot(index, |p| {
                            p.rows = vec![1];
                            p.filters = vec![(0, None)];
                        })
                        .unwrap();
                    }),
                    Act(Box::new(
                        crate::workbook::pivot_pages::ShowReportFilterPages,
                    )),
                ],
            ),
        ];
        let count = dialogs.len();
        let mut opened = Vec::new();
        let mut faults = Vec::new();
        let mut fields_set = 0;
        for (name, steps) in dialogs {
            vcx.update(|window, cx| {
                let focus = wb.read(cx).focus.clone();
                window.focus(&focus, cx);
            });
            wb.update(vcx, |wb, _| wb.dialog_keys = Keys::default());
            for step in steps {
                match step {
                    Act(action) => vcx.update(|window, cx| window.dispatch_action(action, cx)),
                    Press(keys) => vcx.simulate_keystrokes(keys),
                    Grid(change) => wb.update(vcx, |wb, cx| wb.update(cx, change)),
                    TextFile => wb.update_in(vcx, |wb, window, cx| {
                        let bytes = b"a,b\n1,2\n".to_vec();
                        wb.ask_text_import("data.csv".into(), bytes, window, cx)
                    }),
                }
                vcx.run_until_parked();
            }
            let (kinds, current) = wb.read_with(vcx, |wb, _| wb.dialog_stops());
            if kinds.is_empty() {
                continue;
            }
            opened.push(name);
            if print {
                // A dialog's controls are made before its panel, and the
                // rest of the window after it.
                let frame = seen::last_frame();
                let end = frame
                    .iter()
                    .position(|a| a.role == Role::Pane && a.label == "Ribbon")
                    .unwrap_or(frame.len());
                println!("dialog\t{name}");
                for a in &frame[..end] {
                    println!(
                        "  {:?}\t{}\t{}\t{}\t{}",
                        a.role,
                        a.label,
                        a.shortcut.as_deref().unwrap_or(""),
                        if a.disabled { "disabled" } else { "" },
                        a.value.as_deref().unwrap_or(""),
                    );
                }
                let stops: Vec<String> = wb.read_with(vcx, |wb, _| {
                    let dialogs = &wb.dialog_keys.dialogs;
                    let top = dialogs.iter().rposition(|stops| !stops.is_empty());
                    top.map_or(Vec::new(), |d| {
                        dialogs[d]
                            .iter()
                            .map(|s| match s.access {
                                Some(c) => format!("{:?} {c}", s.kind),
                                None => format!("{:?}", s.kind),
                            })
                            .collect()
                    })
                });
                println!("  stops\t{}", stops.join(", "));
            }
            // The one button drawn as the default is the one Enter
            // presses, from wherever the dialog starts and from every
            // control but another button.
            let defaults: Vec<usize> = (0..kinds.len())
                .filter(|i| kinds[*i] == Kind::Default)
                .collect();
            if defaults.len() == 1 {
                let default = defaults[0];
                // Custom Lists' "List entries" has several lines, and Enter
                // there starts the next entry, as Excel's dialog says. So
                // do the lines of SmartArt, where its dialogs start.
                let own_enter = |at: usize| match name {
                    "Custom Lists" => at == 5,
                    "Choose a SmartArt Graphic" => at == 5,
                    "SmartArt Text" => at == 0,
                    _ => false,
                };
                let starts = name.contains("SmartArt");
                if !starts
                    && dialog_keys::press(&kinds, current, Key::Enter) != Outcome::Press(default)
                {
                    faults.push(format!("{name}: Enter does not press its default button"));
                }
                // A button, or one with a menu, has its own.
                let pressed = [Kind::Button, Kind::Menu];
                for at in (0..kinds.len()).filter(|i| !pressed.contains(&kinds[*i])) {
                    if own_enter(at) {
                        continue;
                    }
                    if dialog_keys::press(&kinds, Some(at), Key::Enter) != Outcome::Press(default) {
                        faults.push(format!("{name}: Enter on control {at} does not press it"));
                    }
                }
            } else if !(defaults.is_empty() && DEFAULT_DISABLED.contains(&name)) {
                faults.push(format!("{name} has {} default buttons", defaults.len()));
            }
            // And it is drawn in the brand colour: the frame lists a
            // default only for a button made by `default_button`.
            //
            // The menus wait while it is open: Alt and a letter of no
            // control of the dialog opens no menu behind it.
            if !wb.read_with(vcx, |wb, _| wb.is_modal()) {
                faults.push(format!("{name} is not modal"));
            }
            // A click outside the dialog, on the grid or the title bar,
            // leaves it open, as Excel's dialogs are modal.
            vcx.simulate_click(gpui::point(px(20.), px(500.)), gpui::Modifiers::none());
            vcx.simulate_click(gpui::point(px(300.), px(20.)), gpui::Modifiers::none());
            vcx.run_until_parked();
            // A label's key reaches the list it names, not what follows.
            let list_key = match name {
                // After the list of workbooks.
                "Move or Copy" => Some((1, 'b')),
                "New Formatting Rule" => Some((0, 's')),
                _ => None,
            };
            if let Some((place, key)) = list_key {
                let has = wb.read_with(vcx, |wb, _| {
                    let dialogs = &wb.dialog_keys.dialogs;
                    let top = dialogs.iter().rev().find(|stops| !stops.is_empty());
                    top.and_then(|stops| stops[place].access)
                });
                if has != Some(key) {
                    faults.push(format!("{name}: its list has the key {has:?}, not {key}"));
                }
            }
            // Insert Chart still closes on such a click (the charts' own
            // work is open elsewhere; ROADMAP, "Dialogs").
            let stays = name == "Insert Chart"
                || !wb.read_with(vcx, |wb, _| wb.dialog_stops().0.is_empty());
            if !stays {
                faults.push(format!("{name} closes on a click outside it"));
            }
            // Every text field of the dialog takes a text set in it
            // through UI Automation; the fields behind it do not.
            let open = !wb.read_with(vcx, |wb, _| wb.dialog_stops().0.is_empty());
            let bars = |frame: Vec<Access>| {
                let ribbon = |a: &Access| a.role == Role::Pane && a.label == "Ribbon";
                frame.iter().position(ribbon).unwrap_or(frame.len())
            };
            let end = bars(seen::last_frame());
            let fields = if open { seen::sets().len() } else { 0 };
            for i in 0..fields {
                let Some((at, field, set)) = seen::sets().into_iter().nth(i) else {
                    break;
                };
                let own = at < end && !BEHIND.contains(&(name, field.label.as_ref()));
                wb.update_in(vcx, |wb, window, cx| set(wb, "7", window, cx));
                vcx.run_until_parked();
                let now = seen::sets().get(i).map(|(_, f, _)| f.clone());
                let is = now.filter(|f| f.label == field.label).and_then(|f| f.value);
                let want = match (own, field.role) {
                    (false, _) => field.value.as_deref(),
                    (true, Role::PasswordInput) => Some("\u{2022}"),
                    (true, _) => Some("7"),
                };
                if is.as_deref() != want {
                    faults.push(format!("{name}: {} set to 7 is {is:?}", field.label));
                }
                fields_set += usize::from(own);
            }
            vcx.simulate_keystrokes("escape");
            vcx.run_until_parked();
            for _ in 0..3 {
                if !wb.read_with(vcx, |wb, _| wb.dialog_stops().0.is_empty()) {
                    vcx.simulate_keystrokes("escape");
                    vcx.run_until_parked();
                }
            }
        }
        assert!(faults.is_empty(), "{}", faults.join("\n"));
        assert_eq!(opened.len(), count, "dialogs walked: {opened:?}");
        assert!(fields_set > 50, "only {fields_set} fields were set");
    }

    #[test]
    fn the_keys_move_down_a_combo_boxes_list_and_over_a_palettes_rows() {
        let plain = ComboList {
            count: 5,
            skip: Rc::from([1usize, 4]),
            stride: 0,
            more: false,
        };
        // Items that cannot be chosen are passed over; the ends stop.
        assert_eq!(plain.step(0, Key::Down), 2);
        assert_eq!(plain.step(2, Key::Right), 3);
        assert_eq!(plain.step(3, Key::Down), 3);
        assert_eq!(plain.step(2, Key::Up), 0);
        assert_eq!(plain.step(0, Key::Left), 0);
        // "Automatic", then two rows of three.
        let palette = ComboList {
            count: 7,
            skip: Rc::from([]),
            stride: 3,
            more: false,
        };
        assert_eq!(palette.step(0, Key::Down), 1);
        assert_eq!(palette.step(1, Key::Down), 4);
        assert_eq!(palette.step(2, Key::Right), 3);
        assert_eq!(palette.step(5, Key::Up), 2);
        assert_eq!(palette.step(3, Key::Up), 0);
        assert_eq!(palette.step(6, Key::Down), 6);
        assert_eq!(palette.step(4, Key::Tab), 4);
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
