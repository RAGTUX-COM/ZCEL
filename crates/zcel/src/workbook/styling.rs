//! Cell styling in the grid: the commands that style the selection, their
//! keys and menu items, and how styled cells draw.

use std::ops::Range;

use gpui::{
    Context, Div, FontStyle, FontWeight, KeyBinding, Menu, MenuItem, Rgba, Styled, Window, actions,
    div, prelude::*, px, rgb,
};
use zcel_core::{Border, CellRef, CellStyle, CellValue, Color, HAlign, Side, VAlign};

use super::{CELL_H, CONTEXT, HEADER_W, Workbook};
use crate::state::FontToggle;

actions!(
    zcel,
    [
        ToggleBold,
        ToggleItalic,
        ToggleUnderline,
        ToggleStrikethrough,
        AlignLeft,
        AlignCenter,
        AlignRight,
        FontColorAutomatic,
        FontColorRed,
        FontColorGreen,
        FontColorBlue,
        FontColorPurple,
        FillNone,
        FillYellow,
        FillGreen,
        FillBlue,
        FillOrange,
        FillGray,
        AllBorders,
        OutsideBorders,
        NoBorders,
        ClearFormatting,
    ]
);

const RED: Color = Color::rgb(0xFF0000);
const GREEN: Color = Color::rgb(0x00B050);
const BLUE: Color = Color::rgb(0x0070C0);
const PURPLE: Color = Color::rgb(0x7030A0);
const FILL_YELLOW: Color = Color::rgb(0xFFFF00);
const FILL_GREEN: Color = Color::rgb(0xC6EFCE);
const FILL_BLUE: Color = Color::rgb(0xDDEBF7);
const FILL_ORANGE: Color = Color::rgb(0xFCE4D6);
const FILL_GRAY: Color = Color::rgb(0xD9D9D9);

macro_rules! on {
    ($el:expr, $cx:expr, { $($action:ty => $body:expr),* $(,)? }) => {
        $el$(.on_action($cx.listener(|this, _: &$action, _, cx| this.update(cx, $body))))*
    };
}

/// Handles the styling commands on the workbook's root element.
pub(super) fn on_actions(root: Div, cx: &mut Context<Workbook>) -> Div {
    on!(root, cx, {
        ToggleBold => |s| s.toggle_font(FontToggle::Bold),
        ToggleItalic => |s| s.toggle_font(FontToggle::Italic),
        ToggleUnderline => |s| s.toggle_font(FontToggle::Underline),
        ToggleStrikethrough => |s| s.toggle_font(FontToggle::Strikethrough),
        AlignLeft => |s| s.align(HAlign::Left),
        AlignCenter => |s| s.align(HAlign::Center),
        AlignRight => |s| s.align(HAlign::Right),
        FontColorAutomatic => |s| s.set_font_color(None),
        FontColorRed => |s| s.set_font_color(Some(RED)),
        FontColorGreen => |s| s.set_font_color(Some(GREEN)),
        FontColorBlue => |s| s.set_font_color(Some(BLUE)),
        FontColorPurple => |s| s.set_font_color(Some(PURPLE)),
        FillNone => |s| s.set_fill(None),
        FillYellow => |s| s.set_fill(Some(FILL_YELLOW)),
        FillGreen => |s| s.set_fill(Some(FILL_GREEN)),
        FillBlue => |s| s.set_fill(Some(FILL_BLUE)),
        FillOrange => |s| s.set_fill(Some(FILL_ORANGE)),
        FillGray => |s| s.set_fill(Some(FILL_GRAY)),
        AllBorders => |s| s.set_all_borders(Some(Border::thin())),
        OutsideBorders => |s| s.set_outside_borders(Border::thin()),
        NoBorders => |s| s.set_all_borders(None),
        ClearFormatting => |s| s.clear_formatting(),
    })
}

/// Keys for the styling commands: Cmd on macOS, Ctrl elsewhere.
pub(super) fn key_bindings() -> Vec<KeyBinding> {
    let ctx = Some(CONTEXT);
    let mut bindings = Vec::new();
    for m in ["cmd", "ctrl"] {
        bindings.extend([
            KeyBinding::new(&format!("{m}-b"), ToggleBold, ctx),
            KeyBinding::new(&format!("{m}-i"), ToggleItalic, ctx),
            KeyBinding::new(&format!("{m}-u"), ToggleUnderline, ctx),
        ]);
    }
    // Strikethrough is Cmd+Shift+X in Excel for Mac and Ctrl+5 elsewhere.
    bindings.push(KeyBinding::new("cmd-shift-x", ToggleStrikethrough, ctx));
    bindings.push(KeyBinding::new("ctrl-5", ToggleStrikethrough, ctx));
    bindings
}

/// The styling part of the Format menu.
pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::separator(),
        MenuItem::action("Bold", ToggleBold),
        MenuItem::action("Italic", ToggleItalic),
        MenuItem::action("Underline", ToggleUnderline),
        MenuItem::action("Strikethrough", ToggleStrikethrough),
        MenuItem::separator(),
        MenuItem::action("Align Left", AlignLeft),
        MenuItem::action("Align Center", AlignCenter),
        MenuItem::action("Align Right", AlignRight),
        MenuItem::separator(),
        MenuItem::submenu(Menu {
            name: "Font Color".into(),
            items: vec![
                MenuItem::action("Automatic", FontColorAutomatic),
                MenuItem::action("Red", FontColorRed),
                MenuItem::action("Green", FontColorGreen),
                MenuItem::action("Blue", FontColorBlue),
                MenuItem::action("Purple", FontColorPurple),
            ],
        }),
        MenuItem::submenu(Menu {
            name: "Fill Color".into(),
            items: vec![
                MenuItem::action("No Fill", FillNone),
                MenuItem::action("Yellow", FillYellow),
                MenuItem::action("Green", FillGreen),
                MenuItem::action("Blue", FillBlue),
                MenuItem::action("Orange", FillOrange),
                MenuItem::action("Gray", FillGray),
            ],
        }),
        MenuItem::submenu(Menu {
            name: "Borders".into(),
            items: vec![
                MenuItem::action("All Borders", AllBorders),
                MenuItem::action("Outside Borders", OutsideBorders),
                MenuItem::action("No Borders", NoBorders),
            ],
        }),
        MenuItem::separator(),
        MenuItem::action("Clear Formatting", ClearFormatting),
    ]
}

pub(super) fn color(c: Color) -> Rgba {
    rgb(c.to_rgb())
}

/// `el` with its text drawn in a cell's font and colour.
pub(super) fn styled_text<E: Styled>(mut el: E, style: &CellStyle) -> E {
    if style.bold {
        el = el.font_weight(FontWeight::BOLD);
    }
    if style.italic {
        el = el.italic();
    }
    if style.underline {
        el = el.underline();
    }
    if style.strikethrough {
        el = el.line_through();
    }
    if let Some(c) = style.font_color {
        el = el.text_color(color(c));
    }
    el
}

/// Width of `text` in the grid's font, bold or italic as `style` says.
pub(super) fn styled_text_width(window: &Window, text: &str, style: &CellStyle) -> f32 {
    let mut text_style = window.text_style();
    if style.bold {
        text_style.font_weight = FontWeight::BOLD;
    }
    if style.italic {
        text_style.font_style = FontStyle::Italic;
    }
    let font_size = window.rem_size() * 0.875; // text_sm
    let run = text_style.to_run(text.len());
    let line = window
        .text_system()
        .shape_line(text.to_owned().into(), font_size, &[run], None);
    f32::from(line.width)
}

/// A cell's contents placed as its alignment says. General alignment puts
/// text on the left, numbers on the right, and booleans and errors in the
/// middle. Rows are one line high, so bottom (the default) and centred
/// text sit alike.
pub(super) fn aligned(el: Div, style: &CellStyle, value: &CellValue) -> Div {
    let el = match (style.h_align, value) {
        (HAlign::Left, _) | (HAlign::General, CellValue::Text(_)) => el,
        (HAlign::Center, _) | (HAlign::General, CellValue::Bool(_) | CellValue::Error(_)) => {
            el.justify_center()
        }
        (HAlign::Right, _) | (HAlign::General, CellValue::Number(_)) => el.justify_end(),
    };
    match style.v_align {
        VAlign::Top => el.items_start(),
        VAlign::Center | VAlign::Bottom => el,
    }
}

/// Whether long text in a cell styled `style` runs on into empty cells to
/// its right.
pub(super) fn spills(style: &CellStyle) -> bool {
    matches!(style.h_align, HAlign::General | HAlign::Left)
}

impl Workbook {
    /// The border lines of the visible cells of `row`, drawn over the row
    /// (like spilled text) so they can sit on the gridlines they replace.
    pub(super) fn border_lines(&self, row: u32, cols: &Range<u32>) -> Vec<Div> {
        let mut lines = Vec::new();
        for col in cols.clone() {
            let borders = self.state.style_at(CellRef::new(row, col)).borders;
            if borders.is_empty() {
                continue;
            }
            let x = HEADER_W + self.state.col_offset(col);
            let w = self.state.col_width(col);
            for side in Side::ALL {
                let Some(border) = borders.get(side) else {
                    continue;
                };
                let t = border.style.width();
                // A cell draws its gridlines on its right and bottom edges, so
                // its left and top lines sit on its neighbours'. Thicker lines
                // grow into the cell.
                let (left, top, width, height) = match side {
                    Side::Left => (x - 1., -1., t, CELL_H + 1.),
                    Side::Right => (x + w - t, -1., t, CELL_H + 1.),
                    Side::Top => (x - 1., -1., w + 1., t),
                    Side::Bottom => (x - 1., CELL_H - t, w + 1., t),
                };
                lines.push(
                    div()
                        .absolute()
                        .left(px(left))
                        .top(px(top))
                        .w(px(width))
                        .h(px(height))
                        .bg(border.color.map_or(rgb(0x000000), color)),
                );
            }
        }
        lines
    }
}
