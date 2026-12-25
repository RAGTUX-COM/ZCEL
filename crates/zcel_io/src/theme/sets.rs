//! The parts of Excel's built-in themes that `zcel_core::theme` does not
//! have: the effects, the fonts for other scripts and what follows them,
//! as Excel writes each into a workbook's theme part. The table is made by
//! `tools/themes/parts.py`, which says what its lines are.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use zcel_core::shape::color::ShapeColor;
use zcel_core::shape::geometry::Geometry;
use zcel_core::shape::{Object, ObjectKind, Place, Scene, Shape, ShapeStyle, ShapeTheme};
use zcel_core::theme::{FONT_SETS, THEMES};
use zcel_core::{Theme, ThemeEffects, ThemeFonts};

use super::effects_of;
use crate::package::escape;

const PARTS: &str = include_str!("parts.tsv");

#[derive(Default)]
struct Sets {
    fonts: HashMap<&'static str, Arc<str>>,
    effects: Vec<ThemeEffects>,
    /// The fonts' label, the effects and the rest of each theme.
    themes: HashMap<&'static str, (&'static str, ThemeEffects, Arc<str>)>,
}

static SETS: LazyLock<Sets> = LazyLock::new(|| {
    let mut sets = Sets::default();
    let mut scripts = HashMap::new();
    let effects = |scheme: &str| effects_of(scheme.into(), &mut |_| None);
    for line in PARTS.lines() {
        let fields: Vec<&'static str> = line.split('\t').collect();
        match fields[..] {
            ["scripts", number, fonts] => {
                scripts.insert(number, fonts);
            }
            ["fonts", label, name, major, others, minor, more] => {
                let of = |number| scripts.get(number).copied().unwrap_or_default();
                let scheme = format!(
                    r#"<a:fontScheme name="{name}"><a:majorFont>{major}{}</a:majorFont><a:minorFont>{minor}{}</a:minorFont></a:fontScheme>"#,
                    of(others),
                    of(more)
                );
                sets.fonts.insert(label, scheme.into());
            }
            ["effects", _, scheme] => sets.effects.push(effects(scheme)),
            ["theme", label, fonts, scheme, rest] => {
                sets.themes
                    .insert(label, (fonts, effects(scheme), rest.into()));
            }
            _ => {}
        }
    }
    sets
});

/// The labels of [`effect_sets`] in the Effects gallery.
pub const EFFECT_LABELS: [&str; 14] = [
    "Office",
    "Office 2007 - 2010",
    "Subtle Solids",
    "Banded Edge",
    "Smokey Glass",
    "Glow Edge",
    "Frosted Glass",
    "Top Shadow",
    "Inset",
    "Milk Glass",
    "Riblet",
    "Reflection",
    "Extreme Shadow",
    "Glossy",
];

/// Page Layout > Effects, in the gallery's order. Excel's Grunge Texture,
/// which is a picture of Microsoft's, is not among them.
pub fn effect_sets() -> &'static [ThemeEffects] {
    &SETS.effects
}

/// The theme at `at` of [`THEMES`], whole.
pub fn preset(at: usize) -> Option<Theme> {
    let preset = THEMES.get(at)?;
    let mut theme = Theme::from(preset);
    if let Some((fonts, effects, rest)) = SETS.themes.get(preset.label) {
        theme.fonts.scheme = SETS.fonts.get(fonts).cloned();
        theme.effects = effects.clone();
        theme.rest = Some(rest.clone());
    }
    Some(theme)
}

/// The fonts at `at` of [`FONT_SETS`], whole.
pub fn font_set(at: usize) -> Option<ThemeFonts> {
    let set = FONT_SETS.get(at)?;
    Some(ThemeFonts {
        scheme: SETS.fonts.get(set.label).cloned(),
        ..set.into()
    })
}

fn object(place: Place, kind: ObjectKind) -> Object {
    Object {
        name: String::new(),
        description: None,
        hidden: false,
        place,
        kind,
    }
}

/// Three shapes in the three styles of `effects`, plain to intense, in the
/// first accent of `colors`: the picture of a set in the Effects gallery,
/// `size` pixels large at a scale of 1. Shadows and bevels are not drawn,
/// as they are not on the sheet.
pub fn effects_picture(
    effects: &ThemeEffects,
    colors: &[u32; 12],
    (w, h): (f64, f64),
    scale: f64,
) -> Option<crate::raster::Raster> {
    let mut theme = ShapeTheme::default();
    theme.take((**effects.looks.as_ref()?).clone());
    let fonts = crate::FontBook::with_database(fontdb::Database::new());
    let scene = Scene {
        measure: &fonts,
        theme: &theme,
        colors,
        linked: &|_| None,
        equations: None,
    };
    // Each is over the one before, in hundredths of the picture.
    let shapes = [
        ("ellipse", [5., 10., 50., 75.]),
        ("roundRect", [32., 30., 42., 55.]),
        ("rect", [62., 48., 33., 42.]),
    ];
    let members = shapes.into_iter().enumerate().map(|(i, (form, at))| {
        let [x, y, w, h] = at;
        let shape = Shape {
            geometry: Geometry::preset(form),
            style: Some(ShapeStyle {
                line: (i + 1, ShapeColor::theme(4)),
                fill: (i + 1, ShapeColor::theme(4)),
                heading: false,
                text: None,
            }),
            ..Shape::default()
        };
        let place = Place {
            x,
            y,
            w,
            h,
            ..Place::default()
        };
        object(place, ObjectKind::Shape(Box::new(shape)))
    });
    let group = ObjectKind::Group {
        space: [0., 0., 100., 100.],
        fill: None,
        members: members.collect(),
    };
    let marks = object(Place::default(), group).draw((w, h), &scene);
    crate::raster::draw(&marks, scale, Some([0., 0., w, h]), &fonts)
}

/// A pair of fonts of the user's own, written as those of Excel's themes
/// that were made in its dialog are: no fonts for other scripts.
pub fn own_fonts(name: &str, major: &str, minor: &str) -> ThemeFonts {
    let font = |typeface: &str| {
        format!(
            r#"<a:latin typeface="{}"/><a:ea typeface=""/><a:cs typeface=""/>"#,
            escape(typeface)
        )
    };
    let scheme = format!(
        r#"<a:fontScheme name="{}"><a:majorFont>{}</a:majorFont><a:minorFont>{}</a:minorFont></a:fontScheme>"#,
        escape(name),
        font(major),
        font(minor)
    );
    ThemeFonts {
        name: name.to_owned(),
        major: major.to_owned(),
        minor: minor.to_owned(),
        scheme: Some(scheme.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::{fonts_of, part, read};
    use super::*;

    #[test]
    fn every_built_in_theme_and_font_set_is_whole() {
        for (i, preset) in THEMES.iter().enumerate() {
            let theme = super::preset(i).unwrap();
            assert_eq!(theme.effects.name, preset.effects, "{}", preset.label);
            assert!(theme.is_same(&preset.into()), "{}", preset.label);
            assert!(theme.fonts.scheme.is_some() && theme.rest.is_some());
            assert_eq!(read(&part(&theme)), theme);
        }
        for i in 0..FONT_SETS.len() {
            let fonts = font_set(i).unwrap();
            let read = fonts_of(fonts.scheme.as_ref().unwrap()).unwrap();
            assert!(fonts.is_same(&read), "{}", fonts.name);
        }
    }

    #[test]
    fn the_picture_of_a_set_is_in_its_fills() {
        let colors = Theme::office_2013().colors.colors;
        let picture = |label: &str| {
            let at = EFFECT_LABELS.iter().position(|l| *l == label).unwrap();
            effects_picture(&effect_sets()[at], &colors, (64., 44.), 2.).unwrap()
        };
        let solids = picture("Subtle Solids");
        assert!(solids.width > 100 && solids.width <= 132);
        // The circle's left is the first fill, the accent as it is.
        let at = |x: u32, y: u32| {
            let at = ((y * solids.width + x) * 4) as usize;
            [0, 1, 2].map(|i| solids.rgba[at + i])
        };
        assert_eq!(at(16, 36), [0x44, 0x72, 0xC4]);
        assert_ne!(solids, picture("Glossy"));
    }

    #[test]
    fn every_effect_set_has_three_fills_and_lines() {
        assert_eq!(effect_sets().len(), EFFECT_LABELS.len());
        for (effects, label) in effect_sets().iter().zip(EFFECT_LABELS) {
            // Excel names the one of 2007 otherwise in the file.
            assert_eq!(effects.name.replace("2007-2010", "2007 - 2010"), label);
            let looks = effects.looks.as_ref().unwrap();
            let counts = (
                looks.fills.len(),
                looks.lines.len(),
                looks.backgrounds.len(),
            );
            assert_eq!(counts, (3, 3, 3), "{label}");
        }
    }
}
