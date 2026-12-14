//! Preferences kept between runs, in `settings.txt` in the configuration
//! directory: one `key = value` per line. One is the language formulas
//! are shown and typed in (Formula Language), `formula-language =
//! de-DE`, or `auto` to follow the system's language; the other how much
//! of the ribbon stays in the window (Ribbon Display Options), `ribbon =
//! always`, `tabs-only` or `full-screen`. `ZCEL_FORMULA_LOCALE` in the environment overrides
//! it at startup; a pick from the menu then takes over for the rest of
//! the run (see `resolve_choice`).

use std::path::PathBuf;
use std::sync::Mutex;

use gpui::{Action, App, Menu, MenuItem};
use zcel_core::formula::FormulaLocale;

use super::recent::config_dir;
use crate::ribbon::display::Mode;

/// Sets the formula language: a tag such as `de-DE`, or `None` to follow
/// the system's.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct SetFormulaLanguage {
    pub tag: Option<&'static str>,
}

const FORMULA_LANGUAGE: &str = "formula-language";
const RIBBON: &str = "ribbon";

fn settings_file() -> Option<PathBuf> {
    config_dir().map(|d| d.join("settings.txt"))
}

/// The settings in `file` as (key, value) pairs, in file order.
fn read_settings(file: Option<PathBuf>) -> Vec<(String, String)> {
    file.and_then(|f| std::fs::read_to_string(f).ok())
        .map(|text| parse_settings(&text))
        .unwrap_or_default()
}

/// The settings in `text` as (key, value) pairs, in order, skipping `#`
/// comments and lines without `=`.
fn parse_settings(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
        .collect()
}

/// `text` with `key` set to `value`: the line that sets `key` (the last
/// one, which is the one that counts) is replaced in place, or a line is
/// appended when none does. Every other line, comments and blank lines
/// included, is kept verbatim along with its line ending.
fn with_setting(text: &str, key: &str, value: &str) -> String {
    let sets_key = |line: &str| {
        !line.trim_start().starts_with('#')
            && line.split_once('=').is_some_and(|(k, _)| k.trim() == key)
    };
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let new_line = format!("{key} = {value}");
    match lines.iter().rposition(|l| sets_key(l)) {
        Some(i) => lines
            .iter()
            .enumerate()
            .map(|(j, line)| {
                if j != i {
                    return (*line).to_owned();
                }
                let body = line.trim_end_matches(['\r', '\n']);
                format!("{new_line}{}", &line[body.len()..])
            })
            .collect(),
        None => {
            let mut out = text.to_owned();
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&new_line);
            out.push('\n');
            out
        }
    }
}

/// Sets `key` to `value` in `file`, keeping the other lines as they are.
fn write_setting(file: Option<PathBuf>, key: &str, value: &str) {
    let Some(file) = file else {
        return;
    };
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, with_setting(&text, key, value));
}

/// How much of the ribbon the settings keep in the window: `ribbon =
/// always`, `tabs-only` or `full-screen`, the whole ribbon when the
/// file says nothing or something else.
fn ribbon_mode_in(settings: Vec<(String, String)>) -> Mode {
    settings
        .into_iter()
        .rev()
        .find(|(k, _)| k == RIBBON)
        .and_then(|(_, v)| Mode::from_tag(&v))
        .unwrap_or_default()
}

/// The ribbon's display mode a window starts in. Tests start with the
/// whole ribbon, whatever the settings of the machine say.
pub fn ribbon_mode() -> Mode {
    if cfg!(test) {
        return Mode::default();
    }
    ribbon_mode_in(read_settings(settings_file()))
}

/// Keeps the mode chosen in Ribbon Display Options for the next run.
pub fn save_ribbon_mode(mode: Mode) {
    if cfg!(not(test)) {
        write_setting(settings_file(), RIBBON, mode.tag());
    }
}

/// The formula language a settings file chooses, `None` when it follows
/// the system.
fn chosen_in(settings: Vec<(String, String)>) -> Option<FormulaLocale> {
    settings
        .into_iter()
        .rev()
        .find(|(k, _)| k == FORMULA_LANGUAGE)
        .and_then(|(_, v)| FormulaLocale::from_tag(&v))
}

/// The formula language chosen in the settings, `None` when it follows
/// the system.
pub fn chosen_formula_locale() -> Option<FormulaLocale> {
    chosen_in(read_settings(settings_file()))
}

/// The system's language as a formula language, English when it is
/// unknown or one zcel does not know.
pub fn system_formula_locale() -> FormulaLocale {
    sys_locale::get_locale()
        .and_then(|tag| FormulaLocale::from_tag(&tag))
        .unwrap_or_default()
}

/// The formula language picked from the menu in this run: `None` until
/// the user picks one, then `Some(None)` for the system's or
/// `Some(Some(locale))`.
static SESSION_CHOICE: Mutex<Option<Option<FormulaLocale>>> = Mutex::new(None);

/// The formula language `ZCEL_FORMULA_LOCALE` names, if it names one.
fn env_formula_locale() -> Option<FormulaLocale> {
    std::env::var("ZCEL_FORMULA_LOCALE")
        .ok()
        .and_then(|tag| FormulaLocale::from_tag(&tag))
}

/// Which choice is in force, `None` meaning the system's language.
/// Precedence, highest first:
/// 1. a pick from Formulas > Formula Language in this run (`session`),
///    so an explicit choice always takes effect;
/// 2. `ZCEL_FORMULA_LOCALE` (`env`), a startup override of the saved
///    setting;
/// 3. `formula-language` in `settings.txt` (`saved`);
/// 4. the system's language.
fn resolve_choice(
    session: Option<Option<FormulaLocale>>,
    env: Option<FormulaLocale>,
    saved: Option<FormulaLocale>,
) -> Option<FormulaLocale> {
    match session {
        Some(choice) => choice,
        None => env.or(saved),
    }
}

/// The formula language in force as a choice, `None` when it follows the
/// system; see [`resolve_choice`] for the precedence.
fn formula_choice_in_force() -> Option<FormulaLocale> {
    let session = *SESSION_CHOICE.lock().unwrap_or_else(|e| e.into_inner());
    resolve_choice(session, env_formula_locale(), chosen_formula_locale())
}

/// The formula language in force: the one picked in this run, the
/// environment's, the settings', or the system's.
pub fn formula_locale() -> FormulaLocale {
    formula_choice_in_force().unwrap_or_else(system_formula_locale)
}

/// Keeps `tag` (or `auto`) as the formula language and puts it in force
/// in every window, over `ZCEL_FORMULA_LOCALE` for the rest of the run.
pub fn set_formula_language(tag: Option<&str>, cx: &mut App) {
    write_setting(settings_file(), FORMULA_LANGUAGE, tag.unwrap_or("auto"));
    *SESSION_CHOICE.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(tag.and_then(FormulaLocale::from_tag));
    let locale = formula_locale();
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<super::Workbook>() {
            let _ = handle.update(cx, |wb, _, cx| {
                wb.state.set_formula_locale(locale);
                cx.notify();
            });
        }
    }
    super::refresh_menus(cx);
}

/// Formulas > Formula Language: the system's language and each one zcel
/// knows, the one in force marked.
pub fn formula_language_menu() -> MenuItem {
    let chosen = formula_choice_in_force();
    let mark = |on: bool| if on { "✓ " } else { "" };
    let system = system_formula_locale();
    let mut items = vec![
        MenuItem::action(
            format!("{}System ({})", mark(chosen.is_none()), system.name()),
            SetFormulaLanguage { tag: None },
        ),
        MenuItem::separator(),
    ];
    items.extend(FormulaLocale::ALL.into_iter().map(|locale| {
        MenuItem::action(
            format!("{}{}", mark(chosen == Some(locale)), locale.name()),
            SetFormulaLanguage {
                tag: Some(locale.tag()),
            },
        )
    }));
    MenuItem::submenu(Menu {
        disabled: false,
        name: "Formula Language".into(),
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_round_trips_through_the_file() {
        let dir = std::env::temp_dir().join(format!("zcel-settings-{}", std::process::id()));
        let file = || Some(dir.join("settings.txt"));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(chosen_in(read_settings(file())), None);
        write_setting(file(), FORMULA_LANGUAGE, "de-DE");
        write_setting(file(), "other", "x");
        assert_eq!(chosen_in(read_settings(file())), Some(FormulaLocale::DeDe));
        write_setting(file(), FORMULA_LANGUAGE, "auto");
        assert_eq!(chosen_in(read_settings(file())), None);
        let text = std::fs::read_to_string(dir.join("settings.txt")).unwrap();
        assert_eq!(
            text,
            "formula-language = auto
other = x
"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_ribbons_mode_round_trips_and_defaults_to_the_whole_ribbon() {
        assert_eq!(ribbon_mode_in(parse_settings("")), Mode::Always);
        assert_eq!(
            ribbon_mode_in(parse_settings("ribbon = classic")),
            Mode::Always
        );
        for mode in Mode::ALL {
            let text = with_setting("formula-language = de-DE\n", RIBBON, mode.tag());
            assert_eq!(ribbon_mode_in(parse_settings(&text)), mode);
            assert_eq!(chosen_in(parse_settings(&text)), Some(FormulaLocale::DeDe));
        }
    }

    #[test]
    fn setting_a_key_keeps_comments_and_other_lines() {
        let text = "# my settings\r\n\nformula-language = de-DE  \r\nnote: no equals\nother=x";
        assert_eq!(
            with_setting(text, FORMULA_LANGUAGE, "fr-FR"),
            "# my settings\r\n\nformula-language = fr-FR\r\nnote: no equals\nother=x"
        );
        assert_eq!(with_setting(text, "new", "1"), format!("{text}\nnew = 1\n"));
        assert_eq!(with_setting("", "k", "v"), "k = v\n");
    }

    #[test]
    fn setting_a_key_replaces_the_line_that_counts() {
        let text =
            "# formula-language = it-IT\nformula-language = de-DE\nformula-language = es-ES\n";
        let out = with_setting(text, FORMULA_LANGUAGE, "auto");
        assert_eq!(
            out,
            "# formula-language = it-IT\nformula-language = de-DE\nformula-language = auto\n"
        );
        assert_eq!(chosen_in(parse_settings(&out)), None);
    }

    #[test]
    fn a_pick_from_the_menu_beats_the_environment() {
        use FormulaLocale::{DeDe, FrFr};
        // Nothing picked yet: the environment beats the saved setting.
        assert_eq!(resolve_choice(None, Some(FrFr), Some(DeDe)), Some(FrFr));
        assert_eq!(resolve_choice(None, None, Some(DeDe)), Some(DeDe));
        assert_eq!(resolve_choice(None, None, None), None);
        // A pick, the system's included, beats both.
        assert_eq!(
            resolve_choice(Some(Some(DeDe)), Some(FrFr), None),
            Some(DeDe)
        );
        assert_eq!(resolve_choice(Some(None), Some(FrFr), Some(DeDe)), None);
    }
}
