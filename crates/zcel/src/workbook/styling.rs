//! Cell styling in the grid: the commands that style the selection, their
//! keys and menu items, and how styled cells draw.

use gpui::{
    Bounds, Context, Div, FontStyle, FontWeight, KeyBinding, Menu, MenuItem, Pixels, Rgba,
    SharedString, Styled, UnderlineStyle, Window, actions, div, point, prelude::*, px, rgb,
};
use zcel_core::{
    Border, CellStyle, CellValue, Color, DefaultFont, FontFamily, FontSize, HAlign, Underline,
    VAlign,
};

use super::{CELL_PAD, CONTEXT, Workbook, colors, primary, rich, tokens};
use crate::state::metrics::{self, FontMetrics};
use crate::state::{DEFAULT_FONT_POINTS, FontToggle};

/// The families a cell's text is drawn in when the one it names is not
/// installed, first installed first (`docs/design.md`, 5.2): Calibri and
/// Carlito have Aptos Narrow's digit width and line height, so sheets
/// keep their sizes in them; the Arial-class fonts are the last resort.
const FALLBACK_FAMILIES: [&str; 8] = [
    "Aptos Narrow",
    "Calibri",
    "Carlito",
    "Arial Narrow",
    "Liberation Sans Narrow",
    "Helvetica Neue",
    "Arial",
    "Liberation Sans",
];

/// What the frame being drawn knows of fonts: the families installed,
/// the family each named one is drawn in, and their metrics. Found once
/// per family; a book names a handful, so a cell's lookup is a short
/// scan.
#[derive(Default)]
struct Fonts {
    system: Option<std::sync::Arc<gpui::TextSystem>>,
    /// Installed families, in lower case, once a window has listed them
    /// (`listed`); until then every family draws as named.
    installed: std::collections::HashSet<String>,
    listed: bool,
    known: Vec<(FontFamily, SharedString, FontMetrics)>,
}

impl Fonts {
    fn has(&self, family: &str) -> bool {
        self.installed.contains(&family.to_lowercase())
    }

    /// The family text that names `family` is drawn in, and its metrics.
    fn font(&mut self, family: FontFamily) -> &(FontFamily, SharedString, FontMetrics) {
        if let Some(at) = self.known.iter().position(|known| known.0 == family) {
            return &self.known[at];
        }
        let shown = self.pick(family);
        let metrics = self.measure(&shown);
        self.known.push((family, shown, metrics));
        &self.known[self.known.len() - 1]
    }

    /// The family text that names `family` is drawn in.
    fn shown(&mut self, family: FontFamily) -> SharedString {
        self.font(family).1.clone()
    }

    /// The metrics of the font `family` is drawn in.
    fn metrics(&mut self, family: FontFamily) -> FontMetrics {
        self.font(family).2
    }

    fn pick(&self, family: FontFamily) -> SharedString {
        let name = family.name();
        if !self.listed || self.has(name) {
            name.to_owned().into()
        } else {
            FALLBACK_FAMILIES
                .into_iter()
                .find(|f| self.has(f))
                .unwrap_or(name)
                .to_owned()
                .into()
        }
    }

    /// The metrics of the family `shown`: Calibri's until a window has
    /// given the text system.
    fn measure(&self, shown: &SharedString) -> FontMetrics {
        let Some(system) = &self.system else {
            return FontMetrics::CALIBRI;
        };
        // Measured at a large size, as shares of the em.
        let em = px(1000.);
        let id = system.resolve_font(&gpui::font(shown.clone()));
        let share = |v: gpui::Pixels| f32::from(v).abs() / 1000.;
        let digit = ('0'..='9')
            .filter_map(|c| system.advance(id, em, c).ok())
            .map(|advance| share(advance.width))
            .fold(0., f32::max);
        let digit = if digit > 0. {
            digit
        } else {
            FontMetrics::CALIBRI.digit
        };
        // The font's own tables, where its file is found: what GDI and
        // so Excel size a line by. Tests measure with their own fonts.
        let tables = if cfg!(test) {
            None
        } else {
            zcel_io::FontBook::system().line_tables(shown)
        };
        match tables {
            Some(t) => FontMetrics::from_tables(
                t.units_per_em,
                (t.win_ascent, t.win_descent),
                (t.ascender, t.descender, t.line_gap),
                // Kept for as long as the app runs: once per family.
                Vec::leak(t.device),
                digit,
            ),
            None => FontMetrics {
                ascent: share(system.ascent(id, em)),
                descent: share(system.descent(id, em)),
                leading: 0.,
                digit,
                device: &[],
            },
        }
    }
}

thread_local! {
    /// The zoom the cells are drawn at this frame; see [`set_frame`].
    static ZOOM: std::cell::Cell<f32> = const { std::cell::Cell::new(1.) };
    /// One device pixel in logical pixels this frame.
    static HAIRLINE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.) };
    /// The family and size text without its own is drawn in this frame.
    static BOOK_FONT: std::cell::Cell<Option<(FontFamily, f32)>> =
        const { std::cell::Cell::new(None) };
    static FONTS: std::cell::RefCell<Fonts> = std::cell::RefCell::default();
}

/// Tells the cells' drawing what the frame being drawn is drawn with: the
/// zoom, the window's scale, the book's default font and the system's
/// fonts.
pub(super) fn set_frame(zoom: f32, font: DefaultFont, window: &Window, cx: &gpui::App) {
    set_zoom(zoom);
    HAIRLINE.with(|h| h.set(f32::from(tokens::stroke_hairline(window))));
    set_book_font(font);
    FONTS.with_borrow_mut(|fonts| {
        if fonts.system.is_none() {
            let system = cx.text_system().clone();
            fonts.installed = system
                .all_font_names()
                .into_iter()
                .map(|name| name.to_lowercase())
                .collect();
            fonts.system = Some(system);
            fonts.listed = true;
            fonts.known.clear();
        }
    });
}

/// Makes `zoom` the factor cell fonts draw at, for the frame being drawn.
pub(super) fn set_zoom(zoom: f32) {
    ZOOM.with(|z| z.set(zoom));
}

pub(super) fn zoom() -> f32 {
    ZOOM.with(std::cell::Cell::get)
}

/// One device pixel, in logical pixels: the thickness of gridlines and
/// of the lines of the headers, which Excel does not scale.
pub(super) fn hairline() -> f32 {
    HAIRLINE.with(std::cell::Cell::get)
}

/// `value` logical pixels moved to the nearest device pixel, so that a
/// hairline drawn there is sharp.
pub(super) fn snap(value: f32) -> f32 {
    let hairline = hairline();
    (value / hairline).round() * hairline
}

/// Makes the book's default font what cells without a family or size of
/// their own draw in, for the frame being drawn.
pub(super) fn set_book_font(font: DefaultFont) {
    BOOK_FONT.with(|f| f.set(Some((font.family, font.size.points()))));
}

fn book_font() -> (FontFamily, f32) {
    BOOK_FONT
        .with(std::cell::Cell::get)
        .unwrap_or_else(|| (DefaultFont::calibri().family, DEFAULT_FONT_POINTS))
}

/// [`book_font`], for what is kept by it.
pub(super) fn book_font_key() -> (FontFamily, u32) {
    let (family, points) = book_font();
    (family, points.to_bits())
}

/// The size in points of text whose style has none.
pub(super) fn default_points() -> f32 {
    book_font().1
}

/// The family a cell's style names, or the book's default.
pub(super) fn named_family(style: &CellStyle) -> FontFamily {
    style.font_family.unwrap_or_else(|| book_font().0)
}

/// The family a cell's text draws in: the one its style names, or the
/// book's default, or the first installed of [`FALLBACK_FAMILIES`] when
/// that one is not installed.
pub(super) fn shown_family(style: &CellStyle) -> SharedString {
    FONTS.with_borrow_mut(|fonts| fonts.shown(named_family(style)))
}

/// The family text in the font called `name` is drawn in: itself when it
/// is installed.
pub(super) fn shown_name(name: &str) -> SharedString {
    FONTS.with_borrow_mut(|fonts| fonts.shown(FontFamily::named(name)))
}

/// The metrics of the font the book's default font is drawn in, which
/// the grid's columns and rows are sized by.
pub(super) fn book_font_metrics() -> FontMetrics {
    FONTS.with_borrow_mut(|fonts| fonts.metrics(book_font().0))
}

/// The pixel of a cell's right edge that its gridline takes, which text
/// keeps clear of besides the padding.
const GRIDLINE: f32 = 1.;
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
        AlignTop,
        AlignMiddle,
        AlignBottom,
        IncreaseIndent,
        DecreaseIndent,
        ToggleDoubleUnderline,
        ToggleLocked,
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
        BorderBottom,
        AllBorders,
        OutsideBorders,
        NoBorders,
        ClearFormatting,
        ToggleWrap,
        FontDefault,
        /// The theme's heading font and its body font, as the theme
        /// names them.
        FontThemeHeadings,
        FontThemeBody,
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
        AlignTop => |s| s.align_vertical(VAlign::Top),
        AlignMiddle => |s| s.align_vertical(VAlign::Center),
        AlignBottom => |s| s.align_vertical(VAlign::Bottom),
        IncreaseIndent => |s| s.change_indent(1),
        DecreaseIndent => |s| s.change_indent(-1),
        ToggleDoubleUnderline => |s| s.toggle_double_underline(),
        ToggleLocked => |s| s.toggle_locked(),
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
        BorderBottom => |s| s.set_bottom_border(Border::thin()),
        AllBorders => |s| s.set_all_borders(Some(Border::thin())),
        OutsideBorders => |s| s.set_outside_borders(Border::thin()),
        NoBorders => |s| s.set_all_borders(None),
        ClearFormatting => |s| s.clear_formatting(),
        ToggleWrap => |s| s.toggle_wrap(),
        FontDefault => |s| s.set_font_family(None),
        FontThemeHeadings => |s| s.set_theme_font(zcel_core::ThemeFont::Major),
        FontThemeBody => |s| s.set_theme_font(zcel_core::ThemeFont::Minor),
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

/// The styling part of the Format menu, which is also the cells' context
/// menu's Format submenu: it starts with an item, not a separator.
pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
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
                MenuItem::action("Bottom Border", BorderBottom),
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

/// The colour `action` gives the text or the fill, if it is one of the
/// colour commands that gives one (not Automatic, not No Fill): the
/// ribbon's colour buttons show the colour last chosen.
pub(super) fn applied_color(action: &dyn gpui::Action) -> Option<Color> {
    let named = |a: &dyn gpui::Action| action.name() == a.name();
    [
        (&FontColorRed as &dyn gpui::Action, RED),
        (&FontColorGreen, GREEN),
        (&FontColorBlue, BLUE),
        (&FontColorPurple, PURPLE),
        (&FillYellow, FILL_YELLOW),
        (&FillGreen, FILL_GREEN),
        (&FillBlue, FILL_BLUE),
        (&FillOrange, FILL_ORANGE),
        (&FillGray, FILL_GRAY),
    ]
    .into_iter()
    .find_map(|(a, colour)| named(a).then_some(colour))
}

pub(super) fn color(c: Color) -> Rgba {
    rgb(c.to_rgb())
}

/// The size a cell's text draws at, in pixels: its points at 96 to the
/// inch, as Excel converts them (11 points are 14.67 pixels), times the
/// zoom.
pub(super) fn font_px(style: &CellStyle) -> f32 {
    let points = style
        .font_size
        .map_or_else(default_points, FontSize::points);
    metrics::points_to_px(points) * zoom()
}

/// The height of a line of a cell's text, in pixels: the height Excel
/// gives a row of its font (see [`metrics::row_px`]), so that a line of
/// the default font fills a default row and wrapped text takes a row's
/// height for each line.
pub(super) fn line_px(style: &CellStyle) -> f32 {
    let points = style
        .font_size
        .map_or_else(default_points, FontSize::points);
    let font = FONTS.with_borrow_mut(|fonts| fonts.metrics(named_family(style)));
    metrics::row_px(font, points, metrics::PX_PER_POINT) * zoom()
}

pub(super) fn points(style: &CellStyle) -> f32 {
    style
        .font_size
        .map_or_else(default_points, FontSize::points)
}

/// The height of a line of a cell's text in the pixels of a screen of
/// `scale`, at 100 %: what Excel fits a row of turned text by.
pub(super) fn device_line(style: &CellStyle, scale: f32) -> f32 {
    let font = FONTS.with_borrow_mut(|fonts| fonts.metrics(named_family(style)));
    metrics::row_px(font, points(style), metrics::PX_PER_POINT * scale)
}

/// The width of the widest digit of a cell's font in the pixels of a
/// screen of `scale`, at 100 %.
pub(super) fn device_digit(style: &CellStyle, scale: f32) -> f32 {
    let font = FONTS.with_borrow_mut(|fonts| fonts.metrics(named_family(style)));
    metrics::digit_px(font, points(style), scale)
}

/// How much wider than its letters a cell's text is for being italic, on
/// each side, in the pixels of a screen of `scale`.
pub(super) fn device_overhang(style: &CellStyle, scale: f32) -> f32 {
    if !style.italic {
        return 0.;
    }
    let font = FONTS.with_borrow_mut(|fonts| fonts.metrics(named_family(style)));
    metrics::italic_overhang(font, points(style), metrics::PX_PER_POINT * scale)
}

/// Adds the letters of `text` and how far each advances in the pixels of
/// a screen of `scale`, at 100 %: whole pixels of the font at a whole
/// size, as GDI has them and Excel adds them up. A line break is as wide
/// as the box fonts have for letters they lack, about half an em: Excel
/// counts it so in text that does not wrap.
pub(super) fn device_advances(
    text: &str,
    style: &CellStyle,
    scale: f32,
    out: &mut Vec<(char, f32)>,
) {
    let em = metrics::round(metrics::points_to_px(points(style)) * scale).max(1.);
    let mut font = gpui::font(shown_family(style));
    if style.bold {
        font.weight = FontWeight::BOLD;
    }
    if style.italic {
        font.style = FontStyle::Italic;
    }
    FONTS.with_borrow(|fonts| {
        let system = fonts.system.as_ref();
        let system = system.map(|system| (system, system.resolve_font(&font)));
        out.extend(text.chars().map(|c| {
            let known = system
                .filter(|_| c != '\n')
                .and_then(|(system, id)| system.advance(id, px(em), c).ok());
            // A letter the font has not comes from another, most likely
            // one of an em's width.
            let wide = known.map_or(em, |a| f32::from(a.width));
            (c, metrics::round(if c == '\n' { em * 0.507 } else { wide }))
        }));
    });
}

/// `el` with its text drawn in a cell's font and colour.
pub(super) fn styled_text<E: Styled>(mut el: E, style: &CellStyle) -> E {
    el = el
        .font_family(shown_family(style))
        .text_size(px(font_px(style)))
        .line_height(px(line_px(style)));
    if style.bold {
        el = el.font_weight(FontWeight::BOLD);
    }
    if style.italic {
        el = el.italic();
    }
    match style.underline {
        Underline::None => {}
        // An accounting underline is drawn lower and across the cell only
        // for a cell the canvas paints (see `plain.rs`); here it is the
        // plain line.
        Underline::Single | Underline::SingleAccounting => el = el.underline(),
        // Drawn as one thick line, but where the canvas paints the cell:
        // the text system draws no double lines.
        Underline::Double | Underline::DoubleAccounting => {
            el.text_style().underline = Some(UnderlineStyle {
                thickness: px(2.),
                ..Default::default()
            });
        }
    }
    if style.strikethrough {
        el = el.line_through();
    }
    match (style.font_color, ground_color(style)) {
        (Some(c), _) => el = el.text_color(color(c)),
        (None, Some(fill)) => el = el.text_color(automatic_text(fill)),
        (None, None) => {}
    }
    el
}

/// The colour behind a cell's text, when the file gave it one: its fill,
/// or the middle of its gradient.
pub(super) fn ground_color(style: &CellStyle) -> Option<Color> {
    match style.gradient {
        Some(gradient) => Some(gradient.gradient().color_at(0.5)),
        None => style.shown_fill(),
    }
}

/// Automatic text on a `fill`: black on every one, as Excel's. In a
/// contrast theme, whose automatic text may be light, dark or light by
/// the fill's luminance.
pub(super) fn automatic_text(fill: Color) -> Rgba {
    if !super::theme::current().contrast {
        return colors::cell_text();
    }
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
    text_style.font_family = shown_family(style);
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
        // Painted by the canvas, under the text's own line.
        Underline::Double | Underline::SingleAccounting | Underline::DoubleAccounting => None,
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
    if rich::spreads(style) {
        let text = rich::plain_text(text);
        return rich::rich_height(&text, style, Some(width), &mut rich::WindowMeasure(window));
    }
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
        (HAlign::Left | HAlign::Justify | HAlign::Fill, _)
        | (HAlign::General, CellValue::Text(_) | CellValue::Picture(_)) => {
            el.pl(px(CELL_PAD + indent)).pr(px(CELL_PAD + GRIDLINE))
        }
        (HAlign::Center | HAlign::Distributed | HAlign::CenterAcross, _)
        | (HAlign::General, CellValue::Bool(_) | CellValue::Error(_)) => el
            .justify_center()
            .pl(px(CELL_PAD))
            .pr(px(CELL_PAD + GRIDLINE)),
        (HAlign::Right, _) | (HAlign::General, CellValue::Number(_)) => el
            .justify_end()
            .pl(px(CELL_PAD))
            .pr(px(CELL_PAD + GRIDLINE + indent)),
    };
    v_aligned(el, style)
}

/// A flex row's items placed from top to bottom as `style` says. A line
/// of text is as tall as Excel's row of its font, the pixel of the
/// gridline included, so text at the bottom sits on the cell's bottom
/// edge and a line of the default font fills a default row.
pub(super) fn v_aligned(el: Div, style: &CellStyle) -> Div {
    match style.v_align {
        VAlign::Top => el.items_start(),
        VAlign::Center => el.items_center(),
        VAlign::Bottom => el.items_end(),
    }
}

/// How far a cell's indent, and the room for a button before its text,
/// move the text, in pixels.
pub(super) fn indent_px(style: &CellStyle) -> f32 {
    f32::from(style.indent) * INDENT_W + f32::from(style.lead)
}

/// Where text `text_width` pixels wide starts in a cell `cell_width`
/// wide, from the cell's left edge, as the style's alignment says: text
/// that does not fit hangs out of the cell on the side away from its
/// alignment, and centred text out of both sides equally.
pub(super) fn text_x(style: &CellStyle, cell_width: f32, text_width: f32) -> f32 {
    match style.h_align {
        HAlign::General | HAlign::Left | HAlign::Justify | HAlign::Fill => {
            CELL_PAD + indent_px(style)
        }
        HAlign::Center | HAlign::Distributed | HAlign::CenterAcross => {
            (cell_width - GRIDLINE - text_width) / 2.
        }
        HAlign::Right => cell_width - GRIDLINE - CELL_PAD - indent_px(style) - text_width,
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
        (HAlign::Left | HAlign::Justify | HAlign::Fill, _)
        | (HAlign::General, CellValue::Text(_) | CellValue::Picture(_)) => block.text_left(),
        (HAlign::Center | HAlign::Distributed | HAlign::CenterAcross, _)
        | (HAlign::General, CellValue::Bool(_) | CellValue::Error(_)) => block.text_center(),
        (HAlign::Right, _) | (HAlign::General, CellValue::Number(_)) => block.text_right(),
    }
}

/// Whether long text in a cell styled `style` runs on into the empty
/// cells beside it. Wrapped text stays in its cell, shrunk text shrinks
/// to its cell instead, and text with the Fill alignment is cut at its
/// cell's edge, as in Excel. Turned text runs on by rules of its own
/// (`turned.rs`).
pub(super) fn spills(style: &CellStyle) -> bool {
    !style.wraps()
        && !style.shrink
        && style.h_align != HAlign::Fill
        && style.turn() == zcel_core::Rotation::None
}

/// How many times a cell `cell_width` pixels wide with the Fill
/// alignment shows its text: as many whole times as fit between its
/// paddings, and once when it does not fit at all (it is then cut at the
/// cell's edge). Excel shows `12` (14.9 pixels of Calibri 11) four times
/// in a column of 64 pixels and five times in one of 79.
pub(super) fn fill_repeats(text_width: f32, cell_width: f32) -> usize {
    if text_width <= 0. {
        return 1;
    }
    (((cell_width - 2. * CELL_PAD) / text_width).floor() as usize).max(1)
}

/// Where the lines of an accounting underline lie under text drawn in a
/// font `font_px` tall, as (top, thickness) pairs in pixels from the
/// text's baseline, at a window scale of `scale`. Excel draws them
/// lower than a plain underline: under Calibri 11 at 175% (a font of 26
/// pixels) a single line covers the 7th and 8th pixel below the
/// baseline, and a double one the 7th and the 9th.
pub(super) fn accounting_lines(double: bool, font_px: f32, scale: f32) -> Vec<(f32, f32)> {
    let device = |css: f32| (css * scale).round().max(1.) / scale;
    let top = device(font_px * 0.27);
    if double {
        let thin = device(font_px * 0.04);
        vec![(top, thin), (top + 2. * thin, thin)]
    } else {
        vec![(top, device(font_px * 0.07))]
    }
}

/// The two lines of a plain double underline, as [`accounting_lines`] has
/// its own: the first where a single underline is, the other a line's
/// thickness under it.
pub(super) fn double_lines(font_px: f32, scale: f32) -> Vec<(f32, f32)> {
    let device = |css: f32| (css * scale).round().max(1.) / scale;
    let (top, thin) = (device(font_px * 0.1), device(font_px * 0.04));
    vec![(top, thin), (top + 2. * thin, thin)]
}

/// Paints `gradient` over `bounds`.
pub(super) fn paint_gradient(
    gradient: &zcel_core::Gradient,
    bounds: Bounds<Pixels>,
    window: &mut Window,
) {
    // Bands are counted in device pixels, so a slanted gradient's rows
    // are one pixel of the screen high.
    let scale = window.scale_factor();
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    for band in gradient.bands(width * scale, height * scale) {
        let at = point(
            bounds.origin.x + px(band.x / scale),
            bounds.origin.y + px(band.y / scale),
        );
        // A hair over, so that no line of the ground shows between two
        // bands that do not end on a device pixel.
        let end = point(
            (at.x + px((band.width + 0.5) / scale)).min(bounds.origin.x + bounds.size.width),
            (at.y + px((band.height + 0.5) / scale)).min(bounds.origin.y + bounds.size.height),
        );
        let (from, to) = (color(band.from), color(band.to));
        let background = if band.from == band.to {
            gpui::Background::from(from)
        } else {
            // 180 degrees runs from the top down, 90 from the left across.
            gpui::linear_gradient(
                if band.down { 180. } else { 90. },
                gpui::linear_color_stop(from, 0.),
                gpui::linear_color_stop(to, 1.),
            )
        };
        window.paint_quad(gpui::fill(Bounds::from_corners(at, end), background));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_alignment_repeats_text_as_many_whole_times_as_fit() {
        // Excel, `12` in Calibri 11: four times in a default column, five
        // in one ten characters wide.
        assert_eq!(fill_repeats(14.87, 64.), 4);
        assert_eq!(fill_repeats(14.87, 79.43), 5);
        assert_eq!(fill_repeats(30., 64.), 2);
        // Text that does not fit once is still shown once, and not run
        // over the next cell.
        assert_eq!(fill_repeats(200., 64.), 1);
        assert_eq!(fill_repeats(0., 64.), 1);
        let fill = CellStyle {
            h_align: HAlign::Fill,
            ..CellStyle::default()
        };
        assert!(!spills(&fill) && spills(&CellStyle::default()));
    }

    #[test]
    fn accounting_underlines_lie_lower_than_plain_ones() {
        // Excel's picture of Calibri 11 at 175%: a font of 25.67 device
        // pixels, the single line on the 7th and 8th pixel below the
        // baseline, the double one on the 7th and the 9th.
        let device = |lines: Vec<(f32, f32)>| -> Vec<(f32, f32)> {
            lines
                .into_iter()
                .map(|(top, thick)| ((top * 1.75).round(), (thick * 1.75).round()))
                .collect()
        };
        let font = 14.67;
        assert_eq!(device(accounting_lines(false, font, 1.75)), [(7., 2.)]);
        assert_eq!(
            device(accounting_lines(true, font, 1.75)),
            [(7., 1.), (9., 1.)]
        );
        // At 100% each line is a pixel, the double one a pixel apart.
        assert_eq!(accounting_lines(false, font, 1.), [(4., 1.)]);
        assert_eq!(accounting_lines(true, font, 1.), [(4., 1.), (6., 1.)]);
        // A plain double one lies higher, its lines apart too.
        assert_eq!(double_lines(font, 1.), [(1., 1.), (3., 1.)]);
    }

    #[test]
    fn automatic_text_is_read_against_a_gradient_as_against_a_fill() {
        let gradient = zcel_core::Gradient {
            kind: zcel_core::GradientKind::Linear { degree: 0. },
            stops: vec![(0., Color::rgb(0x000000)), (1., Color::rgb(0x202020))],
        };
        let style = CellStyle {
            gradient: Some(zcel_core::GradientFill::of(&gradient)),
            ..CellStyle::default()
        };
        assert_eq!(ground_color(&style), Some(Color::rgb(0x101010)));
        assert_eq!(ground_color(&CellStyle::default()), None);
    }

    #[test]
    fn the_format_submenu_starts_and_ends_with_an_item() {
        let items = menu_items();
        assert!(matches!(items.first(), Some(MenuItem::Action { name, .. }) if name == "Bold"));
        assert!(!matches!(items.last(), Some(MenuItem::Separator)));
    }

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
        assert_eq!(shown_family(&plain), "Calibri");
        // 11 points are 14.67 pixels at 96 to the inch, and a line of
        // them is Excel's 20-pixel row.
        assert_eq!(font_px(&plain), metrics::points_to_px(11.));
        assert!((font_px(&plain) - 14.667).abs() < 1e-3);
        assert_eq!(line_px(&plain), 20.);
        set_book_font(DefaultFont {
            family: FontFamily::named("Arial"),
            size: FontSize::from_points(10.),
            row_points: 12.75,
        });
        assert_eq!(shown_family(&plain), "Arial");
        assert_eq!(font_px(&plain), metrics::points_to_px(10.));
        assert_eq!(shown_family(&own), "Courier New", "a cell's own wins");
        assert_eq!(font_px(&own), metrics::points_to_px(22.));
        set_zoom(2.);
        assert_eq!(font_px(&own), 2. * metrics::points_to_px(22.));
        set_zoom(1.);
        set_book_font(DefaultFont::calibri());
    }

    /// The columns and rows of the corpus that have a size of their own
    /// in their file, as Excel showed them on a screen at 175 %, in that
    /// screen's pixels: file, sheet, column or row from 1, pixels. Read
    /// from Excel through `Range.Width` and `Range.Height`. The pivot
    /// table's sheet is left out: Excel fits its columns anew on opening.
    const CORPUS_COLUMNS: [(&str, &str, u32, f32); 22] = [
        ("corpus/conditional.xlsx", "CF", 4, 165.),
        ("corpus/dates-1904.xlsx", "Dates1904", 1, 217.),
        ("corpus/dates-1904.xlsx", "Dates1904", 2, 269.),
        ("corpus/formulas.xlsx", "Calc", 1, 243.),
        ("corpus/formulas.xlsx", "Calc", 2, 295.),
        ("corpus/functions1.xlsx", "Fn", 4, 529.),
        ("corpus/functions2.xlsx", "Shape", 6, 529.),
        ("corpus/functions3.xlsx", "Agg", 7, 581.),
        ("corpus/functions4.xlsx", "Db", 11, 789.),
        ("corpus/functions5.xlsx", "Dist", 4, 789.),
        ("corpus/functions6.xlsx", "Info", 3, 269.),
        ("corpus/functions6.xlsx", "Info", 5, 919.),
        ("corpus/references.xlsx", "Refs", 4, 399.),
        ("corpus/semantics.xlsx", "Semantics", 4, 477.),
        ("corpus/styles.xlsx", "Styles", 1, 269.),
        ("corpus/styles.xlsx", "Styles", 2, 399.),
        ("corpus/styles.xlsx", "Styles", 4, 61.),
        ("corpus/validation.xlsx", "Validation", 1, 295.),
        ("corpus/values.xlsx", "Values", 1, 243.),
        ("corpus/values.xlsx", "Values", 2, 295.),
        ("excel-made.xlsx", "Budget", 1, 362.),
        ("excel-validation.xlsx", "Budget", 1, 362.),
    ];
    const CORPUS_ROWS: [(&str, &str, u32, f32); 2] = [
        ("corpus/styles.xlsx", "Styles", 18, 92.),
        ("corpus/styles.xlsx", "Styles", 32, 70.),
    ];

    /// The corpus keeps the widths and heights its files give: each
    /// becomes the pixels Excel showed for it, by the rules of
    /// `state/metrics.rs` on the screen Excel was measured on, where the
    /// digit of Calibri 11 is 13 pixels and that of Aptos Narrow 12 is 14.
    #[test]
    fn the_corpus_keeps_the_widths_and_heights_of_its_files() {
        let fixtures =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../zcel_io/tests/fixtures");
        let open = |file: &str, sheet: &str| {
            let book = zcel_io::load(&fixtures.join(file)).unwrap().book;
            let sheet = book.sheet_by_name(sheet).unwrap();
            (book, sheet)
        };
        for (file, sheet, col, px) in CORPUS_COLUMNS {
            let (book, sheet) = open(file, sheet);
            let font = book.default_font();
            let digit = (FontMetrics::CALIBRI.digit * font.size.points() * 168. / 72.).round();
            let stored = book
                .col_width(sheet, col - 1)
                .unwrap_or_else(|| panic!("{file}: column {col} has a width"));
            assert_eq!(
                metrics::stored_to_px(stored, digit),
                px,
                "{file}: column {col}, {stored} characters"
            );
        }
        for (file, sheet, row, px) in CORPUS_ROWS {
            let (book, sheet) = open(file, sheet);
            let points = book.row_height(sheet, row - 1).unwrap().points;
            assert_eq!(
                metrics::cut(points * 168. / 72.),
                px,
                "{file}: row {row}, {points} points"
            );
        }
    }

    #[test]
    fn a_family_that_is_not_installed_draws_in_the_first_fallback_that_is() {
        // Before a window has listed the fonts, a family draws as named.
        let mut fonts = Fonts::default();
        assert_eq!(
            fonts.shown(FontFamily::named("Aptos Narrow")),
            "Aptos Narrow"
        );
        let pick = |names: &[&str], family: &str| {
            let mut fonts = Fonts {
                installed: names.iter().map(|n| n.to_lowercase()).collect(),
                listed: true,
                ..Fonts::default()
            };
            fonts.shown(FontFamily::named(family)).to_string()
        };
        assert_eq!(pick(&["Calibri", "Arial"], "Aptos Narrow"), "Calibri");
        assert_eq!(
            pick(&["Aptos Narrow", "Calibri"], "Aptos Narrow"),
            "Aptos Narrow"
        );
        assert_eq!(pick(&["Carlito", "Liberation Sans"], "Calibri"), "Carlito");
        assert_eq!(pick(&["Arial"], "Aptos Narrow"), "Arial");
        assert_eq!(pick(&["Arial", "Georgia"], "Georgia"), "Georgia");
        assert_eq!(pick(&[], "Aptos Narrow"), "Aptos Narrow");
    }
}
