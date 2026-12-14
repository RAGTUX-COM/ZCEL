//! The toolbar above the formula bar: the everyday formatting commands
//! as buttons showing the active cell's state, with dropdowns that open
//! the same menus the menu bar has.

use std::rc::Rc;

use gpui::accesskit::{HasPopup, Role};
use gpui::{
    Action, Context, Div, Menu, MenuItem, MouseButton, MouseDownEvent, SharedString, Stateful,
    actions, div, point, prelude::*, px,
};
use zcel_core::{HAlign, NumberFormat, Underline};

use super::a11y_shell::{Access, Press, on_expand, on_press};
use super::{
    DecreaseDecimal, FormatCurrency, FormatDate, FormatGeneral, FormatNumber, FormatPercent,
    FormatScientific, FormatTime, IncreaseDecimal, Workbook, colors, merges, styling,
};
use crate::workbook::tokens::{self, TokenStyle};

actions!(zcel, [ToggleToolbar]);

pub(super) const TOOLBAR_H: f32 = 32.;
const BUTTON_H: f32 = tokens::CONTROL_H;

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

/// The number formats the toolbar's dropdown offers.
fn number_format_items() -> Vec<MenuItem> {
    vec![
        MenuItem::action("General", FormatGeneral),
        MenuItem::action("Number", FormatNumber),
        MenuItem::action("Currency", FormatCurrency),
        MenuItem::action("Percent", FormatPercent),
        MenuItem::action("Scientific", FormatScientific),
        MenuItem::action("Date", FormatDate),
        MenuItem::action("Time", FormatTime),
    ]
}

/// What the number format dropdown calls `format`.
fn format_label(format: Option<&NumberFormat>) -> &'static str {
    let Some(format) = format else {
        return "General";
    };
    match format.code() {
        "" | "General" => "General",
        "#,##0.00" | "0.00" | "#,##0" | "0" => "Number",
        "$#,##0.00" => "Currency",
        "0%" | "0.00%" => "Percent",
        "0.00E+00" => "Scientific",
        "yyyy-mm-dd" => "Date",
        "h:mm:ss" | "h:mm" | "h:mm AM/PM" => "Time",
        _ if format.is_date() => "Date",
        _ => "Custom",
    }
}

impl Workbook {
    /// Height the toolbar takes, when shown.
    pub(super) fn toolbar_height(&self) -> f32 {
        if self.show_toolbar { TOOLBAR_H } else { 0. }
    }

    pub(super) fn toggle_toolbar(&mut self, cx: &mut Context<Self>) {
        self.show_toolbar = !self.show_toolbar;
        cx.notify();
    }

    /// A button that runs `action`, drawn pressed when `on`. `name` is
    /// what a screen reader calls it; one that turns something on or off
    /// (`on` is `Some`) reads as a toggle, on or off.
    fn tool_button(
        &self,
        label: impl Into<SharedString>,
        name: &'static str,
        on: Option<bool>,
        action: impl Action + Clone,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut access = Access::new(Role::Button, name);
        if let Some(on) = on {
            access = access.toggled(on);
        }
        let el = access.apply(div().id(name));
        let run = action.clone();
        let press: Press = Rc::new(move |this, window, cx| {
            window.focus(&this.focus, cx);
            window.dispatch_action(Box::new(run.clone()), cx);
        });
        let on = on.unwrap_or(false);
        on_press(el, cx, press)
            .h(px(BUTTON_H))
            .min_w(px(BUTTON_H))
            .px_1()
            .flex()
            .items_center()
            .justify_center()
            .radius_medium()
            // A toggled button has a border; the others keep its room.
            .border_1()
            .border_color(gpui::transparent_black())
            .cursor_pointer()
            .hover(|d| d.bg(colors::bg1_hover()))
            .active(|d| d.bg(colors::bg1_pressed()))
            .when(on, |d| {
                d.bg(colors::bg1_selected())
                    .border_color(colors::stroke_accessible())
            })
            .child(label.into())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.focus, cx);
                    window.dispatch_action(Box::new(action.clone()), cx);
                }),
            )
    }

    /// A button that opens `items` as a menu under the toolbar. `name` is
    /// what a screen reader calls it; one showing a `value` (the font, its
    /// size, the number format) reads as a combo box with that value.
    /// Either reads as collapsed, or expanded while its menu is open, and a
    /// screen reader's Expand and Collapse open and close it.
    fn tool_dropdown(
        &self,
        label: impl IntoElement,
        name: &'static str,
        value: Option<String>,
        width: Option<f32>,
        items: impl Fn() -> Vec<MenuItem> + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let bottom = self.title_bar_height() + self.menu_bar_height() + TOOLBAR_H;
        let access = match value {
            Some(value) => Access::new(Role::ComboBox, name).value(value),
            None => Access::new(Role::Button, name),
        };
        let expanded = self.menu_from(name);
        let el = access
            .popup(HasPopup::Menu)
            .expanded(expanded)
            .apply(div().id(name));
        let items = Rc::new(items);
        let open = items.clone();
        let press: Press = Rc::new(move |this, window, cx| {
            if this.menu_from(name) {
                this.close_menu(cx);
                return;
            }
            window.focus(&this.focus, cx);
            this.open_menu_from(name, open(), point(px(16.), px(bottom)), cx);
        });
        on_expand(el, expanded, cx, press)
            .h(px(BUTTON_H))
            .when_some(width, |d, w| d.w(px(w)))
            .px_2()
            .flex()
            .items_center()
            .justify_between()
            .gap_1()
            .radius_medium()
            .border_1()
            .border_color(colors::stroke_control())
            .bg(colors::bg1())
            .cursor_pointer()
            .hover(|d| d.border_color(colors::stroke_control_hover()))
            .child(div().whitespace_nowrap().overflow_hidden().child(label))
            .child(div().text_color(colors::fg2()).child("\u{25be}"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.focus, cx);
                    let at = point(event.position.x - px(16.), px(bottom));
                    this.open_menu_from(name, items(), at, cx);
                }),
            )
    }

    /// A swatch of `color` under `label`, for the colour dropdowns.
    fn swatch(label: &'static str, color: Option<gpui::Rgba>) -> Div {
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(div().child(label))
            .child(
                div()
                    .w(px(16.))
                    .h(px(3.))
                    .radius_small()
                    .bg(color.unwrap_or_else(colors::fg1)),
            )
    }

    pub(super) fn render_toolbar(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !self.show_toolbar {
            return None;
        }
        let active = self.state.active();
        let mut style = self.state.style_at(active);
        // While text is edited the font buttons show the characters' font.
        if let Some(font) = self.state.entry_font() {
            let cell = style;
            style = font.over(&cell);
            if cell.font_family.is_none()
                && style.font_family == Some(self.state.book.default_font().family)
            {
                style.font_family = None;
            }
        }
        // A cell with no font of its own is in the workbook's, which the
        // box names as Excel's does.
        let family = style
            .font_family
            .unwrap_or(self.state.book.default_font().family)
            .name()
            .to_owned();
        let size = self.state.book.default_font().points_of(style.font_size);
        let size = format!("{size}");
        let format = format_label(self.state.format_at(active));
        let separator = || {
            div()
                .w(px(tokens::STROKE_THIN))
                .h(px(BUTTON_H - 6.))
                .mx_1()
                .bg(colors::stroke1())
        };
        let font_color = style.font_color.map(styling::color);
        let fill = style.shown_fill().map(styling::color);
        Some(
            Access::new(Role::Toolbar, "Formatting")
                .apply(div().id("toolbar"))
                .h(px(TOOLBAR_H))
                .px_2()
                .flex()
                .items_center()
                .gap_1()
                .bg(colors::bg1())
                .border_b_1()
                .border_color(colors::stroke1())
                .type_body()
                .overflow_hidden()
                .child(self.tool_dropdown(
                    family.clone(),
                    "Font",
                    Some(family),
                    Some(132.),
                    || submenu(styling::menu_items(), "Font"),
                    cx,
                ))
                .child(self.tool_dropdown(
                    size.clone(),
                    "Font Size",
                    Some(size),
                    Some(56.),
                    || submenu(styling::menu_items(), "Font Size"),
                    cx,
                ))
                .child(separator())
                .child(
                    self.tool_button("B", "Bold", Some(style.bold), styling::ToggleBold, cx)
                        .font_weight(gpui::FontWeight::BOLD),
                )
                .child(
                    self.tool_button("I", "Italic", Some(style.italic), styling::ToggleItalic, cx)
                        .italic(),
                )
                .child(
                    self.tool_button(
                        "U",
                        "Underline",
                        Some(style.underline != Underline::None),
                        styling::ToggleUnderline,
                        cx,
                    )
                    .underline(),
                )
                .child(
                    self.tool_button(
                        "S",
                        "Strikethrough",
                        Some(style.strikethrough),
                        styling::ToggleStrikethrough,
                        cx,
                    )
                    .line_through(),
                )
                .child(separator())
                .child(self.tool_dropdown(
                    Self::swatch("A", font_color),
                    "Font Color",
                    None,
                    None,
                    || submenu(styling::menu_items(), "Font Color"),
                    cx,
                ))
                .child(self.tool_dropdown(
                    Self::swatch("\u{25a7}", fill),
                    "Fill Color",
                    None,
                    None,
                    || submenu(styling::menu_items(), "Fill Color"),
                    cx,
                ))
                .child(self.tool_dropdown(
                    "\u{25a6}",
                    "Borders",
                    None,
                    None,
                    || submenu(styling::menu_items(), "Borders"),
                    cx,
                ))
                .child(separator())
                .child(self.tool_button(
                    "\u{21e4}",
                    "Align Left",
                    Some(style.h_align == HAlign::Left),
                    styling::AlignLeft,
                    cx,
                ))
                .child(self.tool_button(
                    "\u{21f9}",
                    "Center",
                    Some(style.h_align == HAlign::Center),
                    styling::AlignCenter,
                    cx,
                ))
                .child(self.tool_button(
                    "\u{21e5}",
                    "Align Right",
                    Some(style.h_align == HAlign::Right),
                    styling::AlignRight,
                    cx,
                ))
                .child(self.tool_button(
                    "\u{21b5}",
                    "Wrap Text",
                    Some(style.wrap),
                    styling::ToggleWrap,
                    cx,
                ))
                .child(self.tool_dropdown(
                    "Merge",
                    "Merge",
                    None,
                    None,
                    || {
                        merges::menu_items()
                            .into_iter()
                            .filter(|i| !matches!(i, MenuItem::Separator))
                            .collect()
                    },
                    cx,
                ))
                .child(separator())
                .child(self.tool_dropdown(
                    format,
                    "Number Format",
                    Some(format.to_owned()),
                    Some(96.),
                    number_format_items,
                    cx,
                ))
                .child(self.tool_button(
                    ".0\u{2192}",
                    "Increase Decimal",
                    None,
                    IncreaseDecimal,
                    cx,
                ))
                .child(self.tool_button(
                    ".0\u{2190}",
                    "Decrease Decimal",
                    None,
                    DecreaseDecimal,
                    cx,
                ))
                .child(separator())
                .child(self.tool_dropdown(
                    "Chart",
                    "Insert Chart",
                    None,
                    None,
                    super::charts::insert_items,
                    cx,
                )),
        )
    }
}
