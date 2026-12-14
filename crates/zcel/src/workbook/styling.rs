//! Cell styling in the grid: the commands that style the selection, their
//! keys and menu items, and how styled cells draw.

use gpui::{
    AnyElement, Context, Div, FontStyle, FontWeight, KeyBinding, Menu, MenuItem, PathBuilder, Rgba,
    Styled, UnderlineStyle, Window, actions, canvas, div, point, prelude::*, px, rgb,
};
use zcel_core::{
    Border, CellRef, CellStyle, CellValue, Color, DefaultFont, FontFamily, FontSize, HAlign, Side,
    Underline, VAlign,
};

use super::{CELL_PAD, CONTEXT, HEADER_W, LINE_H, Workbook, colors, primary, tokens};
use crate::state::{DEFAULT_FONT_POINTS, FontToggle, ROW_CHROME};

/// The grid's font size in pixels (`text_sm`), which draws text of
/// [`DEFAULT_FONT_POINTS`] at 100% zoom.
pub(super) const FONT_SIZE: f32 = 14.;

thread_local! {
    /// The zoom the cells are drawn at this frame; see [`set_zoom`].
    static ZOOM: std::cell::Cell<f32> = const { std::cell::Cell::new(1.) };
    /// The family and size text without its own is drawn in this frame;
    /// see [`set_book_font`].
    static BOOK_FONT: std::cell::Cell<(Option<FontFamily>, f32)> =
        const { std::cell::Cell::new((None, DEFAULT_FONT_POINTS)) };
}

/// Makes `zoom` the factor cell fonts draw at, for the frame being drawn.
pub(super) fn set_zoom(zoom: f32) {
    ZOOM.with(|z| z.set(zoom));
}

fn zoom() -> f32 {
    ZOOM.with(std::cell::Cell::get)
}

/// Makes the book's default font what cells without a family or size of
/// their own draw in, for the frame being drawn. Calibri, new books'
/// family, is drawn in the grid's own font, as cells always were.
pub(super) fn set_book_font(font: DefaultFont) {
    let family = (font.family != DefaultFont::calibri().family).then_some(font.family);
    BOOK_FONT.with(|f| f.set((family, font.size.points())));
}

/// The size in points of text whose style has none.
pub(super) fn default_points() -> f32 {
    BOOK_FONT.with(std::cell::Cell::get).1
}

/// The family a cell's text draws in, when not the grid's own font.
fn shown_family(style: &CellStyle) -> Option<FontFamily> {
    style
        .font_family
        .or_else(|| BOOK_FONT.with(std::cell::Cell::get).0)
}

/// Whether a cell's text draws at a size other than the grid's own.
pub(super) fn own_size(style: &CellStyle) -> bool {
    style.font_size.is_some() || default_points() != DEFAULT_FONT_POINTS
}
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
        FontDefault,
        FontArial,
        FontCalibri,
        FontCourierNew,
        FontGeorgia,
        FontHelvetica,
        FontTimesNewRoman,
        FontVerdana,
        FontSizeDefault,
        FontSize8,
        FontSize9,
        FontSize10,
        FontSize11,
        FontSize12,
        FontSize14,
        FontSize16,
        FontSize18,
        FontSize20,
        FontSize24,
        FontSize28,
        FontSize36,
        IncreaseFontSize,
        DecreaseFontSize,
    ]
);

/// The families the Font menu offers, besides the default.
const FAMILIES: [&str; 7] = [
    "Arial",
    "Calibri",
    "Courier New",
    "Georgia",
    "Helvetica",
    "Times New Roman",
    "Verdana",
];

/// The sizes the Font Size menu offers, in points.
const SIZES: [f32; 12] = [8., 9., 10., 11., 12., 14., 16., 18., 20., 24., 28., 36.];

fn family(name: &str) -> Option<FontFamily> {
    Some(FontFamily::named(name))
}

fn size(points: f32) -> Option<FontSize> {
    Some(FontSize::from_points(points))
}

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
        FontDefault => |s| s.set_font_family(None),
        FontArial => |s| s.set_font_family(family("Arial")),
        FontCalibri => |s| s.set_font_family(family("Calibri")),
        FontCourierNew => |s| s.set_font_family(family("Courier New")),
        FontGeorgia => |s| s.set_font_family(family("Georgia")),
        FontHelvetica => |s| s.set_font_family(family("Helvetica")),
        FontTimesNewRoman => |s| s.set_font_family(family("Times New Roman")),
        FontVerdana => |s| s.set_font_family(family("Verdana")),
        FontSizeDefault => |s| s.set_font_size(None),
        FontSize8 => |s| s.set_font_size(size(8.)),
        FontSize9 => |s| s.set_font_size(size(9.)),
        FontSize10 => |s| s.set_font_size(size(10.)),
        FontSize11 => |s| s.set_font_size(size(11.)),
        FontSize12 => |s| s.set_font_size(size(12.)),
        FontSize14 => |s| s.set_font_size(size(14.)),
        FontSize16 => |s| s.set_font_size(size(16.)),
        FontSize18 => |s| s.set_font_size(size(18.)),
        FontSize20 => |s| s.set_font_size(size(20.)),
        FontSize24 => |s| s.set_font_size(size(24.)),
        FontSize28 => |s| s.set_font_size(size(28.)),
        FontSize36 => |s| s.set_font_size(size(36.)),
        IncreaseFontSize => |s| s.change_font_size(true),
        DecreaseFontSize => |s| s.change_font_size(false),
    })
}

/// Keys for the styling commands: Cmd on macOS, Ctrl elsewhere.
pub(super) fn key_bindings() -> Vec<KeyBinding> {
    let ctx = Some(CONTEXT);
    let mut bindings = vec![
        KeyBinding::new(primary("b"), ToggleBold, ctx),
        KeyBinding::new(primary("i"), ToggleItalic, ctx),
        KeyBinding::new(primary("u"), ToggleUnderline, ctx),
        // Font size steps are Cmd+Shift+> and Cmd+Shift+<; Shift+. and
        // Shift+, are reported as either key depending on the platform.
        KeyBinding::new(primary(">"), IncreaseFontSize, ctx),
        KeyBinding::new(primary("shift-."), IncreaseFontSize, ctx),
        KeyBinding::new(primary("<"), DecreaseFontSize, ctx),
        KeyBinding::new(primary("shift-,"), DecreaseFontSize, ctx),
    ];
    // Strikethrough is Cmd+Shift+X in Excel for Mac and Ctrl+5 elsewhere.
    if cfg!(target_os = "macos") {
        bindings.push(KeyBinding::new("cmd-shift-x", ToggleStrikethrough, ctx));
    } else {
        bindings.push(KeyBinding::new("ctrl-5", ToggleStrikethrough, ctx));
    }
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
            disabled: false,
            name: "Font".into(),
            items: vec![
                MenuItem::action("Default", FontDefault),
                MenuItem::separator(),
                MenuItem::action(FAMILIES[0], FontArial),
                MenuItem::action(FAMILIES[1], FontCalibri),
                MenuItem::action(FAMILIES[2], FontCourierNew),
                MenuItem::action(FAMILIES[3], FontGeorgia),
                MenuItem::action(FAMILIES[4], FontHelvetica),
                MenuItem::action(FAMILIES[5], FontTimesNewRoman),
                MenuItem::action(FAMILIES[6], FontVerdana),
            ],
        }),
        MenuItem::submenu(Menu {
            disabled: false,
            name: "Font Size".into(),
            items: vec![
                MenuItem::action("Increase Font Size", IncreaseFontSize),
                MenuItem::action("Decrease Font Size", DecreaseFontSize),
                MenuItem::separator(),
                MenuItem::action("Default", FontSizeDefault),
                MenuItem::action(size_label(SIZES[0]), FontSize8),
                MenuItem::action(size_label(SIZES[1]), FontSize9),
                MenuItem::action(size_label(SIZES[2]), FontSize10),
                MenuItem::action(size_label(SIZES[3]), FontSize11),
                MenuItem::action(size_label(SIZES[4]), FontSize12),
                MenuItem::action(size_label(SIZES[5]), FontSize14),
                MenuItem::action(size_label(SIZES[6]), FontSize16),
                MenuItem::action(size_label(SIZES[7]), FontSize18),
                MenuItem::action(size_label(SIZES[8]), FontSize20),
                MenuItem::action(size_label(SIZES[9]), FontSize24),
                MenuItem::action(size_label(SIZES[10]), FontSize28),
                MenuItem::action(size_label(SIZES[11]), FontSize36),
            ],
        }),
        MenuItem::submenu(Menu {
            disabled: false,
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
            disabled: false,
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
            disabled: false,
            name: "Borders".into(),
            items: vec![
                MenuItem::action("All Borders", AllBorders),
                MenuItem::action("Outside Borders", OutsideBorders),
                MenuItem::action("No Borders", NoBorders),
            ],
        }),
    ]
}

fn size_label(points: f32) -> String {
    format!("{points}")
}

pub(super) fn color(c: Color) -> Rgba {
    rgb(c.to_rgb())
}

/// The size a cell's text draws at, in pixels: the grid's font size
/// scaled by the cell's own point size, if it has one.
pub(super) fn font_px(style: &CellStyle) -> f32 {
    let points = style
        .font_size
        .map_or_else(default_points, FontSize::points);
    FONT_SIZE * points / DEFAULT_FONT_POINTS * zoom()
}

/// The height of a line of a cell's text, in pixels.
pub(super) fn line_px(style: &CellStyle) -> f32 {
    LINE_H * font_px(style) / FONT_SIZE
}

/// The size a cell's text draws at, at 100% zoom: for the toolbar and
/// dialogs, which do not zoom.
#[allow(dead_code)]
pub(super) fn natural_font_px(style: &CellStyle) -> f32 {
    font_px(style) / zoom()
}

/// `el` with its text drawn in a cell's font and colour.
pub(super) fn styled_text<E: Styled>(mut el: E, style: &CellStyle) -> E {
    if let Some(family) = shown_family(style) {
        el = el.font_family(family.name());
    }
    if own_size(style) {
        el = el
            .text_size(px(font_px(style)))
            .line_height(px(line_px(style)));
    }
    if style.bold {
        el = el.font_weight(FontWeight::BOLD);
    }
    if style.italic {
        el = el.italic();
    }
    match style.underline {
        Underline::None => {}
        Underline::Single => el = el.underline(),
        // Drawn as one thick line: the text system draws no double lines.
        Underline::Double => {
            el.text_style().underline = Some(UnderlineStyle {
                thickness: px(2.),
                ..Default::default()
            });
        }
    }
    if style.strikethrough {
        el = el.line_through();
    }
    match (style.font_color, style.shown_fill()) {
        (Some(c), _) => el = el.text_color(color(c)),
        // Automatic text on a fill of the file's own stays readable
        // whatever the window's colours: dark on light fills, light on
        // dark ones.
        (None, Some(fill)) => el = el.text_color(contrast_text(fill)),
        (None, None) => {}
    }
    el
}

/// Dark or light text for `fill`, by its luminance.
pub(super) fn contrast_text(fill: Color) -> Rgba {
    let v = fill.to_rgb();
    let (r, g, b) = (
        f32::from(((v >> 16) & 0xff) as u8),
        f32::from(((v >> 8) & 0xff) as u8),
        f32::from((v & 0xff) as u8),
    );
    let luminance = (0.299 * r + 0.587 * g + 0.114 * b) / 255.;
    if luminance > 0.55 {
        gpui::rgba(tokens::GREY_12)
    } else {
        gpui::rgba(tokens::GREY_96)
    }
}

/// The grid's text style in the cell's family and size, bold or italic
/// as `style` says.
fn text_style(window: &Window, style: &CellStyle) -> gpui::TextStyle {
    let mut text_style = window.text_style();
    if let Some(family) = shown_family(style) {
        text_style.font_family = family.name().into();
    }
    text_style.font_size = px(font_px(style)).into();
    text_style.line_height = px(line_px(style)).into();
    if style.bold {
        text_style.font_weight = FontWeight::BOLD;
    }
    if style.italic {
        text_style.font_style = FontStyle::Italic;
    }
    text_style
}

/// The style a cell's text is painted in directly: [`text_style`] with
/// the lines [`styled_text`] gives an element's text.
pub(super) fn paint_text_style(window: &Window, style: &CellStyle) -> gpui::TextStyle {
    let mut text_style = text_style(window, style);
    text_style.underline = match style.underline {
        Underline::None => None,
        Underline::Single => Some(UnderlineStyle {
            thickness: px(1.),
            ..Default::default()
        }),
        Underline::Double => Some(UnderlineStyle {
            thickness: px(2.),
            ..Default::default()
        }),
    };
    if style.strikethrough {
        text_style.strikethrough = Some(gpui::StrikethroughStyle {
            thickness: px(1.),
            ..Default::default()
        });
    }
    text_style
}

/// Width of `text` in the cell's font, bold or italic as `style` says.
pub(super) fn styled_text_width(window: &Window, text: &str, style: &CellStyle) -> f32 {
    let text_style = text_style(window, style);
    // Shaping takes one line at a time: a multi-line entry is as wide as
    // its widest line.
    text.split('\n')
        .map(|line| {
            let run = text_style.to_run(line.len());
            let shaped = window.text_system().shape_line(
                line.to_owned().into(),
                px(font_px(style)),
                &[run],
                None,
            );
            f32::from(shaped.width)
        })
        .fold(0., f32::max)
}

/// Height that `text` takes wrapped in a cell `width` pixels wide, in
/// pixels: its lines.
pub(super) fn wrapped_height(window: &Window, text: &str, style: &CellStyle, width: f32) -> f32 {
    let text_style = text_style(window, style);
    let run = text_style.to_run(text.len());
    let lines = window
        .text_system()
        .shape_text(
            text.to_owned().into(),
            px(font_px(style)),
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
    // Excel's rows are their lines, with nothing over: four lines of
    // Calibri 11 fit a row of 60 points, one line the default 15.
    lines as f32 * line_px(style)
}

/// The font size that fits `text` in `room` pixels for a shrink-to-fit
/// cell, or `None` when the cell's font already does.
pub(super) fn shrunk_font_size(
    window: &Window,
    text: &str,
    style: &CellStyle,
    room: f32,
) -> Option<f32> {
    let width = styled_text_width(window, text, style);
    (width > room && room > 0.).then(|| (font_px(style) * room / width).floor().max(MIN_FONT_SIZE))
}

/// A cell's contents placed as its alignment says, with the cell's
/// padding and indent. General alignment puts text on the left, numbers
/// on the right, and booleans and errors in the middle; text sits at the
/// bottom of the cell unless the style says otherwise.
pub(super) fn aligned(el: Div, style: &CellStyle, value: &CellValue) -> Div {
    let indent = indent_px(style);
    // Justified text draws from the left and distributed text from the
    // middle: lines are not spread to both edges yet.
    let el = match (style.h_align, value) {
        (HAlign::Left | HAlign::Justify, _) | (HAlign::General, CellValue::Text(_)) => {
            el.pl(px(CELL_PAD + indent)).pr(px(CELL_PAD))
        }
        (HAlign::Center | HAlign::Distributed, _)
        | (HAlign::General, CellValue::Bool(_) | CellValue::Error(_)) => {
            el.justify_center().px(px(CELL_PAD))
        }
        (HAlign::Right, _) | (HAlign::General, CellValue::Number(_)) => {
            el.justify_end().pl(px(CELL_PAD)).pr(px(CELL_PAD + indent))
        }
    };
    v_aligned(el, style)
}

/// A flex row's items placed from top to bottom as `style` says, with the
/// cell's padding.
pub(super) fn v_aligned(el: Div, style: &CellStyle) -> Div {
    match style.v_align {
        VAlign::Top => el.items_start().pt(px(ROW_CHROME / 2.)),
        VAlign::Center => el.items_center(),
        VAlign::Bottom => el.items_end().pb(px(ROW_CHROME / 2.)),
    }
}

/// How far a cell's indent moves its text, in pixels.
pub(super) fn indent_px(style: &CellStyle) -> f32 {
    f32::from(style.indent) * INDENT_W
}

/// Where text `text_width` pixels wide starts in a cell `cell_width`
/// wide, from the cell's left edge, as the style's alignment says: text
/// that does not fit hangs out of the cell on the side away from its
/// alignment, and centred text out of both sides equally.
pub(super) fn text_x(style: &CellStyle, cell_width: f32, text_width: f32) -> f32 {
    match style.h_align {
        HAlign::General | HAlign::Left | HAlign::Justify => CELL_PAD + indent_px(style),
        HAlign::Center | HAlign::Distributed => (cell_width - text_width) / 2.,
        HAlign::Right => cell_width - CELL_PAD - indent_px(style) - text_width,
    }
}

/// A block for wrapped text inside a cell laid out by [`aligned`]: as wide
/// as the cell, so the text wraps at its edge, with its lines aligned
/// the way the cell is. (A text node that is a flex item on its own does
/// not wrap.)
pub(super) fn wrapped_block(style: &CellStyle, value: &CellValue) -> Div {
    // Lines as far apart as [`wrapped_height`] measures them.
    let block = div().w_full().min_w_0().line_height(px(line_px(style)));
    match (style.h_align, value) {
        (HAlign::Left | HAlign::Justify, _) | (HAlign::General, CellValue::Text(_)) => {
            block.text_left()
        }
        (HAlign::Center | HAlign::Distributed, _)
        | (HAlign::General, CellValue::Bool(_) | CellValue::Error(_)) => block.text_center(),
        (HAlign::Right, _) | (HAlign::General, CellValue::Number(_)) => block.text_right(),
    }
}

/// Whether long text in a cell styled `style` runs on into the empty
/// cells beside it. Wrapped text stays in its cell, and shrunk text
/// shrinks to its cell instead.
pub(super) fn spills(style: &CellStyle) -> bool {
    !style.wraps() && !style.shrink
}

impl Workbook {
    /// The border lines of the visible cells of `row`, drawn over the row
    /// (like spilled text) so they can sit on the gridlines they replace,
    /// and the diagonals across cells.
    pub(super) fn border_lines(&self, row: u32, cols: &[u32]) -> Vec<AnyElement> {
        let mut lines = Vec::new();
        let row_h = self.state.row_height(row);
        for &col in cols {
            let borders = self.state.style_at(CellRef::new(row, col)).borders;
            if borders.is_empty() {
                continue;
            }
            let x = HEADER_W + self.state.col_offset(col);
            let w = self.state.col_width(col);
            if let Some(d) = borders.diagonal {
                let (t, line) = (
                    d.border.style.width(),
                    d.border.color.map_or_else(colors::auto_border, color),
                );
                let (up, down) = (d.up, d.down);
                lines.push(
                    canvas(
                        |_, _, _| (),
                        move |b, _, window, _| {
                            let (o, s) = (b.origin, b.size);
                            let mut path = PathBuilder::stroke(px(t));
                            if down {
                                path.move_to(o);
                                path.line_to(point(o.x + s.width, o.y + s.height));
                            }
                            if up {
                                path.move_to(point(o.x, o.y + s.height));
                                path.line_to(point(o.x + s.width, o.y));
                            }
                            if let Ok(path) = path.build() {
                                window.paint_path(path, line);
                            }
                        },
                    )
                    .absolute()
                    .left(px(x))
                    .top(px(0.))
                    .w(px(w))
                    .h(px(row_h))
                    .into_any_element(),
                );
            }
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
                        .bg(border.color.map_or(super::colors::auto_border(), color))
                        .into_any_element(),
                );
            }
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_without_a_font_of_their_own_draw_in_the_books_default() {
        let plain = CellStyle::default();
        let own = CellStyle {
            font_family: Some(FontFamily::named("Courier New")),
            font_size: Some(FontSize::from_points(22.)),
            ..CellStyle::default()
        };
        set_zoom(1.);
        set_book_font(DefaultFont::calibri());
        assert_eq!(shown_family(&plain), None, "Calibri books draw as ever");
        assert!(!own_size(&plain));
        assert_eq!(font_px(&plain), FONT_SIZE);
        set_book_font(DefaultFont {
            family: FontFamily::named("Arial"),
            size: FontSize::from_points(10.),
            row_points: 12.75,
        });
        assert_eq!(shown_family(&plain), Some(FontFamily::named("Arial")));
        assert!(own_size(&plain));
        assert_eq!(font_px(&plain), FONT_SIZE * 10. / 11.);
        assert_eq!(shown_family(&own), own.font_family, "a cell's own wins");
        assert_eq!(font_px(&own), FONT_SIZE * 2.);
        set_book_font(DefaultFont::calibri());
    }
}
