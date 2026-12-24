//! How a flyout is drawn: the dropdown and context menus of `menu.rs`,
//! to the measurements of `docs/design.md` 3.11 and 3.12, and the mini
//! toolbar that stands over the cell context menu. `menu.rs` keeps what
//! a menu is and does (its items, the keyboard, what a screen reader is
//! told); this file is its look.
//!
//! Icons are Fluent UI System Icons, one for each command the ribbon
//! also shows (`docs/design-ribbon.md`, "The mapping table"), so that a
//! menu item and its ribbon button show the same one. They are drawn
//! when the program has the files (see [`controls::icon`]).

use std::rc::Rc;

use gpui::accesskit::{HasPopup, Role};
use gpui::{
    Action, AnyElement, Context, Div, Menu, MenuItem, MouseButton, MouseDownEvent, Pixels, Point,
    SharedString, Stateful, StyledText, anchored, deferred, div, point, prelude::*, px,
};
use zcel_core::HAlign;
use zcel_core::chart::{ChartChoice, ChartType};

use super::a11y_shell::{Access, Press, on_expand, on_press};
use super::controls::{self, Button, Glyph};
use super::insert_chart::InsertChart;
use super::{DecreaseDecimal, FormatPercent, IncreaseDecimal, Workbook, colors, merges, styling};
use crate::workbook::tokens::{self, TokenStyle};

/// The height of an item (30) and of a separator: a line one pixel thick
/// with two above and below (section 3.11).
pub(super) const ITEM_H: f32 = 30.;
pub(super) const SEPARATOR_H: f32 = 5.;
/// The least width of a menu, and the padding over its first item and
/// under its last.
pub(super) const MENU_MIN_W: f32 = 180.;
pub(super) const MENU_PAD_Y: f32 = 2.;
/// From the menu's left edge: where an icon starts, where the text
/// starts and where a separator starts.
const ICON_X: f32 = 11.;
const TEXT_X: f32 = 38.;
const SEPARATOR_X: f32 = 34.;
/// From the menu's right edge to a shortcut or a submenu's chevron.
const EDGE: f32 = 11.;
const CHEVRON: f32 = 8.;
/// How far inside the menu's edges the lit item's shape is.
const LIT_INSET: f32 = 2.;

/// The mini toolbar: 279 by 56, 15 above the menu (section 3.11).
const MINI_W: f32 = 279.;
const MINI_H: f32 = 56.;
const MINI_GAP: f32 = 15.;
const MINI_ROW_GAP: f32 = 4.;
const MINI_FONT_W: f32 = 72.;
const MINI_SIZE_W: f32 = 41.;

/// The Fluent icon of the command an action runs, by the action's name
/// (`zcel::Cut`), as the ribbon's mapping table gives it.
pub(super) fn icon_of(action: &str) -> Option<&'static str> {
    let name = action.rsplit("::").next().unwrap_or(action);
    ICONS
        .binary_search_by_key(&name, |(action, _)| action)
        .ok()
        .map(|i| ICONS[i].1)
}

/// [`icon_of`] an action, or of the kind of chart it makes.
pub(super) fn icon_for(action: &dyn gpui::Action) -> Option<&'static str> {
    match action.as_any().downcast_ref::<InsertChart>() {
        Some(InsertChart { choice }) => Some(match choice {
            ChartChoice::Combo(_) => "chart_multiple",
            ChartChoice::Form(form) => match form.chart_type() {
                ChartType::Column | ChartType::Bar => "data_bar_vertical",
                ChartType::Line | ChartType::Area => "data_line",
                ChartType::Pie => "data_pie",
                ChartType::Scatter | ChartType::Bubble => "data_scatter",
                ChartType::Stock | ChartType::Surface | ChartType::Radar => "data_waterfall",
                ChartType::Waterfall | ChartType::Funnel => "data_waterfall",
                ChartType::Treemap | ChartType::Sunburst => "data_treemap",
                ChartType::Histogram | ChartType::BoxWhisker => "data_histogram",
            },
        }),
        None => icon_of(action.name()),
    }
}

/// Action and icon, sorted by action.
const ICONS: &[(&str, &str)] = &[
    ("AlignCenter", "text_align_center"),
    ("AlignLeft", "text_align_left"),
    ("AlignRight", "text_align_right"),
    ("BringToFront", "arrow_up"),
    ("CalculateNow", "calculator_arrow_clockwise"),
    ("CalculationOptions", "calculator"),
    ("ClearContents", "eraser"),
    ("ConvertToRange", "table_dismiss"),
    ("Copy", "copy"),
    ("Cut", "cut"),
    ("DecreaseDecimal", "decimal_arrow_left"),
    ("DecreaseFontSize", "font_decrease"),
    ("DeleteComment", "comment_dismiss"),
    ("DeleteLines", "table_cell_cross"),
    ("EditNote", "note"),
    ("Find", "search"),
    ("FormatPercent", "text_percent"),
    ("FreezePanes", "table_freeze_column_and_row"),
    ("IncreaseDecimal", "decimal_arrow_right"),
    ("IncreaseFontSize", "font_increase"),
    ("InsertCheckbox", "checkbox_checked"),
    ("InsertHyperlink", "link"),
    ("InsertLines", "table_cell_add"),
    ("InsertPicture", "image"),
    ("InsertTable", "table"),
    ("MergeAndCenter", "table_cells_merge"),
    ("NameManager", "tag_multiple"),
    ("NewComment", "comment_add"),
    ("NewWindowOnBook", "window_new"),
    ("Paste", "clipboard_paste"),
    ("PivotFields", "panel_right"),
    ("PivotGroup", "group"),
    ("PivotUngroup", "group_dismiss"),
    ("RefreshAllPivots", "arrow_sync"),
    ("RefreshPivot", "arrow_sync"),
    ("ResizeTable", "table_resize_column"),
    ("SendToBack", "arrow_down"),
    ("SortAscending", "text_sort_ascending"),
    ("SortDescending", "text_sort_descending"),
    ("SortDialog", "arrow_sort"),
    ("ToggleBold", "text_bold"),
    ("ToggleFilter", "filter"),
    ("ToggleItalic", "text_italic"),
    ("ToggleUnderline", "text_underline"),
    ("ToggleWrap", "text_wrap"),
];

/// The box of a menu: `bg1`, a `stroke_accessible` border, radius 4 and
/// `shadow16`.
pub(super) fn menu_box(el: Stateful<Div>) -> Stateful<Div> {
    el.min_w(px(MENU_MIN_W))
        .py(px(MENU_PAD_Y))
        .flex()
        .flex_col()
        .bg(colors::bg1())
        .border_1()
        .border_color(colors::stroke_accessible())
        .radius_medium()
        .elevation(tokens::SHADOW16)
        .type_body()
        .text_color(colors::fg1())
}

/// A separator: a `stroke1` line from 34 to the right border.
pub(super) fn separator() -> Div {
    div()
        .h(px(SEPARATOR_H))
        .flex()
        .flex_none()
        .items_center()
        .pl(px(SEPARATOR_X - tokens::STROKE_THIN))
        .child(
            div()
                .h(px(tokens::STROKE_THIN))
                .w_full()
                .bg(colors::stroke1()),
        )
}

/// What an item of a menu shows.
pub(super) struct Item {
    /// Its icon's Fluent name, if its command has one.
    pub icon: Option<&'static str>,
    pub label: StyledText,
    pub shortcut: Option<SharedString>,
    /// Whether it opens a submenu, and so ends in a chevron.
    pub submenu: bool,
    pub checked: bool,
    pub enabled: bool,
    /// Whether it is the highlighted item, and whether the keyboard put
    /// the highlight there, which adds the focus ring.
    pub lit: bool,
    pub ring: bool,
}

/// An item of a menu on `el`: 30 high, its icon (or its check mark) at
/// 11 and its text at 38 from the menu's left edge, its shortcut or its
/// chevron 11 from the right. The lit item is `bg1_hover`, 2 inside the
/// menu's edges, with the focus ring when the keyboard is on it.
pub(super) fn item(el: Stateful<Div>, item: Item) -> Stateful<Div> {
    let Item {
        icon,
        label,
        shortcut,
        submenu,
        checked,
        enabled,
        lit,
        ring,
    } = item;
    // The row is inside the menu's border, and the lit shape inside the
    // row.
    let inset = LIT_INSET - tokens::STROKE_THIN;
    let within = tokens::STROKE_THIN + inset;
    let mark: Option<AnyElement> = if checked {
        Some(controls::glyph(Glyph::Check, tokens::ICON - 4.).into_any_element())
    } else {
        icon.and_then(|base| controls::icon(base, false))
            .map(|svg| {
                svg.text_color(if enabled {
                    colors::fg2()
                } else {
                    colors::fg_disabled()
                })
                .into_any_element()
            })
    };
    let lit = lit && enabled;
    let shape = controls::focus_ring(div(), lit && ring)
        .size_full()
        .pl(px(ICON_X - within))
        .pr(px(EDGE - within))
        .flex()
        .items_center()
        .radius_medium()
        .when(lit, |d| d.bg(colors::bg1_hover()))
        .child(
            div()
                .w(px(TEXT_X - ICON_X))
                .flex()
                .flex_none()
                .items_center()
                .children(mark),
        )
        .child(div().flex_1().whitespace_nowrap().child(label))
        .children(shortcut.map(|s| {
            div()
                .pl_4()
                .flex_none()
                .whitespace_nowrap()
                .text_color(if enabled {
                    colors::fg3()
                } else {
                    colors::fg_disabled()
                })
                .child(s)
        }))
        .when(submenu, |d| {
            d.child(
                div()
                    .pl_4()
                    .flex_none()
                    .text_color(if enabled {
                        colors::fg2()
                    } else {
                        colors::fg_disabled()
                    })
                    .child(controls::glyph(Glyph::ChevronRight, CHEVRON)),
            )
        });
    el.h(px(ITEM_H))
        .p(px(inset))
        .flex_none()
        .when(enabled, |d| d.cursor_pointer())
        .when(!enabled, |d| d.text_color(colors::fg_disabled()))
        .child(shape)
}

/// Where the mini toolbar and the menu under it go for a right-click at
/// `at`: the toolbar over the pointer when there is room, and the menu
/// 15 under the toolbar.
pub(super) fn mini_places(at: Point<Pixels>) -> (Point<Pixels>, Point<Pixels>) {
    let over = MINI_H + MINI_GAP;
    let top = (f32::from(at.y) - over).max(tokens::SPACE_4);
    (point(at.x, px(top)), point(at.x, px(top + over)))
}

/// The items of the submenu called `name` among `items`.
fn submenu(items: Vec<MenuItem>, name: &str) -> Vec<MenuItem> {
    items
        .into_iter()
        .find_map(|item| match item {
            MenuItem::Submenu(Menu {
                disabled: false,
                name: n,
                items,
                ..
            }) if n == name => Some(items),
            _ => None,
        })
        .unwrap_or_default()
}

/// What a tool of the mini toolbar shows: its icon, filled while the
/// tool is `on`, or `text` where the set has no such icon. An SVG takes
/// the colour set on itself, not its parent's, so `enabled` colours it.
fn face(icon: &str, text: &'static str, on: bool, enabled: bool) -> AnyElement {
    let color = if enabled {
        colors::fg2()
    } else {
        colors::fg_disabled()
    };
    match controls::icon(icon, on) {
        Some(svg) => svg.text_color(color).into_any_element(),
        None => text.into_any_element(),
    }
}

impl Workbook {
    /// Runs a command of the mini toolbar: the menus close and the grid
    /// has the keyboard again, as after a menu item.
    fn run_mini(&mut self, action: &dyn Action, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.close_menu(cx);
        window.focus(&self.focus, cx);
        window.dispatch_action(action.boxed_clone(), cx);
    }

    /// A button of the mini toolbar that runs `action`, drawn on when
    /// `on`; with no action it is a command zcel does not have, shown
    /// disabled as Excel shows what is unavailable.
    fn mini_button(
        &self,
        name: &'static str,
        face: AnyElement,
        on: Option<bool>,
        action: Option<Box<dyn Action>>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut access = Access::new(Role::Button, name).disabled(action.is_none());
        if let Some(on) = on {
            access = access.toggled(on);
        }
        let el = access.apply(div().id(name));
        let look = Button::Subtle {
            on: on.unwrap_or(false),
        };
        let Some(action) = action else {
            return controls::tooltip(controls::button(el, look, false, true), name).child(face);
        };
        let action: Rc<dyn Action> = Rc::from(action);
        let press: Press =
            Rc::new(move |this, window, cx| this.run_mini(action.as_ref(), window, cx));
        let el = controls::button(on_press(el, cx, press.clone()), look, false, false)
            .w(px(tokens::CONTROL_H))
            .text_color(colors::fg2())
            .child(face)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    press(this, window, cx);
                }),
            );
        controls::tooltip(el, name)
    }

    /// What opens the menu called `menu` of the formatting menus under
    /// the mini toolbar, in place of the context menu.
    fn mini_menu(menu: &'static str, at: Point<Pixels>) -> Press {
        Rc::new(move |this, window, cx| {
            window.focus(&this.focus, cx);
            let below = point(at.x, at.y + px(MINI_H));
            this.open_menu(submenu(styling::menu_items(), menu), below, cx);
        })
    }

    /// A combo box of the mini toolbar showing `value`, which opens the
    /// menu called `name`.
    fn mini_combo(
        &self,
        name: &'static str,
        value: String,
        width: f32,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let el = Access::new(Role::ComboBox, name)
            .value(value.clone())
            .popup(HasPopup::Menu)
            .expanded(false)
            .apply(div().id(name));
        let open = Self::mini_menu(name, at);
        let el = on_expand(el, false, cx, open.clone());
        controls::combo_box(el, SharedString::from(value), false, false, false)
            .w(px(width))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    open(this, window, cx);
                }),
            )
    }

    /// A split button of the mini toolbar: its main half runs `action`
    /// (or, without one, opens the menu as the arrow does) and its arrow
    /// opens the menu called `name`.
    fn mini_split(
        &self,
        name: &'static str,
        face: AnyElement,
        action: Option<Box<dyn Action>>,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = Self::mini_menu(name, at);
        let run: Press = match action {
            Some(action) => {
                let action: Rc<dyn Action> = Rc::from(action);
                Rc::new(move |this, window, cx| this.run_mini(action.as_ref(), window, cx))
            }
            None => open.clone(),
        };
        let half = |el: Stateful<Div>, press: Press, cx: &mut Context<Self>| {
            on_press(el, cx, press.clone()).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    press(this, window, cx);
                }),
            )
        };
        let main = Access::new(Role::Button, name).apply(div().id(name));
        let main = controls::tooltip(half(main, run, cx), name)
            .text_color(colors::fg2())
            .child(face);
        let arrow = Access::new(Role::Button, format!("{name} options"))
            .popup(HasPopup::Menu)
            .expanded(false)
            .apply(div().id(SharedString::from(format!("{name} options"))));
        let arrow = on_expand(arrow, false, cx, open.clone());
        let arrow = arrow.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                open(this, window, cx);
            }),
        );
        controls::split_button(main, arrow, false)
    }

    /// The mini toolbar with its top-left corner at `at`: the font and
    /// its size, then the everyday formatting commands, bound to the
    /// actions the menus and the ribbon run, in two rows of 24-high
    /// controls. The commands Excel has there and zcel has not are shown
    /// disabled.
    pub(super) fn render_mini_toolbar(
        &self,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let active = self.state.active();
        let style = self.state.style_at(active);
        let painting = self.state.format_painter().is_some();
        let font = self.state.book.default_font();
        let family = style.font_family.unwrap_or(font.family).name().to_owned();
        let size = format!("{}", font.points_of(style.font_size));
        let act = |action: &dyn Action| Some(action.boxed_clone());
        let top = div()
            .flex()
            .items_center()
            .child(self.mini_combo("Font", family, MINI_FONT_W, at, cx))
            .child(
                div()
                    .ml_1()
                    .child(self.mini_combo("Font Size", size, MINI_SIZE_W, at, cx)),
            )
            .child(self.mini_button(
                "Increase Font Size",
                face("font_increase", "A\u{2191}", false, true),
                None,
                act(&styling::IncreaseFontSize),
                cx,
            ))
            .child(self.mini_button(
                "Decrease Font Size",
                face("font_decrease", "A\u{2193}", false, true),
                None,
                act(&styling::DecreaseFontSize),
                cx,
            ))
            .child(self.mini_button(
                "Accounting Number Format",
                face("money", "$", false, true),
                None,
                act(&super::FormatAccounting),
                cx,
            ))
            .child(self.mini_button(
                "Percent Style",
                face("text_percent", "%", false, true),
                None,
                act(&FormatPercent),
                cx,
            ))
            .child(self.mini_button(
                "Comma Style",
                face("comma", ",", false, true),
                None,
                act(&super::FormatComma),
                cx,
            ))
            .child(self.mini_button(
                "Format Painter",
                face("paint_brush", "\u{1f58c}", painting, true),
                Some(painting),
                act(&super::format_painter::FormatPainter),
                cx,
            ));
        let bottom = div()
            .flex()
            .items_center()
            .child(
                self.mini_button(
                    "Bold",
                    face("text_bold", "B", style.bold, true),
                    Some(style.bold),
                    act(&styling::ToggleBold),
                    cx,
                )
                .semibold(),
            )
            .child(
                self.mini_button(
                    "Italic",
                    face("text_italic", "I", style.italic, true),
                    Some(style.italic),
                    act(&styling::ToggleItalic),
                    cx,
                )
                .italic(),
            )
            .child(self.mini_button(
                "Center",
                face(
                    "text_align_center",
                    "\u{21f9}",
                    style.h_align == HAlign::Center,
                    true,
                ),
                Some(style.h_align == HAlign::Center),
                act(&styling::AlignCenter),
                cx,
            ))
            .child(self.mini_split(
                "Fill Color",
                face("color_fill", "\u{25a7}", false, true),
                act(&styling::FillYellow),
                at,
                cx,
            ))
            .child(self.mini_split(
                "Font Color",
                face("text_color", "A", false, true),
                act(&styling::FontColorRed),
                at,
                cx,
            ))
            .child(self.mini_split(
                "Borders",
                face("border_bottom", "\u{25a6}", false, true),
                None,
                at,
                cx,
            ))
            .child(self.mini_button(
                "Increase Decimal",
                face("decimal_arrow_right", ".0\u{2192}", false, true),
                None,
                act(&IncreaseDecimal),
                cx,
            ))
            .child(self.mini_button(
                "Decrease Decimal",
                face("decimal_arrow_left", ".0\u{2190}", false, true),
                None,
                act(&DecreaseDecimal),
                cx,
            ))
            .child(self.mini_button(
                "Merge & Center",
                face("table_cells_merge", "\u{229f}", false, true),
                None,
                act(&merges::MergeAndCenter),
                cx,
            ));
        let bar = Access::new(Role::Toolbar, "Mini Toolbar")
            .apply(div().id("mini-toolbar"))
            .w(px(MINI_W))
            .h(px(MINI_H))
            .px(px(tokens::SPACE_8 - tokens::STROKE_THIN))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(MINI_ROW_GAP))
            .bg(colors::bg1())
            .border_1()
            .border_color(colors::stroke1())
            .radius_medium()
            .elevation(tokens::SHADOW8)
            .type_body()
            .text_color(colors::fg1())
            .occlude()
            .child(top)
            .child(bottom)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
            );
        deferred(
            anchored()
                .position(at)
                .snap_to_window_with_margin(px(tokens::SPACE_4))
                .child(bar),
        )
    }
}

// The two rows of the mini toolbar's controls, and the space between
// them, fit its measured height.
const _: () = assert!(2. * tokens::CONTROL_H + MINI_ROW_GAP <= MINI_H - 2. * tokens::STROKE_THIN);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_table_is_sorted_and_finds_an_action_by_its_name() {
        for pair in ICONS.windows(2) {
            assert!(pair[0].0 < pair[1].0, "{} before {}", pair[0].0, pair[1].0);
        }
        assert_eq!(icon_of("zcel::Cut"), Some("cut"));
        assert_eq!(icon_of("zcel::ToggleBold"), Some("text_bold"));
        assert_eq!(icon_of("Paste"), Some("clipboard_paste"));
        assert_eq!(icon_of("zcel::NoSuchCommand"), None);
    }

    #[gpui::test]
    fn the_cell_menu_has_the_mini_toolbar_with_its_tools_named_and_in_their_state(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::workbook::a11y_shell::seen;
        use gpui::accesskit::Toggled;
        cx.update(|cx| cx.bind_keys(crate::workbook::key_bindings()));
        let (wb, vcx) =
            cx.add_window_view(|_, cx| Workbook::new(zcel_core::Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(styling::ToggleBold);
        wb.update(vcx, |wb, cx| {
            let items = vec![MenuItem::action("Bold", styling::ToggleBold)];
            wb.open_cell_menu(items, point(px(200.), px(300.)), cx);
        });
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.mini_toolbar_shown()));
        let frame = seen::last_frame();
        let find = |role: Role, name: &str| {
            frame
                .iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        find(Role::Toolbar, "Mini Toolbar");
        // The font and its size are combo boxes showing the cell's.
        assert!(find(Role::ComboBox, "Font").value.is_some());
        assert_eq!(
            find(Role::ComboBox, "Font Size").value.as_deref(),
            Some("11")
        );
        // A toggle reads on or off; what zcel has not is disabled.
        assert_eq!(find(Role::Button, "Bold").toggled, Some(Toggled::True));
        assert_eq!(find(Role::Button, "Italic").toggled, Some(Toggled::False));
        assert!(!find(Role::Button, "Percent Style").disabled);
        assert!(!find(Role::Button, "Format Painter").disabled);
        for runs in ["Accounting Number Format", "Comma Style"] {
            assert!(!find(Role::Button, runs).disabled, "{runs}");
        }
        for split in ["Fill Color", "Font Color", "Borders"] {
            find(Role::Button, split);
            assert_eq!(
                find(Role::Button, &format!("{split} options")).popup,
                Some(HasPopup::Menu)
            );
        }
        // An ordinary menu has no mini toolbar.
        wb.update(vcx, |wb, cx| {
            let items = vec![MenuItem::action("Bold", styling::ToggleBold)];
            wb.open_menu(items, point(px(200.), px(300.)), cx);
        });
        vcx.run_until_parked();
        assert!(!wb.read_with(vcx, |wb, _| wb.mini_toolbar_shown()));
        assert!(
            !seen::last_frame()
                .iter()
                .any(|a| a.role == Role::Toolbar && a.label == "Mini Toolbar")
        );
    }

    #[gpui::test]
    fn the_first_down_in_the_cell_menu_goes_to_the_menu_not_the_mini_toolbar(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| cx.bind_keys(crate::workbook::key_bindings()));
        let (wb, vcx) =
            cx.add_window_view(|_, cx| Workbook::new(zcel_core::Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            let items = vec![
                MenuItem::action("Bold", styling::ToggleBold),
                MenuItem::action("Italic", styling::ToggleItalic),
            ];
            wb.open_cell_menu(items, point(px(200.), px(300.)), cx);
        });
        vcx.run_until_parked();
        vcx.simulate_keystrokes("down");
        let lit = |wb: &gpui::Entity<Workbook>, vcx: &mut gpui::VisualTestContext| {
            wb.read_with(vcx, |wb, _| wb.menu_lit())
        };
        assert_eq!(lit(&wb, vcx), Some(0));
        vcx.simulate_keystrokes("down");
        assert_eq!(lit(&wb, vcx), Some(1));
    }

    #[test]
    fn every_icon_a_menu_names_is_in_the_set() {
        for (action, icon) in ICONS {
            assert!(
                crate::icons::file(crate::icons::Set::Fluent, icon, 16, false).is_some(),
                "{action} names {icon}"
            );
        }
    }

    #[test]
    fn the_mini_toolbar_stands_over_the_pointer_and_the_menu_under_it() {
        let (bar, menu) = mini_places(point(px(300.), px(400.)));
        assert_eq!(bar, point(px(300.), px(400. - 56. - 15.)));
        assert_eq!(menu, point(px(300.), px(400.)));
        // Near the top of the window the bar keeps inside it and the menu
        // moves down.
        let (bar, menu) = mini_places(point(px(300.), px(20.)));
        assert_eq!(bar.y, px(4.));
        assert_eq!(menu.y, px(4. + 56. + 15.));
    }
}
