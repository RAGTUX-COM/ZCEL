//! A workbook's theme: twelve colours and two fonts that cells, styles,
//! tables and charts name by their place in it, so that another theme
//! restyles the whole book. The built-in ones are Excel's, by their
//! colours and font names as Excel gives them (`theme/presets.rs`).

mod presets;

use std::sync::Arc;

pub use presets::{COLOR_SETS, FONT_SETS, THEMES};

use crate::shape::{Fill, LineLook};
use crate::style::tint_rgb;
use crate::{Color, FontFamily, Picture, ThemeFont};

/// A built-in set of theme colours: the name the Colors gallery shows,
/// the name files give the set, and the colours as files number them
/// (light 1, dark 1, light 2, dark 2, six accents, the hyperlink and the
/// followed hyperlink).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorSet {
    pub label: &'static str,
    pub name: &'static str,
    pub colors: [u32; 12],
}

/// A built-in pair of theme fonts: the name the Fonts gallery shows, the
/// name files give the pair, and the heading and body fonts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontSet {
    pub label: &'static str,
    pub name: &'static str,
    pub major: &'static str,
    pub minor: &'static str,
}

/// A built-in theme: the name the Themes gallery shows, the name files
/// give it, and its colours, fonts and the name of its effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePreset {
    pub label: &'static str,
    pub name: &'static str,
    pub colors: ColorSet,
    pub fonts: FontSet,
    pub effects: &'static str,
}

/// A theme's colours, as files number them: light 1, dark 1, light 2,
/// dark 2, six accents, the hyperlink and the followed hyperlink.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeColors {
    pub name: String,
    pub colors: [u32; 12],
}

/// A theme's fonts: `major` for headings and `minor` for the body, which
/// the Normal style is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeFonts {
    pub name: String,
    pub major: String,
    pub minor: String,
    /// The pair as its file writes it, with the fonts for other scripts;
    /// `None` where only the names are known.
    pub scheme: Option<Arc<str>>,
}

/// A theme's effects: the fills, lines and shadows that the styles of
/// shapes and charts are numbered by.
#[derive(Debug, Clone, Default)]
pub struct ThemeEffects {
    pub name: String,
    /// The effects as their file writes them; `None` where only the name
    /// is known.
    pub scheme: Option<Arc<str>>,
    /// The pictures the text above fills with, by the id it names each by.
    pub pictures: Vec<(String, Arc<Picture>)>,
    /// What shapes take of them, read from the text above.
    pub looks: Option<Arc<EffectLooks>>,
}

/// The lines and fills of a theme's effects, by which the styles of
/// shapes are numbered.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectLooks {
    pub lines: Vec<LineLook>,
    pub fills: Vec<Fill>,
    pub backgrounds: Vec<Fill>,
}

impl PartialEq for ThemeEffects {
    fn eq(&self, other: &Self) -> bool {
        // The looks are what the text says.
        self.name == other.name && self.scheme == other.scheme && self.pictures == other.pictures
    }
}

impl Eq for ThemeEffects {}

/// The theme of a workbook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub colors: ThemeColors,
    pub fonts: ThemeFonts,
    pub effects: ThemeEffects,
    /// What its file has after the colours, fonts and effects (the looks
    /// of new objects, further colour sets, extensions), as written;
    /// `None` where that is not known.
    pub rest: Option<Arc<str>>,
}

impl From<&ColorSet> for ThemeColors {
    fn from(set: &ColorSet) -> Self {
        Self {
            name: set.name.to_owned(),
            colors: set.colors,
        }
    }
}

impl From<&FontSet> for ThemeFonts {
    fn from(set: &FontSet) -> Self {
        Self {
            name: set.name.to_owned(),
            major: set.major.to_owned(),
            minor: set.minor.to_owned(),
            scheme: None,
        }
    }
}

impl From<&ThemePreset> for Theme {
    fn from(preset: &ThemePreset) -> Self {
        Self {
            name: preset.name.to_owned(),
            colors: (&preset.colors).into(),
            fonts: (&preset.fonts).into(),
            effects: ThemeEffects {
                name: preset.effects.to_owned(),
                ..ThemeEffects::default()
            },
            rest: None,
        }
    }
}

impl Theme {
    /// The theme zcel gives a new book: Office 2013 - 2022, with Calibri.
    pub fn office_2013() -> Self {
        let preset = THEMES
            .iter()
            .find(|t| t.label == "Office 2013 - 2022 Theme")
            .expect("the Office 2013 - 2022 theme is built in");
        preset.into()
    }

    /// Whether this theme and `other` are the same as far as both are
    /// known: one built from names alone does not differ from a file's in
    /// what the names leave out.
    pub fn is_same(&self, other: &Self) -> bool {
        self.name == other.name
            && self.colors == other.colors
            && self.fonts.is_same(&other.fonts)
            && self.effects.is_same(&other.effects)
            && agree(&self.rest, &other.rest)
    }

    /// The built-in theme this one is, by its name, colours, fonts and the
    /// name of its effects.
    pub fn preset(&self) -> Option<&'static ThemePreset> {
        THEMES.iter().find(|t| {
            t.name == self.name
                && self.colors.colors == t.colors.colors
                && self.fonts.major == t.fonts.major
                && self.fonts.minor == t.fonts.minor
                && self.effects.name == t.effects
        })
    }
}

impl ThemeColors {
    /// The built-in set these colours are.
    pub fn preset(&self) -> Option<&'static ColorSet> {
        COLOR_SETS.iter().find(|s| s.colors == self.colors)
    }
}

/// Whether two texts are the same, one that is not known being any.
fn agree(a: &Option<Arc<str>>, b: &Option<Arc<str>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    }
}

impl ThemeEffects {
    /// As [`Theme::is_same`].
    pub fn is_same(&self, other: &Self) -> bool {
        self.name == other.name
            && agree(&self.scheme, &other.scheme)
            && (self.scheme.is_none() || other.scheme.is_none() || self.pictures == other.pictures)
    }
}

impl ThemeFonts {
    /// As [`Theme::is_same`].
    pub fn is_same(&self, other: &Self) -> bool {
        (&self.name, &self.major, &self.minor) == (&other.name, &other.major, &other.minor)
            && agree(&self.scheme, &other.scheme)
    }

    /// The built-in pair these fonts are.
    pub fn preset(&self) -> Option<&'static FontSet> {
        FONT_SETS
            .iter()
            .find(|s| s.major == self.major && s.minor == self.minor)
    }
}

/// What a change of theme does to a colour or a font named by the theme.
#[derive(Debug, Clone, Copy)]
pub struct Retheme<'a> {
    pub from: &'a Theme,
    pub to: &'a Theme,
}

impl Retheme<'_> {
    /// `color` in the new theme: a colour a theme colour resolved to is
    /// that theme colour, tinted as it was, of the new theme; any other
    /// stays.
    pub fn color(&self, color: Color) -> Color {
        match color.theme() {
            Some((index, tint)) => match self.to.colors.colors.get(usize::from(index)) {
                Some(base) => Color::themed(index, tint, tint_rgb(*base, tint)),
                None => color,
            },
            None => color,
        }
    }

    /// `family` in the new theme: a family that is the theme's body or
    /// heading font is the new theme's; any other stays, one with the
    /// name of a theme font too.
    pub fn family(&self, family: FontFamily) -> FontFamily {
        let to = &self.to.fonts;
        match family.theme() {
            Some(ThemeFont::Minor) => FontFamily::themed(ThemeFont::Minor, &to.minor),
            Some(ThemeFont::Major) => FontFamily::themed(ThemeFont::Major, &to.major),
            None => family,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_galleries_are_excels() {
        assert_eq!(THEMES.len(), 11);
        assert_eq!(THEMES[0].label, "Office");
        assert_eq!(THEMES[0].fonts.minor, "Aptos Narrow");
        assert_eq!(COLOR_SETS.len(), 24);
        assert_eq!(FONT_SETS.len(), 26);
        // Files number light 1 before dark 1.
        for set in COLOR_SETS {
            assert_eq!((set.colors[0], set.colors[1]), (0xFFFFFF, 0x000000));
        }
        let blue = COLOR_SETS.iter().find(|s| s.label == "Blue").unwrap();
        assert_eq!((blue.colors[3], blue.colors[4]), (0x17406D, 0x0F6FC6));
        let office = Theme::office_2013();
        assert_eq!(office.colors.colors, crate::OFFICE_THEME);
        assert_eq!(office.fonts.minor, "Calibri");
        assert_eq!(office.preset().unwrap().label, "Office 2013 - 2022 Theme");
        assert_eq!(office.colors.preset().unwrap().label, "Office 2013 - 2022");
    }

    #[test]
    fn a_theme_known_by_its_names_is_the_files_of_those_names() {
        let known = Theme::office_2013();
        let mut read = known.clone();
        read.fonts.scheme = Some("<fonts/>".into());
        read.effects.scheme = Some("<effects/>".into());
        read.rest = Some("<rest/>".into());
        assert!(known.is_same(&read) && read.is_same(&known));
        assert_ne!(known, read);
        let mut other = read.clone();
        other.effects.scheme = Some("<other/>".into());
        assert!(!other.is_same(&read));
        other = read.clone();
        other.fonts.major = "Georgia".into();
        assert!(!other.is_same(&known));
    }

    #[test]
    fn a_change_of_theme_moves_what_the_theme_names() {
        let from = Theme::office_2013();
        let facet: Theme = THEMES.iter().find(|t| t.label == "Facet").unwrap().into();
        let change = Retheme {
            from: &from,
            to: &facet,
        };
        let accent = Color::themed(4, 0., 0x4472C4);
        assert_eq!(change.color(accent), Color::themed(4, 0., 0x90C226));
        let tinted = Color::themed(4, 0.4, tint_rgb(0x4472C4, 0.4));
        assert_eq!(change.color(tinted).to_rgb(), tint_rgb(0x90C226, 0.4));
        assert_eq!(change.color(tinted).theme(), tinted.theme());
        assert_eq!(change.color(Color::rgb(0x4472C4)), Color::rgb(0x4472C4));
        let body = FontFamily::themed(ThemeFont::Minor, "Calibri");
        let heading = FontFamily::themed(ThemeFont::Major, "Calibri Light");
        let trebuchet = |which| FontFamily::themed(which, "Trebuchet MS");
        assert_eq!(change.family(body), trebuchet(ThemeFont::Minor));
        assert_eq!(change.family(heading), trebuchet(ThemeFont::Major));
        // A font of the cell's own stays, the theme's by name too.
        for name in ["Georgia", "Calibri", "Calibri Light"] {
            let own = FontFamily::named(name);
            assert_eq!(change.family(own), own);
        }
    }
}
