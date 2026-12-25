//! The themes, colours and fonts the person made, which every workbook's
//! galleries list under Custom. Excel keeps them in the user's templates;
//! zcel keeps its own beside its settings, laid out and written the same:
//! a `.thmx` file for each theme in `themes`, and in its folders `Theme
//! Colors` and `Theme Fonts` a file for each set. A set is called what
//! its file is.

use std::path::{Path, PathBuf};

use zcel_core::{Theme, ThemeColors, ThemeFonts};
use zcel_io::themes;

use super::Gallery;
use crate::workbook::recent::config_dir;

/// What Excel calls a new set, with a number after it.
const CUSTOM: &str = "Custom";
/// How long a name can be.
const MAX_NAME: usize = 100;

/// The sets there are, by name.
#[derive(Debug, Default)]
pub(super) struct Kept {
    pub(super) themes: Vec<(String, Theme)>,
    pub(super) colors: Vec<ThemeColors>,
    pub(super) fonts: Vec<ThemeFonts>,
}

/// Where the sets of `gallery` are kept.
pub(super) fn folder(gallery: Gallery) -> Option<PathBuf> {
    let themes = config_dir()?.join("themes");
    // Tests run beside each other in one process, each on its own thread.
    #[cfg(test)]
    let themes = themes.join(format!("{:?}", std::thread::current().id()));
    Some(match gallery {
        Gallery::Colors => themes.join("Theme Colors"),
        Gallery::Fonts => themes.join("Theme Fonts"),
        Gallery::Themes | Gallery::Effects => themes,
    })
}

fn extension(gallery: Gallery) -> &'static str {
    match gallery {
        Gallery::Themes => "thmx",
        _ => "xml",
    }
}

/// The file the set of `gallery` called `name` is in.
fn file(gallery: Gallery, name: &str) -> Option<PathBuf> {
    Some(folder(gallery)?.join(format!("{name}.{}", extension(gallery))))
}

/// The name of each file of `gallery`'s sets, and where it is.
fn files(gallery: Gallery) -> Vec<(String, PathBuf)> {
    let entries = folder(gallery).and_then(|f| std::fs::read_dir(f).ok());
    let mut found: Vec<(String, PathBuf)> = entries
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(extension(gallery)))
        })
        .filter_map(|p| Some((p.file_stem()?.to_str()?.to_owned(), p)))
        .collect();
    found.sort_by_key(|(name, _)| name.to_lowercase());
    found
}

/// The sets there are. A file that is none is left out.
pub(super) fn read() -> Kept {
    let themes = files(Gallery::Themes).into_iter();
    let colors = files(Gallery::Colors).into_iter();
    let fonts = files(Gallery::Fonts).into_iter();
    Kept {
        themes: themes
            .filter_map(|(name, path)| Some((name, themes::read_theme(&path).ok()?)))
            .collect(),
        colors: colors
            .filter_map(|(name, path)| {
                let colors = themes::read_colors(&path).ok()?;
                Some(ThemeColors { name, ..colors })
            })
            .collect(),
        fonts: fonts
            .filter_map(|(name, path)| {
                let fonts = themes::read_fonts(&path).ok()?;
                Some(ThemeFonts { name, ..fonts })
            })
            .collect(),
    }
}

/// The name offered for a new set of `gallery`: the first of Custom 1,
/// Custom 2 and so on that none has.
pub(super) fn new_name(gallery: Gallery) -> String {
    let taken = files(gallery);
    (1..)
        .map(|n| format!("{CUSTOM} {n}"))
        .find(|name| !is_among(&taken, name))
        .unwrap_or_default()
}

fn is_among(taken: &[(String, PathBuf)], name: &str) -> bool {
    let name = name.to_lowercase();
    taken.iter().any(|(t, _)| t.to_lowercase() == name)
}

/// Why a set of `gallery` cannot be called `name`, `old` being the one it
/// takes the place of.
pub(super) fn refusal(gallery: Gallery, name: &str, old: Option<&str>) -> Option<&'static str> {
    if name.is_empty() {
        return Some("Type a name for it.");
    }
    if name.chars().count() > MAX_NAME {
        return Some("The name is too long.");
    }
    // It names a file.
    let refused = |c: char| c.is_control() || r#"\/:*?"<>|"#.contains(c);
    if name.contains(refused) || name.starts_with('.') || name.ends_with('.') {
        return Some("A name cannot hold any of \\ / : * ? \" < > | or begin or end with a point.");
    }
    let same = old.is_some_and(|old| old.to_lowercase() == name.to_lowercase());
    (!same && is_among(&files(gallery), name)).then_some("Another one has that name.")
}

/// Has `write` write the set of `gallery` called `name`, in place of the
/// one called `old`.
fn keep(
    gallery: Gallery,
    name: &str,
    old: Option<&str>,
    write: impl FnOnce(&Path) -> Result<(), zcel_io::Error>,
) -> Result<(), zcel_io::Error> {
    let missing = || std::io::Error::other("there is no folder for settings");
    let path = file(gallery, name).ok_or_else(missing)?;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    write(&path)?;
    match old {
        Some(old) if old.to_lowercase() != name.to_lowercase() => Ok(delete(gallery, old)?),
        _ => Ok(()),
    }
}

pub(super) fn keep_colors(colors: &ThemeColors, old: Option<&str>) -> Result<(), zcel_io::Error> {
    keep(Gallery::Colors, &colors.name, old, |path| {
        themes::write_colors(colors, path)
    })
}

pub(super) fn keep_fonts(fonts: &ThemeFonts, old: Option<&str>) -> Result<(), zcel_io::Error> {
    keep(Gallery::Fonts, &fonts.name, old, |path| {
        themes::write_fonts(fonts, path)
    })
}

/// Deletes the set of `gallery` called `name`.
pub(super) fn delete(gallery: Gallery, name: &str) -> std::io::Result<()> {
    match files(gallery).into_iter().find(|(n, _)| n == name) {
        Some((_, path)) => std::fs::remove_file(path),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_are_kept_renamed_and_deleted() {
        assert_eq!(new_name(Gallery::Colors), "Custom 1");
        let mut colors = Theme::office_2013().colors;
        colors.name = "Kept colours".into();
        colors.colors[4] = 0x112233;
        keep_colors(&colors, None).unwrap();
        assert_eq!(read().colors, [colors.clone()]);
        let taken = refusal(Gallery::Colors, "KEPT colours", None);
        assert_eq!(taken, Some("Another one has that name."));
        assert_eq!(refusal(Gallery::Colors, "x", Some("Kept colours")), None);
        assert_eq!(
            refusal(Gallery::Colors, "kept Colours", Some("Kept colours")),
            None
        );

        let old = std::mem::replace(&mut colors.name, "Kept & renamed".into());
        keep_colors(&colors, Some(&old)).unwrap();
        assert_eq!(read().colors, [colors.clone()]);
        delete(Gallery::Colors, &colors.name).unwrap();
        assert!(read().colors.is_empty());

        for name in ["", "a/b", "..", "what?", "a\nb"] {
            assert!(refusal(Gallery::Fonts, name, None).is_some(), "{name:?}");
        }
    }
}
