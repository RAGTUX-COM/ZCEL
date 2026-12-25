//! Task panes docked at the right of the grid, as Excel docks them
//! (`docs/design.md`, 3.17): PivotTable Fields, Comments, the Watch
//! Window, Navigation, Selection, the Accessibility Assistant, Alt Text,
//! Workbook Performance, Clipboard, Workbook Links, Format Shape and,
//! once the chart's options move into it, Format Chart Area.
//! The grid, its scroll
//! bar and the sheet-tab bar end where the dock begins, so a pane covers
//! nothing. A pane has a title row with a Close button, and its edge
//! facing the grid resizes it, by the pointer or, with the keyboard on
//! it, by the arrow keys. With several panes open Excel shows one at a
//! time and a rail of tabs at the far right to choose among them, in the
//! order they were opened; so does this.
//!
//! Which panes are open, which is shown and how wide each is ([`Dock`])
//! is plain data, tested without a window. A width the user gave a pane
//! is kept for the session, for every window. F6 reaches the pane from
//! the grid (`shell_keys.rs`), and Escape gives the grid the keyboard
//! back.
//!
//! A pane's own controls are made with the dialogs' (`dialog.rs`), on a
//! surface that shares their keyboard: [`Workbook::task_pane`] gives the
//! surface with the title row, and the pane adds its body.

use std::rc::Rc;
use std::sync::Mutex;

use gpui::accesskit::Role;
use gpui::{
    Context, CursorStyle, Div, ElementId, FocusHandle, MouseButton, MouseDownEvent, MouseMoveEvent,
    ScrollHandle, Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::{CellRef, SheetId, TextBuffer};

use super::a11y_shell::{Access, Press};
use super::access_pane::AccessUi;
use super::chrome::icon;
use super::controls::{self, Button};
use super::dialog::{self, Adjust, Extra};
use super::dialog_keys::Kind;
use super::navigation::NavUi;
use super::performance_pane::PerformanceUi;
use super::tokens::{self, TokenStyle};
use super::{Cancel, Drag, Workbook, colors};

actions!(zcel, [ShowComments]);

/// The rail of tabs shown while several panes are open, and a tab of it.
pub(super) const RAIL_W: f32 = 40.;
const RAIL_TAB: f32 = 40.;
/// The least a pane is wide, and the least it leaves the sheet. Excel's
/// limits were not measured; these keep a pane's controls and a few
/// columns in view.
pub(super) const MIN_W: f32 = 200.;
pub(super) const MIN_SHEET: f32 = 240.;
/// How far an arrow key moves the pane's edge.
const KEY_STEP: f32 = 16.;
/// The zone at the pane's edge that takes the pointer to resize it.
const EDGE_W: f32 = 5.;
/// The title row (3.14): its height and the room over it, where the
/// title starts, its buttons, and how far Close is from the pane's edge.
const HEADER_H: f32 = 28.;
const HEADER_TOP: f32 = 4.;
const TITLE_X: f32 = 11.;
const HEADER_BUTTON: f32 = 24.;
const CLOSE_RIGHT: f32 = 9.;
/// How far a pane's body is from its sides.
pub(super) const BODY_INSET: f32 = 8.;
const CONTEXT: &str = "TaskPane";

/// A pane that docks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PaneId {
    PivotFields,
    FormatChart,
    Comments,
    WatchWindow,
    Navigation,
    Selection,
    Accessibility,
    AltText,
    Performance,
    Clipboard,
    WorkbookLinks,
    FormatShape,
}

impl PaneId {
    pub(super) const ALL: [PaneId; 12] = [
        Self::PivotFields,
        Self::FormatChart,
        Self::Comments,
        Self::WatchWindow,
        Self::Navigation,
        Self::Selection,
        Self::Accessibility,
        Self::AltText,
        Self::Performance,
        Self::Clipboard,
        Self::WorkbookLinks,
        Self::FormatShape,
    ];

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::PivotFields => "PivotTable Fields",
            Self::FormatChart => "Format Chart Area",
            Self::Comments => "Comments",
            Self::WatchWindow => "Watch Window",
            Self::Navigation => "Navigation",
            Self::Selection => "Selection",
            Self::Accessibility => "Accessibility Assistant",
            Self::AltText => "Alt Text",
            Self::Performance => "Workbook Performance",
            Self::Clipboard => "Clipboard",
            Self::WorkbookLinks => "Workbook Links",
            Self::FormatShape => "Format Shape",
        }
    }

    /// The icon of its tab on the rail.
    fn icon(self) -> &'static str {
        match self {
            Self::PivotFields => "table_settings",
            Self::FormatChart => "paint_brush",
            Self::Comments => "comment_multiple",
            Self::WatchWindow => "glasses",
            Self::Navigation => "panel_left",
            Self::Selection => "panel_right",
            Self::Accessibility => "accessibility_checkmark",
            Self::AltText => "image_alt_text",
            Self::Performance => "table",
            Self::Clipboard => "clipboard_paste",
            Self::WorkbookLinks => "link_multiple",
            Self::FormatShape => "shapes",
        }
    }

    /// The width it opens at: Excel's, as measured. Excel's Watch Window
    /// is no pane, so its width here is zcel's: room for its six columns.
    /// Those of the panes of Review's checks and of Alt Text are zcel's
    /// too: Excel's were not measured.
    pub(super) fn default_width(self) -> f32 {
        match self {
            Self::PivotFields => 350.,
            Self::FormatChart | Self::FormatShape => 285.,
            Self::Comments => 320.,
            Self::WatchWindow => 460.,
            Self::Navigation => 341.,
            Self::Selection => 285.,
            Self::Accessibility | Self::AltText | Self::Performance | Self::WorkbookLinks => 320.,
            Self::Clipboard => 265.,
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|p| *p == self).unwrap_or(0)
    }

    /// The pane a word names: its title in lower case without spaces
    /// (`comments`), as the debug start-up check `ZCEL_TASK_PANE` gives
    /// it.
    pub(super) fn from_word(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|p| p.title().replace(' ', "").eq_ignore_ascii_case(word.trim()))
    }
}

/// The widths the user gave the panes in this run, for every window.
static SESSION_WIDTHS: Mutex<[Option<f32>; 12]> = Mutex::new([None; 12]);

fn session_width(pane: PaneId) -> Option<f32> {
    // Tests have Excel's widths, whatever another test dragged.
    if cfg!(test) {
        return None;
    }
    SESSION_WIDTHS.lock().unwrap_or_else(|e| e.into_inner())[pane.index()]
}

fn keep_session_width(pane: PaneId, width: f32) {
    if cfg!(not(test)) {
        SESSION_WIDTHS.lock().unwrap_or_else(|e| e.into_inner())[pane.index()] = Some(width);
    }
}

/// The dock of one window: the panes open, in the order they were
/// opened, the one shown, and each pane's width.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Dock {
    open: Vec<PaneId>,
    shown: Option<PaneId>,
    widths: [f32; 12],
}

impl Default for Dock {
    fn default() -> Self {
        Self {
            open: Vec::new(),
            shown: None,
            widths: PaneId::ALL.map(|p| session_width(p).unwrap_or(p.default_width())),
        }
    }
}

impl Dock {
    /// Opens `pane`, or shows it when it is open behind another.
    pub(super) fn open(&mut self, pane: PaneId) {
        if !self.open.contains(&pane) {
            self.open.push(pane);
        }
        self.shown = Some(pane);
    }

    /// Closes `pane`. The pane opened last of those left is shown.
    pub(super) fn close(&mut self, pane: PaneId) {
        self.open.retain(|p| *p != pane);
        if self.shown == Some(pane) {
            self.shown = self.open.last().copied();
        }
    }

    /// Shows `pane`, if it is open.
    pub(super) fn show(&mut self, pane: PaneId) {
        if self.open.contains(&pane) {
            self.shown = Some(pane);
        }
    }

    pub(super) fn is_open(&self, pane: PaneId) -> bool {
        self.open.contains(&pane)
    }

    pub(super) fn shown(&self) -> Option<PaneId> {
        self.shown
    }

    /// The panes open, in the order of their tabs.
    pub(super) fn panes(&self) -> &[PaneId] {
        &self.open
    }

    /// The rail's width: it is there while several panes are open.
    pub(super) fn rail(&self) -> f32 {
        if self.open.len() > 1 { RAIL_W } else { 0. }
    }

    /// The width of the pane shown in a window `window` wide: the width
    /// it was given, within what the window allows.
    pub(super) fn pane_width(&self, window: f32) -> f32 {
        self.shown.map_or(0., |pane| {
            fit(self.widths[pane.index()], window, self.rail())
        })
    }

    /// What the dock takes of a window `window` wide: the pane shown and
    /// the rail. Nothing while no pane is open.
    pub(super) fn width(&self, window: f32) -> f32 {
        if self.shown.is_none() {
            return 0.;
        }
        self.pane_width(window) + self.rail()
    }

    /// Makes the pane shown `width` wide, within what a window `window`
    /// wide allows. The width is the pane's for the session.
    pub(super) fn set_width(&mut self, width: f32, window: f32) {
        if let Some(pane) = self.shown {
            let width = fit(width, window, self.rail());
            self.widths[pane.index()] = width;
            keep_session_width(pane, width);
        }
    }

    /// Puts the pane's edge under the pointer at `x` in a window
    /// `window` wide.
    pub(super) fn drag_edge_to(&mut self, x: f32, window: f32) {
        self.set_width(window - x - self.rail(), window);
    }

    /// Steps the pane's width by a key: wider with `wider`.
    pub(super) fn step_width(&mut self, wider: bool, window: f32) {
        let by = if wider { KEY_STEP } else { -KEY_STEP };
        self.set_width(self.pane_width(window) + by, window);
    }
}

/// `width` for a pane in a window `window` wide beside a rail `rail`
/// wide: no less than a pane needs, and leaving the sheet its least
/// where the window has it.
fn fit(width: f32, window: f32, rail: f32) -> f32 {
    let most = (window - MIN_SHEET - rail).max(MIN_W);
    width.clamp(MIN_W, most)
}

/// The dock of one window and what its panes hold.
pub(super) struct DockUi {
    pub(super) dock: Dock,
    /// The focus of a pane that has no other (Comments, Format Chart
    /// Area); PivotTable Fields has its own, with its search box.
    pub(super) focus: FocusHandle,
    /// A pane had the keyboard when the window was last drawn.
    pub(super) had_keyboard: bool,
    /// F6 has just reached the pane: the ring starts on its first
    /// control.
    pub(super) entering: bool,
    pub(super) scroll: ScrollHandle,
    /// The Comments pane: the reply being typed, and the thread it is
    /// for.
    pub(super) reply: TextBuffer,
    pub(super) reply_at: Option<CellRef>,
    /// The Watch Window: the row chosen.
    pub(super) watch: Option<(SheetId, CellRef)>,
    pub(super) nav: NavUi,
    pub(super) objects: super::selection_pane::ObjectsUi,
    pub(super) access: AccessUi,
    pub(super) performance: PerformanceUi,
    pub(super) format: super::format_pane::FormatUi,
}

impl DockUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dock: Dock::default(),
            focus: cx.focus_handle(),
            had_keyboard: false,
            entering: false,
            scroll: ScrollHandle::new(),
            reply: TextBuffer::default(),
            reply_at: None,
            watch: None,
            nav: NavUi::new(cx),
            objects: Default::default(),
            access: AccessUi::default(),
            performance: PerformanceUi::default(),
            format: Default::default(),
        }
    }
}

/// The body of a pane under its title row: it scrolls, 8 from the pane's
/// sides.
pub(super) fn body(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(BODY_INSET))
        .pb(px(BODY_INSET))
        .flex()
        .flex_col()
}

/// A button of a pane the keyboard stops at, by an id of its own: `el`
/// styled and wired; the caller gives it its picture or its text.
pub(super) fn button(
    id: impl Into<ElementId>,
    access: Access,
    look: Button,
    cx: &mut Context<Workbook>,
    press: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let id = id.into();
    let press: Press = Rc::new(press);
    let (focused, stop) =
        dialog::stop_with(&id, Kind::Button, false, press.clone(), Extra::default());
    let el = access.current(focused).apply(div().id(id));
    controls::button(dialog::pressed(el, &stop, cx, press), look, focused, false)
}

/// The sheet beside the dock: the grid over the sheet-tab bar at the
/// left, taking what the dock leaves, and the pane at the right.
pub(super) fn beside(
    grid: impl IntoElement,
    tabs: impl IntoElement,
    pane: Option<impl IntoElement>,
) -> Div {
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .child(grid)
                .child(tabs),
        )
        .children(pane)
}

impl Workbook {
    pub(super) fn task_pane_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ShowComments, window, cx| {
            this.toggle_task_pane(PaneId::Comments, window, cx);
        }))
    }

    /// The width the sheet has: the window's less the dock's.
    pub(super) fn sheet_width(&self, window: &Window) -> f32 {
        let width = f32::from(window.viewport_size().width);
        width - self.task_panes.dock.width(width)
    }

    /// Whether `pane` is open in the dock.
    pub(super) fn task_pane_open(&self, pane: PaneId) -> bool {
        self.task_panes.dock.is_open(pane)
    }

    /// Whether a pane is shown, for F6 to stop at.
    pub(super) fn has_task_pane(&self) -> bool {
        self.task_panes.dock.shown().is_some()
    }

    /// The focus handle the pane shown takes the keyboard by.
    pub(super) fn task_pane_focus(&self) -> &FocusHandle {
        match self.task_panes.dock.shown() {
            Some(PaneId::PivotFields) => &self.pivots.pane.focus,
            Some(PaneId::Navigation) => &self.task_panes.nav.focus,
            _ => &self.task_panes.focus,
        }
    }

    /// Whether the pane shown has the keyboard.
    pub(super) fn task_pane_has_keyboard(&self, window: &Window) -> bool {
        self.has_task_pane() && self.task_pane_focus().is_focused(window)
    }

    /// Opens `pane` in the dock and gives it the keyboard. PivotTable
    /// Fields opens by itself, with the selection (`pivot_fields.rs`);
    /// this one is for the others.
    pub(super) fn open_task_pane(
        &mut self,
        pane: PaneId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_modal() {
            return;
        }
        self.task_panes.dock.open(pane);
        self.focus_task_pane(window, cx);
    }

    /// Closes `pane`; the grid has the keyboard again.
    pub(super) fn close_task_pane(
        &mut self,
        pane: PaneId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if pane == PaneId::PivotFields {
            // It stays closed until Field List shows it again.
            self.field_list_closed();
        }
        self.task_panes.dock.close(pane);
        if pane == PaneId::Comments {
            self.task_panes.reply_at = None;
        }
        self.dialog_keys.enter_field();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Opens `pane`, or closes it when it is the one shown.
    pub(super) fn toggle_task_pane(
        &mut self,
        pane: PaneId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.task_panes.dock.shown() == Some(pane) {
            self.close_task_pane(pane, window, cx);
        } else {
            self.open_task_pane(pane, window, cx);
        }
    }

    /// Gives the pane shown the keyboard, the ring on its first control
    /// (F6, and a pane just opened).
    pub(super) fn focus_task_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_task_pane() {
            return;
        }
        self.task_panes.entering = true;
        let focus = self.task_pane_focus().clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Chooses a tab of the rail.
    pub(super) fn show_task_pane(
        &mut self,
        pane: PaneId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.task_panes.dock.show(pane);
        self.focus_task_pane(window, cx);
    }

    /// Brings the dock in step with what opens and closes by itself,
    /// before the frame is laid out: PivotTable Fields is in the dock
    /// while the active cell is in a pivot table. Where the keyboard goes
    /// is `keyboard.rs`'s, but a pane that went from under it, or that
    /// PivotTable Fields came over, leaves it to the grid.
    pub(super) fn sync_dock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let had = self.task_pane_has_keyboard(window);
        self.sync_fields_pane();
        if had && !self.task_pane_has_keyboard(window) {
            window.focus(&self.focus, cx);
        }
    }

    /// The pointer moved while the pane's edge is dragged. True if it
    /// was.
    pub(super) fn drag_dock(
        &mut self,
        event: &MouseMoveEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.drag != Drag::Dock {
            return false;
        }
        let width = f32::from(window.viewport_size().width);
        self.task_panes
            .dock
            .drag_edge_to(f32::from(event.position.x), width);
        cx.notify();
        true
    }

    /// The pane `pane` as a surface with its title row, for the pane to
    /// add its body to (see [`body`]); `focus` is what gives it the
    /// keyboard. Make the body's controls first: Tab takes them in the
    /// order they are made, and the title row's come after them. `first`
    /// is the control the ring starts on when F6 reaches the pane, the
    /// Close button when there is none.
    pub(super) fn task_pane(
        &mut self,
        pane: PaneId,
        focus: &FocusHandle,
        first: Option<ElementId>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let window_w = f32::from(window.viewport_size().width);
        let dock = &self.task_panes.dock;
        let (pane_w, rail_w) = (dock.pane_width(window_w), dock.rail());
        let close_id = ElementId::from("task-pane-close");
        let close = button(
            close_id.clone(),
            Access::new(Role::Button, "Close pane"),
            Button::Subtle { on: false },
            cx,
            move |this, window, cx| this.close_task_pane(pane, window, cx),
        )
        .size(px(HEADER_BUTTON))
        .child(icon("dismiss", tokens::ICON, colors::fg2()));
        let title = self.pane_title(pane);
        let header = Access::new(Role::TitleBar, title)
            .apply(div().id("task-pane-header"))
            .mt(px(HEADER_TOP))
            .h(px(HEADER_H))
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .pl(px(TITLE_X))
            .pr(px(CLOSE_RIGHT))
            .child(
                Access::new(Role::Heading, title)
                    .apply(div().id("task-pane-title"))
                    .truncate()
                    .type_style(tokens::TYPE_PANE_TITLE)
                    .child(title),
            )
            .child(close);
        // The rail: a tab for each pane open, the one shown chosen.
        let panes: Vec<PaneId> = dock.panes().to_vec();
        let rail = (rail_w > 0.).then(|| {
            let count = panes.len();
            let tabs: Vec<Stateful<Div>> = panes
                .into_iter()
                .enumerate()
                .map(|(i, other)| {
                    let chosen = other == pane;
                    let access = Access::new(Role::Tab, self.pane_title(other))
                        .selected(chosen)
                        .place(i, count);
                    let color = colors::fg2();
                    button(
                        ("task-pane-tab", i),
                        access,
                        Button::Subtle { on: chosen },
                        cx,
                        move |this, window, cx| this.show_task_pane(other, window, cx),
                    )
                    .size(px(RAIL_TAB))
                    .child(icon(other.icon(), tokens::ICON, color))
                })
                .collect();
            Access::new(Role::TabList, "Pane Tabs")
                .apply(div().id("task-pane-rail"))
                .absolute()
                .top_0()
                .right_0()
                .bottom_0()
                .w(px(RAIL_W))
                .flex()
                .flex_col()
                .bg(colors::bg1())
                .children(tabs)
        });
        // The edge: dragged, or stepped by the arrows with the ring on
        // it.
        let edge_id = ElementId::from("task-pane-edge");
        let adjust: Adjust = Rc::new(move |this, wider, window, cx| {
            let window_w = f32::from(window.viewport_size().width);
            this.task_panes.dock.step_width(wider, window_w);
            cx.notify();
        });
        let nothing: Press = Rc::new(|_, _, _| {});
        let extra = Extra {
            access: None,
            adjust: Some(adjust),
        };
        let (on_edge, _) = dialog::stop_with(&edge_id, Kind::Slider, false, nothing, extra);
        let edge = Access::new(Role::Slider, "Pane width")
            .value(format!("{pane_w:.0}"))
            .current(on_edge)
            .apply(div().id(edge_id))
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(-1.))
            .w(px(EDGE_W))
            .cursor(CursorStyle::ResizeColumn)
            .when(on_edge, |d| d.bg(colors::stroke_focus()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.drag = Drag::Dock;
                    cx.notify();
                }),
            );
        if std::mem::take(&mut self.task_panes.entering) {
            self.dialog_keys.start_on(first.unwrap_or(close_id));
            // Drawn again, with the ring where it now is.
            let this = cx.entity();
            cx.defer(move |cx| this.update(cx, |_, cx| cx.notify()));
        }
        let surface = dialog::surface(("task-pane", pane.index()), cx)
            .key_context(CONTEXT)
            .track_focus(focus);
        Access::new(Role::Pane, self.pane_title(pane))
            .apply(surface)
            .relative()
            .w(px(pane_w + rail_w))
            .h_full()
            .flex()
            .flex_none()
            .flex_col()
            .pr(px(rail_w))
            .bg(colors::bg_pane())
            .border_l_1()
            .border_color(colors::stroke1())
            .text_color(colors::fg1())
            .type_body()
            .occlude()
            .child(header)
            .children(rail)
            .child(edge)
            // A press in the pane gives it the keyboard.
            .on_mouse_down(MouseButton::Left, {
                let focus = focus.clone();
                move |_, window, cx| window.focus(&focus, cx)
            })
    }

    /// The pane shown. This file draws Format Chart Area whole, whose
    /// frame is here for the chart's options to move into. Comments is
    /// in `comments_pane.rs`, PivotTable Fields in `pivot_fields.rs`, the
    /// Watch Window in `watch_window.rs`, Navigation in `navigation.rs`,
    /// the Accessibility Assistant and Alt Text in `access_pane.rs`,
    /// Workbook Performance in `performance_pane.rs`, Clipboard in
    /// `office_clipboard.rs`, and Format Shape in `format_pane.rs`.
    pub(super) fn render_task_pane(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        match self.task_panes.dock.shown()? {
            PaneId::PivotFields => Some(self.render_fields_pane(window, cx)),
            PaneId::Comments => Some(self.render_comments_pane(window, cx)),
            PaneId::WatchWindow => Some(self.render_watch_window(window, cx)),
            PaneId::Navigation => Some(self.render_navigation(window, cx)),
            PaneId::Selection => Some(self.render_selection_pane(window, cx)),
            PaneId::Accessibility => Some(self.render_access_pane(window, cx)),
            PaneId::AltText => Some(self.render_alt_text_pane(window, cx)),
            PaneId::Performance => Some(self.render_performance_pane(window, cx)),
            PaneId::WorkbookLinks => Some(self.render_links_pane(window, cx)),
            PaneId::Clipboard => Some(self.render_office_clipboard(window, cx)),
            PaneId::FormatShape => Some(self.render_format_pane(window, cx)),
            PaneId::FormatChart => {
                let focus = self.task_panes.focus.clone();
                let pane = self
                    .task_pane(PaneId::FormatChart, &focus, None, window, cx)
                    .child(body("format-chart-body"))
                    .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                        this.leave_task_pane(window, cx);
                    }));
                Some(pane)
            }
        }
    }

    /// Escape in a pane: the grid has the keyboard, the pane stays.
    pub(super) fn leave_task_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog_keys.enter_field();
        self.task_panes.reply_at = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
