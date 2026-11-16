//! Roles, names and states for the window around the grid (0.2-E): the
//! formula bar and name box, the menu bar and menus, the dialogs and the
//! widgets they are built from, the toolbar and the sheet tabs.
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

use gpui::accesskit::{Action as A11yAction, HasPopup, Node, Role, Toggled};
use gpui::{App, Context, ElementId, SharedString, Window, prelude::*};

use super::Workbook;

/// What a widget tells a screen reader about itself.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Access {
    pub role: Role,
    pub label: SharedString,
    pub value: Option<SharedString>,
    pub description: Option<SharedString>,
    pub toggled: Option<Toggled>,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    pub disabled: bool,
    pub modal: bool,
    pub popup: Option<HasPopup>,
    pub shortcut: Option<SharedString>,
    /// Its place among its siblings and how many there are, from 1.
    pub place: Option<(usize, usize)>,
    /// Whether it is the current part of the container that has the
    /// keyboard, so a screen reader is told it has the focus.
    pub current: bool,
}

impl Access {
    pub fn new(role: Role, label: impl Into<SharedString>) -> Self {
        Self {
            role,
            label: label.into(),
            value: None,
            description: None,
            toggled: None,
            selected: None,
            expanded: None,
            disabled: false,
            modal: false,
            popup: None,
            shortcut: None,
            place: None,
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

    pub fn place(mut self, index: usize, count: usize) -> Self {
        self.place = Some((index + 1, count));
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
        if let Some((index, count)) = self.place {
            node.set_position_in_set(index);
            node.set_size_of_set(count);
        }
    }

    /// The node this makes, as a screen reader is given it.
    #[cfg(test)]
    pub fn node(&self) -> Node {
        let mut node = Node::new(self.role);
        self.write(&mut node);
        node
    }

    /// Puts this on `el`, which must have an id to be in the tree.
    pub fn apply<E: StatefulInteractiveElement>(self, el: E) -> E {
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
}

impl Workbook {
    pub(super) fn root_focus(&self) -> RootFocus {
        if self.menu_bar_has_keyboard() {
            RootFocus::MenuBar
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
/// VoiceOver's press) as a click does, running `press`.
pub(super) fn on_press<E: StatefulInteractiveElement>(
    el: E,
    cx: &mut Context<Workbook>,
    press: Press,
) -> E {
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

/// In tests, every [`Access`] put on an element as the window is drawn,
/// so a test can read the tree a frame builds without a screen reader
/// (GPUI builds the real tree only while one is listening, which a test
/// window never is).
#[cfg(test)]
pub(super) mod seen {
    use std::cell::RefCell;

    use super::Access;

    thread_local! {
        static SEEN: RefCell<Vec<Access>> = const { RefCell::new(Vec::new()) };
    }

    pub fn record(access: &Access) {
        SEEN.with(|s| s.borrow_mut().push(access.clone()));
    }

    /// Forgets the last frame's, as the workbook starts drawing another.
    pub fn begin_frame() {
        SEEN.with(|s| s.borrow_mut().clear());
    }

    /// What the last frame drawn put on its elements, in order.
    pub fn last_frame() -> Vec<Access> {
        SEEN.with(|s| s.borrow().clone())
    }
}
