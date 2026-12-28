//! Roles, names and states for the window around the grid (0.2-E): the
//! formula bar and name box, the menu bar and menus, the dialogs and the
//! widgets they are built from and the sheet tabs. (The ribbon's are in
//! `ribbon_view.rs`.)
//!
//! The widgets are divs drawn with plain text, which GPUI leaves out of
//! the accessibility tree, so each says what it is with an [`Access`]:
//! its role, its name, and the states a screen reader announces. GPUI's
//! element setters cover most of them but not every one (there is no
//! `disabled`, `modal` or `has_popup`), so an [`Access`] writes them all
//! onto the element's node itself, after GPUI has made it.
//!
//! The focus: the element that has the keyboard is the focused node when
//! it has an id and a role, so a dialog's panel, the name box and a tab
//! being renamed are focused as they take the keyboard. Where a container
//! keeps the keyboard while one of its parts is current (a dialog and its
//! current field, the workbook and the entry, the menu bar and its
//! highlighted title, a menu and its highlighted item), the part claims
//! the focus as the active descendant.

use std::rc::Rc;

use gpui::accesskit::{Action as A11yAction, ActionData, HasPopup, Node, Role, Toggled};
use gpui::{App, Context, ElementId, SharedString, Window, prelude::*};

use super::Workbook;
use super::dialog;
use super::keyboard::{self, Part};
use super::text_input::TextTarget;

/// What a widget tells a screen reader about itself.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Access {
    pub role: Role,
    pub label: SharedString,
    pub value: Option<SharedString>,
    pub description: Option<SharedString>,
    /// What it is in words, where its role does not say it: "grouped
    /// object" (UI Automation's LocalizedControlType).
    pub kind: Option<SharedString>,
    /// The number it holds, with the ends it keeps to and how far one step
    /// and one page take it.
    pub range: Option<NumberRange>,
    /// Whether several of its options can be selected at once.
    pub takes_several: bool,
    pub toggled: Option<Toggled>,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    pub disabled: bool,
    pub modal: bool,
    pub popup: Option<HasPopup>,
    pub shortcut: Option<SharedString>,
    /// The keys that reach it from anywhere, as Excel words a KeyTip:
    /// "Alt, H, 1".
    pub access_key: Option<SharedString>,
    /// Its place among its siblings and how many there are, from 1.
    pub place: Option<(usize, usize)>,
    /// How deep in a tree it is, from 1.
    pub level: Option<usize>,
    /// Whether its value can be set (see [`on_set_text`]). A field that
    /// is not says it is read-only.
    pub editable: bool,
    /// Whether it is the current part of the container that has the
    /// keyboard, so a screen reader is told it has the focus.
    pub current: bool,
}

/// The number a spin button or a scroll bar holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct NumberRange {
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub page: f64,
}

impl Access {
    pub fn new(role: Role, label: impl Into<SharedString>) -> Self {
        Self {
            role,
            label: label.into(),
            value: None,
            description: None,
            kind: None,
            range: None,
            takes_several: false,
            toggled: None,
            selected: None,
            expanded: None,
            disabled: false,
            modal: false,
            popup: None,
            shortcut: None,
            access_key: None,
            place: None,
            level: None,
            editable: false,
            current: false,
        }
    }

    pub fn value(mut self, value: impl Into<SharedString>) -> Self {
        self.value = Some(value.into());
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn kind(mut self, kind: impl Into<SharedString>) -> Self {
        self.kind = Some(kind.into());
        self
    }

    /// It holds a number: pair it with [`on_steps`].
    pub fn range(mut self, range: NumberRange) -> Self {
        self.range = Some(range);
        self
    }

    pub fn takes_several(mut self, several: bool) -> Self {
        self.takes_several = several;
        self
    }

    pub fn toggled(mut self, on: bool) -> Self {
        self.toggled = Some(if on { Toggled::True } else { Toggled::False });
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn modal(mut self) -> Self {
        self.modal = true;
        self
    }

    pub fn popup(mut self, popup: HasPopup) -> Self {
        self.popup = Some(popup);
        self
    }

    pub fn shortcut(mut self, shortcut: Option<impl Into<SharedString>>) -> Self {
        self.shortcut = shortcut.map(Into::into);
        self
    }

    pub fn access_key(mut self, keys: Option<impl Into<SharedString>>) -> Self {
        self.access_key = keys.map(Into::into);
        self
    }

    pub fn place(mut self, index: usize, count: usize) -> Self {
        self.place = Some((index + 1, count));
        self
    }

    pub fn level(mut self, level: usize) -> Self {
        self.level = Some(level);
        self
    }

    /// Its value can be set: pair it with [`on_set_text`].
    pub fn editable(mut self) -> Self {
        self.editable = true;
        self
    }

    pub fn current(mut self, current: bool) -> Self {
        self.current = current;
        self
    }

    /// Writes this onto `node`, the element's node GPUI has made.
    pub fn write(&self, node: &mut Node) {
        node.set_role(self.role);
        if !self.label.is_empty() {
            node.set_label(self.label.to_string());
        }
        if let Some(value) = &self.value {
            node.set_value(value.to_string());
        }
        if let Some(description) = &self.description {
            node.set_description(description.to_string());
        }
        if let Some(kind) = &self.kind {
            node.set_role_description(kind.to_string());
        }
        if let Some(range) = self.range {
            node.set_numeric_value(range.value);
            node.set_min_numeric_value(range.min);
            node.set_max_numeric_value(range.max);
            node.set_numeric_value_step(range.step);
            node.set_numeric_value_jump(range.page);
        }
        if self.takes_several {
            node.set_multiselectable();
        }
        if let Some(toggled) = self.toggled {
            node.set_toggled(toggled);
        }
        if let Some(selected) = self.selected {
            node.set_selected(selected);
        }
        if let Some(expanded) = self.expanded {
            node.set_expanded(expanded);
        }
        if self.disabled {
            node.set_disabled();
        }
        if self.modal {
            node.set_modal();
        }
        if let Some(popup) = self.popup {
            node.set_has_popup(popup);
        }
        if let Some(shortcut) = &self.shortcut {
            node.set_keyboard_shortcut(shortcut.to_string());
        }
        if let Some(keys) = &self.access_key {
            node.set_access_key(keys.to_string());
        }
        if let Some((index, count)) = self.place {
            node.set_position_in_set(index);
            node.set_size_of_set(count);
        }
        if let Some(level) = self.level {
            node.set_level(level);
        }
        if self.is_read_only() {
            node.set_read_only();
        }
    }

    /// Whether this is of a role that is taken to be typed in, or set,
    /// and cannot be: a field that only shows something or is greyed, a
    /// list that is chosen from, a slider.
    pub fn is_read_only(&self) -> bool {
        let set = matches!(
            self.role,
            Role::TextInput
                | Role::MultilineTextInput
                | Role::SearchInput
                | Role::PasswordInput
                | Role::ComboBox
                | Role::EditableComboBox
                | Role::SpinButton
                | Role::Slider
        );
        set && (self.disabled || !self.editable)
    }

    /// The node this makes, as a screen reader is given it.
    #[cfg(test)]
    pub fn node(&self) -> Node {
        let mut node = Node::new(self.role);
        self.write(&mut node);
        node
    }

    /// Puts this on `el`, which must have an id to be in the tree. Being
    /// current is asked of the part that holds the keyboard
    /// (`keyboard.rs`), which grants it to one control a frame.
    pub fn apply<E: StatefulInteractiveElement>(mut self, el: E) -> E {
        self.current = self.current && keyboard::claim();
        #[cfg(test)]
        seen::record(&self);
        let el = el.role(self.role);
        let el = if self.current {
            el.aria_active_descendant()
        } else {
            el
        };
        el.a11y_synthetic_children(move |builder| self.write(builder.parent_node()))
    }
}

/// Which part of the window a screen reader is told has the focus while
/// the workbook itself has the keyboard: one claims it at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RootFocus {
    /// The active cell, through the grid.
    Grid,
    /// The formula bar, while an entry is typed.
    Entry,
    /// The highlighted title of the menu bar, after Alt or F10.
    MenuBar,
    /// The part of the ribbon the keyboard is on, after F6, F10 or Alt.
    Ribbon,
    /// A control of the title bar or of the status bar, after F6 (see
    /// `shell_keys.rs`).
    Shell,
}

impl Workbook {
    pub(super) fn root_focus(&self) -> RootFocus {
        if self.menu_bar_has_keyboard() {
            RootFocus::MenuBar
        } else if self.ribbon_has_keyboard() {
            RootFocus::Ribbon
        } else if self.shell_has_keyboard() {
            RootFocus::Shell
        } else if self.state.editor().is_some() {
            RootFocus::Entry
        } else {
            RootFocus::Grid
        }
    }
}

/// An id for a widget made at `at` and showing `label`: two widgets
/// under the same parent differ in one or the other, so their nodes do
/// too.
pub(super) fn widget_id(
    at: &'static std::panic::Location<'static>,
    label: impl Into<SharedString>,
) -> ElementId {
    ElementId::NamedChild(
        std::sync::Arc::new(ElementId::CodeLocation(*at)),
        label.into(),
    )
}

/// What a press runs, shared by the mouse and a screen reader's Click.
pub(super) type Press = Rc<dyn Fn(&mut Workbook, &mut Window, &mut Context<Workbook>)>;

/// Lets a screen reader press `el` (UI Automation's Invoke and Toggle,
/// VoiceOver's press) as a click does, running `press`. While a dialog
/// is open, only its own controls take a press, as only they take a
/// click, and of two dialogs only the one on top; while the question box
/// is open, none of these do (see [`Workbook::is_out_of_reach`]).
pub(super) fn on_press<E: StatefulInteractiveElement>(
    el: E,
    cx: &mut Context<Workbook>,
    press: Press,
) -> E {
    let press = guarded(press);
    #[cfg(test)]
    seen::record_press(&press);
    let listener = cx.listener(move |this, _: &(), window, cx| press(this, window, cx));
    el.on_a11y_action(A11yAction::Click, move |_, window, cx: &mut App| {
        listener(&(), window, cx)
    })
}

/// Lets a screen reader open or close what `el` pops up as a click does,
/// running `toggle`: a widget with a popup is expanded and collapsed
/// (UI Automation's ExpandCollapse) rather than invoked. `expanded` is
/// whether its popup is open now.
pub(super) fn on_expand<E: StatefulInteractiveElement>(
    el: E,
    expanded: bool,
    cx: &mut Context<Workbook>,
    toggle: Press,
) -> E {
    let el = on_press(el, cx, toggle.clone());
    #[cfg(test)]
    seen::record_expand();
    let toggle = guarded(toggle);
    let listener = cx.listener(move |this, _: &(), window, cx| toggle(this, window, cx));
    let listener = Rc::new(listener);
    let (open, close) = (listener.clone(), listener);
    el.on_a11y_action(A11yAction::Expand, move |_, window, cx: &mut App| {
        if !expanded {
            open(&(), window, cx)
        }
    })
    .on_a11y_action(A11yAction::Collapse, move |_, window, cx: &mut App| {
        if expanded {
            close(&(), window, cx)
        }
    })
}

/// Lets a screen reader make the number `el` holds less or more, as one
/// press of its arrows does.
pub(super) fn on_steps<E: StatefulInteractiveElement>(
    el: E,
    cx: &mut Context<Workbook>,
    less: Press,
    more: Press,
) -> E {
    let (less, more) = (guarded(less), guarded(more));
    #[cfg(test)]
    seen::record_steps(&less, &more);
    let less = cx.listener(move |this, _: &(), window, cx| less(this, window, cx));
    let more = cx.listener(move |this, _: &(), window, cx| more(this, window, cx));
    el.on_a11y_action(A11yAction::Decrement, move |_, window, cx: &mut App| {
        less(&(), window, cx)
    })
    .on_a11y_action(A11yAction::Increment, move |_, window, cx: &mut App| {
        more(&(), window, cx)
    })
}

/// What sets a field's text for a screen reader or another program.
pub(super) type SetText = Rc<dyn Fn(&mut Workbook, &str, &mut Window, &mut Context<Workbook>)>;

/// Lets a screen reader, dictation or another program set the text of
/// the field `el` (UI Automation's ValuePattern), as selecting what it
/// holds and typing over it does: `enter` puts the keyboard in the field,
/// and what the field does with what it holds (Enter, OK) stays to be
/// done. It waits as a press does. The field's [`Access`] says it is
/// [`Access::editable`].
pub(super) fn on_set_text<E: StatefulInteractiveElement>(
    el: E,
    cx: &mut Context<Workbook>,
    enter: Press,
) -> E {
    on_set(
        el,
        cx,
        Rc::new(move |this, text, window, cx| {
            enter(this, window, cx);
            this.set_focused_text(text, window, cx);
        }),
    )
}

/// [`on_set_text`] of a field that takes its text with `set`.
pub(super) fn on_set<E: StatefulInteractiveElement>(
    el: E,
    cx: &mut Context<Workbook>,
    set: SetText,
) -> E {
    let made = Made::now();
    let set: SetText = Rc::new(move |this, text, window, cx| {
        if !this.is_out_of_reach(made, window) {
            set(this, text, window, cx);
        }
    });
    #[cfg(test)]
    seen::record_set(&set);
    let listener = cx.listener(move |this, text: &String, window, cx| set(this, text, window, cx));
    el.on_a11y_action(A11yAction::SetValue, move |data, window, cx: &mut App| {
        let text = match data {
            Some(ActionData::Value(text)) => text.to_string(),
            Some(ActionData::NumericValue(n)) => n.to_string(),
            _ => return,
        };
        listener(&text, window, cx)
    })
}

/// Where in the window a control is made: its part, and its dialog.
#[derive(Debug, Clone, Copy)]
pub(super) struct Made {
    part: Option<Part>,
    dialog: Option<usize>,
}

impl Made {
    /// Where the control being drawn is.
    pub(super) fn now() -> Self {
        Self {
            part: keyboard::part_drawn(),
            dialog: dialog::drawn_now(),
        }
    }
}

/// `press`, which waits while a part of the window above the one it is
/// made in is open (`keyboard.rs`), another dialog over its own, or the
/// question box: a screen
/// reader's press reaches no control that a click cannot reach.
pub(super) fn guarded(press: Press) -> Press {
    let made = Made::now();
    Rc::new(move |this, window, cx| {
        if !this.is_out_of_reach(made, window) {
            press(this, window, cx);
        }
    })
}

impl Workbook {
    /// Whether a press of a control made in `part` waits: while a part
    /// above it is open (a dialog over the backstage view or a pane, any
    /// of them over the bars and the grid), while a file is read (which
    /// holds the bars and the grid) or a calculation is under way (which
    /// holds the panes too), and any while the question box asks or another
    /// window of the workbook has a dialog open.
    pub(super) fn press_waits(&self, part: Option<Part>, window: &Window) -> bool {
        let calculates = self.calculation_holds().then_some(Part::Backstage);
        keyboard::press_waits(part, calculates) || self.press_waits_for_part(part, window)
    }

    /// [`Self::press_waits`] for what a calculation holds nobody from.
    pub(super) fn press_waits_for_part(&self, part: Option<Part>, window: &Window) -> bool {
        if self.waits_for_sibling() && !window.has_active_prompt() {
            return true;
        }
        let reading = self.loading.is_some().then_some(Part::TaskPane);
        keyboard::press_waits(part, self.modal_part(window).or(reading))
    }

    /// Whether a screen reader reaches a control made at `made` no more
    /// than the mouse does: a part above its own is open, or a dialog
    /// over its own.
    pub(super) fn is_out_of_reach(&self, made: Made, window: &Window) -> bool {
        self.press_waits(made.part, window) || self.is_covered(made.dialog)
    }

    /// Puts `text` in the field that has the keyboard, in place of what
    /// it holds. The grid is no field: a field that did not take the
    /// keyboard leaves the cell as it is.
    pub(super) fn set_focused_text(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = self.focused_text(window);
        if let Some(target) = target.filter(|t| *t != TextTarget::Cell) {
            self.replace_text(target, text, window, cx);
            cx.notify();
        }
    }
}

/// In tests, every [`Access`] put on an element as the window is drawn,
/// so a test can read the tree a frame builds without a screen reader
/// (GPUI builds the real tree only while one is listening, which a test
/// window never is).
#[cfg(test)]
pub(super) mod seen {
    use std::cell::RefCell;

    use gpui::SharedString;

    use super::{Access, Press, SetText};

    thread_local! {
        static SEEN: RefCell<Vec<Access>> = const { RefCell::new(Vec::new()) };
    }

    thread_local! {
        static PRESSES: RefCell<Vec<(SharedString, Press)>> = const { RefCell::new(Vec::new()) };
    }

    thread_local! {
        static SETS: RefCell<Vec<(usize, Access, SetText)>> = const { RefCell::new(Vec::new()) };
    }

    thread_local! {
        static STEPS: RefCell<Vec<(SharedString, [Press; 2])>> = const { RefCell::new(Vec::new()) };
    }

    /// Keeps what makes the number of the control just named less, and
    /// what makes it more.
    pub fn record_steps(less: &Press, more: &Press) {
        let label = SEEN.with(|s| s.borrow().last().map(|a| a.label.clone()));
        let steps = [less.clone(), more.clone()];
        STEPS.with(|s| s.borrow_mut().push((label.unwrap_or_default(), steps)));
    }

    /// The controls of the last frame drawn that hold a number, by name.
    pub fn steps() -> Vec<(SharedString, [Press; 2])> {
        STEPS.with(|s| s.borrow().clone())
    }

    thread_local! {
        static EXPANDS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    }

    /// Keeps that the control just made can be expanded and collapsed.
    pub fn record_expand() {
        let at = SEEN.with(|s| s.borrow().len()) - 1;
        EXPANDS.with(|e| e.borrow_mut().push(at));
    }

    /// Whether the control at `at` in [`last_frame`] can be.
    pub fn expands(at: usize) -> bool {
        EXPANDS.with(|e| e.borrow().contains(&at))
    }

    /// Keeps what sets the text of the field just made.
    pub fn record_set(set: &SetText) {
        let frame = last_frame();
        let at = frame.len() - 1;
        SETS.with(|s| s.borrow_mut().push((at, frame[at].clone(), set.clone())));
    }

    /// The fields of the last frame drawn whose text can be set, each
    /// with its place in [`last_frame`] and what sets it.
    pub fn sets() -> Vec<(usize, Access, SetText)> {
        SETS.with(|s| s.borrow().clone())
    }

    /// What a screen reader's SetFocus on a control runs.
    pub type Focus = std::rc::Rc<dyn Fn(&mut gpui::Window, &mut gpui::App)>;

    thread_local! {
        static FOCUSES: RefCell<Vec<(SharedString, Focus)>> = const { RefCell::new(Vec::new()) };
    }

    /// Keeps what gives the keyboard to the control just named.
    pub fn record_focus(focus: &Focus) {
        let label = SEEN.with(|s| s.borrow().last().map(|a| a.label.clone()));
        FOCUSES.with(|f| {
            f.borrow_mut()
                .push((label.unwrap_or_default(), focus.clone()))
        });
    }

    /// What a screen reader could give the keyboard to in the last frame
    /// drawn, each by the name of the control made last before it.
    pub fn focuses() -> Vec<(SharedString, Focus)> {
        FOCUSES.with(|f| f.borrow().clone())
    }

    pub fn record(access: &Access) {
        SEEN.with(|s| s.borrow_mut().push(access.clone()));
    }

    /// Keeps what a screen reader's press of the control just named
    /// runs, waiting as it waits.
    pub fn record_press(press: &Press) {
        let label = SEEN.with(|s| s.borrow().last().map(|a| a.label.clone()));
        PRESSES.with(|p| {
            p.borrow_mut()
                .push((label.unwrap_or_default(), press.clone()))
        });
    }

    /// What a screen reader could press in the last frame drawn, each by
    /// the name of the control made last before it.
    pub fn presses() -> Vec<(SharedString, Press)> {
        PRESSES.with(|p| p.borrow().clone())
    }

    /// Forgets the last frame's, as the workbook starts drawing another.
    pub fn begin_frame() {
        SEEN.with(|s| s.borrow_mut().clear());
        PRESSES.with(|p| p.borrow_mut().clear());
        STEPS.with(|s| s.borrow_mut().clear());
        SETS.with(|s| s.borrow_mut().clear());
        FOCUSES.with(|f| f.borrow_mut().clear());
        EXPANDS.with(|e| e.borrow_mut().clear());
    }

    /// What the last frame drawn put on its elements, in order.
    pub fn last_frame() -> Vec<Access> {
        SEEN.with(|s| s.borrow().clone())
    }

    /// The last frame without the cell styles the ribbon previews, which
    /// are drawn just before the button of their gallery: the options of
    /// lists that are open.
    pub fn last_frame_but_previews() -> Vec<Access> {
        let mut frame = last_frame();
        let gallery = |a: &Access| a.role == super::Role::Button && a.label == "Cell Styles";
        if let Some(end) = frame.iter().position(gallery) {
            let before = frame[..end].iter().rev();
            let option = |a: &&Access| a.role == super::Role::ListBoxOption;
            let previews = before.take_while(option).count();
            frame.drain(end - previews..end);
        }
        frame
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, FocusHandle, MenuItem, TestAppContext, VisualTestContext, point, px};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::format_cells::FormatCells;
    use crate::workbook::key_bindings;
    use crate::workbook::styling::ToggleBold;

    gpui::actions!(a11y_test, [Nothing]);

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

    /// What the window was last drawn with, by name.
    fn find(name: &str) -> Access {
        let frame = seen::last_frame();
        frame
            .iter()
            .find(|a| a.label == name)
            .cloned()
            .unwrap_or_else(|| {
                let names: Vec<_> = frame.iter().map(|a| a.label.to_string()).collect();
                panic!("nothing named {name:?} in {names:?}")
            })
    }

    /// The menu item called `name` the window was last drawn with.
    fn item(name: &str) -> Access {
        seen::last_frame()
            .into_iter()
            .find(|a| a.label == name && matches!(a.role, Role::MenuItem | Role::MenuItemCheckBox))
            .unwrap_or_else(|| panic!("no menu item {name:?}"))
    }

    fn of_role(role: Role) -> Vec<Access> {
        seen::last_frame()
            .into_iter()
            .filter(|a| a.role == role)
            .collect()
    }

    fn focused(
        vcx: &mut VisualTestContext,
        wb: &Entity<Workbook>,
        handle: impl Fn(&Workbook) -> FocusHandle,
    ) -> bool {
        vcx.update(|window, cx| handle(wb.read(cx)).is_focused(window))
    }

    /// Sets the text of the field called `name` as UI Automation does.
    fn set(vcx: &mut VisualTestContext, wb: &Entity<Workbook>, name: &str, text: &str) {
        let (_, field, set) = seen::sets()
            .into_iter()
            .find(|(_, a, _)| a.label == name)
            .unwrap_or_else(|| panic!("{name:?} cannot be set"));
        assert!(!field.is_read_only());
        wb.update_in(vcx, |wb, window, cx| set(wb, text, window, cx));
        vcx.run_until_parked();
    }

    /// A file may say any step, the lowest number too, which has no
    /// opposite.
    #[gpui::test]
    fn a_spin_button_of_any_step_is_told(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zcel_io/tests/fixtures/excel-oracle/form-controls.xlsx");
        let mut book = zcel_io::load(&file).unwrap().book;
        let sheet = book.first_sheet();
        let spin = book.drawings(sheet).find(|d| d.name == "Spin").unwrap().id;
        let mut control = zcel_core::control::Control::clone(&book.control(sheet, spin).unwrap());
        control.step = i32::MIN;
        book.set_control(sheet, spin, control);
        wb.update_in(vcx, |wb, _, cx| {
            wb.state = crate::state::GridState::new(book);
            cx.notify();
        });
        vcx.run_until_parked();
        assert_eq!(find("Spin").role, Role::SpinButton);
    }

    #[test]
    fn only_a_field_that_can_be_set_is_not_read_only() {
        let field = |role| Access::new(role, "Name").value("Total");
        for role in [Role::TextInput, Role::SpinButton, Role::ComboBox] {
            assert!(field(role).node().is_read_only());
            assert!(!field(role).editable().node().is_read_only());
            assert!(field(role).editable().disabled(true).node().is_read_only());
        }
        assert!(!field(Role::Button).node().is_read_only());
    }

    /// The bars' fields set through UI Automation's ValuePattern: each
    /// holds the text as if typed, and Enter does what it does with it.
    #[gpui::test]
    fn the_bars_fields_take_a_text_set_in_them(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        set(vcx, &wb, "Formula Bar", "=1+2");
        assert_eq!(find("Formula Bar").value.as_deref(), Some("=1+2"));
        // Set again while the entry is typed, it replaces it.
        set(vcx, &wb, "Formula Bar", "=2+3");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let a1 = |wb: &Workbook| {
            let sheet = wb.state.sheet();
            wb.state
                .book
                .input(sheet, zcel_core::CellRef::new(0, 0))
                .unwrap()
                .into_owned()
        };
        assert_eq!(wb.read_with(vcx, |wb, _| a1(wb)), "=2+3");
        set(vcx, &wb, "Name Box", "C5");
        assert_eq!(find("Name Box").value.as_deref(), Some("C5"));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let active = wb.read_with(vcx, |wb, _| wb.state.active().to_string());
        assert_eq!(active, "C5");
        set(vcx, &wb, "Search", "bold");
        assert_eq!(find("Search").value.as_deref(), Some("bold"));
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        set(vcx, &wb, "Font Size", "18");
        assert_eq!(find("Font Size").value.as_deref(), Some("18"));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(find("Font Size").value.as_deref(), Some("18"));
    }

    #[test]
    fn an_access_writes_its_role_name_and_states_onto_the_node() {
        let node = Access::new(Role::MenuItem, "Paste")
            .disabled(true)
            .shortcut(Some("Ctrl+V"))
            .popup(HasPopup::Menu)
            .expanded(false)
            .place(2, 5)
            .node();
        assert_eq!(node.role(), Role::MenuItem);
        assert_eq!(node.label(), Some("Paste"));
        assert!(node.is_disabled());
        assert_eq!(node.keyboard_shortcut(), Some("Ctrl+V"));
        assert_eq!(node.has_popup(), Some(HasPopup::Menu));
        assert_eq!(node.is_expanded(), Some(false));
        assert_eq!(
            (node.position_in_set(), node.size_of_set()),
            (Some(3), Some(5))
        );

        let node = Access::new(Role::CheckBox, "Locked").toggled(true).node();
        assert_eq!(node.toggled(), Some(Toggled::True));
        assert!(!node.is_disabled());
        let node = Access::new(Role::Dialog, "Sort").modal().node();
        assert!(node.is_modal());
        let node = Access::new(Role::TextInput, "Name").value("Total").node();
        assert_eq!(node.value(), Some("Total"));
    }

    #[test]
    fn a_rows_label_names_its_field_without_the_colon() {
        use super::super::dialog::field_name;
        assert_eq!(field_name("Refers to:"), "Refers to");
        assert_eq!(field_name(" Row height: "), "Row height");
        assert_eq!(field_name("Password (optional)"), "Password (optional)");
    }

    #[gpui::test]
    fn the_name_box_and_formula_bar_read_as_text_fields_that_follow_the_entry(
        cx: &mut TestAppContext,
    ) {
        let (wb, vcx) = open(cx);
        let name_box = find("Name Box");
        assert_eq!(name_box.role, Role::TextInput);
        assert_eq!(name_box.value.as_deref(), Some("A1"));
        let bar = find("Formula Bar");
        assert_eq!(bar.role, Role::MultilineTextInput);
        assert_eq!((bar.value.as_deref(), bar.current), (Some(""), false));
        assert_eq!(bar.description.as_deref(), Some("A1"));

        // Typing: the formula bar holds the entry and claims the focus.
        vcx.simulate_input("=1+2");
        let bar = find("Formula Bar");
        assert_eq!((bar.value.as_deref(), bar.current), (Some("=1+2"), true));
        assert!(of_role(Role::Button).iter().any(|b| b.label == "Enter"));

        // Enter: the grid has it again, on A2, and A1 holds the formula.
        vcx.simulate_keystrokes("enter");
        assert_eq!(find("Name Box").value.as_deref(), Some("A2"));
        let bar = find("Formula Bar");
        assert_eq!((bar.value.as_deref(), bar.current), (Some(""), false));
        vcx.simulate_keystrokes("up");
        assert_eq!(find("Formula Bar").value.as_deref(), Some("=1+2"));

        // Alt+F3 opens the name box, which then has the keyboard.
        vcx.simulate_keystrokes("alt-f3");
        assert!(focused(vcx, &wb, |wb| wb.name_box_focus.clone()));
        assert_eq!(find("Name Box").value.as_deref(), Some("A1"));
        vcx.simulate_input("C3");
        assert_eq!(find("Name Box").value.as_deref(), Some("C3"));
        vcx.simulate_keystrokes("enter");
        assert!(focused(vcx, &wb, |wb| wb.focus.clone()));
        assert_eq!(find("Name Box").value.as_deref(), Some("C3"));
    }

    #[gpui::test]
    fn an_open_menu_has_the_focus_and_its_items_their_states(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update(vcx, |wb, cx| {
            let items = vec![
                MenuItem::action("Bold", ToggleBold).checked(true),
                MenuItem::action("Greyed", ToggleBold).disabled(true),
                MenuItem::action("Unhandled", Nothing),
                MenuItem::separator(),
                MenuItem::submenu(gpui::Menu {
                    name: "More".into(),
                    items: vec![MenuItem::action("Bold", ToggleBold)],
                    disabled: false,
                }),
            ];
            wb.open_menu(items, point(px(40.), px(40.)), cx);
        });
        vcx.run_until_parked();
        // The menu takes the focus as it opens.
        assert!(focused(vcx, &wb, |wb| wb.menu.focus.clone().unwrap()));
        let menu = of_role(Role::Menu);
        assert_eq!(menu.len(), 1);
        assert_eq!(menu[0].label, "Context Menu");

        let bold = item("Bold");
        assert_eq!(bold.role, Role::MenuItemCheckBox);
        assert_eq!(bold.toggled, Some(Toggled::True));
        assert_eq!(bold.place, Some((1, 4)));
        assert!(!bold.disabled);
        // Off by its flag, and by having nothing here to run it.
        assert!(item("Greyed").disabled);
        assert!(item("Unhandled").disabled);
        let more = item("More");
        assert_eq!(
            (more.role, more.popup),
            (Role::MenuItem, Some(HasPopup::Menu))
        );
        assert_eq!(more.expanded, Some(false));
        assert!(seen::last_frame().iter().all(|i| !i.current));

        // Down highlights the first item that can be chosen, which then
        // has the focus; again, it passes the disabled ones to the submenu.
        vcx.simulate_keystrokes("down");
        assert!(item("Bold").current);
        vcx.simulate_keystrokes("down");
        assert!(item("More").current);
        vcx.simulate_keystrokes("right");
        assert_eq!(of_role(Role::Menu).len(), 2);
        assert_eq!(item("More").expanded, Some(true));
        let current: Vec<_> = seen::last_frame()
            .into_iter()
            .filter(|a| a.current)
            .collect();
        assert_eq!(current.len(), 1);
        assert_eq!(
            (current[0].label.as_ref(), current[0].role),
            ("Bold", Role::MenuItem)
        );

        // Escape twice: the menus close and the grid has the focus back.
        vcx.simulate_keystrokes("escape escape");
        assert!(of_role(Role::Menu).is_empty());
        assert!(focused(vcx, &wb, |wb| wb.focus.clone()));
    }

    /// UI Automation gives ExpandCollapse to what says that it is expanded
    /// or not or that it has a popup, and to combo boxes. The list a
    /// gallery is in the ribbon says neither: its button opens the rest.
    #[gpui::test]
    fn what_a_ribbon_says_expands_does(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let mut idle = std::collections::BTreeSet::new();
        for width in [900., 2600.] {
            vcx.simulate_resize(gpui::size(px(width), px(800.)));
            for tab in crate::ribbon::content::TABS {
                wb.update_in(vcx, |wb, window, cx| {
                    wb.show_ribbon_tab_in_tests(tab.id);
                    window.refresh();
                    cx.notify();
                });
                vcx.run_until_parked();
                for (at, a) in seen::last_frame().iter().enumerate() {
                    let says =
                        a.popup.is_some() || a.expanded.is_some() || a.role == Role::ComboBox;
                    if says && !a.disabled && !seen::expands(at) {
                        idle.insert(format!("{:?} {:?} on {}", a.role, a.label, tab.id));
                    }
                }
            }
        }
        assert!(idle.is_empty(), "{idle:#?}");
        let styles = |role: Role| {
            let frame = seen::last_frame();
            let found = frame
                .iter()
                .position(|a| a.role == role && a.label == "Cell Styles");
            let at = found.expect("Cell Styles is in the ribbon");
            (frame[at].expanded, seen::expands(at))
        };
        wb.update_in(vcx, |wb, _, cx| {
            wb.show_ribbon_tab_in_tests("home");
            cx.notify();
        });
        vcx.run_until_parked();
        assert_eq!(styles(Role::ListBox), (None, false));
        assert_eq!(styles(Role::Button), (Some(false), true));
    }

    #[cfg(not(target_os = "macos"))]
    #[gpui::test]
    fn the_menu_bar_hands_the_focus_along_its_titles_and_into_a_menu(cx: &mut TestAppContext) {
        // The menu bar is drawn only when asked for, since the ribbon.
        crate::workbook::menu::shown_in_tests::set(true);
        let (wb, vcx) = open(cx);
        assert_eq!(of_role(Role::MenuBar).len(), 1);
        let titles = of_role(Role::MenuItem);
        assert_eq!(titles[0].label, "zcel");
        assert_eq!(titles[1].label, "File");
        assert!(
            titles
                .iter()
                .all(|t| !t.current && t.expanded == Some(false))
        );

        // F10: the first title has the focus; Right moves it along.
        vcx.simulate_keystrokes("f10");
        assert!(find("zcel").current);
        assert_eq!(
            wb.read_with(vcx, |wb, _| wb.root_focus()),
            RootFocus::MenuBar
        );
        vcx.simulate_keystrokes("right");
        assert!(find("File").current && !find("zcel").current);

        // Down opens File, which takes the focus with its first item.
        vcx.simulate_keystrokes("down");
        assert_eq!(find("File").expanded, Some(true));
        assert!(focused(vcx, &wb, |wb| wb.menu.focus.clone().unwrap()));
        let menu = of_role(Role::Menu);
        assert_eq!(menu.len(), 1);
        assert_eq!(menu[0].label, "File");
        assert!(find("New").current);
        assert_eq!(find("New").shortcut.as_deref(), Some("Ctrl+N"));

        vcx.simulate_keystrokes("escape escape");
        assert!(focused(vcx, &wb, |wb| wb.focus.clone()));
        assert_eq!(wb.read_with(vcx, |wb, _| wb.root_focus()), RootFocus::Grid);
    }

    #[gpui::test]
    fn a_dialog_takes_the_focus_named_by_its_title_and_its_controls_by_their_labels(
        cx: &mut TestAppContext,
    ) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(FormatCells);
        assert!(focused(vcx, &wb, |wb| wb.format_cells.focus.clone()));
        let dialog = of_role(Role::Dialog);
        assert_eq!(dialog.len(), 1);
        assert_eq!(dialog[0].label, "Format Cells");
        assert!(dialog[0].modal);

        vcx.run_until_parked();
        let general = of_role(Role::ListBoxOption)
            .into_iter()
            .find(|a| a.label == "General")
            .unwrap();
        assert_eq!(general.selected, Some(true));
        // The focus starts on the tab of the page shown.
        let page = find("Number");
        assert_eq!((page.role, page.current), (Role::Tab, true));
        assert_eq!(page.selected, Some(true));
        assert!(of_role(Role::Button).iter().any(|b| b.label == "OK"));

        // Escape closes it and gives the grid the keyboard back.
        vcx.simulate_keystrokes("escape");
        assert!(of_role(Role::Dialog).is_empty());
        assert!(focused(vcx, &wb, |wb| wb.focus.clone()));
    }

    #[gpui::test]
    fn the_sheet_tabs_tell_which_sheet_is_current(cx: &mut TestAppContext) {
        let (_wb, vcx) = open(cx);
        // The ribbon's tabs are tabs too: the sheets' are in their list.
        let sheets = || -> Vec<Access> {
            of_role(Role::Tab)
                .into_iter()
                .filter(|a| a.label.starts_with("Sheet"))
                .collect()
        };
        assert!(of_role(Role::TabList).iter().any(|l| l.label == "Sheets"));
        let tabs = sheets();
        assert_eq!(tabs.len(), 1);
        assert_eq!(
            (tabs[0].label.as_ref(), tabs[0].selected),
            ("Sheet1", Some(true))
        );
        vcx.simulate_keystrokes("shift-f11");
        let shown: Vec<_> = sheets()
            .iter()
            .map(|t| (t.label.to_string(), t.selected, t.place))
            .collect();
        assert_eq!(
            shown,
            [
                ("Sheet1".to_owned(), Some(false), Some((1, 2))),
                ("Sheet2".to_owned(), Some(true), Some((2, 2))),
            ]
        );
    }
}
