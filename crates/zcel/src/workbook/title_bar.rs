//! The title bar zcel draws in place of the system's (`docs/design.md`,
//! 3.1 and 6.2 to 6.4): the app icon, the Quick Access buttons (Save,
//! Undo, Redo), the file name with its saved state, the search box, and
//! on Windows and Linux zcel's own Minimize, Maximize or Restore and
//! Close buttons.
//!
//! On Windows the system keeps the window's behaviour through the hit
//! test: the bar is a drag area (`HTCAPTION`: dragging, double-click to
//! maximize) and the three buttons are
//! the Min, Max and Close areas, which is what shows the snap layouts
//! over Maximize; the system carries out their clicks. The buttons and
//! the search box lie over the drag area and block it. Only the system
//! menu has to be asked for (`system_menu.rs`).
//!
//! On macOS the traffic lights and the menu bar stay the system's; the
//! bar leaves them their room and has no icon and no buttons of its own.
//! On Linux zcel asks for client-side decorations and draws the buttons
//! on the side and in the order the desktop sets; where the compositor
//! keeps its own title bar, zcel draws none and the search box sits at
//! the right end of the menu bar. Neither was run: both are written from
//! the gpui-pre source (`docs/design.md`, 6.3 and 6.4).

use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Bounds, Context, Corners, CursorStyle, Decorations, Div, Image, ImageFormat,
    MouseButton, MouseDownEvent, PathBuilder, Pixels, ResizeEdge, SharedString, Stateful,
    TitlebarOptions, Window, WindowButton, WindowControlArea, WindowDecorations, WindowOptions,
    canvas, div, img, point, prelude::*, px, size,
};

use super::a11y_shell::{Access, Press, on_press};
use super::chrome::{self, BarButton, icon};
use super::shell_keys::Control;
use super::tokens::{self, TokenStyle};
use super::{Redo, Save, Undo, Workbook, colors, menu};

/// Height of the bar.
pub(super) const TITLE_BAR_H: f32 = 48.;
/// The line along the top edge of the window, above the bar.
const EDGE_H: f32 = tokens::STROKE_THIN;
/// Side of the app icon, and how far it is from the left edge.
const APP_ICON: f32 = 16.;
const APP_ICON_LEFT: f32 = 16.;
/// Where the Quick Access buttons start, past the icon. (Excel's AutoSave
/// switch starts here; zcel has none.)
const QUICK_LEFT: f32 = 42.;
/// Side of a Quick Access button, and the gap between two.
const QUICK_BUTTON: f32 = 29.;
const QUICK_GAP: f32 = 1.;
/// The gap between the Quick Access buttons and the file name.
const TITLE_GAP: f32 = 14.;
/// The search box: its size, and how far below the bar's top it is.
const SEARCH_W: f32 = 342.;
const SEARCH_H: f32 = 32.;
const SEARCH_TOP: f32 = 8.;
/// The narrowest the search box gets before it is left out, and the room
/// kept between it and its neighbours.
const SEARCH_MIN_W: f32 = 120.;
const SEARCH_GAP: f32 = 16.;
/// Side of a caption button (the whole height of the bar) and of its
/// glyph.
const CAPTION: f32 = 48.;
const CAPTION_GLYPH: f32 = 10.;
/// Where the traffic lights are on macOS, and where the bar's content
/// starts beside them.
const TRAFFIC_LIGHTS: f32 = 16.;
const MAC_CONTENT_LEFT: f32 = 78.;
/// How far inside the window's edge a press resizes it, where zcel draws
/// the window's frame itself (Linux).
const RESIZE_EDGE: f32 = 4.;
const RESIZE_CORNER: f32 = 10.;

/// Whether the system's title bar is asked for instead of zcel's
/// (`ZCEL_SYSTEM_TITLE_BAR` in the environment), should zcel's misbehave
/// on some desktop.
fn system_title_bar() -> bool {
    std::env::var_os("ZCEL_SYSTEM_TITLE_BAR").is_some()
}

/// Asks the platform for a window whose title bar zcel draws: no caption
/// on Windows, a transparent title bar with the traffic lights on macOS,
/// client-side decorations on Linux.
pub(super) fn window_options(options: &mut WindowOptions) {
    let own = !system_title_bar();
    options.titlebar = Some(TitlebarOptions {
        title: Some("zcel".into()),
        appears_transparent: own,
        traffic_light_position: own.then(|| point(px(TRAFFIC_LIGHTS), px(TRAFFIC_LIGHTS))),
    });
    options.window_decorations = Some(if own {
        WindowDecorations::Client
    } else {
        WindowDecorations::Server
    });
}

/// Picks out the window's corners a part reaches from those that are
/// rounded (`Workbook::window_corners`): `corners.top().right()` is the
/// top-right one alone.
pub(super) trait CornerSides: Sized {
    fn top(self) -> Self;
    fn bottom(self) -> Self;
    fn left(self) -> Self;
    fn right(self) -> Self;
}

impl CornerSides for Corners<bool> {
    fn top(self) -> Self {
        Self {
            bottom_left: false,
            bottom_right: false,
            ..self
        }
    }
    fn bottom(self) -> Self {
        Self {
            top_left: false,
            top_right: false,
            ..self
        }
    }
    fn left(self) -> Self {
        Self {
            top_right: false,
            bottom_right: false,
            ..self
        }
    }
    fn right(self) -> Self {
        Self {
            top_left: false,
            bottom_left: false,
            ..self
        }
    }
}

/// All four corners, or none.
fn all_corners(all: bool) -> Corners<bool> {
    Corners {
        top_left: all,
        top_right: all,
        bottom_right: all,
        bottom_left: all,
    }
}

/// Who draws the window's title bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Chrome {
    /// zcel, with its own caption buttons: Windows, and Linux with
    /// client-side decorations.
    Own,
    /// zcel, beside the system's traffic lights: macOS.
    TrafficLights,
    /// The system: Linux where the compositor decorates the window, and
    /// anywhere with `ZCEL_SYSTEM_TITLE_BAR`.
    System,
}

impl Chrome {
    /// Who draws the title bar of `window`; `system` when the system's
    /// was asked for.
    fn of(window: &Window, system: bool) -> Self {
        if system {
            Self::System
        } else if cfg!(target_os = "macos") {
            Self::TrafficLights
        } else if cfg!(target_os = "windows") {
            Self::Own
        } else {
            match window.window_decorations() {
                Decorations::Server => Self::System,
                Decorations::Client { .. } => Self::Own,
            }
        }
    }

    /// The chrome a window starts with, before it is first drawn.
    fn at_first(system: bool) -> Self {
        if system {
            Self::System
        } else if cfg!(target_os = "macos") {
            Self::TrafficLights
        } else {
            Self::Own
        }
    }

    /// Height of the bar zcel draws, with the line above it.
    fn height(self) -> f32 {
        match self {
            Self::Own | Self::TrafficLights => EDGE_H + TITLE_BAR_H,
            Self::System => 0.,
        }
    }
}

/// What the bar says of the file after its name, as Excel does ("Saved
/// to this PC"). Excel shows nothing of unsaved changes there without
/// AutoSave; zcel says "Edited", as its window title has. A workbook
/// marked as final, or whose file is not to be written, is `read_only`.
pub(super) fn saved_state(
    has_file: bool,
    dirty: bool,
    saving: bool,
    read_only: bool,
) -> Option<&'static str> {
    if saving {
        Some("Saving\u{2026}")
    } else if dirty {
        Some("Edited")
    } else if read_only {
        Some("Read-Only")
    } else if has_file {
        Some(if cfg!(target_os = "macos") {
            "Saved to my Mac"
        } else {
            "Saved to this PC"
        })
    } else {
        None
    }
}

/// Where the parts of the bar go, in pixels from the window's left edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Layout {
    /// Where the app icon starts, when there is one.
    pub icon: Option<f32>,
    /// Where the Quick Access buttons start.
    pub quick: f32,
    /// Where the file name starts, and the room it has.
    pub title: (f32, f32),
    /// Where the search box starts and how wide it is, when it fits.
    pub search: Option<(f32, f32)>,
}

/// Lays the bar out in a window `width` wide. `lead` is where zcel's
/// content starts (past the traffic lights, or past caption buttons on
/// the left) and `trail` where the caption buttons on the right start;
/// `title_w` is the width of the file name and its state.
///
/// The search box is centred on the window when that leaves it clear of
/// the name and the buttons; otherwise it moves right and then narrows,
/// and below [`SEARCH_MIN_W`] it is left out. The name gets at most half
/// the room between the Quick Access buttons and the caption buttons.
pub(super) fn layout(width: f32, lead: f32, trail: f32, has_icon: bool, title_w: f32) -> Layout {
    let quick = if has_icon { lead + QUICK_LEFT } else { lead };
    let title_left = quick + 3. * QUICK_BUTTON + 2. * QUICK_GAP + TITLE_GAP;
    let room = (trail - SEARCH_GAP - title_left).max(0.);
    let title_w = title_w.min(room / 2.);
    let lo = title_left + title_w + SEARCH_GAP;
    let hi = trail - SEARCH_GAP;
    let left = ((width - SEARCH_W) / 2.).max(lo);
    let right = (left + SEARCH_W).min(hi);
    Layout {
        icon: has_icon.then_some(lead + APP_ICON_LEFT),
        quick,
        title: (title_left, title_w),
        search: (right - left >= SEARCH_MIN_W).then_some((left, right - left)),
    }
}

/// The edge of a window `size` a press at `at` resizes, within `edge`
/// pixels of its sides (`corner` of its corners).
pub(super) fn resize_edge(
    at: (f32, f32),
    size: (f32, f32),
    edge: f32,
    corner: f32,
) -> Option<ResizeEdge> {
    let (x, y) = at;
    let (w, h) = size;
    let near = |d: f32, by: f32| d < by;
    let (left, right) = (near(x, edge), near(w - x, edge));
    let (top, bottom) = (near(y, edge), near(h - y, edge));
    let (near_left, near_right) = (near(x, corner), near(w - x, corner));
    let (near_top, near_bottom) = (near(y, corner), near(h - y, corner));
    Some(if (top && near_left) || (left && near_top) {
        ResizeEdge::TopLeft
    } else if (top && near_right) || (right && near_top) {
        ResizeEdge::TopRight
    } else if (bottom && near_left) || (left && near_bottom) {
        ResizeEdge::BottomLeft
    } else if (bottom && near_right) || (right && near_bottom) {
        ResizeEdge::BottomRight
    } else if top {
        ResizeEdge::Top
    } else if bottom {
        ResizeEdge::Bottom
    } else if left {
        ResizeEdge::Left
    } else if right {
        ResizeEdge::Right
    } else {
        return None;
    })
}

/// The caption buttons on the left and on the right of the bar, in
/// order: the desktop's layout where it sets one (Linux), else Minimize,
/// Maximize, Close on the right. `allowed` leaves out what the
/// compositor does not offer.
pub(super) fn caption_buttons(
    desktop: Option<gpui::WindowButtonLayout>,
    allowed: impl Fn(WindowButton) -> bool,
) -> (Vec<WindowButton>, Vec<WindowButton>) {
    let (left, right) = match desktop {
        Some(layout) => (
            layout.left.into_iter().flatten().collect(),
            layout.right.into_iter().flatten().collect(),
        ),
        None => (
            Vec::new(),
            vec![
                WindowButton::Minimize,
                WindowButton::Maximize,
                WindowButton::Close,
            ],
        ),
    };
    let keep = |buttons: Vec<WindowButton>| buttons.into_iter().filter(|b| allowed(*b)).collect();
    (keep(left), keep(right))
}

/// What a press on a caption button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CaptionAction {
    Minimize,
    /// Maximizes the window, or on Linux and macOS, where the platform's
    /// zoom goes both ways, restores a maximized one.
    Zoom,
    /// Restores a maximized window on Windows, where GPUI's zoom only
    /// maximizes (`system_menu.rs`).
    Restore,
    Close,
}

/// What a press on `button` does in a window that is `maximized` or not.
pub(super) fn caption_action(button: WindowButton, maximized: bool) -> CaptionAction {
    match button {
        WindowButton::Minimize => CaptionAction::Minimize,
        WindowButton::Maximize if maximized && cfg!(target_os = "windows") => {
            CaptionAction::Restore
        }
        WindowButton::Maximize => CaptionAction::Zoom,
        WindowButton::Close => CaptionAction::Close,
    }
}

/// zcel's icon, as the title bar shows it.
fn app_icon() -> Arc<Image> {
    static ICON: OnceLock<Arc<Image>> = OnceLock::new();
    ICON.get_or_init(|| {
        let bytes = include_bytes!("../../../../assets/icon/hicolor/32.png");
        Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
    })
    .clone()
}

/// The title bar's state.
pub(super) struct TitleBarUi {
    /// The system's title bar was asked for (`ZCEL_SYSTEM_TITLE_BAR`),
    /// as the window opened.
    system: bool,
    /// Who draws the bar, as of the last frame.
    chrome: Chrome,
    /// Redraws the bar when the window becomes the active one or stops
    /// being it.
    activation: Option<gpui::Subscription>,
    /// A press on the bar that becomes a move of the window if the
    /// pointer moves (macOS and Linux; on Windows the system moves it).
    moving: bool,
    /// The window's corners are rounded, as of the last frame: zcel
    /// draws its frame and it is free (`Workbook::frames_window`).
    rounded: bool,
}

impl Default for TitleBarUi {
    fn default() -> Self {
        let system = system_title_bar();
        Self {
            system,
            chrome: Chrome::at_first(system),
            activation: None,
            moving: false,
            rounded: false,
        }
    }
}

impl Workbook {
    /// Height of the title bar zcel draws: none where the system draws
    /// the window's.
    pub(super) fn title_bar_height(&self) -> f32 {
        self.title_bar.chrome.height()
    }

    /// As the window is drawn: who draws its title bar now, and a watch
    /// on the window's activation, which the bar shows.
    pub(super) fn settle_title_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.title_bar.chrome = Chrome::of(window, self.title_bar.system);
        let rounded = self.frames_window(window);
        if rounded != self.title_bar.rounded {
            self.title_bar.rounded = rounded;
            // The compositor's blur, where there is one, follows them.
            let r = px(if rounded { tokens::RADIUS_XLARGE } else { 0. });
            window.set_client_corner_radii(Corners::all(r));
        }
        if self.title_bar.activation.is_none() {
            self.title_bar.activation =
                Some(cx.observe_window_activation(window, |_, _, cx| cx.notify()));
        }
    }

    /// Whether zcel draws the window's frame (Linux, client-side
    /// decorations) and the window is free: not tiled, maximized or
    /// full screen. Its edges resize it then, and its corners are
    /// rounded.
    fn frames_window(&self, window: &Window) -> bool {
        matches!(window.window_decorations(),
            Decorations::Client { tiling } if !tiling.is_tiled())
            && self.title_bar.chrome == Chrome::Own
            && cfg!(not(any(target_os = "windows", target_os = "macos")))
            && !window.is_maximized()
            && !window.is_fullscreen()
    }

    /// The window's corners that are rounded: all four where zcel draws
    /// its frame and the window is free, else none. The window is not
    /// inset, so a part that lies in a corner is rounded there itself
    /// (`TokenStyle::radius_window`), and the corner beyond it is left
    /// clear. A rounded element does not clip what it holds.
    pub(super) fn window_corners(&self) -> Corners<bool> {
        all_corners(self.title_bar.rounded)
    }

    /// The file's name and what the bar says of its state.
    fn title_text(&self) -> String {
        let name = format!(
            "{}{}{}",
            self.display_name(),
            self.window_number(),
            self.group_title()
        );
        // That a file is somebody else's matters more than changes to it.
        let locked = self.access.is_read_only();
        let read_only = locked || self.state.is_final();
        let edited = self.is_dirty() && !locked;
        match saved_state(self.path.is_some(), edited, self.saving, read_only) {
            Some(state) => format!("{name}  \u{2022}  {state}"),
            None => name,
        }
    }

    /// The caption buttons zcel draws, left and right.
    fn caption_layout(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> (Vec<WindowButton>, Vec<WindowButton>) {
        if self.title_bar.chrome != Chrome::Own {
            return (Vec::new(), Vec::new());
        }
        let controls = window.window_controls();
        caption_buttons(cx.button_layout(), |button| match button {
            WindowButton::Minimize => controls.minimize,
            WindowButton::Maximize => controls.maximize,
            WindowButton::Close => true,
        })
    }

    /// Where the parts of the bar are in this window.
    fn title_layout(&self, window: &Window, cx: &Context<Self>) -> Layout {
        let width = f32::from(window.viewport_size().width);
        let (left, right) = self.caption_layout(window, cx);
        let lead = match self.title_bar.chrome {
            // Full screen hides the traffic lights.
            Chrome::TrafficLights if !window.is_fullscreen() => MAC_CONTENT_LEFT,
            Chrome::TrafficLights => APP_ICON_LEFT,
            _ => left.len() as f32 * CAPTION,
        };
        let trail = width - right.len() as f32 * CAPTION;
        let title_w = chrome::text_width(window, cx, &self.title_text(), tokens::TYPE_BODY).ceil();
        let has_icon = self.title_bar.chrome == Chrome::Own;
        layout(width, lead, trail, has_icon, title_w)
    }

    /// The Quick Access buttons, left to right, each with its left edge,
    /// top and side in the window and whether it can be pressed: the
    /// ribbon's KeyTips number them from 1, as Excel's do. None where the
    /// system draws the title bar.
    pub(super) fn quick_access(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Vec<(Control, (f32, f32, f32), bool)> {
        if self.title_bar.chrome == Chrome::System {
            return Vec::new();
        }
        let lay = self.title_layout(window, cx);
        let top = (self.title_bar_height() + EDGE_H - QUICK_BUTTON) / 2.;
        [Control::Save, Control::Undo, Control::Redo]
            .into_iter()
            .enumerate()
            .map(|(i, control)| {
                let x = lay.quick + i as f32 * (QUICK_BUTTON + QUICK_GAP);
                (
                    control,
                    (x, top, QUICK_BUTTON),
                    self.control_enabled(control),
                )
            })
            .collect()
    }

    /// Presses a Quick Access button, as a click on it does.
    pub(super) fn press_quick(
        &mut self,
        control: Control,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.control_enabled(control) {
            return;
        }
        window.focus(&self.focus, cx);
        match control {
            Control::Save => window.dispatch_action(Box::new(Save), cx),
            Control::Undo => window.dispatch_action(Box::new(Undo), cx),
            Control::Redo => window.dispatch_action(Box::new(Redo), cx),
            _ => {}
        }
    }

    /// One of the Quick Access buttons: `action` is what it runs, as its
    /// menu item and its shortcut do.
    fn quick_button(
        &self,
        control: Control,
        (name, glyph): (&'static str, &'static str),
        action: impl gpui::Action + Clone,
        active: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let enabled = self.control_enabled(control);
        let color = if enabled && active {
            colors::fg2()
        } else {
            colors::fg_disabled()
        };
        let press: Press = Rc::new(move |this, window, cx| {
            window.focus(&this.focus, cx);
            window.dispatch_action(Box::new(action.clone()), cx);
        });
        // The ribbon's KeyTips number the buttons from 1 (`quick_access`).
        let key = match control {
            Control::Save => "Alt, 1",
            Control::Undo => "Alt, 2",
            _ => "Alt, 3",
        };
        let button = BarButton::new(
            Access::new(Role::Button, name).access_key(Some(key)),
            (QUICK_BUTTON, QUICK_BUTTON),
        )
        .enabled(enabled)
        .ring(self.ring_on(control));
        self.chrome_button(name, button, press, cx)
            .child(icon(glyph, tokens::ICON, color))
    }

    /// One of zcel's caption buttons. On Windows it is the system's
    /// button area of its kind, and the system carries out its click;
    /// elsewhere the click is zcel's. A screen reader's press does what
    /// the click does.
    fn caption_button(
        &self,
        button: WindowButton,
        active: bool,
        corners: Corners<bool>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let maximized = window.is_maximized();
        let (name, area) = match button {
            WindowButton::Minimize => ("Minimize", WindowControlArea::Min),
            WindowButton::Maximize if maximized => ("Restore", WindowControlArea::Max),
            WindowButton::Maximize => ("Maximize", WindowControlArea::Max),
            WindowButton::Close => ("Close", WindowControlArea::Close),
        };
        let press: Press = Rc::new(move |this, window, cx| {
            let action = caption_action(button, window.is_maximized());
            match action {
                CaptionAction::Minimize => window.minimize_window(),
                CaptionAction::Zoom => window.zoom_window(),
                #[cfg(target_os = "windows")]
                CaptionAction::Restore => super::system_menu::restore(window),
                #[cfg(not(target_os = "windows"))]
                CaptionAction::Restore => window.zoom_window(),
                CaptionAction::Close => this.close_window(window, cx),
            }
        });
        let close = button == WindowButton::Close;
        let el = Access::new(Role::Button, name).apply(div().id(name));
        let el = on_press(el, cx, press.clone())
            .w(px(CAPTION))
            .h(px(TITLE_BAR_H))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .occlude()
            // At an end of the bar the button lies in the window's
            // corner: its hover is rounded with it.
            .radius_window(corners)
            .text_color(if active {
                colors::fg1()
            } else {
                colors::fg_disabled()
            })
            .hover(move |d| {
                if close {
                    // White on the red in both themes.
                    d.bg(colors::caption_close_hover())
                        .text_color(gpui::rgba(tokens::GREY_100))
                } else {
                    d.bg(colors::caption_hover())
                }
            })
            .child(caption_glyph(button, maximized));
        if cfg!(target_os = "windows") {
            el.window_control_area(area)
        } else {
            el.on_click(
                cx.listener(move |this, _: &gpui::ClickEvent, window, cx| press(this, window, cx)),
            )
        }
    }

    /// The title bar, where zcel draws it: a title bar named as the
    /// window is, whose buttons are buttons and whose file name is a
    /// label.
    pub(super) fn render_title_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let chrome = self.title_bar.chrome;
        if chrome == Chrome::System {
            return None;
        }
        let active = window.is_window_active();
        let lay = self.title_layout(window, cx);
        let (left, right) = self.caption_layout(window, cx);
        let title = SharedString::from(self.title_text());
        // Where the dragging part starts: past the buttons on the left.
        let lead = left.len() as f32 * CAPTION;
        // The outermost button on each side lies in the window's corner.
        let corners = self.window_corners().top();
        let no_corners = all_corners(false);
        let last = right.len().saturating_sub(1);
        let left_buttons: Vec<_> = left
            .into_iter()
            .enumerate()
            .map(|(i, b)| {
                let at = if i == 0 { corners.left() } else { no_corners };
                self.caption_button(b, active, at, window, cx)
            })
            .collect();
        let right_buttons: Vec<_> = right
            .into_iter()
            .enumerate()
            .map(|(i, b)| {
                let at = if i == last {
                    corners.right()
                } else {
                    no_corners
                };
                self.caption_button(b, active, at, window, cx)
            })
            .collect();

        let quick = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(QUICK_GAP))
            .child(self.quick_button(Control::Save, ("Save", "save"), Save, active, cx))
            .child(self.quick_button(Control::Undo, ("Undo", "arrow_undo"), Undo, active, cx))
            .child(self.quick_button(Control::Redo, ("Redo", "arrow_redo"), Redo, active, cx));
        let name = Access::new(Role::Label, title.clone())
            .apply(div().id("title-text"))
            .ml(px(TITLE_GAP))
            .max_w(px(lay.title.1))
            .flex_none()
            .truncate()
            .text_color(if active {
                colors::fg1()
            } else {
                colors::fg_disabled()
            })
            .child(title);

        // The part that drags the window; what is pressed in it lies
        // over it.
        let drag = div()
            .id("title-drag")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .when_some(lay.icon, |d, _| {
                d.child(
                    img(app_icon())
                        .size(px(APP_ICON))
                        .flex_none()
                        .ml(px(APP_ICON_LEFT))
                        .mr(px(QUICK_LEFT - APP_ICON_LEFT - APP_ICON)),
                )
            })
            .when(lay.icon.is_none(), |d| d.pl(px(lay.quick - lead)))
            .child(quick)
            .child(name)
            .when_some(lay.search, |d, (x, width)| {
                d.child(
                    div()
                        .absolute()
                        .left(px(x - lead))
                        .top(px(SEARCH_TOP))
                        .child(self.render_search_box((width, SEARCH_H), window, cx)),
                )
            });
        // The system moves the window by the drag area; its menu on a
        // right click is asked for (see `system_menu.rs`).
        #[cfg(target_os = "windows")]
        let drag = drag
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_up(MouseButton::Right, |_, window, _| {
                super::system_menu::show_at_pointer(window);
            });
        #[cfg(not(target_os = "windows"))]
        let drag = self.moves_window(drag, chrome, cx);

        Some(
            Access::new(Role::TitleBar, self.window_title())
                .apply(div().id("title-bar"))
                .h(px(chrome.height()))
                .flex()
                .flex_none()
                .items_center()
                .bg(colors::bg4())
                .border_t_1()
                .border_color(colors::window_edge())
                .radius_window(corners)
                .type_body()
                .children(left_buttons)
                .child(drag)
                .children(right_buttons),
        )
    }

    /// Makes `bar` move the window where the system does not do it from
    /// a hit test: a press that the pointer then moves starts the move, a
    /// double click zooms the window as the system would, and on Linux a
    /// right click opens the window's menu.
    #[cfg_attr(target_os = "windows", allow(dead_code))]
    fn moves_window(
        &self,
        bar: Stateful<Div>,
        chrome: Chrome,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        bar.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, _| {
                if event.click_count >= 2 {
                    this.title_bar.moving = false;
                    if chrome == Chrome::TrafficLights {
                        // The system's setting says what a double click does.
                        window.titlebar_double_click();
                    } else {
                        window.zoom_window();
                    }
                } else {
                    this.title_bar.moving = true;
                }
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, _| this.title_bar.moving = false),
        )
        .on_mouse_move(cx.listener(|this, _, window, _| {
            if this.title_bar.moving {
                this.title_bar.moving = false;
                window.start_window_move();
            }
        }))
        .when(chrome == Chrome::Own, |d| {
            d.on_mouse_down(MouseButton::Right, |event, window, _| {
                window.show_window_menu(event.position);
            })
        })
    }

    /// Where the system keeps its title bar, the search box at the right
    /// end of the menu bar, or of the ribbon's tab strip when no menu bar
    /// is drawn. It lies over the bars and under the popups and dialogs,
    /// which it must not reach through.
    pub(super) fn system_bar_search(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // Without a menu bar it goes at the right end of the ribbon's tab
        // strip, when the tabs leave it room.
        let (row_top, row_h, room) = if self.title_bar.chrome != Chrome::System {
            None
        } else if menu::wants_menu_bar() {
            Some((0., menu::MENU_BAR_H, f32::MAX))
        } else {
            self.ribbon_strip_room(window, cx)
                .map(|(top, room)| (top, super::ribbon_view::TAB_STRIP_H, room))
        }?;
        let width = f32::from(window.viewport_size().width);
        let box_w = SEARCH_W.min(width / 3.);
        let box_h = tokens::CONTROL_H;
        (box_w >= SEARCH_MIN_W && box_w + 2. * tokens::SPACE_8 <= room).then(|| {
            div()
                .absolute()
                .top(px(row_top + ((row_h - box_h) / 2.).max(0.)))
                .right(px(tokens::SPACE_8))
                .type_body()
                .child(self.render_search_box((box_w, box_h), window, cx))
                .into_any_element()
        })
    }

    /// Where zcel draws the window's frame itself (Linux, client-side
    /// decorations), the edges that resize it, over everything else.
    pub(super) fn window_edges(&self, window: &Window) -> Option<AnyElement> {
        self.frames_window(window)
            .then(|| resize_edges().into_any_element())
    }
}

/// The strips along the window's edges that resize it, where no system
/// frame does: each shows the cursor of its edge and starts the resize
/// when pressed. The window has no shadow to put them in, so they lie
/// just inside its edge, over the outermost pixels of the bars.
fn resize_edges() -> Div {
    let strip = |edge: ResizeEdge| {
        let cursor = match edge {
            ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
            ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
            ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
            ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
        };
        div().absolute().occlude().cursor(cursor).on_mouse_down(
            MouseButton::Left,
            move |event, window, cx| {
                cx.stop_propagation();
                // The strips overlap at the corners: the press decides.
                let at = (f32::from(event.position.x), f32::from(event.position.y));
                let viewport = window.viewport_size();
                let size = (f32::from(viewport.width), f32::from(viewport.height));
                let edge = resize_edge(at, size, RESIZE_EDGE, RESIZE_CORNER).unwrap_or(edge);
                window.start_window_resize(edge);
            },
        )
    };
    let (thin, corner) = (px(RESIZE_EDGE), px(RESIZE_CORNER));
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(strip(ResizeEdge::Top).top_0().left_0().right_0().h(thin))
        .child(
            strip(ResizeEdge::Bottom)
                .bottom_0()
                .left_0()
                .right_0()
                .h(thin),
        )
        .child(strip(ResizeEdge::Left).top_0().bottom_0().left_0().w(thin))
        .child(
            strip(ResizeEdge::Right)
                .top_0()
                .bottom_0()
                .right_0()
                .w(thin),
        )
        .child(strip(ResizeEdge::TopLeft).top_0().left_0().size(corner))
        .child(strip(ResizeEdge::TopRight).top_0().right_0().size(corner))
        .child(
            strip(ResizeEdge::BottomLeft)
                .bottom_0()
                .left_0()
                .size(corner),
        )
        .child(
            strip(ResizeEdge::BottomRight)
                .bottom_0()
                .right_0()
                .size(corner),
        )
}

/// The glyph of a caption button: zcel's own strokes, one pixel wide, in
/// the button's text colour, so the look depends on no font.
fn caption_glyph(button: WindowButton, maximized: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, (), window, _| {
            let color = window.text_style().color;
            let line = px(tokens::STROKE_THIN);
            let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
            let bar = |x: f32, y: f32, w: f32, h: f32| {
                gpui::fill(Bounds::new(at(x, y), size(px(w), px(h))), color)
            };
            let side = CAPTION_GLYPH;
            // A square's four sides, from its top-left corner.
            let square = |x: f32, y: f32, s: f32| {
                [
                    bar(x, y, s, 1.),
                    bar(x, y + s - 1., s, 1.),
                    bar(x, y, 1., s),
                    bar(x + s - 1., y, 1., s),
                ]
            };
            match button {
                WindowButton::Minimize => window.paint_quad(bar(0., side / 2., side, 1.)),
                WindowButton::Maximize if !maximized => {
                    for quad in square(0., 0., side) {
                        window.paint_quad(quad);
                    }
                }
                // Restore: a square in front, and behind it the top and
                // right of another.
                WindowButton::Maximize => {
                    let s = side - 2.;
                    for quad in square(0., 2., s) {
                        window.paint_quad(quad);
                    }
                    window.paint_quad(bar(2., 0., s, 1.));
                    window.paint_quad(bar(side - 1., 0., 1., s));
                    window.paint_quad(bar(2., 0., 1., 2.));
                    window.paint_quad(bar(s, s - 1., 2., 1.));
                }
                WindowButton::Close => {
                    for (from, to) in [((0., 0.), (side, side)), ((side, 0.), (0., side))] {
                        let mut path = PathBuilder::stroke(line);
                        path.move_to(at(from.0, from.1));
                        path.line_to(at(to.0, to.1));
                        if let Ok(path) = path.build() {
                            window.paint_path(path, color);
                        }
                    }
                }
            }
        },
    )
    .size(px(CAPTION_GLYPH))
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    #[cfg(target_os = "windows")]
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    #[test]
    fn the_bar_is_laid_out_to_the_measurements() {
        // 1280 wide, three caption buttons at the right, an icon.
        let lay = layout(1280., 0., 1280. - 3. * CAPTION, true, 120.);
        assert_eq!(lay.icon, Some(16.));
        assert_eq!(lay.quick, 42.);
        // Three buttons of 29 a pixel apart, then 14 to the name.
        assert_eq!(lay.title, (42. + 89. + 14., 120.));
        // Centred on the window at its measured width.
        assert_eq!(lay.search, Some(((1280. - 342.) / 2., 342.)));
        assert_eq!((TITLE_BAR_H, CAPTION, QUICK_BUTTON), (48., 48., 29.));
        assert_eq!((SEARCH_W, SEARCH_H, SEARCH_TOP), (342., 32., 8.));
    }

    #[test]
    fn a_part_is_rounded_only_in_the_corners_it_reaches() {
        let all = all_corners(true);
        let only = |tl, tr, br, bl| Corners {
            top_left: tl,
            top_right: tr,
            bottom_right: br,
            bottom_left: bl,
        };
        // The title bar, the outermost caption buttons, the status bar.
        assert_eq!(all.top(), only(true, true, false, false));
        assert_eq!(all.top().left(), only(true, false, false, false));
        assert_eq!(all.top().right(), only(false, true, false, false));
        assert_eq!(all.bottom(), only(false, false, true, true));
        assert_eq!(all.bottom().left(), only(false, false, false, true));
        // A square window rounds nothing.
        assert_eq!(all_corners(false).top().right(), all_corners(false));
    }

    #[test]
    fn the_search_box_moves_aside_then_narrows_then_goes() {
        let trail = |width: f32| width - 3. * CAPTION;
        // A long name pushes it right of the centre, still whole.
        let lay = layout(1280., 0., trail(1280.), true, 400.);
        let (left, width) = lay.search.unwrap();
        assert_eq!(left, lay.title.0 + 400. + SEARCH_GAP);
        assert_eq!(width, SEARCH_W);
        // A narrow window: it ends before the buttons and narrows.
        let lay = layout(700., 0., trail(700.), true, 150.);
        let (left, width) = lay.search.unwrap();
        assert_eq!(left + width, trail(700.) - SEARCH_GAP);
        assert!((SEARCH_MIN_W..SEARCH_W).contains(&width));
        // The name never takes more than half the room.
        let lay = layout(700., 0., trail(700.), true, 5000.);
        assert_eq!(lay.title.1, (trail(700.) - SEARCH_GAP - lay.title.0) / 2.);
        assert!(lay.search.is_some());
        // Too narrow for a box of any use: none.
        let lay = layout(420., 0., trail(420.), true, 150.);
        assert_eq!(lay.search, None);
        // Beside the traffic lights there is no icon, and no buttons at
        // the right.
        let lay = layout(1280., MAC_CONTENT_LEFT, 1280., false, 100.);
        assert_eq!((lay.icon, lay.quick), (None, 78.));
        assert_eq!(lay.search, Some((469., 342.)));
    }

    #[test]
    fn the_bar_says_how_the_file_stands() {
        assert_eq!(saved_state(false, false, false, false), None);
        assert_eq!(saved_state(false, true, false, false), Some("Edited"));
        assert_eq!(saved_state(true, true, false, true), Some("Edited"));
        assert_eq!(saved_state(true, true, true, false), Some("Saving\u{2026}"));
        assert_eq!(saved_state(true, false, false, true), Some("Read-Only"));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(
            saved_state(true, false, false, false),
            Some("Saved to this PC")
        );
    }

    #[test]
    fn the_caption_buttons_follow_the_desktop() {
        use WindowButton::{Close, Maximize, Minimize};
        let all = |_: WindowButton| true;
        assert_eq!(
            caption_buttons(None, all),
            (vec![], vec![Minimize, Maximize, Close])
        );
        // GNOME's default: Close alone, at the right; elementary's: Close
        // at the left, Maximize at the right.
        let gnome = gpui::WindowButtonLayout {
            left: [None; 3],
            right: [Some(Close), None, None],
        };
        assert_eq!(caption_buttons(Some(gnome), all), (vec![], vec![Close]));
        let elementary = gpui::WindowButtonLayout {
            left: [Some(Close), None, None],
            right: [Some(Maximize), None, None],
        };
        assert_eq!(
            caption_buttons(Some(elementary), all),
            (vec![Close], vec![Maximize])
        );
        // A compositor that cannot minimize offers no such button.
        assert_eq!(
            caption_buttons(None, |b| b != Minimize),
            (vec![], vec![Maximize, Close])
        );
    }

    #[test]
    fn a_press_on_restore_restores_the_window() {
        use WindowButton::{Close, Maximize, Minimize};
        assert_eq!(caption_action(Maximize, false), CaptionAction::Zoom);
        // GPUI's zoom only maximizes on Windows: Restore is asked of the
        // window itself there.
        let restore = if cfg!(target_os = "windows") {
            CaptionAction::Restore
        } else {
            CaptionAction::Zoom
        };
        assert_eq!(caption_action(Maximize, true), restore);
        assert_eq!(caption_action(Minimize, true), CaptionAction::Minimize);
        assert_eq!(caption_action(Close, false), CaptionAction::Close);
    }

    #[test]
    fn a_press_near_the_edge_of_an_undecorated_window_resizes_it() {
        let edge = |x: f32, y: f32| resize_edge((x, y), (800., 600.), RESIZE_EDGE, RESIZE_CORNER);
        assert_eq!(edge(400., 1.), Some(ResizeEdge::Top));
        assert_eq!(edge(400., 598.), Some(ResizeEdge::Bottom));
        assert_eq!(edge(1., 300.), Some(ResizeEdge::Left));
        assert_eq!(edge(798., 300.), Some(ResizeEdge::Right));
        assert_eq!(edge(1., 1.), Some(ResizeEdge::TopLeft));
        // Along an edge, near its end, is the corner.
        assert_eq!(edge(8., 1.), Some(ResizeEdge::TopLeft));
        assert_eq!(edge(798., 592.), Some(ResizeEdge::BottomRight));
        assert_eq!(edge(795., 2.), Some(ResizeEdge::TopRight));
        assert_eq!(edge(2., 595.), Some(ResizeEdge::BottomLeft));
        assert_eq!(edge(400., 300.), None);
        assert_eq!(edge(8., 8.), None);
    }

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

    #[cfg(target_os = "windows")]
    fn find(name: &str) -> Access {
        seen::last_frame()
            .into_iter()
            .find(|a| a.label == name)
            .unwrap_or_else(|| panic!("nothing named {name:?}"))
    }

    // zcel draws this bar on Windows; a Linux test window is decorated by
    // the system, which leaves no bar of zcel's.
    #[cfg(target_os = "windows")]
    #[gpui::test]
    fn the_bar_names_the_file_and_its_buttons_follow_the_document(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let bar = seen::last_frame()
            .into_iter()
            .find(|a| a.role == Role::TitleBar)
            .expect("a title bar");
        assert_eq!(bar.label, "Untitled");
        assert_eq!(find("Untitled").role, Role::Label);
        for name in ["Save", "Minimize", "Maximize", "Close"] {
            let button = find(name);
            assert_eq!(button.role, Role::Button, "{name}");
            assert!(!button.disabled, "{name}");
        }
        // Nothing to undo or redo yet.
        assert!(find("Undo").disabled && find("Redo").disabled);
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.title_bar_height(), 49.);
            // Under the title bar, the ribbon's tabs and its band.
            assert_eq!(wb.grid_top() - wb.bar_height(), 49. + 30. + 100.);
        });

        // An edit: the bar says so, and Undo can be pressed.
        vcx.simulate_input("5");
        vcx.simulate_keystrokes("enter");
        assert_eq!(find("Untitled  \u{2022}  Edited").role, Role::Label);
        assert!(!find("Undo").disabled && find("Redo").disabled);

        // Pressing Undo, as a screen reader does, undoes; Redo comes on.
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| s.undo());
        });
        vcx.run_until_parked();
        assert!(find("Undo").disabled && !find("Redo").disabled);
    }

    #[gpui::test]
    fn under_the_systems_title_bar_the_search_box_stays_under_a_dialog(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update(vcx, |wb, cx| {
            wb.title_bar.system = true;
            cx.notify();
        });
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| wb.title_bar_height()), 0.);
        // The box is at the right end of the ribbon's tab strip. The click
        // is near its foot: in a test the dialog stays where its entrance
        // starts, 20 pixels low, its backdrop too.
        let at = vcx.update(|window, cx| {
            let (top, _) = wb.read(cx).ribbon_strip_room(window, cx).expect("room");
            let width = f32::from(window.viewport_size().width);
            point(
                px(width - tokens::SPACE_8 - SEARCH_W / 2.),
                px(top + super::super::ribbon_view::TAB_STRIP_H - 6.),
            )
        });
        let searching = |vcx: &mut VisualTestContext| {
            vcx.update(|window, cx| wb.read(cx).search.focus.is_focused(window))
        };
        // The test window is drawn anew on an event, not on a change of
        // state: a resize to its own size draws it.
        let redraw = |vcx: &mut VisualTestContext| {
            let size = vcx.update(|window, _| window.viewport_size());
            vcx.simulate_resize(size);
        };
        redraw(vcx);
        vcx.simulate_click(at, gpui::Modifiers::none());
        assert!(searching(vcx), "a click on the box searches");
        vcx.simulate_keystrokes("escape");
        assert!(!searching(vcx));

        // With a dialog open, the click does not reach the box.
        vcx.dispatch_action(crate::workbook::format_cells::FormatCells);
        assert!(wb.read_with(vcx, |wb, _| wb.is_modal()));
        redraw(vcx);
        vcx.simulate_click(at, gpui::Modifiers::none());
        assert!(!searching(vcx), "the box was reached through the dialog");
    }

    // zcel draws this bar on Windows; a Linux test window is decorated by
    // the system, which leaves no bar of zcel's.
    #[cfg(target_os = "windows")]
    #[gpui::test]
    fn save_waits_while_a_cell_is_edited_as_in_excel(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        assert!(!find("Save").disabled);
        vcx.simulate_input("5");
        assert!(find("Save").disabled);
        // A click on it leaves the entry as it is.
        let save = point(
            px(QUICK_LEFT + QUICK_BUTTON / 2.),
            px(EDGE_H + TITLE_BAR_H / 2.),
        );
        vcx.simulate_click(save, gpui::Modifiers::none());
        wb.read_with(vcx, |wb, _| {
            let entry = wb.state.editor().map(|e| e.buffer.text().to_owned());
            assert_eq!(entry.as_deref(), Some("5"));
        });
        vcx.simulate_keystrokes("enter");
        assert!(!find("Save").disabled);
    }
}
