//! The workbook's theme: changing it, its colours or its fonts, each as
//! one undo step that restyles every sheet.

use zcel_core::theme::{COLOR_SETS, FONT_SETS, THEMES};
use zcel_core::{
    FontFamily, Theme, ThemeColors, ThemeEffects, ThemeFont, ThemeFonts, ThemeSnapshot,
};
use zcel_io::themes;

use super::{Change, FormatStep, GridState};

/// What of the theme a command changes: the whole of it, its colours, its
/// fonts or its effects, to the built-in one at that place in its gallery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeChoice {
    Theme(usize),
    Colors(usize),
    Fonts(usize),
    Effects(usize),
}

/// Where the revisions of previews are counted from, above any a workbook
/// comes to.
const PREVIEWS: u64 = 1 << 62;

/// A theme shown and not applied: what puts back the workbook's own.
#[derive(Debug, Clone)]
pub(super) struct ThemePreview {
    was: ThemeSnapshot,
    kept: Theme,
    revision: u64,
}

/// Whether two sets of effects are the same whatever each is called.
fn same_effects(a: &ThemeEffects, b: &ThemeEffects) -> bool {
    fn look(e: &ThemeEffects) -> Option<&str> {
        e.scheme.as_deref().and_then(|s| Some(s.split_once('>')?.1))
    }
    look(a).is_some() && look(a) == look(b)
}

const THEME: &str = "The theme can't be changed on a protected sheet.";

impl GridState {
    /// Whether `choice` is what the workbook's theme is in.
    pub fn theme_is(&self, choice: ThemeChoice) -> bool {
        let theme = self.kept_theme();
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
            ThemeChoice::Effects(i) => themes::effect_sets()
                .get(i)
                .is_some_and(|e| same_effects(e, &theme.effects)),
        }
    }

    /// The workbook's theme with `choice` in it.
    pub fn theme_of(&self, choice: ThemeChoice) -> Option<Theme> {
        let now = || self.kept_theme().clone();
        Some(match choice {
            ThemeChoice::Theme(i) => themes::preset(i)?,
            ThemeChoice::Colors(i) => Theme {
                colors: COLOR_SETS.get(i)?.into(),
                ..now()
            },
            ThemeChoice::Fonts(i) => Theme {
                fonts: themes::font_set(i)?,
                ..now()
            },
            ThemeChoice::Effects(i) => Theme {
                effects: themes::effect_sets().get(i)?.clone(),
                ..now()
            },
        })
    }

    /// Gives the workbook the theme, colours, fonts or effects of
    /// `choice`: what names the theme's colours or is in its fonts
    /// follows, on every sheet, and shapes take its effects.
    pub fn apply_theme_choice(&mut self, choice: ThemeChoice) {
        if let Some(theme) = self.theme_of(choice) {
            self.apply_theme(theme);
        }
    }

    /// Gives the workbook's theme colours of its own.
    pub fn apply_custom_colors(&mut self, colors: ThemeColors) {
        self.apply_theme(Theme {
            colors,
            ..self.book.theme().clone()
        });
    }

    /// Gives the workbook's theme a heading and a body font of its own.
    pub fn apply_custom_fonts(&mut self, fonts: ThemeFonts) {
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

    /// Shows the workbook in `theme` until [`Self::end_theme_preview`],
    /// as pointing at a gallery does: no change of it, and nothing saves
    /// it so.
    pub fn preview_theme(&mut self, theme: Theme) {
        self.end_theme_preview();
        let protected = self.book.active_protection(self.sheet).is_some();
        if protected || theme.is_same(self.book.theme()) {
            return;
        }
        let kept = self.book.theme().clone();
        let was = self.book.apply_theme(theme);
        // What is worked out for a revision is worked out anew.
        let shown = PREVIEWS + self.theme_previews;
        self.theme_previews += 1;
        self.theme_preview = Some(Box::new(ThemePreview {
            was,
            kept,
            revision: std::mem::replace(&mut self.revision, shown),
        }));
    }

    /// Puts the workbook back in its own theme.
    pub fn end_theme_preview(&mut self) {
        if let Some(preview) = self.theme_preview.take() {
            self.book.swap_theme(preview.was);
            self.revision = preview.revision;
        }
    }

    pub fn is_previewing_theme(&self) -> bool {
        self.theme_preview.is_some()
    }

    /// The revision the workbook is at, whatever it is shown in.
    pub fn kept_revision(&self) -> u64 {
        match &self.theme_preview {
            Some(preview) => preview.revision,
            None => self.revision,
        }
    }

    /// The theme the workbook has, whatever it is shown in.
    pub fn kept_theme(&self) -> &Theme {
        match &self.theme_preview {
            Some(preview) => &preview.kept,
            None => self.book.theme(),
        }
    }

    /// Gives the workbook `theme`. Refused on a protected sheet, where
    /// Excel greys the themes.
    pub fn apply_theme(&mut self, theme: Theme) {
        self.end_theme_preview();
        if theme.is_same(self.book.theme()) || !self.commit() || self.refuse_protected(THEME) {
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

    fn labels() -> Vec<&'static str> {
        THEMES.iter().map(|t| t.label).collect()
    }

    #[test]
    fn a_protected_sheet_keeps_the_theme() {
        let mut s = GridState::new(Book::new());
        s.protect_sheet(zcel_core::SheetProtection::default(), "");
        let was = s.book.theme().clone();
        s.apply_theme_choice(ThemeChoice::Theme(place(&labels(), "Facet")));
        assert_eq!(s.book.theme(), &was);
        assert!(s.take_refusal().is_some());
        let facet = s.theme_of(ThemeChoice::Theme(place(&labels(), "Facet")));
        s.preview_theme(facet.unwrap());
        assert!(!s.is_previewing_theme());
        s.unprotect_sheet("").unwrap();
        s.apply_theme_choice(ThemeChoice::Theme(place(&labels(), "Facet")));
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
        let office = ThemeChoice::Theme(place(&labels(), "Office 2013 - 2022 Theme"));
        let facet = ThemeChoice::Theme(place(&labels(), "Facet"));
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
    fn effects_are_chosen_apart_and_shapes_take_them() {
        let mut state = GridState::new(Book::new());
        let effects = |label| {
            let at = themes::EFFECT_LABELS.iter().position(|l| *l == label);
            ThemeChoice::Effects(at.unwrap())
        };
        let before = state.book.shape_theme().clone();
        assert!((0..14).all(|i| !state.theme_is(ThemeChoice::Effects(i))));
        state.apply_theme_choice(effects("Glossy"));
        assert!(state.theme_is(effects("Glossy")) && !state.theme_is(effects("Inset")));
        let theme = state.book.theme();
        assert_eq!(theme.effects.name, "Glossy");
        assert_eq!(theme.colors, Theme::office_2013().colors);
        // It is no theme of the gallery's now.
        assert!((0..THEMES.len()).all(|i| !state.theme_is(ThemeChoice::Theme(i))));
        let looks = theme.effects.looks.clone().unwrap();
        assert_eq!(state.book.shape_theme().fills, looks.fills);
        assert_ne!(*state.book.shape_theme(), before);
        state.undo();
        assert_eq!(*state.book.shape_theme(), before);
        assert!(!state.theme_is(effects("Glossy")));
        // The Office theme is in the gallery's first.
        state.apply_theme_choice(ThemeChoice::Theme(0));
        assert!(state.theme_is(effects("Office")));
    }

    #[test]
    fn a_theme_shown_while_pointing_leaves_nothing_behind() {
        let mut state = GridState::new(Book::new());
        let theme = |label| state_theme(label);
        state.apply_theme_choice(theme("Facet"));
        let (revision, depth) = (state.revision(), state.undo.len());
        let ion = state.theme_of(theme("Ion")).unwrap();
        state.preview_theme(ion.clone());
        assert_eq!(state.book.theme().name, "Ion");
        assert_eq!(state.book.default_font().family.name(), "Century Gothic");
        // What is worked out by revision sees a change, another preview too.
        let first = state.revision();
        assert_ne!(first, revision);
        assert!(state.theme_is(theme("Facet")) && state.kept_theme().name == "Facet");
        state.preview_theme(state.theme_of(theme("Slice")).unwrap());
        assert_ne!(state.revision(), first);
        state.end_theme_preview();
        assert_eq!(state.book.theme().name, "Facet");
        assert_eq!((state.revision(), state.undo.len()), (revision, depth));
        // One chosen while shown is one step from the workbook's own.
        state.preview_theme(ion.clone());
        state.apply_theme(ion);
        assert!(!state.is_previewing_theme() && state.theme_is(theme("Ion")));
        assert_eq!(state.undo.len(), depth + 1);
        state.undo();
        assert!(state.theme_is(theme("Facet")));
    }

    fn state_theme(label: &str) -> ThemeChoice {
        ThemeChoice::Theme(place(&labels(), label))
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
        state.apply_custom_colors(ThemeColors {
            name: "Custom 1".into(),
            colors,
        });
        let theme = state.book.theme().clone();
        assert_eq!(theme.colors.name, "Custom 1");
        assert!(theme.colors.preset().is_none());
        // The rest of the theme stays, and what names the colour follows.
        assert_eq!(theme.fonts, Theme::office_2013().fonts);
        let fill = state.book.style_at(sheet, cell).fill.unwrap();
        assert_eq!((fill.to_rgb(), fill.theme()), (0x112233, Some((4, 0.))));
        assert!((0..COLOR_SETS.len()).all(|i| !state.theme_is(ThemeChoice::Colors(i))));

        state.apply_custom_fonts(themes::own_fonts("Mine", "Georgia", "Verdana"));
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
