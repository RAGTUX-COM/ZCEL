//! The workbook's theme: changing it, its colours or its fonts, each as
//! one undo step that restyles every sheet.

use zcel_core::theme::{COLOR_SETS, FONT_SETS, THEMES};
use zcel_core::{FontFamily, Theme, ThemeColors, ThemeFont, ThemeFonts, ThemeSnapshot};

use super::{Change, FormatStep, GridState};

/// What of the theme a command changes: the whole of it, its colours or
/// its fonts, to the built-in one at that place in its gallery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeChoice {
    Theme(usize),
    Colors(usize),
    Fonts(usize),
}

const THEME: &str = "The theme can't be changed on a protected sheet.";

impl GridState {
    /// Whether `choice` is what the workbook's theme is in.
    pub fn theme_is(&self, choice: ThemeChoice) -> bool {
        let theme = self.book.theme();
        let same = |a: &'static str, b: Option<&'static str>| b == Some(a);
        match choice {
            ThemeChoice::Theme(i) => THEMES
                .get(i)
                .is_some_and(|t| same(t.label, theme.preset().map(|p| p.label))),
            ThemeChoice::Colors(i) => COLOR_SETS
                .get(i)
                .is_some_and(|s| same(s.label, theme.colors.preset().map(|p| p.label))),
            ThemeChoice::Fonts(i) => FONT_SETS
                .get(i)
                .is_some_and(|s| same(s.label, theme.fonts.preset().map(|p| p.label))),
        }
    }

    /// Gives the workbook the theme, colours or fonts of `choice`: what
    /// names the theme's colours or is in its fonts follows, on every
    /// sheet.
    pub fn apply_theme_choice(&mut self, choice: ThemeChoice) {
        let theme = match choice {
            ThemeChoice::Theme(i) => THEMES.get(i).map(Theme::from),
            ThemeChoice::Colors(i) => COLOR_SETS.get(i).map(|set| Theme {
                colors: set.into(),
                ..self.book.theme().clone()
            }),
            ThemeChoice::Fonts(i) => FONT_SETS.get(i).map(|set| Theme {
                fonts: set.into(),
                ..self.book.theme().clone()
            }),
        };
        if let Some(theme) = theme {
            self.apply_theme(theme);
        }
    }

    /// Gives the workbook's theme colours of its own, called `name`: what
    /// Customize Colors saves. They are kept in the book's theme.
    pub fn apply_custom_colors(&mut self, name: &str, colors: [u32; 12]) {
        let colors = ThemeColors {
            name: name.to_owned(),
            colors,
        };
        self.apply_theme(Theme {
            colors,
            ..self.book.theme().clone()
        });
    }

    /// Gives the workbook's theme a heading and a body font of its own,
    /// called `name`: what Customize Fonts saves.
    pub fn apply_custom_fonts(&mut self, name: &str, major: &str, minor: &str) {
        let fonts = ThemeFonts {
            name: name.to_owned(),
            major: major.to_owned(),
            minor: minor.to_owned(),
        };
        self.apply_theme(Theme {
            fonts,
            ..self.book.theme().clone()
        });
    }

    /// The theme's heading or body font, as a cell names it: a cell in
    /// it follows the theme's fonts when they change.
    pub fn theme_font(&self, which: ThemeFont) -> FontFamily {
        let fonts = &self.book.theme().fonts;
        let name = match which {
            ThemeFont::Major => &fonts.major,
            ThemeFont::Minor => &fonts.minor,
        };
        FontFamily::themed(which, name)
    }

    /// Puts the selection, or the characters selected in an entry, in the
    /// theme's heading or body font: the Theme Fonts of a font list.
    pub fn set_theme_font(&mut self, which: ThemeFont) {
        self.set_font_family(Some(self.theme_font(which)));
    }

    /// Gives the workbook `theme`. Refused on a protected sheet, where
    /// Excel greys the themes.
    pub fn apply_theme(&mut self, theme: Theme) {
        if theme == *self.book.theme() || !self.commit() || self.refuse_protected(THEME) {
            return;
        }
        let was: ThemeSnapshot = self.book.apply_theme(theme);
        self.revision += 1;
        self.push_change(Change {
            formats: Some(FormatStep::Theme(Box::new(was))),
            ..Change::at(self.view())
        });
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, CellRange, CellRef, Color, StylePatch};

    use super::*;

    fn place(of: &[&'static str], label: &str) -> usize {
        of.iter().position(|l| *l == label).unwrap()
    }

    fn themes() -> Vec<&'static str> {
        THEMES.iter().map(|t| t.label).collect()
    }

    #[test]
    fn a_protected_sheet_keeps_the_theme() {
        let mut s = GridState::new(Book::new());
        s.protect_sheet(zcel_core::SheetProtection::default(), "");
        let was = s.book.theme().clone();
        s.apply_theme_choice(ThemeChoice::Theme(place(&themes(), "Facet")));
        assert_eq!(s.book.theme(), &was);
        assert!(s.take_refusal().is_some());
        s.unprotect_sheet("").unwrap();
        s.apply_theme_choice(ThemeChoice::Theme(place(&themes(), "Facet")));
        assert_ne!(s.book.theme(), &was);
    }

    #[test]
    fn a_theme_is_one_undo_step_over_every_sheet() {
        let mut book = Book::new();
        let first = book.first_sheet();
        let second = book.add_sheet(Some("Other"), None).unwrap();
        let cell = CellRef::new(0, 0);
        let accent = StylePatch {
            fill: Some(Some(Color::themed(4, 0., 0x4472C4))),
            ..StylePatch::default()
        };
        for sheet in [first, second] {
            book.set_style(sheet, CellRange::single(cell), accent);
        }
        let mut state = GridState::new(book);
        let office = ThemeChoice::Theme(place(&themes(), "Office 2013 - 2022 Theme"));
        let facet = ThemeChoice::Theme(place(&themes(), "Facet"));
        assert!(state.theme_is(office));
        let fill = |state: &GridState, sheet| {
            let style = state.book.style_at(sheet, cell);
            style.fill.unwrap().to_rgb()
        };

        state.apply_theme_choice(facet);
        assert!(state.theme_is(facet) && !state.theme_is(office));
        assert_eq!(state.book.default_font().family.name(), "Trebuchet MS");
        assert_eq!(
            (fill(&state, first), fill(&state, second)),
            (0x90C226, 0x90C226)
        );

        // The theme it has already is no step.
        state.apply_theme_choice(facet);
        state.undo();
        assert!(state.theme_is(office));
        assert_eq!(state.book.default_font().family.name(), "Calibri");
        assert_eq!(
            (fill(&state, first), fill(&state, second)),
            (0x4472C4, 0x4472C4)
        );
        state.redo();
        assert!(state.theme_is(facet));
        assert_eq!(
            (fill(&state, first), fill(&state, second)),
            (0x90C226, 0x90C226)
        );
    }

    #[test]
    fn colours_and_fonts_are_chosen_apart() {
        let mut state = GridState::new(Book::new());
        let colors: Vec<_> = COLOR_SETS.iter().map(|s| s.label).collect();
        let fonts: Vec<_> = FONT_SETS.iter().map(|s| s.label).collect();
        let blue = ThemeChoice::Colors(place(&colors, "Blue"));
        let arial = ThemeChoice::Fonts(place(&fonts, "Arial"));
        state.apply_theme_choice(blue);
        state.apply_theme_choice(arial);
        assert!(state.theme_is(blue) && state.theme_is(arial));
        // The theme is Office 2013 - 2022 by its name still, and none of
        // the gallery's as it stands.
        assert_eq!(state.book.theme().name, "Office 2013 - 2022 Theme");
        assert!((0..THEMES.len()).all(|i| !state.theme_is(ThemeChoice::Theme(i))));
        state.undo();
        assert!(state.theme_is(blue) && !state.theme_is(arial));
        state.undo();
        assert!(!state.theme_is(blue));
    }

    #[test]
    fn colours_and_fonts_of_the_books_own_are_kept_in_its_theme() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let cell = CellRef::new(0, 0);
        let accent = StylePatch {
            fill: Some(Some(Color::themed(4, 0., 0x4472C4))),
            ..StylePatch::default()
        };
        book.set_style(sheet, CellRange::single(cell), accent);
        let mut state = GridState::new(book);
        let mut colors = state.book.theme().colors.colors;
        colors[4] = 0x112233;
        state.apply_custom_colors("Custom 1", colors);
        let theme = state.book.theme().clone();
        assert_eq!(theme.colors.name, "Custom 1");
        assert!(theme.colors.preset().is_none());
        // The rest of the theme stays, and what names the colour follows.
        assert_eq!(theme.fonts, Theme::office_2013().fonts);
        let fill = state.book.style_at(sheet, cell).fill.unwrap();
        assert_eq!((fill.to_rgb(), fill.theme()), (0x112233, Some((4, 0.))));
        assert!((0..COLOR_SETS.len()).all(|i| !state.theme_is(ThemeChoice::Colors(i))));

        state.apply_custom_fonts("Mine", "Georgia", "Verdana");
        let fonts = &state.book.theme().fonts;
        assert_eq!(
            (
                fonts.name.as_str(),
                fonts.major.as_str(),
                fonts.minor.as_str()
            ),
            ("Mine", "Georgia", "Verdana")
        );
        assert_eq!(state.book.default_font().family.name(), "Verdana");
        assert_eq!(state.book.theme().colors.name, "Custom 1");
        state.undo();
        state.undo();
        assert_eq!(*state.book.theme(), Theme::office_2013());
        let fill = state.book.style_at(sheet, cell).fill.unwrap();
        assert_eq!(fill.to_rgb(), 0x4472C4);
    }

    #[test]
    fn a_cell_given_a_theme_font_follows_the_themes_fonts() {
        let mut state = GridState::new(Book::new());
        let sheet = state.sheet();
        state.set_theme_font(ThemeFont::Major);
        let family = |state: &GridState| {
            let style = state.book.style_at(sheet, state.active());
            style.font_family.unwrap()
        };
        assert_eq!(family(&state).name(), "Calibri Light");
        assert_eq!(family(&state).theme(), Some(ThemeFont::Major));
        let fonts: Vec<_> = FONT_SETS.iter().map(|s| s.label).collect();
        state.apply_theme_choice(ThemeChoice::Fonts(place(&fonts, "Arial")));
        assert_eq!(family(&state).name(), "Arial");
        assert_eq!(family(&state).theme(), Some(ThemeFont::Major));
        // The body font by the theme is not the body font by its name.
        state.set_theme_font(ThemeFont::Minor);
        assert_eq!(
            family(&state),
            FontFamily::themed(ThemeFont::Minor, "Arial")
        );
        assert_ne!(family(&state), FontFamily::named("Arial"));
    }
}
