//! Who holds the keyboard: one part of the window at a time, decided
//! once a frame before anything is drawn, and the only part whose
//! controls may tell a screen reader they have the focus.
//!
//! zcel keeps several notions of where the keyboard is: GPUI's focus
//! handle, the ring of the dialogs and panes (`dialog.rs`), the grid's
//! active cell, the ribbon's and the bars' rings (`shell_keys.rs`), the
//! menus' highlight. Each draws itself as current, and each, drawn as
//! current, asks GPUI to make it the screen reader's focus
//! (`aria_active_descendant`). GPUI honours such a claim under the
//! focused element, and two in one frame are a bug it stops on in debug
//! builds ("active descendant claimed by multiple nodes in one frame");
//! a release build takes the last and the screen reader follows a part
//! the keys do not reach. Under the workbook's root, which has the focus
//! while the grid has the keyboard, every part of the window is a
//! claimant, so two surfaces both remembering that they are current
//! (the backstage and the grid after a title-bar button, a pane and the
//! grid after a click) was enough.
//!
//! So [`Workbook::settle_focus`] runs first in every frame. It brings
//! GPUI's focus in step with what is open: a modal surface (the question
//! box, a dialog, the backstage view, PivotTable Fields arranging a
//! table) keeps the keyboard while it is open, a pane whose ring a
//! screen reader moved takes it, a pane that lost it gives its ring up;
//! then it names the one [`Part`] that owns the keyboard. Each part is
//! drawn inside [`drawing`], and every claim to the screen reader's
//! focus passes [`claim`], which grants it only to the owner and only
//! once a frame. Two claims in a frame cannot happen however the parts'
//! own notions drift; a part that is not the owner draws its ring but is
//! not announced.

use std::cell::RefCell;

use gpui::{Context, FocusHandle, Window};

use super::Workbook;
use super::a11y_shell::RootFocus;

/// A part of the window that can hold the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Part {
    /// The question box (`prompt.rs`), over everything.
    Question,
    /// A dialog, or anything else with a focus of its own: a field of a
    /// bar, a list dropped from a cell.
    Dialog,
    /// The backstage view File opens.
    Backstage,
    /// A menu or flyout that is open, and a filter's list.
    Menu,
    /// The menu bar's titles, after Alt or F10.
    MenuBar,
    /// The ribbon and its KeyTips, after F6, F10 or Alt, and a box of it
    /// being typed in.
    Ribbon,
    /// The task pane shown.
    TaskPane,
    /// A control of the title bar or of the status bar, after F6.
    Shell,
    /// The title bar's search box being typed in, and its matches.
    Search,
    /// The name box being typed in.
    NameBox,
    /// An entry typed in a cell or in the formula bar.
    Entry,
    /// The grid's active cell.
    Grid,
}

impl Part {
    /// How far above the window it is while open, for presses: a press
    /// of a part under the one open waits (see [`press_waits`]).
    fn layer(self) -> u8 {
        match self {
            Part::Question => 4,
            // A menu is drawn over the dialog that opened it, and a click
            // reaches it there.
            Part::Dialog | Part::Menu => 3,
            Part::Backstage => 2,
            Part::TaskPane => 1,
            _ => 0,
        }
    }
}

/// The parts being drawn, and the claims made in the frame.
#[derive(Default)]
struct Frame {
    owner: Option<Part>,
    drawing: Vec<Part>,
    granted: Option<Part>,
    /// Every claim made, by the part made in (none outside every part),
    /// and whether it was granted.
    #[cfg(test)]
    asked: Vec<(Option<Part>, bool)>,
}

thread_local! {
    static FRAME: RefCell<Frame> = RefCell::new(Frame::default());
}

/// Starts a frame whose keyboard `owner` holds.
pub(super) fn begin_frame(owner: Part) {
    FRAME.with(|f| {
        *f.borrow_mut() = Frame {
            owner: Some(owner),
            ..Frame::default()
        }
    });
}

/// Draws `part` with `draw`: claims made meanwhile are that part's.
pub(super) fn drawing<T>(part: Part, draw: impl FnOnce() -> T) -> T {
    FRAME.with(|f| f.borrow_mut().drawing.push(part));
    let drawn = draw();
    FRAME.with(|f| f.borrow_mut().drawing.pop());
    drawn
}

/// The part being drawn now, if any.
pub(super) fn part_drawn() -> Option<Part> {
    FRAME.with(|f| f.borrow().drawing.last().copied())
}

/// A control drawn now asks to be the screen reader's focus. Granted to
/// the first claim of the part that owns the keyboard in this frame and
/// to no other: the answer is what the control tells GPUI.
pub(super) fn claim() -> bool {
    FRAME.with(|f| {
        let mut f = f.borrow_mut();
        let part = f.drawing.last().copied();
        let granted = part.is_some() && part == f.owner && f.granted.is_none();
        if granted {
            f.granted = part;
        }
        #[cfg(test)]
        f.asked.push((part, granted));
        granted
    })
}

/// Whether a press of a control made in `part` waits: while the question
/// box is asked, and while a part above it is open (a dialog over the
/// backstage, the backstage over a pane, any of them over the bars and
/// the grid), as Excel's modal windows hold every click behind them.
pub(super) fn press_waits(part: Option<Part>, open: Option<Part>) -> bool {
    let at = part.map_or(0, Part::layer);
    open.is_some_and(|open| open == Part::Question || open.layer() > at)
}

/// The claims of the frame last drawn, for tests: the owner, and each
/// claim by its part and whether it was granted.
#[cfg(test)]
pub(super) fn last_frame() -> (Option<Part>, Vec<(Option<Part>, bool)>) {
    FRAME.with(|f| {
        let f = f.borrow();
        (f.owner, f.asked.clone())
    })
}

/// What the window keeps between frames to keep the keyboard where it
/// belongs.
#[derive(Default)]
pub(super) struct Keeper {
    /// The focus the dialog open last had, to give it back if a click or
    /// a screen reader takes it to the grid behind.
    dialog: Option<FocusHandle>,
}

impl Workbook {
    /// The modal part open, which the keyboard does not leave: the
    /// question box, a dialog, the backstage view, PivotTable Fields
    /// while it arranges a table.
    pub(super) fn modal_part(&self, window: &Window) -> Option<Part> {
        if window.has_active_prompt() {
            Some(Part::Question)
        } else if self.modal_dialog_open() {
            Some(Part::Dialog)
        } else if self.backstage_open() {
            Some(Part::Backstage)
        } else if self.pivot_fields_docked() {
            Some(Part::TaskPane)
        } else {
            None
        }
    }

    /// The part that holds the keyboard, by where GPUI's focus is.
    pub(super) fn keyboard_owner(&self, window: &Window) -> Part {
        if window.has_active_prompt() {
            return Part::Question;
        }
        self.part_focused(window)
    }

    /// The part GPUI's focus is in, the question box aside.
    fn part_focused(&self, window: &Window) -> Part {
        let on = |handle: &FocusHandle| handle.is_focused(window);
        if self.menu.focus.as_ref().is_some_and(on) || on(&self.filter_focus) {
            Part::Menu
        } else if self.backstage_open() && on(&self.backstage.focus) {
            Part::Backstage
        } else if self.task_pane_has_keyboard(window) {
            Part::TaskPane
        } else if on(&self.search.focus) {
            Part::Search
        } else if on(&self.name_box_focus) {
            Part::NameBox
        } else if on(self.ribbon_text_focus()) {
            Part::Ribbon
        } else if on(&self.focus) {
            match self.root_focus() {
                RootFocus::Grid => Part::Grid,
                RootFocus::Entry => Part::Entry,
                RootFocus::MenuBar => Part::MenuBar,
                RootFocus::Ribbon => Part::Ribbon,
                RootFocus::Shell => Part::Shell,
            }
        } else {
            Part::Dialog
        }
    }

    /// The one authority on the keyboard, run once at the start of each
    /// frame before anything is drawn: settles what the frame before left
    /// moving (a search box clicked away from, a menu opened or closed,
    /// PivotTable Fields docking), brings GPUI's focus into the modal
    /// part open when a click, a title-bar button or a screen reader has
    /// taken it behind, follows or drops a pane's ring, and returns the
    /// part that owns the keyboard, for [`begin_frame`].
    pub(super) fn settle_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Part {
        self.settle_search(window, cx);
        self.sync_menu_focus(window, cx);
        self.dock_pivot_fields();
        let root = self.focus.is_focused(window) || window.focused(cx).is_none();
        match self.modal_part(window) {
            // GPUI gives the question box the keyboard and takes it back.
            Some(Part::Question) => {}
            // A dialog waiting for a range picked on the grid leaves it
            // the keyboard.
            Some(Part::Dialog) => {
                // Behind it is anything of the window but a dialog and a
                // menu (a dialog's own list or a menu it opened): the
                // grid, a pane, the backstage, the search box of the
                // title bar, the Name Box or a ribbon field.
                let behind = root
                    || !matches!(
                        self.keyboard_owner(window),
                        Part::Dialog | Part::Menu | Part::Question
                    );
                if behind
                    && !self.charts.picking()
                    && let Some(kept) = self.keyboard.dialog.clone()
                {
                    window.focus(&kept, cx);
                }
            }
            // A button of the title bar gives the grid the focus before
            // its command runs, and the grid is behind the view.
            // So does a dialog closing, which may leave the focus on its
            // own handle, drawn no more.
            Some(Part::Backstage) => {
                let behind = !matches!(
                    self.part_focused(window),
                    Part::Backstage | Part::Menu | Part::Search
                );
                if root || behind {
                    window.focus(&self.backstage.focus.clone(), cx);
                }
            }
            // PivotTable Fields arranging a table is a dialog: a click on
            // the grid behind it changes nothing there, and must not
            // leave the keys (Escape among them) with the grid.
            // A dialog closed over it may leave the focus on its handle.
            Some(_) => {
                if root || self.part_focused(window) == Part::Dialog {
                    let focus = self.task_pane_focus().clone();
                    window.focus(&focus, cx);
                }
            }
            None => self.follow_pane_ring(window, cx),
        }
        self.task_panes.had_keyboard = self.task_pane_has_keyboard(window);
        // The dialog's focus is kept under the question box too: a dialog
        // may open while it is asked, and the answer gives the window's
        // focus back.
        if !self.modal_dialog_open() {
            self.keyboard.dialog = None;
        } else if self.part_focused(window) == Part::Dialog {
            self.keyboard.dialog = window.focused(cx);
        }
        self.keyboard_owner(window)
    }

    /// With nothing modal open: a pane that has lost the keyboard gives
    /// its ring up, and a ring put on one of its controls while the
    /// keyboard is elsewhere (a screen reader's SetFocus, which moves the
    /// ring alone) brings the keyboard into the pane.
    fn follow_pane_ring(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A file being read holds everything as a dialog would.
        if self.task_pane_has_keyboard(window) || self.is_modal() {
            return;
        }
        if self.task_panes.had_keyboard {
            self.dialog_keys.enter_field();
            self.task_panes.reply_at = None;
        } else if self.has_task_pane() && self.dialog_keys.on_control() {
            let focus = self.task_pane_focus().clone();
            window.focus(&focus, cx);
        }
    }
}

#[cfg(test)]
mod tests;
