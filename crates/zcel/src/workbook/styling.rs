//! Cell styling in the grid: the commands that style the selection, their
//! keys and menu items, and how styled cells draw.

use gpui::{
    Context, Div, FontStyle, FontWeight, KeyBinding, Menu, MenuItem, Rgba, Styled, Window, actions,
    div, prelude::*, px, rgb,
};
use zcel_core::{Border, CellRef, CellStyle, CellValue, Color, HAlign, Side, VAlign};

use super::{CELL_PAD, CONTEXT, HEADER_W, LINE_H, Workbook};
use crate::state::{FontToggle, ROW_CHROME};

/// The grid's font size in pixels (`text_sm`).
const FONT_SIZE: f32 = 14.;
/// Shrink-to-fit never goes below this font size.
const MIN_FONT_SIZE: f32 = 6.;
/// Pixels per step of indent.
const INDENT_W: f32 = 9.;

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
        ToggleWrap,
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
        ToggleWrap => |s| s.toggle_wrap(),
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
        MenuItem::action("Wrap Text", ToggleWrap),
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

/// The grid's text style, bold or italic as `style` says.
fn text_style(window: &Window, style: &CellStyle) -> gpui::TextStyle {
    let mut text_style = window.text_style();
    if style.bold {
        text_style.font_weight = FontWeight::BOLD;
    }
    if style.italic {
        text_style.font_style = FontStyle::Italic;
    }
    text_style
}

/// Width of `text` in the grid's font, bold or italic as `style` says.
pub(super) fn styled_text_width(window: &Window, text: &str, style: &CellStyle) -> f32 {
    let text_style = text_style(window, style);
    let run = text_style.to_run(text.len());
    let line = window
        .text_system()
        .shape_line(text.to_owned().into(), px(FONT_SIZE), &[run], None);
    f32::from(line.width)
}

/// Height that `text` takes wrapped in a cell `width` pixels wide, in
/// pixels: its lines, plus the cell's padding.
pub(super) fn wrapped_height(window: &Window, text: &str, style: &CellStyle, width: f32) -> f32 {
    let text_style = text_style(window, style);
    let run = text_style.to_run(text.len());
    let lines = window
        .text_system()
        .shape_text(
            text.to_owned().into(),
            px(FONT_SIZE),
            &[run],
            Some(px(width.max(1.))),
            None,
        )
        .map_or(1, |lines| {
            lines
                .iter()
                .map(|line| 1 + line.wrap_boundaries().len())
                .sum::<usize>()
                .max(1)
        });
    lines as f32 * LINE_H + ROW_CHROME
}

/// The font size that fits `text` in `room` pixels for a shrink-to-fit
/// cell, or `None` when the grid's font already does.
pub(super) fn shrunk_font_size(
    window: &Window,
    text: &str,
    style: &CellStyle,
    room: f32,
) -> Option<f32> {
    let width = styled_text_width(window, text, style);
    (width > room && room > 0.).then(|| (FONT_SIZE * room / width).floor().max(MIN_FONT_SIZE))
}

/// A cell's contents placed as its alignment says, with the cell's
/// padding and indent. General alignment puts text on the left, numbers
/// on the right, and booleans and errors in the middle; text sits at the
/// bottom of the cell unless the style says otherwise.
pub(super) fn aligned(el: Div, style: &CellStyle, value: &CellValue) -> Div {
    let indent = f32::from(style.indent) * INDENT_W;
    let el = match (style.h_align, value) {
        (HAlign::Left, _) | (HAlign::General, CellValue::Text(_)) => {
            el.pl(px(CELL_PAD + indent)).pr(px(CELL_PAD))
        }
        (HAlign::Center, _) | (HAlign::General, CellValue::Bool(_) | CellValue::Error(_)) => {
            el.justify_center().px(px(CELL_PAD))
        }
        (HAlign::Right, _) | (HAlign::General, CellValue::Number(_)) => {
            el.justify_end().pl(px(CELL_PAD)).pr(px(CELL_PAD + indent))
        }
    };
    match style.v_align {
        VAlign::Top => el.items_start().pt(px(ROW_CHROME / 2.)),
        VAlign::Center => el.items_center(),
        VAlign::Bottom => el.items_end().pb(px(ROW_CHROME / 2.)),
    }
}

/// A block for wrapped text inside a cell laid out by [`aligned`]: as wide
/// as the cell, so the text wraps at its edge, with its lines aligned
/// the way the cell is. (A text node that is a flex item on its own does
/// not wrap.)
pub(super) fn wrapped_block(style: &CellStyle, value: &CellValue) -> Div {
    let block = div().w_full().min_w_0();
    match (style.h_align, value) {
        (HAlign::Left, _) | (HAlign::General, CellValue::Text(_)) => block.text_left(),
        (HAlign::Center, _) | (HAlign::General, CellValue::Bool(_) | CellValue::Error(_)) => {
            block.text_center()
        }
        (HAlign::Right, _) | (HAlign::General, CellValue::Number(_)) => block.text_right(),
    }
}

/// Whether long text in a cell styled `style` runs on into empty cells to
/// its right. Wrapped text stays in its cell.
pub(super) fn spills(style: &CellStyle) -> bool {
    matches!(style.h_align, HAlign::General | HAlign::Left) && !style.wrap
}

impl Workbook {
    /// The border lines of the visible cells of `row`, drawn over the row
    /// (like spilled text) so they can sit on the gridlines they replace.
    pub(super) fn border_lines(&self, row: u32, cols: &[u32]) -> Vec<Div> {
        let mut lines = Vec::new();
        let row_h = self.state.row_height(row);
        for &col in cols {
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
                    Side::Left => (x - 1., -1., t, row_h + 1.),
                    Side::Right => (x + w - t, -1., t, row_h + 1.),
                    Side::Top => (x - 1., -1., w + 1., t),
                    Side::Bottom => (x - 1., row_h - t, w + 1., t),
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
