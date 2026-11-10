//! Colours of the window's own parts (not of cells, which keep the
//! colours their file gives them), in a light and a dark set, chosen by
//! the window's appearance (or `ZCEL_APPEARANCE=light|dark` in the
//! environment). `colors::*` read the set in force for the frame being
//! drawn, so every view draws from one source.

use std::cell::Cell;

use gpui::WindowAppearance;

/// One set of colours, as `0xRRGGBBAA`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    /// The window's background, and that of fields, dialogs and popups.
    pub surface: u32,
    /// Cells with no fill of their own.
    pub cell_bg: u32,
    pub grid_line: u32,
    pub thumb: u32,
    pub thumb_hover: u32,
    pub header_bg: u32,
    pub header_active_bg: u32,
    pub header_border: u32,
    pub hidden_mark: u32,
    pub accent: u32,
    /// Text drawn on the accent colour.
    pub on_accent: u32,
    pub selection_bg: u32,
    pub text: u32,
    pub muted: u32,
    pub point: u32,
    pub spill: u32,
    pub point_bg: u32,
    pub error: u32,
    pub warning: u32,
    pub text_selection: u32,
    /// A note's popup, and the mark of a threaded comment.
    pub note_bg: u32,
    pub thread_mark: u32,
    /// An input message under a cell.
    pub tooltip_bg: u32,
    /// The line between frozen and scrolling cells.
    pub split_line: u32,
    /// A cell border with no colour of its own ("automatic").
    pub auto_border: u32,
    /// A page in the print preview, which shows what prints.
    pub paper: u32,
}

impl Theme {
    pub const LIGHT: Self = Self {
        surface: 0xffffffff,
        cell_bg: 0xffffffff,
        grid_line: 0xe2e2e2ff,
        thumb: 0x00000050,
        thumb_hover: 0x00000090,
        header_bg: 0xf3f3f3ff,
        header_active_bg: 0xdde6f5ff,
        header_border: 0xd0d0d0ff,
        hidden_mark: 0x8c8c8cff,
        accent: 0x2f6fdeff,
        on_accent: 0xffffffff,
        selection_bg: 0xe9f0fcff,
        text: 0x1f1f1fff,
        muted: 0x5f5f5fff,
        point: 0x1e8e3eff,
        spill: 0x7da7eaff,
        point_bg: 0xeaf6ecff,
        error: 0xc62828ff,
        warning: 0x9a6700ff,
        text_selection: 0xb4d5feff,
        note_bg: 0xffffe1ff,
        thread_mark: 0x7b3fd4ff,
        tooltip_bg: 0xfffbe6ff,
        split_line: 0xa8a8a8ff,
        auto_border: 0x000000ff,
        paper: 0xffffffff,
    };

    pub const DARK: Self = Self {
        surface: 0x1e1f22ff,
        cell_bg: 0x1e1f22ff,
        grid_line: 0x34363bff,
        thumb: 0xffffff40,
        thumb_hover: 0xffffff70,
        header_bg: 0x2a2c31ff,
        header_active_bg: 0x33415cff,
        header_border: 0x3f4249ff,
        hidden_mark: 0x8a8d94ff,
        accent: 0x5b96f5ff,
        on_accent: 0xffffffff,
        selection_bg: 0x2b3a55ff,
        text: 0xe6e6e6ff,
        muted: 0xa0a4abff,
        point: 0x4cc26eff,
        spill: 0x5f87c9ff,
        point_bg: 0x243b2cff,
        error: 0xf07070ff,
        warning: 0xe0b443ff,
        text_selection: 0x3b5f99ff,
        note_bg: 0x4a4830ff,
        thread_mark: 0xa07cf0ff,
        tooltip_bg: 0x3d3a2aff,
        split_line: 0x6a6d74ff,
        auto_border: 0xe6e6e6ff,
        paper: 0xffffffff,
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
            $(pub fn $name() -> Rgba { gpui::rgba(super::current().$name) })*
        };
    }

    tokens!(
        surface,
        cell_bg,
        grid_line,
        thumb,
        thumb_hover,
        header_bg,
        header_active_bg,
        header_border,
        hidden_mark,
        accent,
        on_accent,
        selection_bg,
        text,
        muted,
        point,
        spill,
        point_bg,
        error,
        warning,
        text_selection,
        note_bg,
        thread_mark,
        tooltip_bg,
        split_line,
        auto_border,
        paper,
    );
}
