//! The toolbar above the formula bar: the everyday formatting commands
//! as buttons showing the active cell's state, with dropdowns that open
//! the same menus the menu bar has.

use gpui::{
    Action, Context, Div, Menu, MenuItem, MouseButton, MouseDownEvent, SharedString, actions, div,
    point, prelude::*, px,
};
use zcel_core::{HAlign, NumberFormat, Underline};

use super::{
    DecreaseDecimal, FormatCurrency, FormatDate, FormatGeneral, FormatNumber, FormatPercent,
    FormatScientific, FormatTime, IncreaseDecimal, Workbook, colors, merges, styling,
};

actions!(zcel, [ToggleToolbar]);

pub(super) const TOOLBAR_H: f32 = 32.;
const BUTTON_H: f32 = 24.;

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

    /// A button that runs `action`, drawn pressed when `on`.
    fn tool_button(
        &self,
        label: impl Into<SharedString>,
        on: bool,
        action: impl Action + Clone,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .h(px(BUTTON_H))
            .min_w(px(BUTTON_H))
            .px_1()
            .flex()
            .items_center()
            .justify_center()
            .rounded_sm()
            .cursor_pointer()
            .when(on, |d| {
                d.bg(colors::header_active_bg())
                    .text_color(colors::accent())
            })
            .hover(|d| d.bg(colors::header_active_bg()))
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

    /// A button that opens `items` as a menu under the toolbar.
    fn tool_dropdown(
        &self,
        label: impl IntoElement,
        width: Option<f32>,
        items: impl Fn() -> Vec<MenuItem> + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        let bottom = self.menu_bar_height() + TOOLBAR_H;
        div()
            .h(px(BUTTON_H))
            .when_some(width, |d, w| d.w(px(w)))
            .px_2()
            .flex()
            .items_center()
            .justify_between()
            .gap_1()
            .rounded_sm()
            .border_1()
            .border_color(colors::header_border())
            .bg(colors::surface())
            .cursor_pointer()
            .hover(|d| d.bg(colors::header_active_bg()))
            .child(div().whitespace_nowrap().overflow_hidden().child(label))
            .child(div().text_color(colors::muted()).child("\u{25be}"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.focus, cx);
                    let at = point(event.position.x - px(16.), px(bottom));
                    this.open_menu(items(), at, cx);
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
                    .rounded_sm()
                    .bg(color.unwrap_or_else(colors::text)),
            )
    }

    pub(super) fn render_toolbar(&self, cx: &mut Context<Self>) -> Option<Div> {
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
        let family = style
            .font_family
            .map_or_else(|| "Default".to_owned(), |f| f.name().to_owned());
        let size = self.state.book.default_font().points_of(style.font_size);
        let size = format!("{size}");
        let format = format_label(self.state.format_at(active));
        let separator = || {
            div()
                .w(px(1.))
                .h(px(BUTTON_H - 6.))
                .mx_1()
                .bg(colors::header_border())
        };
        let font_color = style.font_color.map(styling::color);
        let fill = style.shown_fill().map(styling::color);
        Some(
            div()
                .h(px(TOOLBAR_H))
                .px_2()
                .flex()
                .items_center()
                .gap_1()
                .bg(colors::header_bg())
                .border_b_1()
                .border_color(colors::header_border())
                .text_sm()
                .overflow_hidden()
                .child(self.tool_dropdown(
                    family,
                    Some(132.),
                    || submenu(styling::menu_items(), "Font"),
                    cx,
                ))
                .child(self.tool_dropdown(
                    size,
                    Some(56.),
                    || submenu(styling::menu_items(), "Font Size"),
                    cx,
                ))
                .child(separator())
                .child(
                    self.tool_button("B", style.bold, styling::ToggleBold, cx)
                        .font_weight(gpui::FontWeight::BOLD),
                )
                .child(
                    self.tool_button("I", style.italic, styling::ToggleItalic, cx)
                        .italic(),
                )
                .child(
                    self.tool_button(
                        "U",
                        style.underline != Underline::None,
                        styling::ToggleUnderline,
                        cx,
                    )
                    .underline(),
                )
                .child(
                    self.tool_button("S", style.strikethrough, styling::ToggleStrikethrough, cx)
                        .line_through(),
                )
                .child(separator())
                .child(self.tool_dropdown(
                    Self::swatch("A", font_color),
                    None,
                    || submenu(styling::menu_items(), "Font Color"),
                    cx,
                ))
                .child(self.tool_dropdown(
                    Self::swatch("\u{25a7}", fill),
                    None,
                    || submenu(styling::menu_items(), "Fill Color"),
                    cx,
                ))
                .child(self.tool_dropdown(
                    "\u{25a6}",
                    None,
                    || submenu(styling::menu_items(), "Borders"),
                    cx,
                ))
                .child(separator())
                .child(self.tool_button(
                    "\u{21e4}",
                    style.h_align == HAlign::Left,
                    styling::AlignLeft,
                    cx,
                ))
                .child(self.tool_button(
                    "\u{21f9}",
                    style.h_align == HAlign::Center,
                    styling::AlignCenter,
                    cx,
                ))
                .child(self.tool_button(
                    "\u{21e5}",
                    style.h_align == HAlign::Right,
                    styling::AlignRight,
                    cx,
                ))
                .child(self.tool_button("\u{21b5}", style.wrap, styling::ToggleWrap, cx))
                .child(self.tool_dropdown(
                    "Merge",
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
                .child(self.tool_dropdown(format, Some(96.), number_format_items, cx))
                .child(self.tool_button(".0\u{2192}", false, IncreaseDecimal, cx))
                .child(self.tool_button(".0\u{2190}", false, DecreaseDecimal, cx))
                .child(separator())
                .child(self.tool_dropdown("Chart", None, super::charts::insert_items, cx)),
        )
    }
}
