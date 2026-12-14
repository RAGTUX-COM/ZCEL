//! Colours of the window's own parts (not of cells, which keep the
//! colours their file gives them), in a light and a dark set, chosen by
//! the window's appearance (or `ZCEL_APPEARANCE=light|dark` in the
//! environment). The fields are the colour tokens of `docs/design.md`
//! section 2.3, built from the ramps of [`super::tokens`]. `colors::*`
//! read the set in force for the frame being drawn, so every view draws
//! from one source.

use std::cell::Cell;

use gpui::WindowAppearance;

use super::tokens::*;

/// One set of colour tokens, as `0xRRGGBBAA`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    /// Whether this is the dark set, in which shadows are twice as
    /// strong.
    pub dark: bool,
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
    pub caption_close_hover: u32,
    pub caption_hover: u32,
    /// The selection's border and the fill handle.
    pub grid_selection: u32,
    /// Black at 22%, drawn over the selected cells.
    pub grid_selection_fill: u32,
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
        caption_close_hover: opaque(0xE81123),
        caption_hover: opaque(0xFEFEFE),
        grid_selection: GRID_SELECTION,
        grid_selection_fill: 0x00000038,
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
        caption_close_hover: opaque(0xE81123),
        caption_hover: opaque(0x282828),
        grid_selection: GRID_SELECTION,
        grid_selection_fill: 0x00000038,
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
        danger_fg: opaque(0xDC626D),
        warning_fg: opaque(0xFAA06B),
        success_fg: opaque(0x54B054),
        cell_bg: GREY_100,
        cell_text: GREY_0,
        auto_border: GREY_0,
        paper: GREY_100,
        point: opaque(0x4CC26E),
        spill: opaque(0x5F87C9),
        point_bg: opaque(0x243B2C),
        text_selection: BRAND_60,
        note_bg: opaque(0x4A4830),
        thread_mark: opaque(0xA07CF0),
    };
    /// The set for a window appearance, unless `ZCEL_APPEARANCE` in the
    /// environment says `light` or `dark`.
    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        match std::env::var("ZCEL_APPEARANCE").as_deref() {
            Ok("dark") => return Self::DARK,
            Ok("light") => return Self::LIGHT,
            _ => {}
        }
        match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::LIGHT,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::DARK,
        }
    }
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
        caption_close_hover,
        caption_hover,
        grid_selection,
        grid_selection_fill,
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
        auto_border,
        paper,
        point,
        spill,
        point_bg,
        text_selection,
        note_bg,
        thread_mark,
    );

    /// The fill of a selected range drawn over cells of the colour
    /// `under`, as one opaque colour: over white it is `#C7C7C7`.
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

    /// A selected cell with no fill of its own.
    pub fn selection_bg() -> Rgba {
        selected_over(cell_bg())
    }

    /// The names the colours had before the tokens, each reading the
    /// token that took its place (`docs/design.md` section 8).
    macro_rules! renamed {
        ($($old:ident => $new:ident),* $(,)?) => {
            $(pub fn $old() -> Rgba { $new() })*
        };
    }

    renamed!(
        surface => bg1,
        thumb => scroll_thumb,
        thumb_hover => fg3,
        header_bg => bg4,
        header_active_bg => bg1_selected,
        header_border => stroke1,
        hidden_mark => fg4,
        accent => brand_bg,
        on_accent => fg_on_brand,
        text => fg1,
        muted => fg3,
        error => danger_fg,
        warning => warning_fg,
        tooltip_bg => bg1,
        split_line => grid_freeze_line,
    );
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
            ("danger_fg", 0xB10E1C, 0xDC626D),
            ("warning_fg", 0xBC4B09, 0xFAA06B),
            ("success_fg", 0x0E700E, 0x54B054),
            ("cell_bg", 0xFFFFFF, 0xFFFFFF),
            ("cell_text", 0x000000, 0x000000),
            ("auto_border", 0x000000, 0x000000),
            ("paper", 0xFFFFFF, 0xFFFFFF),
            ("point", 0x1E8E3E, 0x4CC26E),
            ("spill", 0x7DA7EA, 0x5F87C9),
            ("point_bg", 0xEAF6EC, 0x243B2C),
            ("text_selection", 0xCDEAD7, 0x0C5E31),
            ("note_bg", 0xFFFFE1, 0x4A4830),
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

    /// The relative luminance of an opaque colour (WCAG 2).
    fn luminance(colour: u32) -> f64 {
        let [r, g, b, a] = colour.to_be_bytes();
        assert_eq!(a, 0xff, "{colour:#010x} is opaque");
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
    fn contrast(a: u32, b: u32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn contrast_is_wcags() {
        assert!((contrast(GREY_0, GREY_100) - 21.).abs() < 1e-9);
        assert!((contrast(GREY_100, GREY_100) - 1.).abs() < 1e-9);
        // #767676 on white is the well-known 4.54.
        assert!((contrast(opaque(0x767676), GREY_100) - 4.54).abs() < 0.01);
    }

    /// Asserts every `text` token reads on every `on` token at `least`.
    fn assert_contrast(text: &[&str], on: &[&str], least: f64) {
        for theme in [Theme::LIGHT, Theme::DARK] {
            let set = if theme.dark { "dark" } else { "light" };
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
        assert_contrast(
            &["brand_fg"],
            &["bg1", "bg1_hover", "bg2", "bg3", "bg4", "bg_pane"],
            4.5,
        );
        assert_contrast(
            &["warning_fg", "success_fg"],
            &["bg1", "bg2", "bg_pane"],
            4.5,
        );
        assert_contrast(&["grid_header_text"], &["bg4"], 4.5);
        assert_contrast(&["fg1"], &["note_bg", "point_bg", "text_selection"], 4.5);
    }

    /// What is not body text is held to what it is. Placeholders (`fg4`)
    /// and the text of a selected header are Excel's own colours and
    /// fall just short of 4.5 on the chrome; the borders that mark a
    /// control or the focus are held to the 3 to 1 of a graphic.
    #[test]
    fn other_tokens_read_as_their_kind() {
        // Fluent's dark danger red is 4.16 to 1 on the dark `bg1`, the
        // one text colour of the document under 4.5 (its section 2.3
        // says so).
        let danger = |theme: &Theme| contrast(theme.danger_fg, theme.bg1);
        assert!(danger(&Theme::LIGHT) >= 4.5);
        assert!((4.1..4.5).contains(&danger(&Theme::DARK)));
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
        // both themes.
        assert_contrast(&["auto_border", "cell_text"], &["cell_bg", "paper"], 21.);
    }

    /// The fill of a selected range is black at 22%, which Excel shows
    /// as `#C7C7C7` on a white cell.
    #[test]
    fn selected_cells_are_the_fill_over_their_own() {
        for theme in [Theme::LIGHT, Theme::DARK] {
            set_current(theme);
            let bytes = |c: gpui::Rgba| [c.r, c.g, c.b, c.a].map(|v| (v * 255.).round() as u8);
            assert_eq!(bytes(colors::selection_bg()), [0xC7, 0xC7, 0xC7, 0xFF]);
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

    /// The names of before read the tokens section 8 gives them.
    #[test]
    fn old_names_read_their_tokens() {
        for theme in [Theme::LIGHT, Theme::DARK] {
            set_current(theme);
            assert_eq!(colors::surface(), colors::bg1());
            assert_eq!(colors::accent(), colors::brand_bg());
            assert_eq!(colors::text(), colors::fg1());
            assert_eq!(colors::error(), colors::danger_fg());
            assert_eq!(colors::thumb(), colors::scroll_thumb());
            assert_eq!(colors::split_line(), colors::grid_freeze_line());
        }
        set_current(Theme::LIGHT);
        assert_eq!(colors::accent(), gpui::rgb(0x107C41), "Excel's green");
    }
}
