//! The workbook's theme: changing it, its colours or its fonts, each as
//! one undo step that restyles every sheet.

use zcel_core::theme::{COLOR_SETS, FONT_SETS, THEMES};
use zcel_core::{Theme, ThemeSnapshot};

use super::{Change, FormatStep, GridState};

/// What of the theme a command changes: the whole of it, its colours or
/// its fonts, to the built-in one at that place in its gallery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeChoice {
    Theme(usize),
    Colors(usize),
    Fonts(usize),
}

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

    /// Gives the workbook `theme`.
    pub fn apply_theme(&mut self, theme: Theme) {
        if theme == *self.book.theme() || !self.commit() {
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
}
