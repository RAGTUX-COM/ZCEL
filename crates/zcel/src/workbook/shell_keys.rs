//! The keyboard among the bars around the grid. F6 moves it from pane to
//! pane as in Excel, Shift+F6 back: the grid, the task pane docked at the
//! right while one is shown (`task_pane.rs`, which has its keys), the
//! status bar (the view buttons and the zoom controls), the title bar
//! (Save, Undo, Redo and
//! the search box), the menu bar where it is drawn, and the ribbon
//! (whose own keys are in `ribbon_view.rs`).
//! Within a pane Tab and the arrows move from control to control, Enter
//! or Space presses the one the ring is on, Up and Down move the zoom
//! slider, and Escape gives the grid the keyboard back.
//!
//! GPUI's focus stays on the workbook while the ring is on a control, as
//! it does while the menu bar has the keyboard: the keys are taken ahead
//! of the grid's bindings (`watch_shell_keys`), and the control with the
//! ring claims the focus for a screen reader as the active descendant.
//! Which pane comes next and which control is plain functions
//! ([`next_pane`], [`step`], [`Key::of`]), tested without a window. Any
//! other key leaves the bars and goes on to the grid.

use gpui::{Context, Div, KeyBinding, Keystroke, Window, actions, prelude::*};

use super::status::{ZoomIn, ZoomOut};
use super::{CONTEXT, Redo, Save, Undo, Workbook, menu};

actions!(zcel, [NextPane, PreviousPane]);

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    let ctx = Some(CONTEXT);
    vec![
        KeyBinding::new("f6", NextPane, ctx),
        KeyBinding::new("shift-f6", PreviousPane, ctx),
    ]
}

/// A part of the window F6 stops at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pane {
    Grid,
    /// The task pane docked at the right, while one is shown.
    Task,
    Status,
    Title,
    Menu,
    Ribbon,
}

/// The panes in the order F6 visits them.
const PANES: [Pane; 6] = [
    Pane::Grid,
    Pane::Task,
    Pane::Status,
    Pane::Title,
    Pane::Menu,
    Pane::Ribbon,
];

/// The pane F6 (or, going back, Shift+F6) reaches from `from`, among
/// those the window `has`. The grid is always there.
pub(super) fn next_pane(from: Pane, forward: bool, has: impl Fn(Pane) -> bool) -> Pane {
    let at = PANES.iter().position(|p| *p == from).unwrap_or(0);
    let count = PANES.len();
    (1..=count)
        .map(|n| {
            let by = if forward { n } else { count - n };
            PANES[(at + by) % count]
        })
        .find(|p| *p == Pane::Grid || has(*p))
        .unwrap_or(Pane::Grid)
}

/// A control of the bars the keyboard reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Control {
    Save,
    Undo,
    Redo,
    Search,
    Normal,
    PageLayout,
    PageBreakPreview,
    ZoomOut,
    ZoomSlider,
    ZoomIn,
    ZoomLevel,
}

/// The controls of the title bar and of the status bar, left to right.
const TITLE: [Control; 4] = [Control::Save, Control::Undo, Control::Redo, Control::Search];
const STATUS: [Control; 7] = [
    Control::Normal,
    Control::PageLayout,
    Control::PageBreakPreview,
    Control::ZoomOut,
    Control::ZoomSlider,
    Control::ZoomIn,
    Control::ZoomLevel,
];

impl Control {
    pub(super) fn pane(self) -> Pane {
        if TITLE.contains(&self) {
            Pane::Title
        } else {
            Pane::Status
        }
    }

    /// The controls of its pane, left to right.
    fn row(self) -> &'static [Control] {
        match self.pane() {
            Pane::Title => &TITLE,
            _ => &STATUS,
        }
    }
}

/// The control Tab (or, going back, Shift+Tab) reaches from `at` in
/// `row`, passing those not `enabled` and going round at the ends; `at`
/// itself when no other can be reached.
pub(super) fn step(
    row: &[Control],
    at: Control,
    forward: bool,
    enabled: impl Fn(Control) -> bool,
) -> Control {
    let Some(index) = row.iter().position(|c| *c == at) else {
        return at;
    };
    let count = row.len();
    (1..count)
        .map(|n| {
            let by = if forward { n } else { count - n };
            row[(index + by) % count]
        })
        .find(|c| enabled(*c))
        .unwrap_or(at)
}

/// The first control of `row` that is `enabled`.
pub(super) fn first(row: &[Control], enabled: impl Fn(Control) -> bool) -> Option<Control> {
    row.iter().copied().find(|c| enabled(*c))
}

/// What a key is to the bars while one of their controls has the ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Key {
    /// Tab, Right: the next control.
    Next,
    /// Shift+Tab, Left: the one before.
    Previous,
    /// Enter, Space.
    Press,
    /// Up and Down, which move the zoom slider.
    Up,
    Down,
    /// Escape: back to the grid.
    Leave,
    /// F6 and the modifier keys on their own, which leave the ring where
    /// it is and go on to their bindings.
    Pass,
    /// Anything else leaves the bars and goes on to the grid.
    Other,
}

impl Key {
    pub(super) fn of(keystroke: &Keystroke) -> Self {
        let m = &keystroke.modifiers;
        let plain = !(m.control || m.platform || m.alt || m.function);
        match keystroke.key.as_str() {
            "f6" if plain => Self::Pass,
            "shift" | "control" | "alt" | "platform" | "function" => Self::Pass,
            "tab" if plain && m.shift => Self::Previous,
            "tab" if plain => Self::Next,
            _ if !plain || m.shift => Self::Other,
            "right" => Self::Next,
            "left" => Self::Previous,
            "enter" | "space" => Self::Press,
            "up" => Self::Up,
            "down" => Self::Down,
            "escape" => Self::Leave,
            _ => Self::Other,
        }
    }
}

/// The bars' hold on the keyboard.
#[derive(Default)]
pub(super) struct ShellKeys {
    /// The control the ring is on, while the bars have the keyboard.
    pub(super) at: Option<Control>,
    /// Watches the keys while they do (see `watch_shell_keys`).
    interceptor: Option<gpui::Subscription>,
}

impl Workbook {
    pub(super) fn shell_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &NextPane, window, cx| {
            let from = this.current_pane(window);
            this.cycle_pane(from, true, window, cx);
        }))
        .on_action(cx.listener(|this, _: &PreviousPane, window, cx| {
            let from = this.current_pane(window);
            this.cycle_pane(from, false, window, cx);
        }))
    }

    /// Whether the keyboard's ring is on `control`.
    pub(super) fn ring_on(&self, control: Control) -> bool {
        self.shell.at == Some(control)
    }

    /// Whether the bars have the keyboard, a control of theirs claiming
    /// the focus (see [`RootFocus`](super::a11y_shell::RootFocus)).
    pub(super) fn shell_has_keyboard(&self) -> bool {
        self.shell.at.is_some()
    }

    /// Whether `control` can be pressed now.
    pub(super) fn control_enabled(&self, control: Control) -> bool {
        match control {
            // Excel greys Save while a cell is edited: the entry is
            // finished or abandoned first.
            Control::Save => self.state.editor().is_none() && !self.final_and_saved(),
            // Undo also abandons an entry in progress.
            Control::Undo => self.state.can_undo() || self.state.editor().is_some(),
            Control::Redo => self.state.can_redo(),
            // A chart sheet has no pages of cells.
            Control::PageLayout | Control::PageBreakPreview => !self.state.on_chart_sheet(),
            _ => true,
        }
    }

    /// The pane that has the keyboard, the menu bar apart (its keys are
    /// taken before they get here).
    fn current_pane(&self, window: &Window) -> Pane {
        if self.search_open(window) {
            Pane::Title
        } else if self.task_pane_has_keyboard(window) {
            Pane::Task
        } else if self.ribbon_has_keyboard() {
            Pane::Ribbon
        } else {
            self.shell.at.map_or(Pane::Grid, Control::pane)
        }
    }

    /// F6 from `from`: the keyboard moves to the next pane, or with
    /// `forward` off to the one before. It waits while a dialog is open
    /// or a cell is being edited.
    fn cycle_pane(
        &mut self,
        from: Pane,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_modal() || self.state.editor().is_some() {
            return;
        }
        let title = self.title_bar_height() > 0.;
        let to = next_pane(from, forward, |pane| match pane {
            Pane::Title => title,
            Pane::Menu => menu::wants_menu_bar(),
            Pane::Task => self.has_task_pane(),
            _ => true,
        });
        self.close_menu(cx);
        self.ribbon_ran(cx);
        self.close_search(window, cx);
        window.focus(&self.focus, cx);
        self.shell.at = match to {
            Pane::Grid | Pane::Menu | Pane::Ribbon | Pane::Task => None,
            Pane::Status => first(&STATUS, |c| self.control_enabled(c)),
            Pane::Title => first(&TITLE, |c| self.control_enabled(c)),
        };
        if to == Pane::Menu {
            self.toggle_menu_bar(window, cx);
        }
        if to == Pane::Ribbon {
            self.focus_ribbon(window, cx);
        }
        if to == Pane::Task {
            self.focus_task_pane(window, cx);
        } else if from == Pane::Task {
            // The ring leaves the pane with the keyboard.
            self.dialog_keys.enter_field();
        }
        cx.notify();
    }

    /// A click anywhere takes the ring off the bars.
    pub(super) fn release_shell(&mut self, cx: &mut Context<Self>) {
        if self.shell.at.take().is_some() {
            cx.notify();
        }
    }

    /// Tab out of the search box: the ring goes to the button after it,
    /// or with `forward` off before it.
    pub(super) fn leave_search_for_buttons(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_search(window, cx);
        window.focus(&self.focus, cx);
        let to = step(&TITLE, Control::Search, forward, |c| {
            self.control_enabled(c)
        });
        self.shell.at = (to != Control::Search).then_some(to);
        cx.notify();
    }

    /// Sends the window's keys to the bars while a control of theirs
    /// has the ring, ahead of the grid's bindings, and F6 to the panes
    /// while the menu bar has the keyboard (its own keys would swallow
    /// it).
    pub(super) fn watch_shell_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shell.interceptor.is_some() {
            return;
        }
        let handle = window.window_handle();
        let this = cx.entity().downgrade();
        self.shell.interceptor = Some(cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != handle {
                return;
            }
            let Some(this) = this.upgrade() else {
                return;
            };
            let handled = this.update(cx, |wb, cx| {
                wb.shell_keystroke(&event.keystroke, window, cx)
            });
            if handled {
                cx.stop_propagation();
            }
        }));
    }

    /// Gives `keystroke` to the bars; whether they took it.
    fn shell_keystroke(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = Key::of(keystroke);
        if key == Key::Pass && keystroke.key == "f6" && self.menu_open() {
            // A menu of the ribbon's, where the menu bar is not drawn.
            let from = if menu::wants_menu_bar() {
                Pane::Menu
            } else {
                Pane::Ribbon
            };
            self.cycle_pane(from, !keystroke.modifiers.shift, window, cx);
            return true;
        }
        let Some(at) = self.shell.at else {
            return false;
        };
        if keystroke.key == "f10" && keystroke.modifiers.shift && at.pane() == Pane::Status {
            self.shell.at = None;
            self.open_stats_picker_by_keys(window, cx);
            return true;
        }
        match key {
            Key::Pass => return false,
            Key::Other => {
                self.shell.at = None;
                cx.notify();
                return false;
            }
            Key::Leave => self.shell.at = None,
            Key::Next | Key::Previous => {
                let to = step(at.row(), at, key == Key::Next, |c| self.control_enabled(c));
                self.shell.at = Some(to);
            }
            Key::Press => self.press_control(at, window, cx),
            Key::Up | Key::Down => {
                if at == Control::ZoomSlider {
                    let by = if key == Key::Up { 1 } else { -1 };
                    self.look(cx, |s| s.zoom_by(by));
                }
            }
        }
        cx.notify();
        true
    }

    /// Enter or Space on `control`: what a click on it does.
    fn press_control(&mut self, control: Control, window: &mut Window, cx: &mut Context<Self>) {
        if !self.control_enabled(control) {
            return;
        }
        match control {
            Control::Save => window.dispatch_action(Box::new(Save), cx),
            Control::Undo => window.dispatch_action(Box::new(Undo), cx),
            Control::Redo => window.dispatch_action(Box::new(Redo), cx),
            Control::Search => self.open_search(window, cx),
            Control::Normal => {
                window.dispatch_action(Box::new(super::break_preview::ViewNormal), cx);
            }
            Control::PageBreakPreview => {
                let action = super::break_preview::ViewPageBreakPreview;
                window.dispatch_action(Box::new(action), cx);
            }
            Control::PageLayout => {
                window.dispatch_action(Box::new(super::page_layout::ViewPageLayout), cx);
            }
            Control::ZoomOut => window.dispatch_action(Box::new(ZoomOut), cx),
            Control::ZoomIn => window.dispatch_action(Box::new(ZoomIn), cx),
            Control::ZoomLevel => self.open_zoom(window, cx),
            Control::ZoomSlider => {}
        }
    }

    /// As the window is drawn: an entry being typed takes the ring off
    /// the bars, and a ring on a control that can no longer be pressed
    /// (Undo with nothing left to undo) moves on.
    pub(super) fn settle_shell(&mut self) {
        if self.state.editor().is_some() {
            self.shell.at = None;
        }
        if let Some(at) = self.shell.at
            && !self.control_enabled(at)
        {
            self.shell.at = Some(step(at.row(), at, true, |c| self.control_enabled(c)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // What the tests in a window use. They pass through zcel's title bar,
    // which a Linux test window, decorated by the system, does not have.
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    use {
        crate::workbook::a11y_shell::{Access, RootFocus, seen},
        crate::workbook::key_bindings,
        gpui::accesskit::Role,
        gpui::{Entity, TestAppContext, VisualTestContext},
        zcel_core::{Book, CellRef},
    };

    #[test]
    fn f6_goes_round_the_panes_the_window_has() {
        let all = |_: Pane| true;
        assert_eq!(next_pane(Pane::Grid, true, all), Pane::Task);
        assert_eq!(next_pane(Pane::Task, true, all), Pane::Status);
        assert_eq!(next_pane(Pane::Status, false, all), Pane::Task);
        assert_eq!(next_pane(Pane::Status, true, all), Pane::Title);
        assert_eq!(next_pane(Pane::Title, true, all), Pane::Menu);
        assert_eq!(next_pane(Pane::Menu, true, all), Pane::Ribbon);
        assert_eq!(next_pane(Pane::Ribbon, true, all), Pane::Grid);
        assert_eq!(next_pane(Pane::Grid, false, all), Pane::Ribbon);
        assert_eq!(next_pane(Pane::Task, false, all), Pane::Grid);
        // macOS has no menu bar in the window; a system title bar is not
        // zcel's to walk.
        let no_menu = |p: Pane| p != Pane::Menu;
        assert_eq!(next_pane(Pane::Title, true, no_menu), Pane::Ribbon);
        assert_eq!(next_pane(Pane::Grid, false, no_menu), Pane::Ribbon);
        assert_eq!(next_pane(Pane::Ribbon, false, no_menu), Pane::Title);
        let status_only = |p: Pane| p == Pane::Status;
        assert_eq!(next_pane(Pane::Status, true, status_only), Pane::Grid);
        assert_eq!(next_pane(Pane::Grid, false, status_only), Pane::Status);
    }

    #[test]
    fn tab_goes_round_a_panes_controls_past_the_disabled_ones() {
        let all = |_: Control| true;
        assert_eq!(step(&TITLE, Control::Save, true, all), Control::Undo);
        assert_eq!(step(&TITLE, Control::Search, true, all), Control::Save);
        assert_eq!(step(&TITLE, Control::Save, false, all), Control::Search);
        let nothing_to_undo = |c: Control| !matches!(c, Control::Undo | Control::Redo);
        assert_eq!(
            step(&TITLE, Control::Save, true, nothing_to_undo),
            Control::Search
        );
        assert_eq!(
            step(&TITLE, Control::Search, false, nothing_to_undo),
            Control::Save
        );
        // A view that cannot be shown is passed over.
        let normal_only =
            |c: Control| !matches!(c, Control::PageLayout | Control::PageBreakPreview);
        assert_eq!(
            step(&STATUS, Control::Normal, true, normal_only),
            Control::ZoomOut
        );
        assert_eq!(
            step(&STATUS, Control::ZoomOut, false, normal_only),
            Control::Normal
        );
        assert_eq!(
            step(&STATUS, Control::ZoomLevel, true, all),
            Control::Normal
        );
        // Alone, it stays.
        assert_eq!(
            step(&TITLE, Control::Save, true, |c| c == Control::Save),
            Control::Save
        );
        assert_eq!(first(&TITLE, nothing_to_undo), Some(Control::Save));
        assert_eq!(Control::Search.pane(), Pane::Title);
        assert_eq!(Control::ZoomSlider.pane(), Pane::Status);
    }

    #[test]
    fn keys_read_as_the_bars_keys() {
        let key = |k: &'static str| Key::of(&Keystroke::parse(k).unwrap());
        assert_eq!(key("tab"), Key::Next);
        assert_eq!(key("shift-tab"), Key::Previous);
        assert_eq!(key("right"), Key::Next);
        assert_eq!(key("left"), Key::Previous);
        assert_eq!(key("enter"), Key::Press);
        assert_eq!(key("space"), Key::Press);
        assert_eq!(key("up"), Key::Up);
        assert_eq!(key("escape"), Key::Leave);
        assert_eq!(key("f6"), Key::Pass);
        assert_eq!(key("shift-f6"), Key::Pass);
        // A shortcut, a letter, a selecting arrow: the grid's.
        assert_eq!(key("ctrl-s"), Key::Other);
        assert_eq!(key("a"), Key::Other);
        assert_eq!(key("shift-right"), Key::Other);
        assert_eq!(key("f2"), Key::Other);
    }

    #[cfg(any(target_os = "windows", target_os = "macos"))]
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

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    fn find(name: &str) -> Access {
        seen::last_frame()
            .into_iter()
            .find(|a| a.label == name)
            .unwrap_or_else(|| panic!("nothing named {name:?}"))
    }

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    /// The names of what claims the focus in the last frame.
    fn current() -> Vec<String> {
        seen::last_frame()
            .into_iter()
            .filter(|a| a.current)
            .map(|a| a.label.to_string())
            .collect()
    }

    // These pass through zcel's title bar, which a Linux test window,
    // decorated by the system, does not have.
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    #[gpui::test]
    fn f6_walks_the_panes_and_tab_their_controls(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        assert!(current().is_empty());

        // The status bar: the current view, then Page Layout and Page
        // Break Preview, which Enter shows, and the zoom controls.
        vcx.simulate_keystrokes("f6");
        assert_eq!(current(), ["Normal"]);
        assert_eq!(wb.read_with(vcx, |wb, _| wb.root_focus()), RootFocus::Shell);
        vcx.simulate_keystrokes("tab");
        assert_eq!(current(), ["Page Layout"]);
        vcx.simulate_keystrokes("enter");
        wb.read_with(vcx, |wb, _| assert!(wb.state.in_page_layout()));
        vcx.simulate_keystrokes("tab");
        assert_eq!(current(), ["Page Break Preview"]);
        vcx.simulate_keystrokes("enter");
        wb.read_with(vcx, |wb, _| assert!(wb.state.in_break_preview()));
        vcx.simulate_keystrokes("shift-tab shift-tab enter");
        wb.read_with(vcx, |wb, _| assert!(!wb.state.in_break_preview()));
        assert_eq!(current(), ["Normal"]);
        vcx.simulate_keystrokes("tab tab tab");
        assert_eq!(current(), ["Zoom Out"]);
        vcx.simulate_keystrokes("enter");
        wb.read_with(vcx, |wb, _| assert!(wb.state.zoom() < 1.));
        vcx.simulate_keystrokes("right");
        assert_eq!(current(), ["Zoom"]);
        vcx.simulate_keystrokes("up up down");
        vcx.simulate_keystrokes("right right");
        assert_eq!(current(), ["Zoom Level"]);
        vcx.simulate_keystrokes("space");
        vcx.simulate_keystrokes("alt-1 enter");
        wb.read_with(vcx, |wb, _| assert_eq!(wb.state.zoom(), 1.));
        // The arrows did not move the selection.
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.active(), CellRef::new(0, 0))
        });

        // The title bar: Save, and with nothing to undo straight on to
        // the search box, which takes the keyboard when pressed. The
        // Zoom dialog gave the keyboard back to the grid.
        vcx.simulate_keystrokes("f6 f6");
        assert_eq!(current(), ["Save"]);
        assert!(find("Undo").disabled && find("Redo").disabled);
        vcx.simulate_keystrokes("tab");
        assert_eq!(current(), ["Search"]);
        vcx.simulate_keystrokes("enter");
        assert!(vcx.update(|window, cx| wb.read(cx).search.focus.is_focused(window)));
        // Tab leaves the box for the buttons, Shift+F6 goes back a pane.
        vcx.simulate_keystrokes("tab");
        assert_eq!(current(), ["Save"]);
        vcx.simulate_keystrokes("shift-f6");
        assert_eq!(current(), ["Normal"]);
        vcx.simulate_keystrokes("shift-f6");
        assert!(current().is_empty());
        assert_eq!(wb.read_with(vcx, |wb, _| wb.root_focus()), RootFocus::Grid);
    }

    // Its title bar of caption buttons: Windows. A Linux test window is
    // decorated by the system, so has no bar of zcel's to reach.
    #[cfg(target_os = "windows")]
    #[gpui::test]
    fn f6_passes_through_the_ribbon_and_back_to_the_grid(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.simulate_keystrokes("f6 f6 f6");
        assert_eq!(
            wb.read_with(vcx, |wb, _| wb.root_focus()),
            RootFocus::Ribbon
        );
        assert_eq!(current(), ["Home"]);
        vcx.simulate_keystrokes("f6");
        assert_eq!(wb.read_with(vcx, |wb, _| wb.root_focus()), RootFocus::Grid);
        assert!(current().is_empty());
        // Back into it from the grid, and out to the title bar.
        vcx.simulate_keystrokes("shift-f6");
        assert_eq!(
            wb.read_with(vcx, |wb, _| wb.root_focus()),
            RootFocus::Ribbon
        );
        vcx.simulate_keystrokes("shift-f6");
        assert_eq!(current(), ["Save"]);
    }

    // These pass through zcel's title bar, which a Linux test window,
    // decorated by the system, does not have.
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    #[gpui::test]
    fn escape_a_click_or_any_other_key_gives_the_grid_the_keyboard_back(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.simulate_keystrokes("f6");
        assert_eq!(current(), ["Normal"]);
        vcx.simulate_keystrokes("escape");
        assert!(current().is_empty());

        // A letter leaves the bars and is typed into the cell.
        vcx.simulate_keystrokes("f6");
        vcx.simulate_input("7");
        assert!(current().iter().all(|c| c != "Normal"));
        vcx.simulate_keystrokes("enter");
        wb.read_with(vcx, |wb, _| {
            let input = wb.state.book.input(wb.state.sheet(), CellRef::new(0, 0));
            assert_eq!(input.as_deref(), Some("7"));
        });

        // With something to undo, the ring stops at Undo, and pressing
        // it undoes; with nothing left it moves on.
        vcx.simulate_keystrokes("f6 f6 tab");
        assert_eq!(current(), ["Undo"]);
        assert_eq!(find("Undo").role, Role::Button);
        vcx.simulate_keystrokes("enter");
        wb.read_with(vcx, |wb, _| {
            let input = wb.state.book.input(wb.state.sheet(), CellRef::new(0, 0));
            assert_eq!(input, None);
        });
        assert_eq!(current(), ["Redo"]);

        // F6 waits while a cell is being edited.
        vcx.simulate_keystrokes("escape");
        vcx.simulate_input("x");
        vcx.simulate_keystrokes("f6");
        assert!(wb.read_with(vcx, |wb, _| wb.state.editor().is_some()));
        assert_eq!(wb.read_with(vcx, |wb, _| wb.root_focus()), RootFocus::Entry);
    }
}
