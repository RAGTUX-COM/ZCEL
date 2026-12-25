//! Colours of the window's own parts (not of cells, which keep the
//! colours their file gives them), in a light and a dark set and a set
//! built from the system's colours when Windows has a contrast theme on
//! (`docs/design.md` section 7). Which one is drawn is [`Choice`]: the
//! Office Theme setting (File > Office Theme) or `ZCEL_APPEARANCE`, and
//! under "Use system setting" the window's appearance; a contrast theme
//! of the system beats all of them, as in Excel. The fields are the
//! colour tokens of `docs/design.md` section 2.3, built from the ramps of
//! [`super::tokens`]. `colors::*` read the set in force for the frame
//! being drawn, so every view draws from one source.

use std::cell::Cell;

use gpui::WindowAppearance;

use super::tokens::*;

/// The colours of a Windows contrast theme, as `0xRRGGBBAA`: the system
/// colours of `docs/design.md` section 7.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemColors {
    /// `COLOR_WINDOW`, registry value `Window`.
    pub window: u32,
    /// `COLOR_WINDOWTEXT`, `WindowText`.
    pub window_text: u32,
    /// `COLOR_HIGHLIGHT`, `Hilight`.
    pub highlight: u32,
    /// `COLOR_HIGHLIGHTTEXT`, `HilightText`.
    pub highlight_text: u32,
    /// `COLOR_BTNFACE`, `ButtonFace`.
    pub button_face: u32,
    /// `COLOR_BTNTEXT`, `ButtonText`.
    pub button_text: u32,
    /// `COLOR_GRAYTEXT`, `GrayText`.
    pub gray_text: u32,
    /// `COLOR_HOTLIGHT`, `HotTrackingColor`.
    pub hotlight: u32,
}

impl SystemColors {
    /// Windows 11's "Night sky" contrast theme, as its theme file
    /// (`C:\Windows\Resources\Ease of Access Themes\hc2.theme`) gives it.
    /// `ZCEL_APPEARANCE=contrast` draws in it.
    pub const NIGHT_SKY: Self = Self {
        window: opaque(0x000000),
        window_text: opaque(0xFFFFFF),
        highlight: opaque(0xD6B4FD),
        highlight_text: opaque(0x2B2B2B),
        button_face: opaque(0x000000),
        button_text: opaque(0xFFEE32),
        gray_text: opaque(0xA6A6A6),
        hotlight: opaque(0x8080FF),
    };
    /// "Aquatic", `hcblack.theme`; the other three are for the tests.
    #[cfg(test)]
    pub const AQUATIC: Self = Self {
        window: opaque(0x202020),
        window_text: opaque(0xFFFFFF),
        highlight: opaque(0x8EE3F0),
        highlight_text: opaque(0x263B50),
        button_face: opaque(0x202020),
        button_text: opaque(0xFFFFFF),
        gray_text: opaque(0xA6A6A6),
        hotlight: opaque(0x75E9FC),
    };
    /// "Desert", `hcwhite.theme`, the light one.
    #[cfg(test)]
    pub const DESERT: Self = Self {
        window: opaque(0xFFFAEF),
        window_text: opaque(0x3D3D3D),
        highlight: opaque(0x903909),
        highlight_text: opaque(0xFFF5E3),
        button_face: opaque(0xFFFAEF),
        button_text: opaque(0x202020),
        gray_text: opaque(0x676767),
        hotlight: opaque(0x1C5E75),
    };
    /// "Dusk", `hc1.theme`.
    #[cfg(test)]
    pub const DUSK: Self = Self {
        window: opaque(0x2D3236),
        window_text: opaque(0xFFFFFF),
        highlight: opaque(0xA1BFDE),
        highlight_text: opaque(0x212D3B),
        button_face: opaque(0x2D3236),
        button_text: opaque(0xB6F6F0),
        gray_text: opaque(0xA6A6A6),
        hotlight: opaque(0x70EBDE),
    };
}

/// Which set the window draws in, as the Office Theme setting or
/// `ZCEL_APPEARANCE` asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Choice {
    /// "Use system setting": light or dark as the window's appearance.
    #[default]
    System,
    /// Excel's White.
    Light,
    /// Excel's Black.
    Dark,
    /// The built-in contrast set, Night sky, as if Windows had it on
    /// (`ZCEL_APPEARANCE=contrast`), to see it without touching the
    /// system's settings.
    Contrast,
}

impl Choice {
    /// The word for it in `settings.txt` and `ZCEL_APPEARANCE`.
    pub fn word(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Contrast => "contrast",
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        [Self::System, Self::Light, Self::Dark, Self::Contrast]
            .into_iter()
            .find(|c| c.word().eq_ignore_ascii_case(word.trim()))
    }
}

/// One set of colour tokens, as `0xRRGGBBAA`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    /// Whether this is the dark set, in which shadows are twice as
    /// strong.
    pub dark: bool,
    /// Whether this set is built from a contrast theme's colours, in
    /// which there are no shadows.
    pub contrast: bool,
    /// Ribbon body, menus, combo boxes, dialogs.
    pub bg1: u32,
    /// A control or item under the pointer.
    pub bg1_hover: u32,
    /// A control held down.
    pub bg1_pressed: u32,
    /// A toggled control, a selected item.
    pub bg1_selected: u32,
    /// The search box; a dialog's tab page.
    pub bg2: u32,
    /// The status bar.
    pub bg3: u32,
    /// The window's chrome: bars, headers, the sheet-tab bar.
    pub bg4: u32,
    /// A task pane.
    pub bg_pane: u32,
    pub bg_disabled: u32,
    /// All chrome text.
    pub fg1: u32,
    /// Icons and glyphs.
    pub fg2: u32,
    /// Secondary text.
    pub fg3: u32,
    /// Placeholders, marks.
    pub fg4: u32,
    pub fg_disabled: u32,
    /// Text on `brand_bg`.
    pub fg_on_brand: u32,
    /// Separators, the borders of surfaces.
    pub stroke1: u32,
    /// The quieter lines of the sheet-tab bar.
    pub stroke2: u32,
    /// The border of a field, a combo box, an outline button.
    pub stroke_control: u32,
    pub stroke_control_hover: u32,
    pub stroke_search: u32,
    /// The border of a toggled button, of menus and flyouts.
    pub stroke_accessible: u32,
    /// The keyboard focus ring.
    pub stroke_focus: u32,
    /// A filled (default) button.
    pub brand_bg: u32,
    pub brand_bg_hover: u32,
    pub brand_bg_pressed: u32,
    /// The underline of a selected tab.
    pub brand_stroke: u32,
    /// Links and brand-coloured text.
    pub brand_fg: u32,
    /// A KeyTip's badge, as Excel draws it: its box, its keys, and the
    /// keys of a command that cannot be chosen.
    pub key_tip_bg: u32,
    pub key_tip_fg: u32,
    pub key_tip_fg_disabled: u32,
    pub caption_close_hover: u32,
    pub caption_hover: u32,
    /// The selection's border and the fill handle.
    pub grid_selection: u32,
    /// Black at 22%, drawn over the selected cells.
    pub grid_selection_fill: u32,
    /// The handles that change a shape's form.
    pub shape_grip: u32,
    /// What lies over the part of a picture that is cropped off, and the
    /// marks that crop it.
    pub crop_shade: u32,
    pub crop_mark: u32,
    pub grid_line: u32,
    /// The line between headers and cells.
    pub grid_header_line: u32,
    pub grid_header_text: u32,
    pub grid_header_selected_bg: u32,
    pub grid_header_selected_text: u32,
    /// The lines between headers.
    pub grid_header_sep: u32,
    pub grid_header_sep_selected: u32,
    pub grid_corner: u32,
    /// The edge of frozen panes; the dark value is not measured.
    pub grid_freeze_line: u32,
    pub scroll_track: u32,
    pub scroll_thumb: u32,
    pub status_top: u32,
    pub status_selected: u32,
    pub status_hover: u32,
    pub slider: u32,
    pub window_edge: u32,
    /// Status colours, Fluent's.
    pub danger_fg: u32,
    pub warning_fg: u32,
    pub success_fg: u32,
    /// Cells with no fill of their own: the sheet stays white in dark.
    pub cell_bg: u32,
    /// Cell text with no colour of its own, on no fill.
    pub cell_text: u32,
    /// Selected text in an entry typed in a cell, which is on the
    /// white sheet in both themes.
    pub cell_text_selection: u32,
    /// The text of the active sheet tab, which is `cell_bg` in both
    /// themes (section 3.8).
    pub sheet_tab_active_text: u32,
    /// A cell border with no colour of its own ("automatic").
    pub auto_border: u32,
    /// A page in the print preview, which shows what prints.
    pub paper: u32,
    /// Formula point mode; not measured.
    pub point: u32,
    pub spill: u32,
    pub point_bg: u32,
    /// Selected text in a field.
    pub text_selection: u32,
    /// A note's popup.
    pub note_bg: u32,
    /// The mark of a threaded comment.
    pub thread_mark: u32,
}

impl Theme {
    pub const LIGHT: Self = Self {
        dark: false,
        contrast: false,
        bg1: GREY_100,
        bg1_hover: GREY_96,
        bg1_pressed: GREY_88,
        bg1_selected: GREY_92,
        bg2: GREY_98,
        bg3: GREY_96,
        bg4: GREY_94,
        bg_pane: opaque(0xFCFCFC),
        bg_disabled: GREY_94,
        fg1: GREY_14,
        fg2: GREY_26,
        fg3: GREY_38,
        fg4: GREY_44,
        fg_disabled: GREY_60,
        fg_on_brand: GREY_100,
        stroke1: GREY_82,
        stroke2: GREY_88,
        stroke_control: GREY_54,
        stroke_control_hover: GREY_50,
        stroke_search: GREY_84,
        stroke_accessible: GREY_38,
        stroke_focus: GREY_0,
        brand_bg: BRAND_80,
        brand_bg_hover: BRAND_70,
        brand_bg_pressed: BRAND_40,
        brand_stroke: BRAND_70,
        brand_fg: BRAND_80,
        key_tip_bg: GREY_32,
        key_tip_fg: GREY_100,
        key_tip_fg_disabled: GREY_84,
        caption_close_hover: opaque(0xE81123),
        caption_hover: opaque(0xFEFEFE),
        grid_selection: GRID_SELECTION,
        grid_selection_fill: 0x00000038,
        shape_grip: opaque(0xFFC000),
        crop_shade: 0x606060A0,
        crop_mark: opaque(0x000000),
        grid_line: GREY_88,
        grid_header_line: opaque(0xABABAB),
        grid_header_text: opaque(0x444444),
        grid_header_selected_bg: opaque(0xE1E1E1),
        grid_header_selected_text: GRID_SELECTION,
        grid_header_sep: opaque(0xECECEC),
        grid_header_sep_selected: opaque(0xBFBFBF),
        grid_corner: opaque(0xDFDFDF),
        grid_freeze_line: opaque(0x9B9B9B),
        scroll_track: GREY_96,
        scroll_thumb: GREY_44,
        status_top: GREY_100,
        status_selected: GREY_88,
        status_hover: GREY_92,
        slider: GREY_38,
        window_edge: GREY_100,
        danger_fg: opaque(0xB10E1C),
        warning_fg: opaque(0xBC4B09),
        success_fg: opaque(0x0E700E),
        cell_bg: GREY_100,
        cell_text: GREY_0,
        cell_text_selection: BRAND_150,
        sheet_tab_active_text: GREY_14,
        auto_border: GREY_0,
        paper: GREY_100,
        point: opaque(0x1E8E3E),
        spill: opaque(0x7DA7EA),
        point_bg: opaque(0xEAF6EC),
        text_selection: BRAND_150,
        note_bg: opaque(0xFFFFE1),
        thread_mark: opaque(0x7B3FD4),
    };

    pub const DARK: Self = Self {
        dark: true,
        contrast: false,
        bg1: GREY_16,
        bg1_hover: GREY_24,
        bg1_pressed: GREY_12,
        bg1_selected: GREY_22,
        bg2: GREY_12,
        bg3: GREY_8,
        bg4: GREY_4,
        bg_pane: opaque(0x181818),
        bg_disabled: GREY_8,
        fg1: GREY_100,
        fg2: GREY_84,
        fg3: GREY_68,
        fg4: GREY_60,
        fg_disabled: GREY_36,
        fg_on_brand: GREY_0,
        stroke1: GREY_40,
        stroke2: GREY_26,
        stroke_control: GREY_46,
        stroke_control_hover: GREY_52,
        stroke_search: GREY_46,
        stroke_accessible: GREY_68,
        stroke_focus: GREY_100,
        brand_bg: BRAND_100,
        brand_bg_hover: BRAND_110,
        brand_bg_pressed: BRAND_90,
        brand_stroke: BRAND_110,
        brand_fg: BRAND_110,
        key_tip_bg: GREY_32,
        key_tip_fg: GREY_100,
        key_tip_fg_disabled: GREY_84,
        caption_close_hover: opaque(0xE81123),
        caption_hover: opaque(0x282828),
        grid_selection: GRID_SELECTION,
        grid_selection_fill: 0x00000038,
        shape_grip: opaque(0xFFC000),
        crop_shade: 0x606060A0,
        crop_mark: opaque(0x000000),
        grid_line: GREY_88,
        grid_header_line: GREY_60,
        grid_header_text: opaque(0xDADADA),
        grid_header_selected_bg: opaque(0x646464),
        grid_header_selected_text: GREY_100,
        grid_header_sep: opaque(0x3A3A3B),
        grid_header_sep_selected: opaque(0xB1B1B1),
        grid_corner: opaque(0x646464),
        grid_freeze_line: opaque(0x9B9B9B),
        scroll_track: GREY_8,
        scroll_thumb: GREY_60,
        status_top: opaque(0x3B3A39),
        status_selected: GREY_14,
        status_hover: GREY_16,
        slider: opaque(0xB2B2B2),
        window_edge: GREY_16,
        // Fluent's `#DC626D` lightened until it reads at 4.5 to 1 on
        // `bg1` (`docs/design.md` 2.3).
        danger_fg: opaque(0xDE6D77),
        warning_fg: opaque(0xFAA06B),
        success_fg: opaque(0x54B054),
        cell_bg: GREY_100,
        cell_text: GREY_0,
        cell_text_selection: BRAND_150,
        sheet_tab_active_text: GREY_14,
        auto_border: GREY_0,
        paper: GREY_100,
        point: opaque(0x4CC26E),
        spill: opaque(0x5F87C9),
        point_bg: opaque(0xEAF6EC),
        text_selection: BRAND_60,
        note_bg: opaque(0xFFFFE1),
        thread_mark: opaque(0xA07CF0),
    };

    /// The set built from a contrast theme's colours, as section 7 of
    /// `docs/design.md` maps them: every background is the window
    /// colour, every text and line the window text colour, what is
    /// selected or brand-coloured the highlight colour, links the
    /// hot-light colour, disabled text the grey-text colour. Cells with
    /// no fill and automatic text take the window's colours too; the
    /// page in the print preview stays white, as it prints.
    ///
    /// Excel draws a hovered or selected item in the highlight colour
    /// with the highlight text colour. zcel's views draw such an item's
    /// text in the colour it has at rest, so where the window text does
    /// not read on the highlight those backgrounds are the highlight
    /// mixed into the window colour as far as the window text still
    /// reads at 4.5 to 1 ([`readable_mix`]).
    pub fn contrast(c: SystemColors) -> Self {
        let (window, text) = (c.window, c.window_text);
        let lit = readable_mix(window, c.highlight, text);
        Self {
            dark: luminance(window) < luminance(text),
            contrast: true,
            bg1: window,
            bg1_hover: lit,
            bg1_pressed: lit,
            bg1_selected: lit,
            bg2: window,
            bg3: window,
            bg4: window,
            bg_pane: window,
            bg_disabled: window,
            fg1: text,
            fg2: text,
            fg3: text,
            fg4: text,
            fg_disabled: c.gray_text,
            fg_on_brand: c.highlight_text,
            stroke1: text,
            stroke2: text,
            stroke_control: c.button_text,
            stroke_control_hover: c.highlight,
            stroke_search: text,
            stroke_accessible: text,
            stroke_focus: text,
            brand_bg: c.highlight,
            brand_bg_hover: c.highlight,
            brand_bg_pressed: c.highlight,
            brand_stroke: c.highlight,
            brand_fg: c.hotlight,
            key_tip_bg: text,
            key_tip_fg: window,
            key_tip_fg_disabled: window,
            caption_close_hover: lit,
            caption_hover: lit,
            grid_selection: c.highlight,
            // The highlight at 30%.
            grid_selection_fill: (c.highlight & 0xffff_ff00) | 0x4d,
            shape_grip: c.highlight,
            crop_shade: (c.window & 0xffff_ff00) | 0xb0,
            crop_mark: c.window_text,
            grid_line: text,
            grid_header_line: text,
            grid_header_text: text,
            grid_header_selected_bg: c.highlight,
            grid_header_selected_text: c.highlight_text,
            grid_header_sep: text,
            grid_header_sep_selected: text,
            grid_corner: text,
            grid_freeze_line: text,
            scroll_track: window,
            scroll_thumb: c.highlight,
            status_top: text,
            status_selected: lit,
            status_hover: lit,
            slider: text,
            window_edge: text,
            danger_fg: text,
            warning_fg: text,
            success_fg: text,
            cell_bg: window,
            cell_text: text,
            cell_text_selection: lit,
            sheet_tab_active_text: text,
            auto_border: text,
            paper: GREY_100,
            point: c.highlight,
            spill: c.hotlight,
            point_bg: lit,
            text_selection: lit,
            note_bg: window,
            thread_mark: c.highlight,
        }
    }

    /// The set for `choice`, with the system's contrast colours when
    /// Windows has a contrast theme on, and the window's `appearance`
    /// for "Use system setting". A contrast theme of the system beats
    /// the Office Theme setting, as in Excel.
    pub fn resolve(
        choice: Choice,
        system_contrast: Option<SystemColors>,
        appearance: WindowAppearance,
    ) -> Self {
        match (choice, system_contrast) {
            (Choice::Contrast, _) => Self::contrast(SystemColors::NIGHT_SKY),
            (_, Some(colors)) => Self::contrast(colors),
            (Choice::Light, None) => Self::LIGHT,
            (Choice::Dark, None) => Self::DARK,
            (Choice::System, None) => match appearance {
                WindowAppearance::Light | WindowAppearance::VibrantLight => Self::LIGHT,
                WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::DARK,
            },
        }
    }

    /// The set in force for a window of `appearance`: the Office Theme
    /// setting or `ZCEL_APPEARANCE` (see `settings::office_theme`), and
    /// what the system says about contrast.
    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        Self::resolve(
            super::settings::office_theme(),
            super::system::look().contrast,
            appearance,
        )
    }
}

/// The relative luminance of an opaque colour (WCAG 2).
pub fn luminance(colour: u32) -> f64 {
    let [r, g, b, _] = colour.to_be_bytes();
    let linear = |c: u8| {
        let c = f64::from(c) / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// The contrast ratio of two opaque colours (WCAG 2).
pub fn contrast_ratio(a: u32, b: u32) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `over` mixed into `under` at `t` (0 is `under`), opaque.
fn mix(under: u32, over: u32, t: f64) -> u32 {
    let (u, o) = (under.to_be_bytes(), over.to_be_bytes());
    let channel = |i: usize| (f64::from(u[i]) * (1. - t) + f64::from(o[i]) * t).round() as u32;
    (channel(0) << 24) | (channel(1) << 16) | (channel(2) << 8) | 0xff
}

/// The most of `highlight` mixed into `window`, in steps of a tenth, on
/// which `text` still reads at 4.5 to 1: the highlight itself when the
/// text reads on it.
pub fn readable_mix(window: u32, highlight: u32, text: u32) -> u32 {
    (0..=10)
        .rev()
        .map(|tenths| mix(window, highlight, f64::from(tenths) / 10.))
        .find(|&c| contrast_ratio(text, c) >= 4.5)
        .unwrap_or(window)
}

thread_local! {
    static CURRENT: Cell<Theme> = const { Cell::new(Theme::LIGHT) };
}

/// Makes `theme` the one `colors::*` read, for the frame being drawn.
pub fn set_current(theme: Theme) {
    CURRENT.with(|c| c.set(theme));
}

/// The theme in force.
pub fn current() -> Theme {
    CURRENT.with(Cell::get)
}

/// The colours of the theme in force, one function each.
pub mod colors {
    use gpui::Rgba;

    macro_rules! tokens {
        ($($name:ident),* $(,)?) => {
            $(
                // Some tokens wait for the surface that uses them.
                #[allow(dead_code)]
                pub fn $name() -> Rgba { gpui::rgba(super::current().$name) }
            )*

            /// Every token of `theme` under its name.
            #[cfg(test)]
            pub fn all(theme: &super::Theme) -> Vec<(&'static str, u32)> {
                vec![$((stringify!($name), theme.$name)),*]
            }
        };
    }

    tokens!(
        bg1,
        bg1_hover,
        bg1_pressed,
        bg1_selected,
        bg2,
        bg3,
        bg4,
        bg_pane,
        bg_disabled,
        fg1,
        fg2,
        fg3,
        fg4,
        fg_disabled,
        fg_on_brand,
        stroke1,
        stroke2,
        stroke_control,
        stroke_control_hover,
        stroke_search,
        stroke_accessible,
        stroke_focus,
        brand_bg,
        brand_bg_hover,
        brand_bg_pressed,
        brand_stroke,
        brand_fg,
        key_tip_bg,
        key_tip_fg,
        key_tip_fg_disabled,
        caption_close_hover,
        caption_hover,
        grid_selection,
        grid_selection_fill,
        shape_grip,
        crop_shade,
        crop_mark,
        grid_line,
        grid_header_line,
        grid_header_text,
        grid_header_selected_bg,
        grid_header_selected_text,
        grid_header_sep,
        grid_header_sep_selected,
        grid_corner,
        grid_freeze_line,
        scroll_track,
        scroll_thumb,
        status_top,
        status_selected,
        status_hover,
        slider,
        window_edge,
        danger_fg,
        warning_fg,
        success_fg,
        cell_bg,
        cell_text,
        cell_text_selection,
        sheet_tab_active_text,
        auto_border,
        paper,
        point,
        spill,
        point_bg,
        text_selection,
        note_bg,
        thread_mark,
    );

    /// What the fill of a selected range shows as over cells of the
    /// colour `under`: over white it is `#C7C7C7`. The grid paints the
    /// fill itself, translucent, over each cell; this is the check of
    /// its colour against Excel's, and the colour of the line round each
    /// of several areas (a gridline under the fill).
    pub fn selected_over(under: Rgba) -> Rgba {
        let top = grid_selection_fill();
        let a = top.a;
        Rgba {
            r: top.r * a + under.r * (1. - a),
            g: top.g * a + under.g * (1. - a),
            b: top.b * a + under.b * (1. - a),
            a: under.a,
        }
    }

    /// A selected cell: the selection's fill over the cell's own fill,
    /// or over the sheet's colour when it has none.
    #[cfg(test)]
    pub fn selected(fill: Option<Rgba>) -> Rgba {
        selected_over(fill.unwrap_or_else(cell_bg))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESIGN: &str = include_str!("../../../../docs/design.md");

    /// `#RRGGBB` or `#RRGGBBAA` in backticks, as `0xRRGGBBAA`.
    fn hex(cell: &str) -> Option<u32> {
        let digits = cell.trim().strip_prefix("`#")?.strip_suffix('`')?;
        let value = u32::from_str_radix(digits, 16).ok()?;
        match digits.len() {
            6 => Some(opaque(value)),
            8 => Some(value),
            _ => None,
        }
    }

    fn token(theme: &Theme, name: &str) -> u32 {
        colors::all(theme)
            .into_iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("no token `{name}`"))
            .1
    }

    /// Every row of the table of section 2.3 is a token with the
    /// document's light and dark value.
    #[test]
    fn colour_tokens_are_the_documents() {
        let section = DESIGN
            .split("### 2.3 Colour tokens")
            .nth(1)
            .and_then(|rest| rest.split("### 2.4").next())
            .expect("section 2.3");
        let mut rows = 0;
        for line in section.lines().filter(|l| l.starts_with("| `")) {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            let name = cells[1].trim_matches('`');
            let light = hex(cells[3]).unwrap_or_else(|| panic!("{name}: light value"));
            assert_eq!(token(&Theme::LIGHT, name), light, "{name}, light");
            // The dark edge of frozen panes was not measured.
            if let Some(dark) = hex(cells[4]) {
                assert_eq!(token(&Theme::DARK, name), dark, "{name}, dark");
            } else {
                assert_eq!(name, "grid_freeze_line");
            }
            rows += 1;
        }
        assert_eq!(rows, 47, "the whole table was read");
    }

    /// The tokens the table of section 2.3 does not hold: the status
    /// colours under it, and what section 8 keeps or changes.
    #[test]
    fn status_and_kept_colours_are_the_documents() {
        let table = [
            ("danger_fg", 0xB10E1C, 0xDE6D77),
            ("warning_fg", 0xBC4B09, 0xFAA06B),
            ("success_fg", 0x0E700E, 0x54B054),
            ("cell_bg", 0xFFFFFF, 0xFFFFFF),
            ("cell_text", 0x000000, 0x000000),
            ("sheet_tab_active_text", 0x242424, 0x242424),
            ("cell_text_selection", 0xCDEAD7, 0xCDEAD7),
            ("auto_border", 0x000000, 0x000000),
            ("paper", 0xFFFFFF, 0xFFFFFF),
            ("point", 0x1E8E3E, 0x4CC26E),
            ("spill", 0x7DA7EA, 0x5F87C9),
            ("point_bg", 0xEAF6EC, 0xEAF6EC),
            ("text_selection", 0xCDEAD7, 0x0C5E31),
            ("note_bg", 0xFFFFE1, 0xFFFFE1),
            ("thread_mark", 0x7B3FD4, 0xA07CF0),
            ("grid_freeze_line", 0x9B9B9B, 0x9B9B9B),
        ];
        for (name, light, dark) in table {
            assert_eq!(token(&Theme::LIGHT, name), opaque(light), "{name}, light");
            assert_eq!(token(&Theme::DARK, name), opaque(dark), "{name}, dark");
            let cited = [light, dark].map(|c| format!("`#{c:06X}`"));
            assert!(
                cited.iter().all(|c| DESIGN.contains(c.as_str())),
                "{name}: the document gives {cited:?}"
            );
        }
        assert_eq!(Theme::LIGHT.text_selection, BRAND_150);
        assert_eq!(Theme::DARK.text_selection, BRAND_60);
        assert_eq!((Theme::LIGHT.dark, Theme::DARK.dark), (false, true));
    }

    /// The contrast ratio of two opaque colours (WCAG 2).
    fn contrast(a: u32, b: u32) -> f64 {
        for c in [a, b] {
            assert_eq!(c & 0xff, 0xff, "{c:#010x} is opaque");
        }
        contrast_ratio(a, b)
    }

    #[test]
    fn contrast_is_wcags() {
        assert!((contrast(GREY_0, GREY_100) - 21.).abs() < 1e-9);
        assert!((contrast(GREY_100, GREY_100) - 1.).abs() < 1e-9);
        // #767676 on white is the well-known 4.54.
        assert!((contrast(opaque(0x767676), GREY_100) - 4.54).abs() < 0.01);
    }

    /// The light and dark sets and the set of each of Windows' four
    /// contrast themes, by name.
    fn every_theme() -> Vec<(&'static str, Theme)> {
        vec![
            ("light", Theme::LIGHT),
            ("dark", Theme::DARK),
            ("Night sky", Theme::contrast(SystemColors::NIGHT_SKY)),
            ("Aquatic", Theme::contrast(SystemColors::AQUATIC)),
            ("Desert", Theme::contrast(SystemColors::DESERT)),
            ("Dusk", Theme::contrast(SystemColors::DUSK)),
        ]
    }

    /// Asserts every `text` token reads on every `on` token at `least`,
    /// in every theme.
    fn assert_contrast(text: &[&str], on: &[&str], least: f64) {
        for (set, theme) in every_theme() {
            for fg in text {
                for bg in on {
                    let ratio = contrast(token(&theme, fg), token(&theme, bg));
                    assert!(
                        ratio >= least,
                        "{fg} on {bg}, {set}: {ratio:.2} is under {least}"
                    );
                }
            }
        }
    }

    /// Body text reads at 4.5 to 1 or better on every background it is
    /// drawn on, at rest and in every state of a control.
    #[test]
    fn body_text_reads_on_its_backgrounds() {
        assert_contrast(
            &["fg1", "fg2", "fg3"],
            &[
                "bg1",
                "bg1_hover",
                "bg1_pressed",
                "bg1_selected",
                "bg2",
                "bg3",
                "bg4",
                "bg_pane",
                "status_selected",
                "status_hover",
            ],
            4.5,
        );
        assert_contrast(
            &["fg_on_brand"],
            &["brand_bg", "brand_bg_hover", "brand_bg_pressed"],
            4.5,
        );
        assert_contrast(&["brand_fg"], &["bg1", "bg2", "bg3", "bg4", "bg_pane"], 4.5);
        // A link under the pointer: in a contrast theme the hover is the
        // highlight, which the hot-light colour need not read on.
        for theme in [Theme::LIGHT, Theme::DARK] {
            assert!(contrast(theme.brand_fg, theme.bg1_hover) >= 4.5);
        }
        assert_contrast(
            &["danger_fg", "warning_fg", "success_fg"],
            &["bg1", "bg2", "bg_pane"],
            4.5,
        );
        assert_contrast(&["grid_header_text"], &["bg4"], 4.5);
        assert_contrast(&["fg1"], &["text_selection"], 4.5);
        assert_contrast(&["cell_text"], &["note_bg"], 4.5);
        assert_contrast(&["cell_text"], &["point_bg"], 4.5);
    }

    /// What is not body text is held to what it is. Placeholders (`fg4`)
    /// and the text of a selected header are Excel's own colours and
    /// fall just short of 4.5 on the chrome; the borders that mark a
    /// control or the focus are held to the 3 to 1 of a graphic.
    #[test]
    fn other_tokens_read_as_their_kind() {
        // Fluent's dark danger red was 4.16 to 1 on the dark `bg1`; the
        // one zcel draws is lightened just enough (section 2.3).
        assert!((4.1..4.2).contains(&contrast(opaque(0xDC626D), Theme::DARK.bg1)));
        assert!((4.5..4.6).contains(&contrast(Theme::DARK.danger_fg, Theme::DARK.bg1)));
        assert_contrast(&["fg4"], &["bg1"], 4.5);
        assert_contrast(&["fg4"], &["bg2", "bg3", "bg4", "bg_pane"], 4.);
        assert_contrast(
            &["grid_header_selected_text"],
            &["grid_header_selected_bg"],
            4.4,
        );
        assert_contrast(
            &["stroke_control", "stroke_accessible", "stroke_focus"],
            &["bg1", "bg2", "bg4"],
            3.,
        );
        assert_contrast(&["grid_selection"], &["cell_bg"], 3.);
        assert_contrast(
            &["brand_stroke", "scroll_thumb", "slider"],
            &["bg3", "bg4"],
            3.,
        );
        // A cell with no fill and automatic text is black on white in
        // both themes; in a contrast theme it is the window's text on
        // the window.
        for theme in [Theme::LIGHT, Theme::DARK] {
            for fg in [theme.auto_border, theme.cell_text] {
                for bg in [theme.cell_bg, theme.paper] {
                    assert!((contrast(fg, bg) - 21.).abs() < 1e-9);
                }
            }
        }
        assert_contrast(&["auto_border", "cell_text"], &["cell_bg"], 4.5);
        assert_contrast(&["sheet_tab_active_text"], &["cell_bg"], 4.5);
        assert_contrast(&["cell_text"], &["cell_text_selection"], 4.5);
    }

    /// The fill of a selected range is black at 22%, which Excel shows
    /// as `#C7C7C7` on a white cell.
    #[test]
    fn selected_cells_are_the_fill_over_their_own() {
        for theme in [Theme::LIGHT, Theme::DARK] {
            set_current(theme);
            let bytes = |c: gpui::Rgba| [c.r, c.g, c.b, c.a].map(|v| (v * 255.).round() as u8);
            assert_eq!(bytes(colors::selected(None)), [0xC7, 0xC7, 0xC7, 0xFF]);
            assert_eq!(
                bytes(colors::selected_over(gpui::rgb(0x000000))),
                [0, 0, 0, 0xFF]
            );
            assert_eq!(
                bytes(colors::selected_over(gpui::rgb(0xFFFF00))),
                [0xC7, 0xC7, 0, 0xFF]
            );
        }
    }

    /// Section 7's table: which system colour replaces which token.
    #[test]
    fn a_contrast_theme_draws_in_the_system_colours() {
        let c = SystemColors::DESERT;
        let theme = Theme::contrast(c);
        assert!(theme.contrast && !theme.dark);
        assert!(Theme::contrast(SystemColors::NIGHT_SKY).dark);
        let all = colors::all(&theme);
        let of = |names: &[&str]| -> Vec<u32> {
            names
                .iter()
                .map(|n| all.iter().find(|(k, _)| k == n).unwrap().1)
                .collect()
        };
        let backgrounds = ["bg1", "bg2", "bg3", "bg4", "bg_pane", "bg_disabled"];
        assert!(of(&backgrounds).iter().all(|&v| v == c.window));
        assert!(
            of(&["cell_bg", "note_bg", "scroll_track"])
                .iter()
                .all(|&v| v == c.window)
        );
        let text = [
            "fg1",
            "fg2",
            "fg3",
            "fg4",
            "stroke1",
            "stroke2",
            "stroke_accessible",
            "stroke_focus",
            "grid_line",
            "grid_header_line",
            "grid_header_text",
            "cell_text",
            "auto_border",
            "danger_fg",
        ];
        assert!(of(&text).iter().all(|&v| v == c.window_text));
        let highlight = [
            "brand_bg",
            "brand_stroke",
            "grid_selection",
            "grid_header_selected_bg",
            "scroll_thumb",
        ];
        assert!(of(&highlight).iter().all(|&v| v == c.highlight));
        assert_eq!(theme.fg_on_brand, c.highlight_text);
        assert_eq!(theme.grid_header_selected_text, c.highlight_text);
        assert_eq!(theme.fg_disabled, c.gray_text);
        assert_eq!(theme.brand_fg, c.hotlight);
        assert_eq!(theme.stroke_control, c.button_text);
        // The highlight at 30% over the cells.
        assert_eq!(theme.grid_selection_fill, 0x9039094d);
        // What prints stays white.
        assert_eq!(theme.paper, GREY_100);
        // Desert's text does not read on its highlight, so a hovered
        // item is the highlight mixed in as far as the text reads.
        assert!(contrast(c.window_text, c.highlight) < 4.5);
        assert_ne!(theme.bg1_hover, c.window);
        assert!(contrast(theme.fg1, theme.bg1_hover) >= 4.5);
    }

    #[test]
    fn the_mix_stops_where_the_text_would_stop_reading() {
        // White text on black: any highlight dark enough is used whole.
        let dark_blue = opaque(0x000080);
        assert_eq!(readable_mix(GREY_0, dark_blue, GREY_100), dark_blue);
        // White text on a white highlight: only as much as leaves the
        // text readable, a grey.
        let grey = readable_mix(GREY_0, GREY_100, GREY_100);
        assert_eq!(grey, opaque(0x666666));
        assert!(contrast(GREY_100, grey) >= 4.5);
        // Text that reads on nothing: the window as it is.
        assert_eq!(readable_mix(GREY_0, GREY_0, GREY_0), GREY_0);
        // Night sky's lilac: part of it, readable, and more than nothing.
        let c = SystemColors::NIGHT_SKY;
        let lit = readable_mix(c.window, c.highlight, c.window_text);
        assert!(contrast(c.window_text, lit) >= 4.5);
        assert!(lit != c.window && lit != c.highlight);
    }

    /// No shadow is drawn in a contrast theme.
    #[test]
    fn a_contrast_theme_has_no_shadows() {
        set_current(Theme::contrast(SystemColors::NIGHT_SKY));
        assert!(shadows(SHADOW16).is_empty());
        set_current(Theme::DARK);
        assert_eq!(shadows(SHADOW16).len(), 2);
        set_current(Theme::LIGHT);
    }

    #[test]
    fn the_choice_and_the_system_decide_the_set() {
        use WindowAppearance::{Dark, Light};
        let night = Some(SystemColors::NIGHT_SKY);
        assert_eq!(Theme::resolve(Choice::System, None, Light), Theme::LIGHT);
        assert_eq!(Theme::resolve(Choice::System, None, Dark), Theme::DARK);
        assert_eq!(Theme::resolve(Choice::Light, None, Dark), Theme::LIGHT);
        assert_eq!(Theme::resolve(Choice::Dark, None, Light), Theme::DARK);
        // The system's contrast theme beats the Office Theme setting.
        for choice in [Choice::System, Choice::Light, Choice::Dark] {
            let theme = Theme::resolve(choice, Some(SystemColors::DESERT), Dark);
            assert_eq!(theme, Theme::contrast(SystemColors::DESERT));
        }
        // `ZCEL_APPEARANCE=contrast` draws Night sky without the system.
        assert_eq!(
            Theme::resolve(Choice::Contrast, None, Light),
            Theme::contrast(SystemColors::NIGHT_SKY)
        );
        assert_eq!(
            Theme::resolve(Choice::Contrast, night, Light),
            Theme::contrast(SystemColors::NIGHT_SKY)
        );
        for choice in [
            Choice::System,
            Choice::Light,
            Choice::Dark,
            Choice::Contrast,
        ] {
            assert_eq!(Choice::from_word(choice.word()), Some(choice));
        }
        assert_eq!(Choice::from_word(" Dark "), Some(Choice::Dark));
        assert_eq!(Choice::from_word("blue"), None);
    }
}
