//! The ribbon in the window: the tab strip and the band of commands,
//! drawn from `crate::ribbon` (what the tabs hold, what each control
//! shows for the selection, and how the groups fold to the width).
//!
//! Each frame reads the facts, fits the selected tab to the window and
//! draws every control where `fold::fit` put it; a press, from the
//! pointer, the keyboard or a screen reader, finds the control again by
//! its id and runs its action or opens its menu through `menu.rs`.
//! Sizes are those measured in `docs/design.md`, sections 3.2 and 3.3.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui::accesskit::{HasPopup, Role};
use gpui::{
    Action, AnyElement, App, Context, Div, ElementId, FocusHandle, Keystroke, Menu, MenuItem,
    MouseButton, MouseDownEvent, Pixels, Point, Rgba, SharedString, Stateful, Window, actions,
    canvas, div, point, prelude::*, px, svg,
};

use super::a11y_shell::{Access, Press, on_expand, on_press, on_set_text};
use super::controls::{self, Button, Glyph};
use super::text_input::{Surface, TextTarget};
use super::{Cancel, Confirm, MoveDown, TabNext, Workbook, cell_styles, colors, menu, settings};
use crate::icons;
use crate::ribbon::content;
use crate::ribbon::display::{Display, Mode};
use crate::ribbon::facts::Facts;
use crate::ribbon::fold::{self, GroupLayout, Layout, Measure, Metrics, Placed, Rect, Stage};
use crate::ribbon::keytips::{self, KeyTips, Legacy, LegacyOutcome, Level};
use crate::ribbon::model::{Control, ControlState, Form, Group, Icon, Kind, Run, Tab};
use crate::ribbon::tabs::Tabs;
use crate::ribbon::typing;
use crate::state::SlicerMeasure;
use crate::workbook::tokens::{self, TokenStyle, TypeStyle};
use zcel_core::{FontFamily, FontSize, NumberFormat, TextBuffer};

actions!(
    zcel,
    [
        /// Gives the ribbon the keyboard, or takes it back (F6, F10, Alt).
        FocusRibbon,
        /// Collapses the ribbon to its tabs, or shows it again (Ctrl+F1).
        ToggleRibbon,
        RibbonAlwaysShow,
        RibbonTabsOnly,
        RibbonFullScreen,
    ]
);

/// The height of the tab strip.
pub(super) const TAB_STRIP_H: f32 = 30.;
/// The height of the band: the card the groups stand on.
pub(super) const BODY_H: f32 = 100.;
/// The line full-screen mode leaves at the window's top edge.
pub(super) const EDGE_H: f32 = 4.;
/// The card's distance from the window's left and right edges.
const CARD_X: f32 = tokens::SPACE_8;
/// The card's padding above and below the groups.
const BODY_PAD: f32 = tokens::SPACE_2;
/// The room the Ribbon Display Options button takes of the card. In an
/// Excel started with no workbook, which shows no Copilot card, the
/// groups' band ends 42.9 px before the window's outer edge: 7 of the
/// window's unseen border, 8 of margin and 28 of this room. With the
/// margins and the slack that is 49 px of the window's width beside the
/// groups, in Excel and here.
const OPTIONS_ROOM: f32 = 28.;
const OPTIONS_W: f32 = 20.;
/// Excel takes a fold step when the groups come this near the room's end.
const FOLD_SLACK: f32 = 36. / 7.;
/// A tab is its text and this much at each side; tabs start this far in
/// and stand this far apart.
const TAB_PAD: f32 = 8.5;
const TABS_X: f32 = tokens::SPACE_4;
const TAB_GAP: f32 = 1.;
/// The top of the selected tab's underline, and of a group's label.
const UNDERLINE_Y: f32 = 25.;
const LABEL_Y: f32 = 80.;
/// A large control's icon and a small one's.
const LARGE_ICON: f32 = 32.;
const SMALL_ICON: f32 = tokens::ICON;
/// The arrow of a menu: its box, and the part of a split button or of a
/// combo box that holds it.
const CHEVRON: f32 = 8.;
/// The arrow's half of a small split button, beside an icon alone and
/// beside a label; the arrow's part of a combo box; a check box's side
/// (`docs/design.md`, section 3.3).
const SPLIT_ARROW: f32 = 15.;
const SPLIT_ARROW_WIDE: f32 = 24.;
const COMBO_ARROW: f32 = 13.;
const CHECK_BOX: f32 = 13.;
/// The top half of a large split button, which runs its command.
const LARGE_TOP: f32 = 41.;
/// What a folded group's popup adds around the group.
const POPUP_PAD: f32 = tokens::SPACE_4;
/// A KeyTip's badge: its height, and where it sits on what it names.
const BADGE_H: f32 = 19.;
const BADGE_PAD: f32 = 4.5;
const BADGE_MIN_W: f32 = 15.;
/// The width of the box a badge is centred in.
const BADGE_ROOM: f32 = 60.;
/// A badge of the backstage view's navigation begins this far into
/// its item.
const FILE_BADGE_X: f32 = 24.;
/// A tab's badge begins this far above the strip's lower edge.
const TAB_BADGE_UP: f32 = 4.;
/// A small control's badge begins this far right of the control.
const SMALL_BADGE_X: f32 = 12.;
/// The badges of the lowest row are centred this far under the
/// controls' lower edge.
const LOW_BADGE_DOWN: f32 = 1.7;
/// The menus this file opens say who opened them by these names.
const OPTIONS_MENU: &str = "ribbon.options";
const MISSING: &str = "Not available in zcel yet";
/// An arrow that scrolls the groups, at an end of the band.
const SCROLL_ARROW_W: f32 = 24.;
/// The galleries drawn with previews in the ribbon.
const PIVOT_STYLES: &str = "pivot_design.pivottable_styles.quick_styles";
const CHART_STYLES: &str = "chart_design.chart_styles.quick_styles";
const SMARTART_LAYOUTS: &str = "smartart_design.layouts.change_layout";
const SMARTART_STYLES: &str = "smartart_design.smartart_styles.quick_styles";
const PICTURE_STYLES: &str = "picture_format.picture_styles.quick_styles";
const TABLE_STYLES: &str = "table_design.table_styles.quick_styles";
const CELL_STYLES: &str = "home.styles.cell_styles";
const SPARKLINE_STYLES_BOX: &str = "sparkline.style.sparkline_style";
/// The boxes that can be typed in.
const FONT_BOX: &str = "home.font.font";
const SIZE_BOX: &str = "home.font.font_size";
const FORMAT_BOX: &str = "home.number.number_format";
/// Scale to Fit's Scale, typed in as a percentage.
const SCALE_BOX: &str = "page_layout.scale_to_fit.scale";
/// The boxes of the Slicer and Timeline tabs: the caption, and the
/// measures, which have arrows to step them.
const SLICER_CAPTION: &str = "slicer.slicer.slicer_caption";
const TIMELINE_CAPTION: &str = "timeline.timeline.timeline_caption";
const SLICER_SPINS: [(&str, SlicerMeasure); 7] = [
    ("slicer.buttons.columns", SlicerMeasure::Columns),
    ("slicer.buttons.height", SlicerMeasure::ButtonHeight),
    ("slicer.buttons.width", SlicerMeasure::ButtonWidth),
    ("slicer.size.shape_height", SlicerMeasure::Height),
    ("slicer.size.shape_width", SlicerMeasure::Width),
    ("timeline.size.shape_height", SlicerMeasure::Height),
    ("timeline.size.shape_width", SlicerMeasure::Width),
];
const TYPED: [&str; 13] = [
    FONT_BOX,
    SIZE_BOX,
    FORMAT_BOX,
    SCALE_BOX,
    SLICER_CAPTION,
    TIMELINE_CAPTION,
    SLICER_SPINS[0].0,
    SLICER_SPINS[1].0,
    SLICER_SPINS[2].0,
    SLICER_SPINS[3].0,
    SLICER_SPINS[4].0,
    SLICER_SPINS[5].0,
    SLICER_SPINS[6].0,
];
const SLICER_STYLES_BOX: &str = "slicer.slicer_styles.quick_styles";
const TIMELINE_STYLES_BOX: &str = "timeline.timeline_styles.quick_styles";

/// The boxes of the Size group, on the tab of each kind of object.
const HEIGHT_BOX: &str = ".size.shape_height";
const WIDTH_BOX: &str = ".size.shape_width";

/// Whether the box of the control `id` is one to type in.
fn is_typed(id: &str) -> bool {
    TYPED.contains(&id) || id.ends_with(HEIGHT_BOX) || id.ends_with(WIDTH_BOX)
}

/// The measure of the selected slicer or timeline the box `id` sets.
fn slicer_spin(id: &str) -> Option<SlicerMeasure> {
    SLICER_SPINS.iter().find(|(at, _)| *at == id).map(|s| s.1)
}
const FIELD_CONTEXT: &str = "RibbonField";
/// The split buttons whose main half repeats what was last chosen from
/// their menu: the two colours, then Borders.
const REMEMBERS: [&str; 3] = [
    "home.font.fill_color",
    "home.font.font_color",
    "home.font.borders",
];

/// A place the keyboard or a press can be on the ribbon, by the id of
/// what is there, so that it stays the same place from frame to frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Item {
    File,
    Tab(&'static str),
    Control(&'static str),
    Launcher(&'static str),
    /// A folded group's button, by the group's id.
    Folded(&'static str),
    Options,
    /// A Quick Access button of the title bar, counted from the left:
    /// the ribbon's KeyTips reach it, its other keys are the title bar's.
    Quick(usize),
}

/// Which half of a control is pressed: a split button's has two.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Half {
    Main,
    Arrow,
}

/// The ribbon's state in a window.
pub(super) struct RibbonUi {
    /// The selected tab, and what it goes back to.
    tabs: Tabs,
    display: Display,
    /// The folded group whose popup is open.
    folded: Option<&'static str>,
    /// The KeyTips' level a menu was opened from by its KeyTip: Escape
    /// in the menu shows that level's badges again.
    tip_menu: Option<Level>,
    /// Whether the backstage view's navigation shows its KeyTips (Alt,
    /// F, then an item's letter).
    file_tips: bool,
    /// Where the keyboard is, when the ribbon has it.
    keys: Option<Item>,
    /// The KeyTip badges shown, while the ribbon has the keyboard.
    tips: Option<KeyTips>,
    /// A key sequence of Excel 2003's menus in progress (Alt+E, S).
    legacy: Option<Legacy>,
    /// How far the groups are scrolled to the left, where even folded
    /// they do not fit the window.
    scroll: f32,
    /// The box being typed in, by its control's id, and its text.
    typing: Option<(&'static str, TextBuffer)>,
    /// Has the keyboard while a box is typed in.
    type_focus: FocusHandle,
    /// The fonts the Font box completes from, read when first typed in.
    fonts: Vec<String>,
    /// What was last chosen from the menu of a split button that keeps
    /// it: its main half then does the same again.
    last: Vec<(&'static str, Box<dyn Action>)>,
    /// Contexts shown whatever is selected (`ZCEL_RIBBON_CONTEXTS`).
    pub(super) forced: Vec<crate::ribbon::model::Context>,
    /// The ribbon's top-left corner in the window, from the last frame:
    /// its menus and popups open from there, whatever is drawn above it.
    origin: Rc<Cell<Point<Pixels>>>,
    /// The window was made to match the mode it started in.
    started: bool,
    /// The frame `render_ribbon` drew, for what the rest of the window
    /// draws of the ribbon in the same frame: the popups, the badges and
    /// the search box's room. Commands read the frame afresh.
    drawn: Option<Rc<Frame>>,
    /// The selected tab folded to a width: the same from frame to frame
    /// until the tab or the width changes, so it is fitted once.
    fitted: RefCell<Option<(&'static str, u32, Rc<Layout>)>>,
    /// The keys of each control's command, as its tooltip names them,
    /// for the commands that have keys.
    shortcuts: RefCell<HashMap<&'static str, SharedString>>,
}

#[cfg(test)]
impl Workbook {
    /// Shows a tab of the ribbon, as a click on it does.
    pub(super) fn show_ribbon_tab_in_tests(&mut self, id: &'static str) {
        self.ribbon.tabs.select(id);
    }
}

impl RibbonUi {
    /// The tab selected.
    pub(super) fn tab(&self) -> &'static str {
        self.tabs.selected()
    }

    pub(super) fn new(cx: &mut App) -> Self {
        // `ZCEL_RIBBON_TAB=insert` starts on another tab, for pictures
        // of the window taken without touching it.
        let tab = std::env::var("ZCEL_RIBBON_TAB")
            .ok()
            .and_then(|id| content::TABS.iter().find(|t| t.id == id))
            .map_or("home", |t| t.id);
        // `ZCEL_RIBBON_KEYTIPS=tabs` (or `commands`) starts with the
        // KeyTips showing, for the same.
        let tips = match std::env::var("ZCEL_RIBBON_KEYTIPS").as_deref() {
            Ok("tabs") => Some(KeyTips::new()),
            Ok("commands") => Some(KeyTips::at(Level::Commands)),
            _ => None,
        };
        // `ZCEL_RIBBON_CONTEXTS=chart,picture` shows contextual tabs
        // without their selection, for pictures and for reading the tabs
        // by script.
        let forced = std::env::var("ZCEL_RIBBON_CONTEXTS")
            .map(|names| {
                use crate::ribbon::model::Context as C;
                names
                    .split(',')
                    .filter_map(|name| match name {
                        "table" => Some(C::Table),
                        "pivot" => Some(C::PivotTable),
                        "pivot_chart" => Some(C::PivotChart),
                        "chart" => Some(C::Chart),
                        "picture" => Some(C::Picture),
                        "shape" => Some(C::Shape),
                        "smartart" => Some(C::Diagram),
                        "sparkline" => Some(C::Sparkline),
                        "header_footer" => Some(C::HeaderFooter),
                        "equation" => Some(C::Equation),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            tabs: Tabs::new(tab),
            forced,
            last: Vec::new(),
            scroll: 0.,
            typing: None,
            type_focus: cx.focus_handle(),
            fonts: Vec::new(),
            display: Display::new(settings::ribbon_mode()),
            folded: None,
            tip_menu: None,
            file_tips: false,
            keys: tips.is_some().then_some(Item::Tab(tab)),
            tips,
            legacy: None,
            origin: Rc::default(),
            started: false,
            drawn: None,
            fitted: RefCell::default(),
            shortcuts: RefCell::default(),
        }
    }
}

/// Text measured in the interface's font at a step of the type ramp.
struct Shaped<'a> {
    window: &'a Window,
    style: gpui::TextStyle,
    size: f32,
}

impl<'a> Shaped<'a> {
    fn new(window: &'a Window, cx: &App, step: TypeStyle) -> Self {
        let mut style = window.text_style();
        style.font_family = tokens::interface_font(cx);
        style.font_weight = gpui::FontWeight(step.weight);
        Self {
            window,
            style,
            size: step.size,
        }
    }
}

impl Measure for Shaped<'_> {
    fn text(&self, text: &str) -> f32 {
        if text.is_empty() {
            return 0.;
        }
        let run = self.style.to_run(text.len());
        let line = self.window.text_system().shape_line(
            SharedString::from(text.to_owned()),
            px(self.size),
            &[run],
            None,
        );
        f32::from(line.width)
    }
}

/// What a frame shows: the facts, the tabs, the selected one fitted to
/// the window, and where things are.
pub(super) struct Frame {
    facts: Facts,
    tabs: Vec<&'static Tab>,
    tab: &'static Tab,
    layout: Rc<Layout>,
    metrics: Metrics,
    /// File and each tab: its place in the strip, from the ribbon's left.
    strip: Vec<(Item, f32, f32)>,
    /// The ribbon's top-left corner in the window.
    origin: (f32, f32),
    viewport_w: f32,
    /// How far the groups are scrolled to the left.
    scroll: f32,
}

impl Frame {
    /// The width of the card.
    fn card_w(&self) -> f32 {
        (self.viewport_w - 2. * CARD_X).max(0.)
    }

    /// The room the groups have on the card.
    fn room(&self) -> f32 {
        (self.card_w() - OPTIONS_ROOM).max(0.)
    }

    /// How far the groups can be scrolled: what of them does not fit.
    fn overflow(&self) -> f32 {
        (self.layout.width - self.room()).max(0.)
    }

    /// The top-left corner of the groups in the window.
    fn groups_origin(&self) -> (f32, f32) {
        (
            self.origin.0 + CARD_X - self.scroll,
            self.origin.1 + TAB_STRIP_H + BODY_PAD,
        )
    }

    fn group(&self, id: &str) -> Option<(usize, &'static Group)> {
        self.tab.groups.iter().enumerate().find(|(_, g)| g.id == id)
    }

    /// A control's KeyTip as an access key, in Excel's form: "Alt, H, F, P".
    fn access_key(&self, keytip: &str) -> Option<SharedString> {
        if keytip.is_empty() {
            return None;
        }
        let keys: Vec<String> = self
            .tab
            .keytip
            .chars()
            .chain(keytip.chars())
            .map(String::from)
            .collect();
        Some(format!("Alt, {}", keys.join(", ")).into())
    }
}

/// A control found in the frame: where it is in the window.
struct Found {
    control: &'static Control,
    rect: Rect,
}

/// How a pressable part looks and answers.
#[derive(Clone, Copy)]
struct Look {
    enabled: bool,
    /// Drawn pressed in: a toggle that is on, a menu that is open.
    on: bool,
    /// The keyboard is on it.
    current: bool,
    /// A box with a border, as a combo box has, and not a button.
    boxed: bool,
}

/// The words a control's tooltip shows.
#[derive(Clone)]
struct Tip {
    title: SharedString,
    shortcut: Option<SharedString>,
    body: SharedString,
}

impl Tip {
    /// The tooltip: the name, its keys, and under them what it does.
    fn text(&self) -> SharedString {
        let mut text = self.title.to_string();
        if let Some(keys) = &self.shortcut {
            text.push_str(&format!(" ({keys})"));
        }
        if !self.body.is_empty() {
            text.push('\n');
            text.push_str(&self.body);
        }
        text.into()
    }
}

/// A control as this frame draws it: what each of its forms needs.
struct Drawn<'a> {
    frame: &'a Frame,
    control: &'static Control,
    placed: &'a Placed,
    state: ControlState,
    item: Item,
    /// The keyboard is on it.
    current: bool,
    caption: SharedString,
    name: SharedString,
    shortcut: Option<SharedString>,
    description: &'static str,
    menu_open: bool,
    /// A toggle that is on.
    on: bool,
    split: bool,
    fg: Rgba,
    icon_color: Rgba,
    /// The bar of a colour button, in the colour its command applies.
    accent: Rgba,
}

impl<'a> Drawn<'a> {
    fn new(
        wb: &Workbook,
        frame: &'a Frame,
        control: &'static Control,
        placed: &'a Placed,
        window: &Window,
        cx: &App,
    ) -> Self {
        let state = control.state_in(&frame.facts);
        let caption = state.label.unwrap_or(control.caption()).into();
        let name = state
            .label
            .unwrap_or(control.label.trim_end_matches("..."))
            .into();
        let shortcut = match control.run {
            // Kept once found: before the window has the keyboard there
            // may be none yet.
            Run::Action(action) => {
                let kept = wb.ribbon.shortcuts.borrow().get(control.id).cloned();
                kept.or_else(|| {
                    let keys = shortcut_of(action(&frame.facts).as_ref(), window, cx)?;
                    wb.ribbon
                        .shortcuts
                        .borrow_mut()
                        .insert(control.id, keys.clone());
                    Some(keys)
                })
            }
            _ => None,
        };
        let description = if matches!(control.run, Run::Missing) {
            MISSING
        } else {
            control.tip
        };
        let (fg, icon_color) = if state.enabled {
            (colors::fg1(), colors::fg2())
        } else {
            (colors::fg_disabled(), colors::fg_disabled())
        };
        let accent = wb
            .remembered(control.id)
            .and_then(super::styling::applied_color)
            .unwrap_or(match control.id {
                "home.font.fill_color" => zcel_core::Color::rgb(0xFFFF00),
                "shape_format.shape_styles.shape_fill" | "chart_format.shape_styles.shape_fill" => {
                    wb.last_shape_color(super::shape_tools::Paint::Fill)
                }
                "shape_format.wordart_styles.text_fill" => {
                    wb.last_shape_color(super::shape_tools::Paint::Text)
                }
                "shape_format.wordart_styles.text_outline" => {
                    wb.last_shape_color(super::shape_tools::Paint::TextLine)
                }
                "shape_format.shape_styles.shape_outline"
                | "chart_format.shape_styles.shape_outline"
                | "picture_format.picture_styles.picture_border" => {
                    wb.last_shape_color(super::shape_tools::Paint::Line)
                }
                _ => zcel_core::Color::rgb(0xFF0000),
            });
        let accent = if state.enabled {
            super::styling::color(accent)
        } else {
            icon_color
        };
        let item = Item::Control(control.id);
        Self {
            frame,
            control,
            placed,
            item,
            current: wb.ribbon.keys == Some(item),
            caption,
            name,
            shortcut,
            description,
            menu_open: wb.menu_from(control.id),
            on: state.toggled == Some(true),
            split: matches!(control.kind, Kind::Split { .. }),
            fg,
            icon_color,
            accent,
            state,
        }
    }

    fn tip(&self) -> Tip {
        Tip {
            title: self.name.clone(),
            shortcut: self.shortcut.clone(),
            body: self.description.into(),
        }
    }

    fn look(&self) -> Look {
        Look {
            enabled: self.state.enabled,
            on: self.on,
            current: self.current,
            boxed: false,
        }
    }

    /// What it tells a screen reader, in `role` and named `label`.
    fn access(&self, role: Role, label: SharedString) -> Access {
        let mut access = Access::new(role, label)
            .shortcut(self.shortcut.clone())
            .access_key(self.frame.access_key(self.control.keytip));
        if !self.description.is_empty() {
            access = access.description(self.description);
        }
        // A toggle says on or off though zcel lacks its command, so that
        // it reads as the toggle it is in Excel.
        let toggle = matches!(self.control.kind, Kind::Toggle).then_some(false);
        if let Some(on) = self.state.toggled.or(toggle) {
            access = access.toggled(on);
        }
        if let Some(value) = &self.state.value {
            access = access.value(value.clone());
        }
        access
    }

    fn text(&self, s: SharedString) -> Div {
        div().whitespace_nowrap().text_color(self.fg).child(s)
    }

    /// `d` where the fold put the control.
    fn at(&self, d: Stateful<Div>) -> Stateful<Div> {
        let r = self.placed.rect;
        d.absolute()
            .left(px(r.x))
            .top(px(r.y))
            .w(px(r.w))
            .h(px(r.h))
    }
}

/// A style a gallery shows in the ribbon: its name, whether it is the
/// one in use, its picture, and what a press on it does.
struct GalleryPreview {
    name: SharedString,
    selected: bool,
    picture: Div,
    pick: Press,
    /// The cell style shown, whose menu a right-click opens.
    style: Option<zcel_core::StyleName>,
}

/// How many rows of previews the gallery `id` shows in the ribbon.
fn gallery_rows(id: &str) -> usize {
    match id {
        CELL_STYLES => 2,
        super::equation::SYMBOLS => 3,
        _ => 1,
    }
}

/// The file an icon is drawn from, in a box `size` wide.
fn icon_file(set: icons::Set, name: &str, size: f32, filled: bool) -> Option<&'static str> {
    icons::file(set, name, size as u32, filled)
}

/// An icon `size` wide in `color`; one with a colour bar draws the bar
/// in `accent`. `None` when the control has no icon.
fn icon_el(icon: Icon, size: f32, filled: bool, color: Rgba, accent: Rgba) -> Option<Div> {
    let one = |path: &'static str, color: Rgba| {
        svg()
            .path(path)
            .absolute()
            .top_0()
            .left_0()
            .size(px(size))
            .text_color(color)
    };
    let frame = div().relative().flex_none().size(px(size));
    match icon {
        Icon::None => None,
        Icon::Fluent(name) => Some(frame.child(one(
            icon_file(icons::Set::Fluent, name, size, filled)?,
            color,
        ))),
        Icon::Zcel(name) => {
            Some(frame.child(one(icon_file(icons::Set::Zcel, name, size, filled)?, color)))
        }
        Icon::Accent { base, accent: bar } => Some(
            frame
                .child(one(
                    icon_file(icons::Set::Fluent, base, size, false)?,
                    color,
                ))
                .children(icon_file(icons::Set::Fluent, bar, size, false).map(|p| one(p, accent))),
        ),
    }
}

/// The arrow of a control that opens a menu.
fn chevron(color: Rgba) -> Div {
    div()
        .flex_none()
        .text_color(color)
        .child(controls::glyph(Glyph::ChevronDown, CHEVRON))
}

/// The keys bound to `action`, as a menu shows them.
fn shortcut_of(action: &dyn Action, window: &Window, cx: &App) -> Option<SharedString> {
    let keys = window.keystroke_text_for(action, cx);
    // GPUI gives the action's name for an unbound action.
    (!keys.is_empty() && keys != action.name()).then(|| menu::shortcut_label(&keys).into())
}

/// The File tab's commands, for the title bar's search box: the
/// backstage view's (`backstage.rs`), which File opens.
pub(super) fn file_menu() -> Vec<MenuItem> {
    super::backstage::command_menu()
}

/// Ribbon Display Options, as Excel for Windows lists them, the mode in
/// force ticked.
pub(super) fn options_menu(mode: Mode) -> Vec<MenuItem> {
    let item = |m: Mode, action: Box<dyn Action>| MenuItem::Action {
        name: m.label().into(),
        action,
        os_action: None,
        checked: m == mode,
        disabled: false,
    };
    vec![
        item(Mode::FullScreen, Box::new(RibbonFullScreen)),
        item(Mode::TabsOnly, Box::new(RibbonTabsOnly)),
        item(Mode::Always, Box::new(RibbonAlwaysShow)),
    ]
}

/// The ribbon's key bindings.
pub(super) fn key_bindings(ctx: Option<&'static str>) -> Vec<gpui::KeyBinding> {
    use gpui::KeyBinding;
    let mut bindings = vec![KeyBinding::new("ctrl-f1", ToggleRibbon, ctx)];
    if !menu::wants_menu_bar() {
        bindings.push(KeyBinding::new("f10", FocusRibbon, ctx));
        // Alt pressed and let go on its own, where it is not Option.
        if cfg!(not(target_os = "macos")) {
            bindings.push(KeyBinding::new("alt", FocusRibbon, ctx));
        }
    }
    bindings
}

/// Whether KeyTips are offered: where Alt is free for them. On macOS it
/// is Option and the menu bar has the keyboard, as in Excel for Mac.
fn keytips_offered() -> bool {
    cfg!(not(target_os = "macos"))
}

/// How wide a badge with `keys` is drawn, near enough to place it by
/// its left edge.
fn badge_width(keys: &str) -> f32 {
    (keys.len() as f32 * 7. + 2. * BADGE_PAD).max(BADGE_MIN_W)
}

/// Where a control's badge goes: the middle of its top edge, from the
/// control's rectangle and the top and bottom of the band's controls.
/// As Excel places them, the badges stand on three lines whatever the
/// rows of their controls: one centred on the controls' upper edge, one
/// on the band's middle and one just under the lower edge. A large
/// control's is centred under it on the lowest line; a small one's
/// begins 12 px into the control, a combo box's at the box's middle.
fn badge_place(control: &Control, form: Form, r: Rect, (top, bottom): (f32, f32)) -> (f32, f32) {
    let low = bottom + LOW_BADGE_DOWN - BADGE_H / 2.;
    if matches!(form, Form::Large | Form::Collapsed) {
        return (r.x + r.w / 2., low);
    }
    let at = (r.y + r.h / 2. - top) / (bottom - top).max(1.);
    let y = if at < 0.4 {
        top - BADGE_H / 2.
    } else if at > 0.6 {
        low
    } else {
        (top + bottom) / 2. - BADGE_H / 2.
    };
    let left = match control.kind {
        Kind::Combo { .. } => r.x + r.w / 2.,
        _ => r.x + SMALL_BADGE_X.min(r.w / 2.),
    };
    (left + badge_width(control.keytip) / 2., y)
}

/// How far one press of a scroll arrow moves the groups in a band with
/// `room` for them: most of what is in view, so a part of it stays.
fn scroll_step(room: f32) -> f32 {
    (room - 2. * SCROLL_ARROW_W).max(SCROLL_ARROW_W) * 0.8
}

/// The scroll that brings the span from `x`, `w` wide, into a view
/// `room` wide scrolled by `scroll`, clear of arrows `edge` wide at its
/// ends; unchanged if the span is in view already.
fn reveal(scroll: f32, x: f32, w: f32, room: f32, edge: f32) -> f32 {
    if x - edge < scroll {
        x - edge
    } else if x + w + edge > scroll + room {
        x + w + edge - room
    } else {
        scroll
    }
}

/// The first stop of each group of the band, in order.
fn group_starts(frame: &Frame) -> Vec<Item> {
    frame
        .tab
        .groups
        .iter()
        .zip(&frame.layout.groups)
        .filter_map(|(group, layout)| {
            if layout.stage == Stage::Folded {
                return Some(Item::Folded(group.id));
            }
            layout
                .controls
                .first()
                .map(|p| Item::Control(group.controls[p.control].id))
        })
        .collect()
}

fn presser(item: Item, half: Half) -> Press {
    Rc::new(move |this, window, cx| this.ribbon_press(item, half, window, cx))
}

impl Workbook {
    /// The height the ribbon takes of the window.
    pub(super) fn ribbon_height(&self) -> f32 {
        self.ribbon.display.height(TAB_STRIP_H, BODY_H, EDGE_H)
    }

    /// Whether the keyboard is on the ribbon.
    pub(super) fn ribbon_has_keyboard(&self) -> bool {
        self.ribbon.keys.is_some()
    }

    pub(super) fn ribbon_mode(&self) -> Mode {
        self.ribbon.display.mode()
    }

    /// The ribbon's handlers on the window's root.
    pub(super) fn ribbon_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &FocusRibbon, window, cx| {
            this.focus_ribbon(window, cx);
        }))
        .on_action(cx.listener(|this, _: &ToggleRibbon, window, cx| {
            let mut display = this.ribbon.display;
            display.toggle();
            this.set_ribbon_mode(display.mode(), window, cx);
        }))
        .on_action(cx.listener(|this, _: &RibbonAlwaysShow, window, cx| {
            this.set_ribbon_mode(Mode::Always, window, cx);
        }))
        .on_action(cx.listener(|this, _: &RibbonTabsOnly, window, cx| {
            this.set_ribbon_mode(Mode::TabsOnly, window, cx);
        }))
        .on_action(cx.listener(|this, _: &RibbonFullScreen, window, cx| {
            this.set_ribbon_mode(Mode::FullScreen, window, cx);
        }))
        // What a paste, Undo or Redo brings back is not something made:
        // its contextual tab is offered, not selected (`ribbon/tabs.rs`).
        // Seen on the way down, before the command runs.
        .capture_action(cx.listener(|this, _: &super::Paste, _, _| this.ribbon.tabs.restoring()))
        .capture_action(
            cx.listener(|this, _: &super::clipboard::PasteValues, _, _| {
                this.ribbon.tabs.restoring();
            }),
        )
        .capture_action(
            cx.listener(|this, _: &super::clipboard::PasteFormats, _, _| {
                this.ribbon.tabs.restoring();
            }),
        )
        .capture_action(
            cx.listener(|this, _: &super::clipboard::PasteTranspose, _, _| {
                this.ribbon.tabs.restoring();
            }),
        )
        .capture_action(cx.listener(|this, _: &super::Undo, _, _| this.ribbon.tabs.restoring()))
        .capture_action(cx.listener(|this, _: &super::Redo, _, _| this.ribbon.tabs.restoring()))
    }

    /// The ribbon lets the keyboard go: its badges, an old menu's key
    /// sequence and a folded group's popup go with it.
    fn drop_ribbon_keys(&mut self, cx: &mut Context<Self>) {
        let held = self.ribbon.keys.take().is_some()
            | self.ribbon.tips.take().is_some()
            | self.ribbon.legacy.take().is_some()
            | self.ribbon.folded.take().is_some()
            | std::mem::take(&mut self.ribbon.file_tips);
        self.ribbon.tip_menu = None;
        if held {
            cx.notify();
        }
    }

    /// Chooses a display mode: here, in the settings, and in the other
    /// windows.
    pub(super) fn set_ribbon_mode(
        &mut self,
        mode: Mode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.adopt_ribbon_mode(mode, window, cx);
        settings::save_ribbon_mode(mode);
        let me = window.window_handle();
        cx.defer(move |cx| {
            for handle in cx.windows() {
                if handle == me {
                    continue;
                }
                if let Some(handle) = handle.downcast::<Workbook>() {
                    let _ = handle.update(cx, |wb, window, cx| {
                        wb.adopt_ribbon_mode(mode, window, cx);
                    });
                }
            }
        });
    }

    fn adopt_ribbon_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        self.ribbon.display.set(mode);
        self.ribbon.folded = None;
        self.ribbon.keys = None;
        self.ribbon.tips = None;
        if (mode == Mode::FullScreen) != window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        cx.notify();
    }

    /// Escape closed a menu: if a KeyTip had opened it, the badges it
    /// was among show again, as in Excel.
    pub(super) fn ribbon_menu_escaped(&mut self) {
        if let Some(level) = self.ribbon.tip_menu.take()
            && self.ribbon.keys.is_some()
        {
            self.ribbon.tips = Some(KeyTips::at(level));
        }
    }

    /// A command ran from the ribbon or from one of its menus: the
    /// keyboard goes back to the grid, and what was shown over it goes.
    pub(super) fn ribbon_ran(&mut self, cx: &mut Context<Self>) {
        self.ribbon.tips = None;
        self.ribbon.tip_menu = None;
        let had = self.ribbon.keys.take().is_some();
        let folded = self.ribbon.folded.take().is_some();
        if self.ribbon.display.dismiss() || had || folded {
            cx.notify();
        }
    }

    /// An item was chosen from the menu the ribbon control `owner`
    /// opened. Font Color, Fill Color and Borders keep what was chosen,
    /// as Excel's do: the button then applies that colour or border.
    pub(super) fn ribbon_chose(&mut self, owner: Option<&'static str>, action: &dyn Action) {
        let Some(owner) = owner.filter(|o| REMEMBERS.contains(o)) else {
            return;
        };
        // No Fill and Automatic leave the button's colour as it was.
        if owner != REMEMBERS[2] && super::styling::applied_color(action).is_none() {
            return;
        }
        self.ribbon.last.retain(|(id, _)| *id != owner);
        self.ribbon.last.push((owner, action.boxed_clone()));
    }

    /// What the main half of the split button `id` runs in place of its
    /// own command: what was last chosen from its menu.
    fn remembered(&self, id: &str) -> Option<&dyn Action> {
        self.ribbon
            .last
            .iter()
            .find(|(owner, _)| *owner == id)
            .map(|(_, action)| action.as_ref())
    }

    /// The focus of the box being typed in.
    pub(super) fn ribbon_text_focus(&self) -> &FocusHandle {
        &self.ribbon.type_focus
    }

    /// The text of the box being typed in.
    pub(super) fn ribbon_text(&self) -> Option<&TextBuffer> {
        self.ribbon.typing.as_ref().map(|(_, text)| text)
    }

    /// Edits the text of the box being typed in. Letters added at the
    /// end of the Font box's text are completed to the first font that
    /// begins with them, the completion selected so that typing on
    /// replaces it, as in Excel.
    pub(super) fn edit_ribbon_text(&mut self, f: impl FnOnce(&mut TextBuffer)) {
        let Some((id, text)) = &mut self.ribbon.typing else {
            return;
        };
        // What the edit keeps of the old text, at most.
        let before = text.text().len() - text.selected_text().len();
        f(text);
        let typed = text.text().len();
        if *id == FONT_BOX
            && typed > before
            && text.selection().is_none()
            && text.cursor() == typed
            && let Some(full) = typing::complete(text.text(), &self.ribbon.fonts)
        {
            let full = full.to_owned();
            text.select_all();
            text.insert(&full);
            text.select(typed.min(full.len())..full.len());
        }
    }

    /// Starts typing in the box of the control `id`: its text selected,
    /// the keyboard in it.
    fn ribbon_type(
        &mut self,
        id: &'static str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ribbon.fonts.is_empty() {
            let mut fonts = cx.text_system().all_font_names();
            fonts.retain(|name| !name.starts_with(['.', '@']));
            fonts.sort_by_key(|name| name.to_lowercase());
            fonts.dedup();
            self.ribbon.fonts = fonts;
        }
        self.close_menu(cx);
        let mut text = TextBuffer::new(value);
        text.select_all();
        self.ribbon.typing = Some((id, text));
        self.ribbon.keys = None;
        self.ribbon.tips = None;
        window.focus(&self.ribbon.type_focus, cx);
        cx.notify();
    }

    /// Puts the keyboard in a box of the Size group, on its tab.
    pub(super) fn type_shape_size(
        &mut self,
        height: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((w, h)) = self.state.object_size() else {
            return;
        };
        use zcel_core::DrawingKind::{Chart, Picture, Shape};
        let kind = self.state.selected_drawing().map(|d| &d.kind);
        let (tab, high, wide) = match kind {
            _ if self.is_modal() => return,
            Some(Shape(_)) => (
                "shape_format",
                "shape_format.size.shape_height",
                "shape_format.size.shape_width",
            ),
            Some(Picture(_)) => (
                "picture_format",
                "picture_format.size.shape_height",
                "picture_format.size.shape_width",
            ),
            Some(Chart(_)) => (
                "chart_format",
                "chart_format.size.shape_height",
                "chart_format.size.shape_width",
            ),
            _ => return,
        };
        self.select_tab(tab);
        let (id, side) = if height { (high, h) } else { (wide, w) };
        self.ribbon_type(id, &super::shape_tools::inches(side), window, cx);
    }

    /// Shows the Slicer or Timeline tab and starts typing in its box `id`, opening
    /// the group it is in when that is folded.
    pub(super) fn type_in_slicer_box(
        &mut self,
        id: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = match (self.state.selected_slicer(), self.state.selected_timeline()) {
            (Some(_), _) if id.starts_with("slicer.") => "slicer",
            (_, Some(_)) if id.starts_with("timeline.") => "timeline",
            _ => return,
        };
        self.ribbon.display.show();
        self.select_tab(tab);
        let frame = self.ribbon_frame(window, cx);
        let folded = frame.tab.groups.iter().zip(&frame.layout.groups);
        self.ribbon.folded = folded
            .filter(|(_, l)| l.stage == Stage::Folded)
            .find(|(g, _)| g.controls.iter().any(|c| c.id == id))
            .map(|(g, _)| g.id);
        self.ribbon_press(Item::Control(id), Half::Main, window, cx);
    }

    /// Whether the box of the control `id` is being typed in.
    fn typing_in(&self, id: &str) -> bool {
        self.ribbon.typing.as_ref().is_some_and(|(at, _)| *at == id)
    }

    /// Escape in a box, or the keyboard gone elsewhere: what was typed
    /// is dropped.
    fn ribbon_type_cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ribbon.typing.take().is_some() {
            if self.ribbon.type_focus.is_focused(window) {
                window.focus(&self.focus, cx);
            }
            self.ribbon_ran(cx);
            cx.notify();
        }
    }

    /// Enter in a box: what was typed is applied to the selection, and
    /// the grid has the keyboard again.
    fn ribbon_type_commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, text)) = self.ribbon.typing.take() else {
            return;
        };
        window.focus(&self.focus, cx);
        self.ribbon_ran(cx);
        cx.notify();
        let typed = text.text().trim();
        if typed.is_empty() {
            return;
        }
        match id {
            FONT_BOX => {
                let name = typing::font_named(typed, &self.ribbon.fonts).to_owned();
                self.update(cx, |s| s.set_font_family(Some(FontFamily::named(&name))));
            }
            SIZE_BOX => {
                // A size Excel refuses changes nothing.
                if let Some(points) = typing::font_size(typed) {
                    self.update(cx, |s| s.set_font_size(Some(FontSize::from_points(points))));
                }
            }
            SLICER_CAPTION => {
                let caption = typed.to_owned();
                if let Some((slicer, _)) = self.state.selected_slicer() {
                    self.update(cx, |s| s.change_slicer(slicer, |s| s.caption = caption));
                }
            }
            TIMELINE_CAPTION => {
                let caption = typed.to_owned();
                if let Some((timeline, _)) = self.state.selected_timeline() {
                    self.update(cx, |s| {
                        s.change_timeline(timeline, |t| t.caption = caption);
                    });
                }
            }
            _ if slicer_spin(id).is_some() => {
                if let (Some(what), Some(slicer)) = (slicer_spin(id), self.measured_drawing()) {
                    self.refusable(cx, |s| {
                        let value = what.parse(typed)?;
                        s.set_slicer_measure(slicer, what, value);
                        Ok::<(), String>(())
                    });
                }
            }
            _ if id.ends_with(HEIGHT_BOX) || id.ends_with(WIDTH_BOX) => {
                // What is no length changes nothing.
                if let Some(length) = super::shape_tools::typed_length(typed) {
                    let (w, h) = if id.ends_with(WIDTH_BOX) {
                        (Some(length), None)
                    } else {
                        (None, Some(length))
                    };
                    self.update(cx, |s| {
                        s.size_drawings(w, h);
                    });
                }
            }
            SCALE_BOX => {
                if let Some(percent) = super::commands::typed_scale(typed) {
                    window
                        .dispatch_action(Box::new(super::commands::SetPrintScale { percent }), cx);
                }
            }
            _ => {
                // A format of the list by its name, else a format code.
                let listed = super::ribbon_actions::number_format_menu()
                    .into_iter()
                    .find_map(|item| match item {
                        MenuItem::Action { name, action, .. }
                            if name.eq_ignore_ascii_case(typed) && !name.contains('\u{2026}') =>
                        {
                            Some(action)
                        }
                        _ => None,
                    });
                match listed {
                    Some(action) => window.dispatch_action(action, cx),
                    None => {
                        let code = typed.to_owned();
                        self.update(cx, |s| s.set_number_format(NumberFormat::new(&code)));
                    }
                }
            }
        }
    }

    /// A press anywhere takes the keyboard off the ribbon.
    pub(super) fn release_ribbon(&mut self, cx: &mut Context<Self>) {
        self.ribbon.tips = None;
        if self.ribbon.keys.take().is_some() | self.ribbon.legacy.take().is_some() {
            cx.notify();
        }
    }

    /// The ribbon's commands as menus, for the search box: one menu a
    /// group, named by its tab and group ("Home > Font" with the search's
    /// separator), holding the group's commands and, as submenus, the
    /// menus of its controls; then File's menu and Ribbon Display
    /// Options. Commands zcel lacks are left out; one that cannot run for
    /// the selection is disabled.
    pub(super) fn ribbon_command_menus(&self) -> Vec<Menu> {
        /// Without the items that stand for commands zcel lacks.
        fn real(items: Vec<MenuItem>) -> Vec<MenuItem> {
            let missing = gpui::NoAction.name();
            items
                .into_iter()
                .filter_map(|item| match item {
                    MenuItem::Action { ref action, .. } if action.name() == missing => None,
                    MenuItem::Submenu(menu) => Some(MenuItem::submenu(Menu {
                        items: real(menu.items),
                        ..menu
                    })),
                    other => Some(other),
                })
                .collect()
        }
        let mut facts = Facts::read(&self.state);
        facts.modal = self.is_modal();
        facts.field_list_open = self.fields_pane_shown();
        facts.formula_bar = self.formula_bar.shown;
        facts.focus_cell = self.focus_cell;
        facts.header_footer = self.header_facts();
        if facts.header_footer.is_some() {
            facts
                .contexts
                .push(crate::ribbon::model::Context::HeaderFooter);
        }
        facts.equation = self.equation_facts();
        if facts.equation.is_some() {
            facts.contexts.push(crate::ribbon::model::Context::Equation);
        }
        facts.comments_open = self.task_pane_open(super::task_pane::PaneId::Comments);
        facts.watch_open = self.task_pane_open(super::task_pane::PaneId::WatchWindow);
        facts.accessibility_open = self.task_pane_open(super::task_pane::PaneId::Accessibility);
        facts.alt_text_open = self.task_pane_open(super::task_pane::PaneId::AltText);
        facts.cropping = self.pictures.crop.is_some();
        facts.performance_open = self.task_pane_open(super::task_pane::PaneId::Performance);
        facts.links_open = self.task_pane_open(super::task_pane::PaneId::WorkbookLinks);
        facts.has_book_links = !self.state.book_links().is_empty();
        facts.clipboard_open = self.task_pane_open(super::task_pane::PaneId::Clipboard);
        facts.navigation_open = self.task_pane_open(super::task_pane::PaneId::Navigation);
        facts.selection_open = self.task_pane_open(super::task_pane::PaneId::Selection);
        facts.snaps = self.snaps;
        facts.selects_objects = self.selects_objects();
        facts.draws_text_box = self.shape_tools.draws.is_some_and(|s| s.text_box);
        facts.windows = self.window_facts.clone();
        let mut menus = Vec::new();
        for tab in content::tabs_for(&facts) {
            for group in tab.groups {
                let mut items = Vec::new();
                for control in group.controls.iter().chain(&group.launcher) {
                    let enabled = control.state_in(&facts).enabled;
                    if let Run::Action(action) = control.run {
                        items.push(MenuItem::Action {
                            name: control.label.into(),
                            action: action(&facts),
                            os_action: None,
                            checked: false,
                            disabled: !enabled,
                        });
                    }
                    if let Kind::Split { menu }
                    | Kind::Dropdown { menu }
                    | Kind::Combo { menu, .. } = control.kind
                    {
                        items.push(MenuItem::submenu(Menu {
                            disabled: !enabled,
                            name: control.label.into(),
                            items: real(menu(&facts)),
                        }));
                    }
                }
                menus.push(Menu {
                    disabled: false,
                    name: format!("{} \u{203a} {}", tab.label, group.label).into(),
                    items,
                });
            }
        }
        menus.push(Menu {
            disabled: false,
            name: "File".into(),
            items: file_menu(),
        });
        menus.push(Menu {
            disabled: false,
            name: "Ribbon Display Options".into(),
            items: options_menu(self.ribbon.display.mode()),
        });
        menus
    }

    /// Where the search box goes in the tab strip when the system keeps
    /// its title bar and no menu bar is drawn: the top of the strip in
    /// the window and the room right of the last tab. `None` when the
    /// tabs are not in the window.
    pub(super) fn ribbon_strip_room(&self, window: &Window, cx: &App) -> Option<(f32, f32)> {
        if !self.ribbon.display.tabs_in_window() {
            return None;
        }
        let frame = self.drawn_frame(window, cx);
        let end = frame.strip.last().map_or(TABS_X, |(_, x, w)| x + w);
        // Where the ribbon was last laid out, which may be after the frame
        // drawn was built (the title bar went, say).
        let top = f32::from(self.ribbon.origin.get().y);
        let width = f32::from(window.viewport_size().width);
        Some((top, width - end))
    }

    /// What this frame shows.
    pub(super) fn ribbon_frame(&self, window: &Window, cx: &App) -> Frame {
        self.ribbon_frame_of(self.ribbon_facts(), window, cx)
    }

    /// The frame `render_ribbon` drew, or a new one before it has.
    fn drawn_frame(&self, window: &Window, cx: &App) -> Rc<Frame> {
        self.ribbon
            .drawn
            .clone()
            .unwrap_or_else(|| Rc::new(self.ribbon_frame(window, cx)))
    }

    /// The facts the ribbon shows, with what the view knows of them.
    fn ribbon_facts(&self) -> Facts {
        let mut facts = Facts::read(&self.state);
        facts.modal = self.is_modal();
        facts.field_list_open = self.fields_pane_shown();
        facts.formula_bar = self.formula_bar.shown;
        facts.focus_cell = self.focus_cell;
        facts.header_footer = self.header_facts();
        if facts.header_footer.is_some() {
            facts
                .contexts
                .push(crate::ribbon::model::Context::HeaderFooter);
        }
        facts.equation = self.equation_facts();
        if facts.equation.is_some() {
            facts.contexts.push(crate::ribbon::model::Context::Equation);
        }
        for context in &self.ribbon.forced {
            if !facts.contexts.contains(context) {
                facts.contexts.push(*context);
            }
        }
        facts.comments_open = self.task_pane_open(super::task_pane::PaneId::Comments);
        facts.watch_open = self.task_pane_open(super::task_pane::PaneId::WatchWindow);
        facts.accessibility_open = self.task_pane_open(super::task_pane::PaneId::Accessibility);
        facts.alt_text_open = self.task_pane_open(super::task_pane::PaneId::AltText);
        facts.cropping = self.pictures.crop.is_some();
        facts.performance_open = self.task_pane_open(super::task_pane::PaneId::Performance);
        facts.links_open = self.task_pane_open(super::task_pane::PaneId::WorkbookLinks);
        facts.has_book_links = !self.state.book_links().is_empty();
        facts.clipboard_open = self.task_pane_open(super::task_pane::PaneId::Clipboard);
        facts.navigation_open = self.task_pane_open(super::task_pane::PaneId::Navigation);
        facts.selection_open = self.task_pane_open(super::task_pane::PaneId::Selection);
        facts.snaps = self.snaps;
        facts.selects_objects = self.selects_objects();
        facts.draws_text_box = self.shape_tools.draws.is_some_and(|s| s.text_box);
        facts.windows = self.window_facts.clone();
        facts
    }

    #[cfg(test)]
    pub(super) fn ribbon_facts_for_tests(&self) -> Facts {
        self.ribbon_facts()
    }

    /// The middle of the tab `id` in the strip last drawn, and the tab
    /// selected then.
    #[cfg(test)]
    pub(super) fn ribbon_tab_for_tests(&self, id: &str) -> ((f32, f32), &'static str) {
        let frame = self.ribbon.drawn.as_ref().expect("a frame was drawn");
        let (_, x, w) = frame
            .strip
            .iter()
            .find(|(item, ..)| matches!(item, Item::Tab(tab) if *tab == id))
            .unwrap_or_else(|| panic!("no tab {id}"));
        let (ox, oy) = frame.origin;
        ((ox + x + w / 2., oy + TAB_STRIP_H / 2.), frame.tab.id)
    }

    /// What a frame with `facts` shows.
    fn ribbon_frame_of(&self, facts: Facts, window: &Window, cx: &App) -> Frame {
        let tabs: Vec<&'static Tab> = content::tabs_for(&facts).collect();
        // A contextual tab that went with the selection leaves Home.
        let tab = tabs
            .iter()
            .copied()
            .find(|t| t.id == self.ribbon.tabs.selected())
            .unwrap_or(&content::TABS[0]);
        let metrics = Metrics::default();
        let viewport_w = f32::from(window.viewport_size().width);
        let available = viewport_w - 2. * CARD_X - OPTIONS_ROOM - FOLD_SLACK;
        let width = available.to_bits();
        let fitted = self.ribbon.fitted.borrow().clone();
        let layout = match fitted {
            Some((id, w, layout)) if id == tab.id && w == width => layout,
            _ => {
                let layout = Rc::new(fold::fit(
                    tab,
                    available,
                    &metrics,
                    &Shaped::new(window, cx, tokens::TYPE_BODY),
                ));
                *self.ribbon.fitted.borrow_mut() = Some((tab.id, width, layout.clone()));
                layout
            }
        };
        let text = Shaped::new(window, cx, tokens::TYPE_TAB_SELECTED);
        let mut strip = Vec::new();
        let mut x = TABS_X;
        let titles = std::iter::once((Item::File, "File"))
            .chain(tabs.iter().map(|t| (Item::Tab(t.id), t.label)));
        for (item, label) in titles {
            let w = (text.text(label) + 2. * TAB_PAD).ceil();
            strip.push((item, x, w));
            x += w + TAB_GAP;
        }
        let origin = self.ribbon.origin.get();
        let mut frame = Frame {
            facts,
            tabs,
            tab,
            layout,
            metrics,
            strip,
            origin: (f32::from(origin.x), f32::from(origin.y)),
            viewport_w,
            scroll: 0.,
        };
        frame.scroll = self.ribbon.scroll.clamp(0., frame.overflow());
        frame
    }

    /// Where the popup of the folded group `index` goes in the window,
    /// and the group laid out in it.
    fn popup_place(
        &self,
        frame: &Frame,
        index: usize,
        window: &Window,
        cx: &App,
    ) -> (f32, f32, GroupLayout) {
        let group = &frame.tab.groups[index];
        let layout = fold::layout_group(
            group,
            Stage::Template(0),
            &frame.metrics,
            &Shaped::new(window, cx, tokens::TYPE_BODY),
        );
        let (gx, gy) = frame.groups_origin();
        let room = frame.viewport_w - layout.width - CARD_X;
        let x = (gx + frame.layout.groups[index].x).min(room).max(CARD_X);
        let _ = gy;
        let y = gy + frame.metrics.group_h + BODY_PAD + tokens::SPACE_2;
        (x, y, layout)
    }

    /// The folded group whose popup is open, if it is still folded.
    fn open_popup(&self, frame: &Frame) -> Option<usize> {
        let (index, _) = frame.group(self.ribbon.folded?)?;
        (frame.layout.groups[index].stage == Stage::Folded && self.ribbon.display.band_shown())
            .then_some(index)
    }

    /// The control `id`, or the launcher of the group `id`, where the
    /// frame draws it: on the band, or in the open popup.
    fn find_control(&self, frame: &Frame, item: Item, window: &Window, cx: &App) -> Option<Found> {
        let (gx, gy) = frame.groups_origin();
        let popup = self.open_popup(frame);
        for (index, (group, placed)) in frame
            .tab
            .groups
            .iter()
            .zip(&frame.layout.groups)
            .enumerate()
        {
            let in_popup;
            let (x, y, layout) = if placed.stage == Stage::Folded {
                if popup != Some(index) {
                    continue;
                }
                let (x, y, layout) = self.popup_place(frame, index, window, cx);
                in_popup = layout;
                (x + 1., y + 1. + POPUP_PAD, &in_popup)
            } else {
                (gx + placed.x, gy, placed)
            };
            let at = |r: Rect| Rect {
                x: x + r.x,
                y: y + r.y,
                ..r
            };
            match item {
                Item::Control(id) => {
                    if let Some(p) = layout
                        .controls
                        .iter()
                        .find(|p| group.controls[p.control].id == id)
                    {
                        return Some(Found {
                            control: &group.controls[p.control],
                            rect: at(p.rect),
                        });
                    }
                }
                Item::Launcher(id) if id == group.id => {
                    return Some(Found {
                        control: group.launcher.as_ref()?,
                        rect: at(layout.launcher?),
                    });
                }
                _ => {}
            }
        }
        None
    }

    /// The places the keyboard stops at, in order.
    fn ribbon_stops(&self, frame: &Frame, window: &Window, cx: &App) -> Vec<Item> {
        let of_group = |group: &'static Group, layout: &GroupLayout, out: &mut Vec<Item>| {
            out.extend(
                layout
                    .controls
                    .iter()
                    .map(|p| Item::Control(group.controls[p.control].id)),
            );
            if group.launcher.is_some() {
                out.push(Item::Launcher(group.id));
            }
        };
        let mut stops = Vec::new();
        // An open popup keeps the keyboard among its own controls.
        if let Some(index) = self.open_popup(frame) {
            let (_, _, layout) = self.popup_place(frame, index, window, cx);
            of_group(&frame.tab.groups[index], &layout, &mut stops);
            return stops;
        }
        stops.extend(frame.strip.iter().map(|(item, _, _)| *item));
        if self.ribbon.display.band_shown() {
            for (group, layout) in frame.tab.groups.iter().zip(&frame.layout.groups) {
                if layout.stage == Stage::Folded {
                    stops.push(Item::Folded(group.id));
                } else {
                    of_group(group, layout, &mut stops);
                }
            }
            stops.push(Item::Options);
        }
        stops
    }

    /// F10 or Alt: the keyboard goes to the selected tab and the KeyTips
    /// of the tabs show, or the keyboard goes back to the grid.
    pub(super) fn focus_ribbon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ribbon_keyboard(true, window, cx);
    }

    /// The keyboard goes to the selected tab, or back to the grid if the
    /// ribbon has it. `tips` shows the KeyTips of the tabs with it, as
    /// Alt and F10 do; F6 comes without them.
    pub(super) fn ribbon_keyboard(
        &mut self,
        tips: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // In the backstage view Alt shows or hides its KeyTips.
        if self.backstage_open() {
            self.ribbon.file_tips = tips && keytips_offered() && !self.ribbon.file_tips;
            cx.notify();
            return;
        }
        // A dialog that leaves the grid in reach (Find and Replace) keeps
        // Alt: it is its own window in Excel, where Alt shows its access
        // keys and no KeyTips.
        if self.is_modal() || (tips && self.dialog_has_keyboard(window)) {
            cx.propagate();
            return;
        }
        self.close_menu(cx);
        self.ribbon.legacy = None;
        self.ribbon.tips = None;
        if self.ribbon.keys.take().is_some() {
            self.ribbon.folded = None;
            self.ribbon.display.dismiss();
        } else {
            let frame = self.ribbon_frame(window, cx);
            self.ribbon.keys = Some(Item::Tab(frame.tab.id));
            self.ribbon.tips = (tips && keytips_offered()).then(KeyTips::new);
            if !self.ribbon.display.tabs_in_window() {
                self.ribbon.display.show();
            }
        }
        cx.notify();
    }

    /// The KeyTips shown, if the ribbon is in KeyTip mode.
    fn key_tip_mode(&self) -> Option<&KeyTips> {
        self.ribbon.keys.and(self.ribbon.tips.as_ref())
    }

    /// The badges drawn now: their keys and whether each can be chosen.
    #[cfg(test)]
    pub(super) fn key_tip_badges(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Vec<(&'static str, Item, bool)> {
        let Some(tips) = self.key_tip_mode() else {
            return Vec::new();
        };
        let frame = self.ribbon_frame(window, cx);
        self.key_tips(&frame, tips.level(), window, cx)
            .into_iter()
            .filter(|(tip, _)| tips.shows(tip.keys))
            .map(|(tip, _)| (tip.keys, tip.target, tip.enabled))
            .collect()
    }

    /// Selects the tab `id`.
    fn select_tab(&mut self, id: &'static str) {
        self.ribbon.tabs.select(id);
    }

    /// Alt with a letter or a digit, the ribbon not having the keyboard:
    /// as Alt alone and then the key, so Alt+H shows Home's KeyTips,
    /// Alt+F opens File and Alt+1 saves. A letter no badge begins with
    /// may begin a key sequence of Excel 2003's menus (Alt+E, S).
    /// Whether the ribbon took it.
    pub(super) fn ribbon_alt_letter(
        &mut self,
        letter: char,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !keytips_offered() || self.is_modal() {
            return false;
        }
        let frame = self.ribbon_frame(window, cx);
        let upper = letter.to_ascii_uppercase();
        let begins = self
            .key_tips(&frame, Level::Tabs, window, cx)
            .iter()
            .any(|(tip, _)| tip.keys.starts_with(upper));
        if begins {
            self.ribbon.keys = Some(Item::Tab(frame.tab.id));
            self.ribbon.tips = Some(KeyTips::new());
            self.ribbon.folded = None;
            if !self.ribbon.display.tabs_in_window() {
                self.ribbon.display.show();
            }
            self.key_tip_key(keytips::Key::Char(letter), window, cx);
            cx.notify();
            return true;
        }
        if let Some(legacy) = Legacy::begin(letter) {
            self.ribbon.legacy = Some(legacy);
            cx.notify();
            return true;
        }
        false
    }

    /// The badges of `level` in this frame: the keys of each, what it is
    /// on, whether that can be chosen, and where the badge goes in the
    /// window (the middle of its top edge).
    fn key_tips(
        &self,
        frame: &Frame,
        level: Level,
        window: &Window,
        cx: &Context<Self>,
    ) -> Vec<(keytips::Tip<Item>, (f32, f32))> {
        let (ox, oy) = frame.origin;
        let mut out = Vec::new();
        let mut tip = |keys: &'static str, target: Item, enabled: bool, at: (f32, f32)| {
            if !keys.is_empty() {
                out.push((
                    keytips::Tip {
                        keys,
                        target,
                        enabled,
                    },
                    at,
                ));
            }
        };
        let free = !frame.facts.modal;
        // A group's controls and launcher, the group's corner at (x, y).
        let of_group =
            |group: &'static Group,
             layout: &GroupLayout,
             span: Option<(f32, f32)>,
             (x, y): (f32, f32),
             tip: &mut dyn FnMut(&'static str, Item, bool, (f32, f32))| {
                for placed in &layout.controls {
                    let control = &group.controls[placed.control];
                    let state = control.state_in(&frame.facts);
                    let span = span.unwrap_or_else(|| rows_span(std::slice::from_ref(layout)));
                    // A split button's keys open its menu, which is there
                    // though its own command is missing.
                    let enabled =
                        free && (state.enabled || matches!(control.kind, Kind::Split { .. }));
                    let r = placed.rect;
                    let at = badge_place(control, placed.form, r, span);
                    tip(
                        control.keytip,
                        Item::Control(control.id),
                        enabled,
                        (x + at.0, y + at.1),
                    );
                }
                if let (Some(c), Some(r)) = (&group.launcher, layout.launcher) {
                    let enabled = free && c.state_in(&frame.facts).enabled;
                    tip(
                        c.keytip,
                        Item::Launcher(group.id),
                        enabled,
                        (x + r.x + r.w / 2., y + r.y + r.h),
                    );
                }
            };
        match level {
            Level::Tabs => {
                const DIGITS: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];
                let quick = self.quick_access(window, cx);
                for (i, (_, (x, y, side), enabled)) in quick.into_iter().enumerate().take(9) {
                    let at = (x + side / 2., y + side / 2.);
                    tip(DIGITS[i], Item::Quick(i), enabled && free, at);
                }
                for (i, (item, x, w)) in frame.strip.iter().enumerate() {
                    let keys = match item {
                        Item::Tab(_) => frame.tabs[i - 1].keytip,
                        _ => "F",
                    };
                    let at = (ox + x + w / 2., oy + TAB_STRIP_H - TAB_BADGE_UP);
                    tip(keys, *item, free, at);
                }
            }
            Level::Commands if self.ribbon.display.band_shown() => {
                let (gx, gy) = frame.groups_origin();
                let span = rows_span(&frame.layout.groups);
                for (group, layout) in frame.tab.groups.iter().zip(&frame.layout.groups) {
                    if layout.stage == Stage::Folded {
                        let at = (
                            gx + layout.x + layout.width / 2.,
                            gy + span.1 + LOW_BADGE_DOWN - BADGE_H / 2.,
                        );
                        tip(group.keytip, Item::Folded(group.id), free, at);
                    } else {
                        of_group(group, layout, Some(span), (gx + layout.x, gy), &mut tip);
                    }
                }
                let x = ox + CARD_X + frame.card_w() - tokens::SPACE_2 - OPTIONS_W / 2.;
                let y = oy + TAB_STRIP_H + BODY_H - tokens::SPACE_2 - OPTIONS_W;
                tip("ZR", Item::Options, free, (x, y));
            }
            Level::Commands => {}
            Level::Popup(id) => {
                if let Some(index) = self.open_popup(frame)
                    && frame.tab.groups[index].id == id
                {
                    let (x, y, layout) = self.popup_place(frame, index, window, cx);
                    let corner = (x + 1., y + 1. + POPUP_PAD);
                    of_group(&frame.tab.groups[index], &layout, None, corner, &mut tip);
                }
            }
        }
        out
    }

    /// A key in KeyTip mode. Whether the badges took it: an arrow or Tab
    /// puts them away and is the ribbon's own key.
    fn key_tip_key(
        &mut self,
        key: keytips::Key,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(mut tips) = self.ribbon.tips.take() else {
            return false;
        };
        let frame = self.ribbon_frame(window, cx);
        let list: Vec<keytips::Tip<Item>> = self
            .key_tips(&frame, tips.level(), window, cx)
            .into_iter()
            .map(|(tip, _)| tip)
            .collect();
        cx.notify();
        match tips.key(key, &list) {
            keytips::Outcome::Handled => self.ribbon.tips = Some(tips),
            keytips::Outcome::Navigate => return false,
            keytips::Outcome::Closed => self.ribbon_ran(cx),
            keytips::Outcome::Back(level) => {
                match level {
                    Level::Tabs => self.ribbon.keys = Some(Item::Tab(frame.tab.id)),
                    Level::Commands => {
                        if let Some(group) = self.ribbon.folded.take() {
                            self.ribbon.keys = Some(Item::Folded(group));
                        }
                    }
                    Level::Popup(_) => {}
                }
                self.ribbon.tips = Some(tips);
            }
            keytips::Outcome::Press(item) => match item {
                Item::Tab(id) => {
                    self.select_tab(id);
                    self.ribbon.display.show();
                    self.ribbon.folded = None;
                    self.ribbon.keys = Some(item);
                    tips.enter(Level::Commands);
                    self.ribbon.tips = Some(tips);
                }
                Item::Folded(id) => {
                    self.ribbon.folded = Some(id);
                    self.ribbon.keys = Some(item);
                    let frame = self.ribbon_frame(window, cx);
                    let stops = self.ribbon_stops(&frame, window, cx);
                    self.ribbon.keys = stops.first().copied().or(Some(item));
                    tips.enter(Level::Popup(id));
                    self.ribbon.tips = Some(tips);
                }
                Item::Quick(_) => {
                    self.ribbon_ran(cx);
                    self.ribbon_press(item, Half::Main, window, cx);
                }
                Item::File => {
                    // The backstage view opens with its own KeyTips.
                    self.ribbon_press(item, Half::Main, window, cx);
                    self.ribbon.file_tips = self.backstage_open();
                }
                Item::Options => {
                    self.ribbon.keys = Some(item);
                    self.ribbon_press(item, Half::Main, window, cx);
                    self.show_menu_cues();
                    self.ribbon.tip_menu = self.menu_open().then_some(tips.level());
                }
                Item::Control(_) | Item::Launcher(_) => {
                    // The keys of a split button open its menu, as Excel's
                    // do; the menu then takes its own access keys.
                    let split = self
                        .find_control(&frame, item, window, cx)
                        .is_some_and(|f| matches!(f.control.kind, Kind::Split { .. }));
                    let half = if split { Half::Arrow } else { Half::Main };
                    self.ribbon.keys = Some(item);
                    self.ribbon_press(item, half, window, cx);
                    self.show_menu_cues();
                    self.ribbon.tip_menu = self.menu_open().then_some(tips.level());
                }
            },
        }
        true
    }

    /// A key while the ribbon has the keyboard: `None` when it has not,
    /// else whether the ribbon took the key.
    pub(super) fn ribbon_keystroke(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        let m = &keystroke.modifiers;
        let name = keystroke.key.as_str();
        let modifier = matches!(name, "alt" | "shift" | "control" | "platform" | "function");
        let shortcut = m.control || m.platform;
        // The backstage view's KeyTips: an item's letter chooses it, and
        // any other key puts the badges away and is the view's own.
        if self.ribbon.file_tips {
            if !self.backstage_open() {
                self.ribbon.file_tips = false;
            } else if !modifier {
                self.ribbon.file_tips = false;
                cx.notify();
                let item = super::backstage::Item::NAV
                    .into_iter()
                    .find(|i| !shortcut && !m.alt && i.keytip().eq_ignore_ascii_case(name));
                if let Some(item) = item {
                    self.backstage_press(item, window, cx);
                    return Some(true);
                }
                // Escape puts the badges away and leaves the view open.
                return (name == "escape").then_some(true);
            }
        }
        let tip_key = || {
            let mut chars = name.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_alphanumeric() => keytips::Key::Char(c),
                _ if name == "escape" => keytips::Key::Escape,
                _ if matches!(
                    name,
                    "left" | "right" | "up" | "down" | "tab" | "enter" | "space" | "home" | "end"
                ) =>
                {
                    keytips::Key::Move
                }
                _ => keytips::Key::Other,
            }
        };
        // A dialog has the keys, though the ribbon had them when it opened.
        if self.is_modal() && (self.ribbon.keys.is_some() || self.ribbon.legacy.is_some()) {
            self.drop_ribbon_keys(cx);
            return None;
        }
        // A sequence of the old menus has every key until it ends.
        if let Some(mut legacy) = self.ribbon.legacy.take() {
            cx.notify();
            if shortcut {
                return Some(false);
            }
            if modifier {
                self.ribbon.legacy = Some(legacy);
                return Some(false);
            }
            match legacy.key(tip_key()) {
                LegacyOutcome::Handled => self.ribbon.legacy = Some(legacy),
                LegacyOutcome::Closed => {}
                LegacyOutcome::Run(action) => {
                    window.focus(&self.focus, cx);
                    window.dispatch_action(action(), cx);
                }
            }
            return Some(true);
        }
        let at = self.ribbon.keys?;
        // A shortcut takes the keyboard back and runs; the keys that
        // give the ribbon the keyboard take it back through their action.
        // Ctrl with Left or Right goes to the first control of the group
        // before or after, as in Excel.
        if m.control && matches!(name, "left" | "right") && self.ribbon.tips.is_none() {
            let frame = self.ribbon_frame(window, cx);
            let stops = self.ribbon_stops(&frame, window, cx);
            let starts = group_starts(&frame);
            let place = |item: &Item| stops.iter().position(|s| s == item);
            if let (Some(index), false) = (place(&at), starts.is_empty()) {
                let group = starts
                    .iter()
                    .rposition(|s| place(s).is_some_and(|i| i <= index));
                let n = starts.len() as isize;
                let by = if name == "right" { 1 } else { -1 };
                let to = match group {
                    Some(g) => (g as isize + by).rem_euclid(n) as usize,
                    None => 0,
                };
                self.ribbon.keys = Some(starts[to]);
                self.reveal_ribbon_keys(window, cx);
                cx.notify();
                return Some(true);
            }
        }
        if shortcut || matches!(name, "alt" | "f6" | "f10") {
            if shortcut {
                self.ribbon_ran(cx);
            }
            return Some(false);
        }
        if modifier {
            return Some(false);
        }
        if m.alt && name.chars().count() == 1 {
            // Alt with a letter starts the KeyTips over, from the tabs.
            self.ribbon.keys = None;
            self.ribbon.tips = None;
            self.ribbon.folded = None;
            return None;
        }
        if self.ribbon.tips.is_some() && self.key_tip_key(tip_key(), window, cx) {
            return Some(true);
        }
        let frame = self.ribbon_frame(window, cx);
        let stops = self.ribbon_stops(&frame, window, cx);
        let index = stops.iter().position(|s| *s == at);
        let on_strip = matches!(at, Item::File | Item::Tab(_));
        let step = |by: isize| {
            let n = stops.len() as isize;
            let from = index.map_or(if by > 0 { -1 } else { 0 }, |i| i as isize);
            stops
                .get((from + by).rem_euclid(n.max(1)) as usize)
                .copied()
        };
        let to = match name {
            "escape" => {
                if let Some(group) = self.ribbon.folded.take() {
                    Some(Item::Folded(group))
                } else {
                    self.ribbon_ran(cx);
                    return Some(true);
                }
            }
            "tab" if m.shift => step(-1),
            "tab" | "right" => step(1),
            "left" => step(-1),
            "home" => stops.first().copied(),
            "end" => stops.last().copied(),
            "up" if !on_strip && self.open_popup(&frame).is_none() => Some(Item::Tab(frame.tab.id)),
            "down" if on_strip => {
                if at == Item::File {
                    self.ribbon_press(at, Half::Main, window, cx);
                    return Some(true);
                }
                self.ribbon.display.show();
                let stops = self.ribbon_stops(&frame, window, cx);
                stops
                    .into_iter()
                    .find(|s| !matches!(s, Item::File | Item::Tab(_)))
            }
            "down" => {
                self.ribbon_press(at, Half::Arrow, window, cx);
                return Some(true);
            }
            "enter" | "space" => {
                self.ribbon_press(at, Half::Main, window, cx);
                return Some(true);
            }
            _ => None,
        };
        if let Some(to) = to {
            if let Item::Tab(id) = to {
                self.select_tab(id);
            }
            self.ribbon.keys = Some(to);
            self.reveal_ribbon_keys(window, cx);
            cx.notify();
        }
        Some(true)
    }

    /// The selected chart or picture was double-clicked: the first of
    /// its contextual tabs is selected (`ribbon/tabs.rs`).
    /// A header or footer was clicked into: its tab is selected.
    pub(super) fn ribbon_opened_header(&mut self) {
        self.ribbon
            .tabs
            .activate(crate::ribbon::model::Context::HeaderFooter);
    }

    /// An equation was put in: its tab is selected.
    pub(super) fn ribbon_opened_equation(&mut self) {
        self.ribbon
            .tabs
            .activate(crate::ribbon::model::Context::Equation);
    }

    pub(super) fn ribbon_opened_drawing(&mut self, cx: &mut Context<Self>) {
        let context = match self.state.selected_drawing().map(|d| &d.kind) {
            Some(zcel_core::DrawingKind::Chart(_)) if self.state.chart_pivot().is_some() => {
                crate::ribbon::model::Context::PivotChart
            }
            Some(zcel_core::DrawingKind::Chart(_)) => crate::ribbon::model::Context::Chart,
            Some(zcel_core::DrawingKind::Picture(_)) => crate::ribbon::model::Context::Picture,
            Some(zcel_core::DrawingKind::Shape(_)) => crate::ribbon::model::Context::Shape,
            Some(zcel_core::DrawingKind::Diagram(_)) => crate::ribbon::model::Context::Diagram,
            Some(zcel_core::DrawingKind::Slicer(_)) => crate::ribbon::model::Context::Slicer,
            Some(zcel_core::DrawingKind::Timeline(_)) => crate::ribbon::model::Context::Timeline,
            _ => return,
        };
        self.ribbon.tabs.activate(context);
        cx.notify();
    }

    /// Opens `items` under the rectangle of what was pressed, as its menu.
    fn ribbon_menu(
        &mut self,
        owner: &'static str,
        items: Vec<MenuItem>,
        at: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.menu_from(owner) {
            self.close_menu(cx);
            return;
        }
        window.focus(&self.focus, cx);
        self.open_menu_from(owner, items, point(px(at.0), px(at.1)), cx);
    }

    /// Runs what `item` does when pressed: with the pointer, with Enter,
    /// or by a screen reader.
    pub(super) fn ribbon_press(
        &mut self,
        item: Item,
        half: Half,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ribbon.tip_menu = None;
        let frame = self.ribbon_frame(window, cx);
        let (ox, oy) = frame.origin;
        match item {
            Item::File => self.toggle_backstage(window, cx),
            Item::Tab(id) => {
                let keys = self.ribbon.keys;
                self.close_menu(cx);
                self.ribbon.keys = keys;
                // The selected tab pressed again puts the band away.
                if frame.tab.id == id && self.ribbon.display.band_over_grid() && half == Half::Main
                {
                    self.ribbon.display.dismiss();
                } else {
                    self.ribbon.display.show();
                }
                self.select_tab(id);
                self.ribbon.folded = None;
                cx.notify();
            }
            Item::Options => {
                let x = ox + CARD_X + frame.card_w() - 180.;
                let y = oy + TAB_STRIP_H + BODY_H;
                let items = options_menu(self.ribbon.display.mode());
                self.ribbon_menu(OPTIONS_MENU, items, (x.max(0.), y), window, cx);
            }
            Item::Quick(index) => {
                if let Some((control, _, _)) = self.quick_access(window, cx).get(index) {
                    self.press_quick(*control, window, cx);
                }
            }
            Item::Folded(id) => {
                let (keys, folded) = (self.ribbon.keys, self.ribbon.folded);
                self.close_menu(cx);
                self.ribbon.keys = keys;
                self.ribbon.folded = (folded != Some(id)).then_some(id);
                // The keyboard, if it is here, goes into the popup.
                if self.ribbon.keys.is_some() {
                    self.ribbon.keys = Some(item);
                    if self.ribbon.folded.is_some() {
                        let stops = self.ribbon_stops(&frame, window, cx);
                        self.ribbon.keys = stops.first().copied().or(Some(item));
                    }
                }
                cx.notify();
            }
            Item::Control(_) | Item::Launcher(_) => {
                let Some(found) = self.find_control(&frame, item, window, cx) else {
                    return;
                };
                let control = found.control;
                let state = control.state_in(&frame.facts);
                let under = (found.rect.x, found.rect.y + found.rect.h);
                // The text of a box is typed in; its arrow opens the list.
                if matches!(
                    control.kind,
                    Kind::Combo { .. } | Kind::Spin { .. } | Kind::TextField { .. }
                ) && half == Half::Main
                    && is_typed(control.id)
                {
                    if state.enabled && !frame.facts.modal {
                        let value = state.value.clone().unwrap_or_default();
                        self.ribbon_type(control.id, &value, window, cx);
                    }
                    return;
                }
                if self.ribbon.typing.take().is_some() {
                    cx.notify();
                }
                let menu = match (control.kind, half) {
                    (Kind::Split { menu }, Half::Arrow) => Some(menu),
                    (Kind::Split { .. }, Half::Main) => None,
                    (Kind::Dropdown { menu } | Kind::Combo { menu, .. }, _) => Some(menu),
                    _ => None,
                };
                // The theme's lists are galleries, drawn as what they give.
                if let Some(gallery) = super::book_themes::Gallery::of(control.id) {
                    if state.enabled && !frame.facts.modal {
                        self.close_menu(cx);
                        self.open_theme_gallery(gallery, window, cx);
                    }
                    return;
                }
                // So is the Shapes gallery, and the palette of Shape Fill.
                if menu.is_some()
                    && let Some(gallery) = super::shape_tools::gallery_of(control.id)
                        .or_else(|| super::picture_tools::gallery_of(control.id))
                        .or_else(|| super::equation::gallery_of(control.id))
                {
                    if state.enabled && !frame.facts.modal {
                        self.close_menu(cx);
                        self.ribbon_ran(cx);
                        window.focus(&self.focus, cx);
                        window.dispatch_action(gallery, cx);
                    }
                    return;
                }
                if let Some(menu) = menu {
                    // A split button's arrow opens though its command is missing.
                    let open = state.enabled || matches!(control.kind, Kind::Split { .. });
                    if open && !frame.facts.modal {
                        self.ribbon_menu(control.id, menu(&frame.facts), under, window, cx);
                    }
                    return;
                }
                if half == Half::Arrow {
                    return;
                }
                // What was last chosen from its menu, else its own command:
                // Borders rules under the selection until a border is
                // chosen.
                let action = self
                    .remembered(control.id)
                    .map(|a| a.boxed_clone())
                    .or_else(|| match control.run {
                        Run::Action(action) => Some(action(&frame.facts)),
                        _ => None,
                    });
                if let (Some(action), true) = (action, state.enabled) {
                    self.close_menu(cx);
                    self.ribbon_ran(cx);
                    window.focus(&self.focus, cx);
                    window.dispatch_action(action, cx);
                }
            }
        }
    }

    /// A part of the ribbon that can be pressed, before it is dressed:
    /// its node for a screen reader, its tooltip, and the press itself.
    /// `popup` is whether what it opens is open, for a part that opens
    /// something.
    #[allow(clippy::too_many_arguments)]
    fn wired(
        &self,
        id: impl Into<ElementId>,
        access: Access,
        look: Look,
        popup: Option<bool>,
        tip: Option<Tip>,
        press: Press,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let el = access
            .disabled(!look.enabled)
            .current(look.current)
            .apply(div().id(id));
        let el = match popup {
            Some(open) => on_expand(el, open, cx, press.clone()),
            None => on_press(el, cx, press.clone()),
        };
        let el = match tip {
            Some(tip) => controls::tooltip(el, tip.text()),
            None => el,
        };
        el.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                press(this, window, cx);
            }),
        )
    }

    /// A pressable part dressed as a button with no border at rest, or
    /// as a field's box: the shared controls, at the ribbon's own sizes.
    #[allow(clippy::too_many_arguments)]
    fn part(
        &self,
        id: impl Into<ElementId>,
        access: Access,
        look: Look,
        popup: Option<bool>,
        tip: Option<Tip>,
        press: Press,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let el = self.wired(id, access, look, popup, tip, press, cx);
        if look.boxed {
            let el = controls::field_box(el, look.on, !look.enabled);
            return controls::focus_ring(el, look.current).when(look.enabled, |d| {
                d.cursor_pointer()
                    .hover(|d| d.border_color(colors::stroke_control_hover()))
            });
        }
        let subtle = Button::Subtle { on: look.on };
        controls::button(el, subtle, look.current, !look.enabled)
            .px_0()
            .min_w_0()
    }

    /// The previews a gallery shows in the ribbon, `shown` of them: the
    /// row of its styles that holds the one in use, drawn as the
    /// gallery's own dialog draws them. Empty for a gallery zcel has no
    /// previews for, which is then drawn as a button.
    fn gallery_previews(&self, id: &str, shown: usize) -> Vec<GalleryPreview> {
        // The row of `shown` styles that holds the one at `current`.
        let row = |current: Option<usize>, count: usize| {
            let start = current.map_or(0, |at| at / shown.max(1) * shown.max(1));
            start..(start + shown).min(count)
        };
        match id {
            TABLE_STYLES => {
                if self.state.active_table().is_none() {
                    return Vec::new();
                }
                let (names, current) = self.table_style_names();
                let at = current
                    .as_ref()
                    .and_then(|c| names.iter().position(|n| n.eq_ignore_ascii_case(c)));
                row(at, names.len())
                    .map(|i| {
                        let name = names[i].clone();
                        let picture = self.table_style_swatch(&name);
                        let style = name.clone();
                        GalleryPreview {
                            name: name.into(),
                            selected: at == Some(i),
                            picture,
                            pick: Rc::new(move |this, window, cx| {
                                this.ribbon_ran(cx);
                                window.focus(&this.focus, cx);
                                this.update(cx, |s| {
                                    let _ = s.set_table_style(&style);
                                });
                            }),
                            style: None,
                        }
                    })
                    .collect()
            }
            PICTURE_STYLES => {
                let all = self.style_previews();
                let at = all.iter().position(|(_, has, _)| *has);
                let shown = row(at, all.len());
                let shown = all.into_iter().take(shown.end).skip(shown.start);
                shown
                    .map(|(choice, selected, picture)| GalleryPreview {
                        name: choice.name.clone(),
                        selected,
                        picture,
                        pick: Rc::new(move |this, window, cx| {
                            this.ribbon_ran(cx);
                            window.focus(&this.focus, cx);
                            this.update(cx, |s| {
                                s.edit_shapes(&choice.edits);
                            });
                        }),
                        style: None,
                    })
                    .collect()
            }
            PIVOT_STYLES => {
                let Some(current) = self.pivot_style() else {
                    return Vec::new();
                };
                let names = self.state.book.pivot_style_names();
                let at = current
                    .as_ref()
                    .and_then(|c| names.iter().position(|n| n.eq_ignore_ascii_case(c)));
                row(at, names.len())
                    .map(|i| {
                        let name = names[i].clone();
                        GalleryPreview {
                            name: name.clone().into(),
                            selected: at == Some(i),
                            picture: self.pivot_style_swatch(&name),
                            pick: Rc::new(move |this, window, cx| {
                                this.ribbon_ran(cx);
                                window.focus(&this.focus, cx);
                                this.refusable(cx, |s| s.set_pivot_style(Some(&name)));
                            }),
                            style: None,
                        }
                    })
                    .collect()
            }
            CELL_STYLES => {
                let (styles, current) = self.cell_style_list();
                let at = styles.iter().position(|(_, s)| s.name == current);
                let preview = |i: usize| {
                    let style = &styles[i].1;
                    let name = style.name;
                    GalleryPreview {
                        name: name.name().into(),
                        selected: name == current,
                        picture: cell_styles::picture(name.name(), &style.look, cell_styles::CELL),
                        pick: Rc::new(move |this, window, cx| {
                            this.ribbon_ran(cx);
                            this.pick_cell_style(name, window, cx);
                        }),
                        style: Some(name),
                    }
                };
                row(at, styles.len()).map(preview).collect()
            }
            SLICER_STYLES_BOX => {
                if self.state.selected_slicer().is_none() {
                    return Vec::new();
                }
                let at = self.slicer_style_at();
                row(at, zcel_core::SLICER_STYLES.len())
                    .map(|i| {
                        let name = zcel_core::SLICER_STYLES[i];
                        GalleryPreview {
                            name: super::slicer_dialogs::slicer_style_label(name).into(),
                            selected: at == Some(i),
                            picture: self.slicer_style_swatch(name, (40., 50.)),
                            pick: Rc::new(move |this, window, cx| {
                                this.ribbon_ran(cx);
                                window.focus(&this.focus, cx);
                                this.pick_slicer_style(i, cx);
                            }),
                            style: None,
                        }
                    })
                    .collect()
            }
            TIMELINE_STYLES_BOX => {
                if self.state.selected_timeline().is_none() {
                    return Vec::new();
                }
                let at = self.timeline_style_at();
                row(at, zcel_core::TIMELINE_STYLES.len())
                    .map(|i| {
                        let name = zcel_core::TIMELINE_STYLES[i];
                        GalleryPreview {
                            name: super::slicer_dialogs::slicer_style_label(name).into(),
                            selected: at == Some(i),
                            picture: self.timeline_style_swatch(name, (74., 50.)),
                            pick: Rc::new(move |this, window, cx| {
                                this.ribbon_ran(cx);
                                window.focus(&this.focus, cx);
                                this.pick_timeline_style(i, cx);
                            }),
                            style: None,
                        }
                    })
                    .collect()
            }
            CHART_STYLES => {
                let (styles, at) = self.chart_style_list();
                row(at, styles.len())
                    .map(|i| {
                        let style = styles[i];
                        GalleryPreview {
                            name: super::chart_styles::style_name(i).into(),
                            selected: at == Some(i),
                            picture: self.chart_style_picture(i),
                            pick: Rc::new(move |this, window, cx| {
                                this.ribbon_ran(cx);
                                window.focus(&this.focus, cx);
                                this.pick_chart_style(style, cx);
                            }),
                            style: None,
                        }
                    })
                    .collect()
            }
            SMARTART_LAYOUTS | SMARTART_STYLES => {
                let which = match id {
                    SMARTART_LAYOUTS => super::smartart_design::Which::Layouts,
                    _ => super::smartart_design::Which::Styles,
                };
                let all = self.smartart_choices(which);
                let at = all.iter().position(|c| c.1);
                let shown = row(at, all.len());
                let shown = all.into_iter().take(shown.end).skip(shown.start);
                shown
                    .map(|(name, selected, picture, design)| GalleryPreview {
                        name: name.into(),
                        selected,
                        picture,
                        pick: Rc::new(move |this, window, cx| {
                            this.ribbon_ran(cx);
                            window.focus(&this.focus, cx);
                            this.pick_smartart(design, cx);
                        }),
                        style: None,
                    })
                    .collect()
            }
            SPARKLINE_STYLES_BOX => {
                let count = zcel_core::SPARKLINE_STYLES.len();
                let at =
                    (0..count).find(|i| self.sparkline_style_bars(*i).is_some_and(|(_, on)| on));
                row(at, count)
                    .filter_map(|i| {
                        let (picture, selected) = self.sparkline_style_bars(i)?;
                        Some(GalleryPreview {
                            name: zcel_core::SPARKLINE_STYLES[i].name.into(),
                            selected,
                            picture,
                            pick: Rc::new(move |this, window, cx| {
                                this.ribbon_ran(cx);
                                window.focus(&this.focus, cx);
                                this.update(cx, |s| {
                                    s.set_sparkline_style(i);
                                });
                            }),
                            style: None,
                        })
                    })
                    .collect()
            }
            super::equation::SYMBOLS => self
                .equation_symbols(shown)
                .into_iter()
                .map(|(name, picture, pick)| GalleryPreview {
                    name,
                    selected: false,
                    picture,
                    pick,
                    style: None,
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// A control where the fold put it, relative to its group. Each form
    /// is drawn by a function of its own, and each part of a form that
    /// builds many elements: unoptimised, every element a function builds
    /// has room in the function's frame, and one function for them all
    /// took a quarter of a megabyte of the main thread's stack.
    fn control_el(
        &self,
        frame: &Frame,
        group: &'static Group,
        placed: &Placed,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = Drawn::new(
            self,
            frame,
            &group.controls[placed.control],
            placed,
            window,
            cx,
        );
        match (placed.form, c.control.kind) {
            (Form::Large | Form::Collapsed, _) => self.large_el(&c, window, cx),
            // A field: a combo box, a spin box, a text field, or a
            // gallery's band.
            (Form::Narrow(_), _)
            | (Form::Labeled, Kind::Combo { .. } | Kind::Spin { .. } | Kind::TextField { .. }) => {
                self.field_el(&c, window, cx)
            }
            (Form::Labeled, Kind::CheckBox) => self.check_el(&c, cx),
            _ => self.small_el(&c, cx),
        }
    }

    /// The arrow half of a split button, which opens its menu: `dressed`
    /// as a button of its own, or bare for the split button to dress.
    fn more_el(&self, c: &Drawn, dressed: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let access = Access::new(Role::Button, "More Options")
            .popup(HasPopup::Menu)
            .expanded(c.menu_open);
        let facts = &c.frame.facts;
        // A split button's arrow opens though its command is off, unless
        // it has nothing to open.
        let opens = match c.control.kind {
            Kind::Split { menu } => c.state.enabled || !menu(facts).is_empty(),
            _ => true,
        };
        let look = Look {
            enabled: !facts.modal && opens,
            on: c.menu_open,
            current: false,
            boxed: false,
        };
        let press = presser(c.item, Half::Arrow);
        let id = (c.control.id, 1usize);
        if dressed {
            self.part(id, access, look, Some(c.menu_open), None, press, cx)
        } else {
            self.wired(id, access, look, Some(c.menu_open), None, press, cx)
        }
    }

    /// A large control: its icon over its label.
    fn large_el(&self, c: &Drawn, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let control = c.control;
        let label = self.large_label(c, window, cx);
        let icon = div().mt(px(7.)).h(px(LARGE_ICON)).children(icon_el(
            control.icon,
            LARGE_ICON,
            c.on,
            c.icon_color,
            c.accent,
        ));
        if c.split {
            return self.large_split_el(c, icon, label, cx);
        }
        let opens = matches!(control.kind, Kind::Dropdown { .. });
        let role = c.access(Role::Button, c.name.clone());
        let role = if opens {
            role.popup(HasPopup::Menu).expanded(c.menu_open)
        } else {
            role
        };
        c.at(self.part(
            control.id,
            role,
            Look {
                on: c.on || c.menu_open,
                ..c.look()
            },
            opens.then_some(c.menu_open),
            Some(c.tip()),
            presser(c.item, Half::Main),
            cx,
        ))
        .flex_col()
        .justify_start()
        .child(icon)
        .child(div().mt(px(tokens::SPACE_2)).child(label))
        .into_any_element()
    }

    /// A large control's label, on one line or two, with its arrow.
    fn large_label(&self, c: &Drawn, window: &Window, cx: &App) -> Div {
        let control = c.control;
        let lines = fold::label_lines(
            c.state.label.unwrap_or(control.caption()),
            control.has_arrow(),
            &c.frame.metrics,
            &Shaped::new(window, cx, tokens::TYPE_BODY),
        );
        let arrow = control.has_arrow();
        let line = |s: &'static str, with_arrow: bool| {
            div()
                .h(px(tokens::TYPE_BODY.line))
                .flex()
                .items_center()
                .child(c.text(s.into()))
                .when(with_arrow, |d| d.child(chevron(c.icon_color)))
        };
        let label = div().flex().flex_col().items_center();
        match lines {
            (one, None) => label
                .child(line(one, false))
                .when(arrow, |d| d.child(chevron(c.icon_color))),
            (a, Some(b)) => label.child(line(a, false)).child(line(b, arrow)),
        }
    }

    /// A large split button: the icon's half runs the command, the
    /// label's opens the menu.
    fn large_split_el(
        &self,
        c: &Drawn,
        icon: Div,
        label: Div,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let control = c.control;
        let main = self
            .part(
                control.id,
                c.access(Role::Button, c.name.clone()),
                self.main_look(c),
                None,
                Some(c.tip()),
                presser(c.item, Half::Main),
                cx,
            )
            .h(px(LARGE_TOP))
            .w_full()
            .flex_col()
            .justify_start()
            .child(icon);
        let more = self
            .more_el(c, true, cx)
            .flex_1()
            .w_full()
            .flex_col()
            .justify_start()
            .child(label);
        let group = Access::new(Role::Group, c.name.clone()).apply(div().id((control.id, 2usize)));
        c.at(group)
            .flex()
            .flex_col()
            .child(main)
            .child(more)
            .into_any_element()
    }

    /// A field: a combo box, a spin box, a text field, or a gallery's band.
    fn field_el(&self, c: &Drawn, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(band) = self.gallery_band_el(c, cx) {
            return band;
        }
        let control = c.control;
        let r = c.placed.rect;
        let field = self.field_box_el(c, window, cx);
        if c.placed.form == Form::Labeled {
            // The label, a colon, and the field at the right.
            let width = match control.kind {
                Kind::Combo { widths, .. } => widths.first().copied().unwrap_or(r.w),
                Kind::Spin { width } | Kind::TextField { width } => width,
                _ => r.w,
            };
            let field = match slicer_spin(control.id) {
                Some(what) => self.slicer_spin_el(c, what, field, cx),
                None => field,
            };
            return div()
                .absolute()
                .left(px(r.x))
                .top(px(r.y))
                .w(px(r.w))
                .h(px(r.h))
                .flex()
                .items_center()
                .justify_between()
                .child(c.text(format!("{}:", c.caption).into()))
                .child(field.w(px(width)).h_full())
                .into_any_element();
        }
        if let Some(what) = slicer_spin(control.id) {
            return c
                .at(self.slicer_spin_el(c, what, field, cx))
                .into_any_element();
        }
        // The arrow of a box that is typed in opens its list.
        let item = c.item;
        let lists = matches!(control.kind, Kind::Combo { .. } | Kind::Spin { .. });
        let arrow = (lists && is_typed(control.id) && c.state.enabled).then(|| {
            div()
                .absolute()
                .top_0()
                .right_0()
                .h_full()
                .w(px(COMBO_ARROW + 1.))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.ribbon_press(item, Half::Arrow, window, cx);
                    }),
                )
        });
        c.at(field).children(arrow).into_any_element()
    }

    /// A gallery with previews: as many as the template has columns, and
    /// a button that opens the rest. `None` for a gallery zcel has no
    /// previews for, and for any other field.
    fn gallery_band_el(&self, c: &Drawn, cx: &mut Context<Self>) -> Option<AnyElement> {
        let control = c.control;
        let (
            Kind::Gallery {
                columns,
                item: item_w,
                ..
            },
            Form::Narrow(nth),
        ) = (control.kind, c.placed.form)
        else {
            return None;
        };
        let shown = columns
            .get(usize::from(nth))
            .or(columns.last())
            .map_or(1, |n| usize::from(*n));
        let rows = gallery_rows(control.id);
        let previews = self.gallery_previews(control.id, shown * rows);
        if previews.is_empty() {
            return None;
        }
        let count = previews.len();
        let look = c.look();
        let enabled = c.state.enabled;
        let mut cells = previews.into_iter().enumerate().map(|(i, preview)| {
            let cell = self.wired(
                (control.id, 10 + i),
                Access::new(Role::ListBoxOption, preview.name.clone())
                    .selected(preview.selected)
                    .place(i, count),
                look,
                None,
                None,
                preview.pick,
                cx,
            );
            controls::tooltip(
                controls::gallery_cell(cell, preview.selected, false),
                preview.name,
            )
            .w(px(item_w - 2.))
            .min_w_0()
            .mx(px(1.))
            .h_full()
            .debug_selector(|| format!("{}-{i}", control.id))
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .when(!enabled, |d| d.opacity(0.5))
            .when_some(preview.style, |d, name| {
                d.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.open_style_menu(name, event.position, cx);
                    }),
                )
            })
            .child(preview.picture)
        });
        // Row by row, not wrapped: the cells' widths, rounded to device
        // pixels, may add up to more than the band's, and the last would
        // go to a row under it.
        let lines: Vec<Div> = (0..count.div_ceil(shown))
            .map(|_| {
                div()
                    .flex()
                    .w_full()
                    .h(gpui::relative(1. / rows as f32))
                    .children(cells.by_ref().take(shown))
            })
            .collect();
        let rest = self
            .part(
                (control.id, 1usize),
                // Excel names the button that opens a gallery after the
                // gallery.
                Access::new(Role::Button, c.name.clone())
                    .popup(HasPopup::Dialog)
                    // Without a state UI Automation refuses to expand it.
                    .expanded(false),
                look,
                Some(false),
                Some(c.tip()),
                presser(c.item, Half::Main),
                cx,
            )
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(chevron(c.icon_color));
        let band = c
            .access(Role::ListBox, c.name.clone())
            .apply(div().id(control.id));
        Some(
            controls::focus_ring(c.at(band), c.current)
                .flex()
                .radius_medium()
                .border_1()
                .border_color(colors::stroke1())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w(px(item_w * shown as f32))
                        .h_full()
                        .children(lines),
                )
                .child(rest)
                .into_any_element(),
        )
    }

    /// A field's box, dressed as its kind is.
    fn field_box_el(&self, c: &Drawn, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let control = c.control;
        let (role, popup) = match control.kind {
            Kind::Combo { .. } => (Role::ComboBox, Some(HasPopup::Listbox)),
            Kind::Spin { .. } => (Role::SpinButton, None),
            Kind::Gallery { .. } => (Role::ListBox, None),
            _ => (Role::TextInput, None),
        };
        let mut role = c.access(role, c.name.clone());
        if let Some(popup) = popup {
            role = role.popup(popup).expanded(c.menu_open);
        }
        let gallery = matches!(control.kind, Kind::Gallery { .. });
        let shown: SharedString = match (&c.state.value, gallery) {
            (Some(value), _) => value.clone(),
            (None, true) => c.caption.clone(),
            (None, false) => "".into(),
        };
        let disabled = !c.state.enabled;
        let typed = is_typed(control.id);
        let typing = self.typing_in(control.id);
        // While it is typed in, the box reads what is typed.
        let role = match self.ribbon_text().filter(|_| typing) {
            Some(text) => role.value(text.text().to_owned()),
            None => role,
        };
        let role = if typed { role.editable() } else { role };
        // A box that is typed in is pressed to type; its list opens from
        // its arrow, for a screen reader too.
        let el = self.wired(
            control.id,
            role,
            c.look(),
            popup.filter(|_| !typed).map(|_| c.menu_open),
            Some(c.tip()),
            presser(c.item, Half::Main),
            cx,
        );
        let el = if typed && !disabled {
            let (id, start) = (control.id, presser(c.item, Half::Main));
            let enter: Press = Rc::new(move |this, window, cx| {
                if this.typing_in(id) {
                    window.focus(&this.ribbon.type_focus, cx);
                } else {
                    start(this, window, cx);
                }
            });
            on_set_text(el, cx, enter)
        } else {
            el
        };
        let el = if typed && matches!(control.kind, Kind::Combo { .. }) {
            on_expand(el, c.menu_open, cx, presser(c.item, Half::Arrow))
        } else {
            el
        };
        match control.kind {
            Kind::Combo { .. } | Kind::Spin { .. } | Kind::TextField { .. } if typing => {
                self.typing_box_el(c, el, window, cx)
            }
            Kind::Spin { .. } if slicer_spin(control.id).is_some() => controls::focus_ring(
                controls::text_field(el, false, disabled).child(c.text(shown)),
                c.current,
            ),
            Kind::Combo { .. } | Kind::Spin { .. } => controls::combo_box_sized(
                el,
                c.text(shown),
                c.current,
                c.menu_open,
                disabled,
                COMBO_ARROW,
            )
            .when(typed && !disabled, |d| d.cursor_text()),
            Kind::TextField { .. } => controls::focus_ring(
                controls::text_field(el, false, disabled).child(c.text(shown)),
                c.current,
            ),
            // A gallery without previews: its name, and the arrow that
            // opens it.
            _ => controls::focus_ring(controls::field_box(el, false, disabled), c.current)
                .flex()
                .items_center()
                .when(!disabled, |d| d.cursor_pointer())
                .child(div().flex_1().flex().justify_center().child(c.text(shown)))
                .child(div().mr(px(tokens::SPACE_4)).child(chevron(c.icon_color))),
        }
    }

    /// A box of the Slicer or Timeline tab with the arrows that step it.
    fn slicer_spin_el(
        &self,
        c: &Drawn,
        what: SlicerMeasure,
        field: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let half = |up: bool, cx: &mut Context<Self>| {
            let name = if up { "More" } else { "Less" };
            let press: Press = Rc::new(move |this: &mut Workbook, _, cx| {
                this.step_slicer_measure(what, up, cx);
            });
            let el = Access::new(Role::Button, name)
                .disabled(!c.state.enabled)
                .apply(div().id(name));
            let by_pointer = press.clone();
            on_press(el, cx, press).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    by_pointer(this, window, cx);
                }),
            )
        };
        let arrows = controls::spin_arrows(half(true, cx), half(false, cx), !c.state.enabled);
        field
            .relative()
            .pr_0()
            .child(div().absolute().top_0().right_0().h_full().child(arrows))
    }

    /// The selected slicer or timeline.
    fn measured_drawing(&self) -> Option<zcel_core::DrawingId> {
        let slicer = self.state.selected_slicer().map(|(id, _)| id);
        slicer.or_else(|| self.state.selected_timeline().map(|(id, _)| id))
    }

    /// One step of a measure of the selected slicer or timeline, up or down.
    fn step_slicer_measure(&mut self, what: SlicerMeasure, up: bool, cx: &mut Context<Self>) {
        self.ribbon.typing = None;
        if let Some(id) = self.measured_drawing()
            && let Some(value) = self.state.slicer_measure(id, what)
        {
            let to = what.step(value, up);
            self.update(cx, |s| s.set_slicer_measure(id, what, to));
        }
    }

    /// A combo box being typed in: the text being typed, and the keys
    /// that finish it.
    fn typing_box_el(
        &self,
        c: &Drawn,
        el: Stateful<Div>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let item = c.item;
        let value = self
            .text_view(
                Surface::Field(TextTarget::Ribbon),
                tokens::TYPE_BODY.line,
                window,
                cx,
            )
            .text_color(c.fg);
        let el = el
            .key_context(FIELD_CONTEXT)
            .track_focus(&self.ribbon.type_focus)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.ribbon_type_commit(window, cx);
            }))
            .on_action(cx.listener(|this, _: &TabNext, window, cx| {
                this.ribbon_type_commit(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.ribbon_type_cancel(window, cx);
            }))
            .on_action(cx.listener(move |this, _: &MoveDown, window, cx| {
                this.ribbon_press(item, Half::Arrow, window, cx);
            }));
        let el = self.text_field(el, TextTarget::Ribbon, cx);
        if matches!(c.control.id, SLICER_CAPTION | TIMELINE_CAPTION)
            || slicer_spin(c.control.id).is_some()
        {
            return controls::text_field(el, true, false).child(value);
        }
        controls::combo_box_sized(el, value, true, true, false, COMBO_ARROW).cursor_text()
    }

    /// A check box and its label.
    fn check_el(&self, c: &Drawn, cx: &mut Context<Self>) -> AnyElement {
        let row = self.wired(
            c.control.id,
            c.access(Role::CheckBox, c.name.clone()),
            c.look(),
            None,
            Some(c.tip()),
            presser(c.item, Half::Main),
            cx,
        );
        let disabled = !c.state.enabled;
        let mark = controls::check_mark_sized(c.on, disabled, CHECK_BOX);
        c.at(controls::marked(
            row,
            mark,
            c.text(c.caption.clone()),
            c.current,
            disabled,
        ))
        .into_any_element()
    }

    /// A small control's icon, and its label beside it where it has one.
    fn small_body(&self, c: &Drawn) -> Div {
        let labeled = c.placed.form == Form::Labeled;
        let icon = icon_el(c.control.icon, SMALL_ICON, c.on, c.icon_color, c.accent);
        // A control without an icon shows the start of its name.
        let stand_in = (icon.is_none() && !labeled).then(|| {
            let short: String = c.caption.chars().take(2).collect();
            c.text(short.into())
        });
        // Beside a label its room stays empty, as the fold counts it.
        let room = (icon.is_none() && labeled).then(|| div().flex_none().size(px(SMALL_ICON)));
        div()
            .flex()
            .items_center()
            .when(labeled, |d| d.pl(px(3.)).gap(px(4.5)))
            // A split button's main half fills its side: full width starts
            // the label at the left whatever centres it.
            .when(labeled && c.split, |d| d.w_full())
            .when(!labeled, |d| d.justify_center())
            .children(icon)
            .children(stand_in)
            .children(room)
            .when(labeled, |d| d.child(c.text(c.caption.clone())))
    }

    /// A small button, its icon alone or with its label beside it.
    fn small_el(&self, c: &Drawn, cx: &mut Context<Self>) -> AnyElement {
        if c.split {
            return self.small_split_el(c, cx);
        }
        let control = c.control;
        let labeled = c.placed.form == Form::Labeled;
        let opens = matches!(control.kind, Kind::Dropdown { .. } | Kind::Combo { .. });
        let role = c.access(Role::Button, c.name.clone());
        let role = if opens {
            role.popup(HasPopup::Menu).expanded(c.menu_open)
        } else {
            role
        };
        let body = self.small_body(c);
        c.at(self.part(
            control.id,
            role,
            Look {
                on: c.on || c.menu_open,
                ..c.look()
            },
            opens.then_some(c.menu_open),
            Some(c.tip()),
            presser(c.item, Half::Main),
            cx,
        ))
        .when(labeled, |d| d.justify_start())
        .child(body)
        .when(control.has_arrow() || opens, |d| {
            d.child(div().ml(px(tokens::SPACE_2)).child(chevron(c.icon_color)))
        })
        .into_any_element()
    }

    /// How a split button's command half looks: disabled while there is
    /// nothing for it to run (zcel lacks its command, and nothing was
    /// chosen from its menu yet), though its arrow opens.
    fn main_look(&self, c: &Drawn) -> Look {
        let mut look = c.look();
        look.enabled &=
            matches!(c.control.run, Run::Action(_)) || self.remembered(c.control.id).is_some();
        look
    }

    /// A small split button: its command's half and its arrow's.
    fn small_split_el(&self, c: &Drawn, cx: &mut Context<Self>) -> AnyElement {
        let control = c.control;
        let labeled = c.placed.form == Form::Labeled;
        let body = self.small_body(c);
        let main = self
            .wired(
                control.id,
                c.access(Role::Button, c.name.clone()),
                self.main_look(c),
                None,
                Some(c.tip()),
                presser(c.item, Half::Main),
                cx,
            )
            .flex_1()
            .when(c.on, |d| d.bg(colors::bg1_selected()))
            .child(body);
        let arrow = self
            .more_el(c, false, cx)
            .when(c.menu_open, |d| d.bg(colors::bg1_selected()));
        // The arrow's half is wider where the button has, in some layout
        // of its group, a label beside it.
        let arrow_w = if labeled {
            SPLIT_ARROW_WIDE
        } else {
            (c.placed.rect.w - c.frame.metrics.icon_w).clamp(SPLIT_ARROW, SPLIT_ARROW_WIDE)
        };
        let halves = controls::split_button_sized(main, arrow, c.frame.facts.modal, arrow_w);
        let group = Access::new(Role::Group, c.name.clone()).apply(div().id((control.id, 2usize)));
        controls::focus_ring(c.at(group), c.current)
            .radius_medium()
            .child(halves.size_full())
            .into_any_element()
    }

    /// A group at a template: its controls, label and launcher.
    fn group_el(
        &self,
        frame: &Frame,
        group: &'static Group,
        layout: &GroupLayout,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let m = &frame.metrics;
        let controls: Vec<AnyElement> = layout
            .controls
            .iter()
            .map(|placed| self.control_el(frame, group, placed, window, cx))
            .collect();
        let texts = layout.texts.iter().map(|(text, r)| {
            div()
                .absolute()
                .left(px(r.x))
                .top(px(r.y))
                .h(px(r.h))
                .flex()
                .items_center()
                .whitespace_nowrap()
                .child(*text)
        });
        let rule = |x: f32, top: f32, bottom: f32| {
            div()
                .absolute()
                .left(px(x))
                .top(px(top))
                .bottom(px(bottom))
                .w(px(tokens::STROKE_THIN))
                .bg(colors::stroke1())
        };
        let separators = layout
            .separators
            .iter()
            .map(|x| rule(*x, tokens::SPACE_4, m.group_h - LABEL_Y + tokens::SPACE_2));
        let launcher = group.launcher.as_ref().zip(layout.launcher).map(|(c, r)| {
            let state = c.state_in(&frame.facts);
            let item = Item::Launcher(group.id);
            let color = if state.enabled {
                colors::fg2()
            } else {
                colors::fg_disabled()
            };
            // A launcher zcel lacks says so, as a control does.
            let says = if matches!(c.run, Run::Missing) {
                MISSING
            } else {
                c.tip
            };
            let access = Access::new(Role::Button, c.label.trim_end_matches("..."))
                .description(says)
                .access_key(frame.access_key(c.keytip));
            let tip = Tip {
                title: c.label.trim_end_matches("...").into(),
                shortcut: None,
                body: says.into(),
            };
            self.part(
                c.id,
                access,
                Look {
                    enabled: state.enabled,
                    on: false,
                    current: self.ribbon.keys == Some(item),
                    boxed: false,
                },
                None,
                Some(tip),
                presser(item, Half::Main),
                cx,
            )
            .absolute()
            .left(px(r.x - 1.))
            .top(px(r.y - 1.))
            .size(px(r.w))
            .flex()
            .items_center()
            .justify_center()
            .children(icon_el(Icon::Zcel("launcher"), 10., false, color, color))
        });
        Access::new(Role::Group, group.label)
            .access_key(frame.access_key(group.keytip))
            .apply(div().id(group.id))
            .relative()
            .flex_none()
            .w(px(layout.width))
            .h(px(m.group_h))
            .children(controls)
            .children(texts)
            .children(separators)
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(LABEL_Y))
                    .h(px(m.group_h - LABEL_Y))
                    .flex()
                    .items_center()
                    .justify_center()
                    .whitespace_nowrap()
                    .type_caption()
                    .child(group.label),
            )
            .children(launcher)
    }

    /// A folded group: one button that opens the group in a popup.
    fn folded_el(
        &self,
        frame: &Frame,
        group: &'static Group,
        layout: &GroupLayout,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let item = Item::Folded(group.id);
        let open = self.ribbon.folded == Some(group.id);
        let (a, b) = fold::label_lines(
            group.label,
            true,
            &frame.metrics,
            &Shaped::new(window, cx, tokens::TYPE_BODY),
        );
        let line = |s: &'static str| {
            div()
                .h(px(tokens::TYPE_BODY.line))
                .whitespace_nowrap()
                .child(s)
        };
        let access = Access::new(Role::Button, group.label)
            .popup(HasPopup::Dialog)
            .expanded(open)
            .access_key(frame.access_key(group.keytip));
        self.part(
            group.id,
            access,
            Look {
                enabled: true,
                on: open,
                current: self.ribbon.keys == Some(item),
                boxed: false,
            },
            Some(open),
            None,
            presser(item, Half::Main),
            cx,
        )
        .relative()
        .flex_none()
        .w(px(layout.width - 2.))
        .mx(px(1.))
        .mt(px(tokens::SPACE_2))
        .h(px(frame.metrics.group_h - 2. * tokens::SPACE_2))
        .flex()
        .flex_col()
        .items_center()
        .child(div().mt(px(9.)).h(px(LARGE_ICON)).children(icon_el(
            group.icon,
            LARGE_ICON,
            false,
            colors::fg2(),
            colors::fg2(),
        )))
        .child(div().mt(px(tokens::SPACE_2)).child(line(a)))
        .children(b.map(line))
        .child(chevron(colors::fg2()))
    }

    /// The tab strip: File and the tabs.
    fn strip_el(&self, frame: &Frame, cx: &mut Context<Self>) -> Stateful<Div> {
        let count = frame.tabs.len();
        let tabs = frame.strip.iter().enumerate().map(|(i, (item, x, w))| {
            let item = *item;
            let current = self.ribbon.keys == Some(item);
            // A contextual tab's name is in the brand colour, as Excel's.
            let contextual = matches!(item, Item::Tab(_)) && frame.tabs[i - 1].context.is_some();
            let (label, selected, access) = match item {
                Item::Tab(id) => {
                    let tab = frame.tabs[i - 1];
                    let selected = frame.tab.id == id;
                    let access = Access::new(Role::Tab, tab.label)
                        .selected(selected)
                        .place(i - 1, count)
                        .access_key(Some(format!("Alt, {}", tab.keytip)));
                    (tab.label, selected, access)
                }
                _ => {
                    let open = self.backstage_open();
                    // It opens a view, not a menu: a button that says
                    // whether the view is open.
                    let access = Access::new(Role::Button, "File Tab")
                        .expanded(open)
                        .access_key(Some("Alt, F"));
                    ("File", false, access)
                }
            };
            let press = presser(item, Half::Main);
            let el = access.current(current).apply(div().id(("ribbon-tab", i)));
            let el = match item {
                Item::File => on_expand(el, self.backstage_open(), cx, press.clone()),
                _ => on_press(el, cx, press.clone()),
            };
            el.absolute()
                .left(px(*x))
                .top_0()
                .w(px(*w))
                .h(px(TAB_STRIP_H))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .type_tab()
                .when(selected, |d| d.semibold())
                .when(contextual, |d| d.text_color(colors::brand_fg()))
                .radius_medium()
                .map(|d| controls::focus_ring(d, current))
                .child(label)
                .when(selected, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(TAB_PAD))
                            .right(px(TAB_PAD))
                            .top(px(UNDERLINE_Y))
                            .h(px(tokens::STROKE_THICK))
                            .radius_small()
                            .bg(colors::brand_stroke()),
                    )
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        // A second click on a tab collapses the ribbon to
                        // its tabs, or brings it back.
                        if event.click_count == 2 && matches!(item, Item::Tab(_)) {
                            window.dispatch_action(Box::new(ToggleRibbon), cx);
                            return;
                        }
                        press(this, window, cx);
                    }),
                )
        });
        Access::new(Role::TabList, "Ribbon Tabs")
            .apply(div().id("ribbon-tabs"))
            .relative()
            .flex_none()
            .w_full()
            .h(px(TAB_STRIP_H))
            .bg(colors::bg4())
            .children(tabs)
    }

    /// An arrow at an end of the band that scrolls the groups, where
    /// even folded they do not fit and more of them lie that way.
    fn ribbon_scroll_arrow(
        &self,
        frame: &Frame,
        forward: bool,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let more = if forward {
            frame.scroll < frame.overflow() - 0.5
        } else {
            frame.scroll > 0.5
        };
        if !more {
            return None;
        }
        let (name, glyph) = if forward {
            ("Scroll Right", Glyph::ChevronRight)
        } else {
            ("Scroll Left", Glyph::ChevronLeft)
        };
        let step = scroll_step(frame.room());
        let press: Press = Rc::new(move |this, _, cx| {
            let by = if forward { step } else { -step };
            this.ribbon.scroll = (this.ribbon.scroll + by).max(0.);
            this.ribbon.folded = None;
            cx.notify();
        });
        let el = self
            .wired(
                name,
                Access::new(Role::Button, name),
                Look {
                    enabled: true,
                    on: false,
                    current: false,
                    boxed: false,
                },
                None,
                None,
                press,
                cx,
            )
            .absolute()
            .top_0()
            .h_full()
            .w(px(SCROLL_ARROW_W))
            .flex()
            .items_center()
            .justify_center()
            .bg(colors::bg1())
            .border_1()
            .border_color(colors::stroke_control())
            .text_color(colors::fg2())
            .cursor_pointer()
            .hover(|d| d.bg(colors::bg1_hover()))
            .child(controls::glyph(glyph, CHEVRON));
        // Excel's is a box with a line all round it, as high as the
        // band. The one at the right stands on a strip a pixel wider,
        // so that at a fractional scale no sliver of the groups shows
        // between it and the end of their window.
        Some(if forward {
            div()
                .id("ribbon-scroll-end")
                .absolute()
                .top_0()
                .h_full()
                .left(px(frame.room() - SCROLL_ARROW_W))
                .w(px(SCROLL_ARROW_W + 1.))
                .bg(colors::bg1())
                .child(el.left_0())
        } else {
            el.left_0()
        })
    }

    /// Scrolls the groups so that the part with the keyboard is in view.
    fn reveal_ribbon_keys(&mut self, window: &Window, cx: &App) {
        let Some(at) = self.ribbon.keys else {
            return;
        };
        let frame = self.ribbon_frame(window, cx);
        if frame.overflow() <= 0. {
            self.ribbon.scroll = 0.;
            return;
        }
        // Where the part is among the groups, unscrolled.
        let span = match at {
            Item::Folded(id) => frame
                .group(id)
                .map(|(i, _)| (frame.layout.groups[i].x, frame.layout.groups[i].width)),
            Item::Control(_) | Item::Launcher(_) if self.open_popup(&frame).is_none() => self
                .find_control(&frame, at, window, cx)
                .map(|f| (f.rect.x - frame.groups_origin().0, f.rect.w)),
            _ => None,
        };
        if let Some((x, w)) = span {
            self.ribbon.scroll = reveal(frame.scroll, x, w, frame.room(), SCROLL_ARROW_W)
                .clamp(0., frame.overflow());
        }
    }

    /// The groups of the band, each with the line at its right edge.
    fn band_groups(
        &self,
        frame: &Frame,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let last = frame.tab.groups.len().saturating_sub(1);
        frame
            .tab
            .groups
            .iter()
            .zip(&frame.layout.groups)
            .enumerate()
            .map(|(i, (group, layout))| {
                let el = if layout.stage == Stage::Folded {
                    self.folded_el(frame, group, layout, window, cx)
                } else {
                    self.group_el(frame, group, layout, window, cx)
                };
                // The line at a group's right edge, but the last one's.
                div()
                    .relative()
                    .flex_none()
                    .child(el)
                    .when(i < last, |d| {
                        d.child(
                            div()
                                .absolute()
                                .right_0()
                                .top(px(tokens::SPACE_4 - 1.))
                                .h(px(89.))
                                .w(px(tokens::STROKE_THIN))
                                .bg(colors::stroke1()),
                        )
                    })
                    .into_any_element()
            })
            .collect()
    }

    /// The Ribbon Display Options button, at the band's corner.
    fn options_el(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let item = Item::Options;
        let open = self.menu_from(OPTIONS_MENU);
        self.part(
            "ribbon-options",
            Access::new(Role::Button, "Ribbon Display Options")
                .popup(HasPopup::Menu)
                .expanded(open),
            Look {
                enabled: true,
                on: open,
                current: self.ribbon.keys == Some(item),
                boxed: false,
            },
            Some(open),
            Some(Tip {
                title: "Ribbon Display Options".into(),
                shortcut: None,
                body: "Choose how much of the ribbon stays in the window.".into(),
            }),
            presser(item, Half::Main),
            cx,
        )
        .absolute()
        .right(px(tokens::SPACE_2))
        .bottom(px(tokens::SPACE_2))
        .size(px(OPTIONS_W))
        .flex()
        .items_center()
        .justify_center()
        .child(chevron(colors::fg2()))
    }

    /// The part of the card the groups are seen through, scrolled, with
    /// the arrows that scroll it.
    fn groups_window_el(
        &self,
        frame: &Frame,
        groups: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .absolute()
            .left_0()
            .top(px(BODY_PAD))
            .w(px(frame.room()))
            .h(px(frame.metrics.group_h))
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .left(px(-frame.scroll))
                    .top_0()
                    .h_full()
                    .flex()
                    .children(groups),
            )
            .children(self.ribbon_scroll_arrow(frame, false, cx))
            .children(self.ribbon_scroll_arrow(frame, true, cx))
    }

    /// The band: the card with the selected tab's groups.
    fn band_el(&self, frame: &Frame, window: &Window, cx: &mut Context<Self>) -> Div {
        let groups = self.band_groups(frame, window, cx);
        let options = self.options_el(cx);
        let card = Access::new(Role::TabPanel, frame.tab.label)
            .apply(div().id("ribbon-band"))
            .relative()
            .size_full()
            .bg(colors::bg1())
            .radius_xlarge()
            .elevation(tokens::SHADOW4)
            // A contrast theme has no shadows: the card is told from the
            // window by an outline.
            .when(super::theme::current().contrast, |d| {
                d.border_1().border_color(colors::stroke1())
            })
            .child(self.groups_window_el(frame, groups, cx))
            .child(options)
            // A press on the card's own ground does not reach the grid.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    if this.ribbon.folded.take().is_some() {
                        cx.notify();
                    }
                }),
            );
        div()
            .flex_none()
            .w_full()
            .h(px(BODY_H))
            .px(px(CARD_X))
            .child(card)
    }

    /// The ribbon's share of the window: the tab strip and the band, as
    /// much of them as the display mode keeps there.
    pub(super) fn render_ribbon(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if !std::mem::replace(&mut self.ribbon.started, true) {
            if self.ribbon.display.mode() == Mode::FullScreen && !window.is_fullscreen() {
                window.toggle_fullscreen();
            }
            // Another window taking the keyboard (Alt+Tab, a click
            // elsewhere) takes the badges away, as in Excel: back in the
            // window the grid has the keyboard.
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.drop_ribbon_keys(cx);
                }
            })
            .detach();
        }
        // A dialog that opened while the ribbon had the keyboard (a
        // question, a notice) takes it: the badges do not stay over it
        // with the dialog's keys swallowed.
        if self.is_modal() && (self.ribbon.keys.is_some() || self.ribbon.legacy.is_some()) {
            self.drop_ribbon_keys(cx);
        }
        // The contextual tabs follow the selection (`ribbon/tabs.rs`).
        let facts = self.ribbon_facts();
        self.ribbon.tabs.sync(&facts.contexts, facts.objects);
        // A box loses what was typed with the keyboard.
        if self.ribbon.typing.is_some() && !self.ribbon.type_focus.is_focused(window) {
            self.ribbon.typing = None;
        }
        // The facts are read and the tab fitted once a frame: what else
        // draws the ribbon in this frame takes this one.
        let frame = Rc::new(self.ribbon_frame_of(facts, window, cx));
        self.ribbon.drawn = Some(frame.clone());
        self.ribbon.scroll = frame.scroll;
        // A tab that is gone leaves the selection on Home.
        if frame.tab.id != self.ribbon.tabs.selected() {
            self.ribbon.tabs.select(frame.tab.id);
        }
        self.sync_chart_styles(window);
        self.sync_smartart_samples(window, cx);
        if self.ribbon.folded.is_some() && self.open_popup(&frame).is_none() {
            self.ribbon.folded = None;
        }
        let display = self.ribbon.display;
        let origin = self.ribbon.origin.clone();
        let root = Access::new(Role::Pane, "Ribbon")
            .apply(div().id("ribbon"))
            .relative()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .bg(colors::bg4())
            .child(
                canvas(
                    move |bounds, _, _| origin.set(bounds.origin),
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        if !display.tabs_in_window() {
            // The line full-screen mode leaves: pointing at it or
            // pressing it shows the ribbon over the grid.
            return root.h(px(EDGE_H)).child(
                div()
                    .id("ribbon-edge")
                    .size_full()
                    .bg(colors::stroke1())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if this.ribbon.display.show() {
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, _, _, cx| {
                        if this.ribbon.display.show() {
                            cx.notify();
                        }
                    })),
            );
        }
        root.child(self.strip_el(&frame, cx))
            .when(display.band_in_window(), |d| {
                d.child(self.band_el(&frame, window, cx))
            })
    }

    /// What the ribbon draws over the rest of the window: the band while
    /// it is not kept in the window, and a folded group's popup.
    pub(super) fn render_ribbon_popups(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let display = self.ribbon.display;
        let frame = self.drawn_frame(window, cx);
        let popup = self.open_popup(&frame);
        if !display.band_over_grid() && popup.is_none() {
            return None;
        }
        let (_, oy) = frame.origin;
        // The layer starts under what stays live in the window: the
        // tabs, and the band where it is kept.
        let top = if display.tabs_over_grid() {
            oy
        } else if display.band_over_grid() {
            oy + TAB_STRIP_H
        } else {
            oy + TAB_STRIP_H + BODY_H
        };
        let mut layer = div()
            .absolute()
            .top(px(top))
            .left_0()
            .right_0()
            .bottom_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.ribbon_ran(cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.ribbon_ran(cx);
                }),
            );
        if display.band_over_grid() {
            layer = layer.child(self.band_over_grid_el(&frame, window, cx));
        }
        if let Some(index) = popup {
            layer = layer.child(self.popup_el(&frame, index, top, window, cx));
        }
        Some(layer)
    }

    /// The tabs, where they are not kept in the window, and the band,
    /// shown over the grid.
    fn band_over_grid_el(&self, frame: &Frame, window: &Window, cx: &mut Context<Self>) -> Div {
        let display = self.ribbon.display;
        let stop = cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation());
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bg(colors::bg4())
            .elevation(tokens::SHADOW16)
            .on_mouse_down(MouseButton::Left, stop)
            .when(display.tabs_over_grid(), |d| {
                d.child(self.strip_el(frame, cx))
            })
            .child(self.band_el(frame, window, cx))
            .child(div().h(px(tokens::SPACE_4)))
    }

    /// The popup of the folded group `index`, in a layer whose top is
    /// `top` in the window.
    fn popup_el(
        &self,
        frame: &Frame,
        index: usize,
        top: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let group = &frame.tab.groups[index];
        let (x, y, layout) = self.popup_place(frame, index, window, cx);
        let stop = cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation());
        div()
            .absolute()
            .left(px(x))
            .top(px(y - top))
            .py(px(POPUP_PAD))
            .bg(colors::bg1())
            .border_1()
            .border_color(colors::stroke1())
            .radius_medium()
            .elevation(tokens::SHADOW16)
            .on_mouse_down(MouseButton::Left, stop)
            .child(self.group_el(frame, group, &layout, window, cx))
    }

    /// The KeyTip badges, over everything else in the window, and the
    /// box that says which keys of an old menu's sequence were typed.
    pub(super) fn render_key_tips(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        // The backstage view's: a badge on each item of its navigation,
        // begun at the item's middle as the title bar's are.
        if self.backstage_open() {
            if !self.ribbon.file_tips {
                return None;
            }
            let height = f32::from(window.viewport_size().height);
            let badges = self.backstage_nav_places(height);
            return Some(div().absolute().top_0().left_0().size_full().children(
                badges.into_iter().map(|(item, (x, y, h))| {
                    div()
                        .absolute()
                        .left(px(x + FILE_BADGE_X))
                        .top(px(y + h / 2.))
                        .child(key_tip_badge(item.keytip(), true))
                }),
            ));
        }
        self.ribbon.file_tips = false;
        let legacy = self.ribbon.legacy.as_ref().map(Legacy::text);
        let tips = self.key_tip_mode().cloned();
        if legacy.is_none() && tips.is_none() {
            return None;
        }
        let frame = self.drawn_frame(window, cx);
        let mut layer = div().absolute().top_0().left_0().size_full();
        if let Some(tips) = tips {
            layer = layer.children(self.badges_el(&frame, &tips, window, cx));
        }
        if let Some(text) = legacy {
            layer = layer.child(legacy_el(&frame, &text));
        }
        Some(layer)
    }
}

impl Workbook {
    /// The badges of the KeyTips' level, each in a box as wide as its
    /// keys, centred where it goes.
    fn badges_el(
        &self,
        frame: &Frame,
        tips: &KeyTips,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        self.key_tips(frame, tips.level(), window, cx)
            .into_iter()
            .filter(|(tip, _)| tips.shows(tip.keys))
            .map(|(tip, (x, y))| {
                div()
                    .absolute()
                    .left(px(x - BADGE_ROOM / 2.))
                    .top(px(y.max(0.)))
                    .w(px(BADGE_ROOM))
                    .flex()
                    .justify_center()
                    .child(key_tip_badge(tip.keys, tip.enabled))
            })
            .collect()
    }
}

/// The box that says which keys of an old menu's sequence were typed.
fn legacy_el(frame: &Frame, text: &str) -> Div {
    div()
        .absolute()
        .left_0()
        .right_0()
        .top(px(frame.origin.1 + tokens::SPACE_4))
        .flex()
        .justify_center()
        .child(
            div()
                .px(px(tokens::SPACE_8))
                .py(px(tokens::SPACE_4))
                .bg(colors::bg1())
                .border_1()
                .border_color(colors::stroke1())
                .radius_medium()
                .elevation(tokens::SHADOW8)
                .type_body()
                .text_color(colors::fg1())
                .child(format!("{text}\nContinue typing the menu key sequence from an earlier version of Excel, or press Esc to cancel.")),
        )
}

/// A KeyTip's badge: its keys in a small dark box, dimmed on what
/// cannot be chosen now.
fn key_tip_badge(keys: &'static str, enabled: bool) -> Div {
    // Excel's badge: a square grey box with white keys, lighter grey
    // ones on a command that cannot be chosen (the theme's colours).
    let text = if enabled {
        colors::key_tip_fg()
    } else {
        colors::key_tip_fg_disabled()
    };
    div()
        .flex_none()
        .h(px(BADGE_H))
        .min_w(px(BADGE_MIN_W))
        .px(px(BADGE_PAD))
        .flex()
        .items_center()
        .justify_center()
        .bg(colors::key_tip_bg())
        .text_color(text)
        .type_body()
        .child(keys)
}

/// The top and bottom of the controls of `groups`, from the groups'
/// top: the span the badges' three lines are set by.
fn rows_span(groups: &[GroupLayout]) -> (f32, f32) {
    let rects = groups
        .iter()
        .filter(|g| g.stage != Stage::Folded)
        .flat_map(|g| g.controls.iter().map(|c| c.rect));
    let (mut top, mut bottom) = (f32::MAX, f32::MIN);
    for r in rects {
        top = top.min(r.y);
        bottom = bottom.max(r.y + r.h);
    }
    if top > bottom {
        (0., 0.)
    } else {
        (top, bottom)
    }
}

#[cfg(test)]
mod tests;
