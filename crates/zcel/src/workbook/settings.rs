//! Preferences kept between runs, in `settings.txt` in the configuration
//! directory: one `key = value` per line. The Options dialog
//! (`options.rs`) shows most of them:
//!
//! - the language formulas are shown and typed in (Formulas > Formula
//!   Language), `formula-language = de-DE`, or `auto` to follow the
//!   system's language. `ZCEL_FORMULA_LOCALE` in the environment
//!   overrides it at startup; a pick from the menu then takes over for
//!   the rest of the run (see `resolve_choice`);
//! - the Office Theme (File > Office Theme), `office-theme = system`,
//!   `light` (Excel's White) or `dark` (Excel's Black).
//!   `ZCEL_APPEARANCE=light|dark|system|contrast` overrides it at startup
//!   the same way, `contrast` drawing Windows' Night sky contrast theme;
//! - how much of the ribbon stays in the window (Ribbon Display
//!   Options), `ribbon = always`, `tabs-only` or `full-screen`;
//! - AutoRecover (Options > Save), `autorecover = on` or `off` and
//!   `autorecover-minutes = 1` to `120`: how often unsaved changes are
//!   written to the recovery copy. `ZCEL_AUTOSAVE_SECS` in the
//!   environment overrides both, in seconds;
//! - error checking (Options > Formulas), `error-checking = on` or `off`,
//!   and the rules switched off, `error-checks-off = emptyCellReference,
//!   misleadingFormat`;
//! - whether a PivotTable's value clicked in a formula is written as
//!   GETPIVOTDATA (Options > Formulas), `getpivotdata = on` or `off`;
//! - the user's custom lists (Custom Lists dialog), `custom-lists =
//!   North, South; Low, Medium, High`: fills and sorts follow them;
//! - AutoCorrect (Options > Proofing), `autocorrect-off = days, links`:
//!   what is switched off, and the user's changes to the words replaced,
//!   `autocorrect-added = zc, zcel` and `autocorrect-removed = teh`;
//! - who new workbooks, notes and comments are by (Options > General),
//!   `user-name = Jo Doe`: the system's account when it is not there;
//! - whether a button with other ways to do it comes up at cells pasted
//!   or filled, and at cells inserted (Options > Advanced),
//!   `paste-options-button` and `insert-options-button`, `= on` or `off`;
//! - whether the formula bar shows (View > Formula Bar), `formula-bar =
//!   on` or `off`;
//! - the statistics of the selection in the status bar (its menu),
//!   `status-bar = average, count, sum`, or `none`.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use gpui::{Action, App, Menu, MenuItem};
use zcel_core::autocorrect::AutoCorrect;
use zcel_core::formula::FormulaLocale;
use zcel_core::spelling::SpellingOptions;
use zcel_core::{ErrorCheck, ErrorCheckOptions};

use super::recent::config_dir;
use super::spelling::SpellingChoices;
use super::status::Stat;
use super::theme::Choice;
use crate::ribbon::display::Mode;

/// Sets the Office Theme.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct SetOfficeTheme {
    pub theme: Choice,
}

const OFFICE_THEME: &str = "office-theme";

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

/// The settings in `file` as (key, value) pairs, in file order. A file
/// edited by hand may start with a byte order mark or hold bytes that
/// are no UTF-8 (a comment saved in the system's code page): the settings
/// around them still count.
fn read_settings(file: Option<PathBuf>) -> Vec<(String, String)> {
    file.and_then(|f| std::fs::read(f).ok())
        .map(|bytes| parse_settings(&decode(&bytes)))
        .unwrap_or_default()
}

/// The text of a line or a file of settings, without a byte order mark
/// and with any byte that is no UTF-8 replaced.
fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    String::from_utf8_lossy(bytes).into_owned()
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
#[cfg(test)]
fn with_setting(text: &str, key: &str, value: &str) -> String {
    String::from_utf8_lossy(&with_setting_in(text.as_bytes(), key, value)).into_owned()
}

/// `with_setting` (built for the tests) on the bytes of a file: the lines kept are kept byte
/// for byte, whatever their encoding.
fn with_setting_in(bytes: &[u8], key: &str, value: &str) -> Vec<u8> {
    let sets_key = |line: &[u8]| {
        let line = decode(line);
        !line.trim_start().starts_with('#')
            && line.split_once('=').is_some_and(|(k, _)| k.trim() == key)
    };
    let lines: Vec<&[u8]> = bytes.split_inclusive(|b| *b == b'\n').collect();
    let new_line = format!("{key} = {value}");
    match lines.iter().rposition(|l| sets_key(l)) {
        Some(i) => {
            let mut out = Vec::with_capacity(bytes.len() + new_line.len());
            for (j, line) in lines.iter().enumerate() {
                if j != i {
                    out.extend_from_slice(line);
                    continue;
                }
                let body = line
                    .iter()
                    .rposition(|b| !matches!(b, b'\r' | b'\n'))
                    .map_or(0, |end| end + 1);
                // A mark at the start of the file stays there.
                if j == 0 && line.starts_with(b"\xEF\xBB\xBF") {
                    out.extend_from_slice(b"\xEF\xBB\xBF");
                }
                out.extend_from_slice(new_line.as_bytes());
                out.extend_from_slice(&line[body..]);
            }
            out
        }
        None => {
            let mut out = bytes.to_vec();
            if !out.is_empty() && !out.ends_with(b"\n") {
                out.push(b'\n');
            }
            out.extend_from_slice(new_line.as_bytes());
            out.push(b'\n');
            out
        }
    }
}

/// Sets `key` to `value` in `file`, keeping the other lines as they are.
/// A file that is there but cannot be read is left alone: writing would
/// lose the settings in it.
fn write_setting(file: Option<PathBuf>, key: &str, value: &str) {
    let Some(file) = file else {
        return;
    };
    let bytes = match std::fs::read(&file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(_) => return,
    };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, with_setting_in(&bytes, key, value));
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
pub(super) fn formula_choice_in_force() -> Option<FormulaLocale> {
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
    // Deferred: the window whose menu made the pick is being updated
    // now, and could not have its own menu bar rebuilt until it is done.
    cx.defer(super::refresh_menus);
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

/// The Office Theme a settings file chooses, `None` when it has none or
/// one zcel does not know. Contrast is not a setting: it is the system's.
fn theme_in(settings: Vec<(String, String)>) -> Option<Choice> {
    settings
        .into_iter()
        .rev()
        .find(|(k, _)| k == OFFICE_THEME)
        .and_then(|(_, v)| Choice::from_word(&v))
        .filter(|c| *c != Choice::Contrast)
}

/// The Office Theme in `settings.txt`, read once: the theme is asked for
/// on every frame.
fn saved_office_theme() -> Option<Choice> {
    static SAVED: OnceLock<Option<Choice>> = OnceLock::new();
    *SAVED.get_or_init(|| theme_in(read_settings(settings_file())))
}

/// What `ZCEL_APPEARANCE` asks for, if it names a theme.
fn env_office_theme() -> Option<Choice> {
    static ENV: OnceLock<Option<Choice>> = OnceLock::new();
    *ENV.get_or_init(|| {
        std::env::var("ZCEL_APPEARANCE")
            .ok()
            .and_then(|v| Choice::from_word(&v))
    })
}

/// The Office Theme picked from the menu in this run.
static THEME_SESSION: Mutex<Option<Choice>> = Mutex::new(None);

/// Which theme is in force, highest first: a pick from File > Office
/// Theme in this run, `ZCEL_APPEARANCE`, `office-theme` in
/// `settings.txt`, and "Use system setting".
fn resolve_theme(session: Option<Choice>, env: Option<Choice>, saved: Option<Choice>) -> Choice {
    session.or(env).or(saved).unwrap_or_default()
}

/// The Office Theme in force; see [`resolve_theme`].
pub fn office_theme() -> Choice {
    let session = *THEME_SESSION.lock().unwrap_or_else(|e| e.into_inner());
    resolve_theme(session, env_office_theme(), saved_office_theme())
}

/// Keeps `theme` as the Office Theme and puts it in force in every
/// window at once, over `ZCEL_APPEARANCE` for the rest of the run.
pub fn set_office_theme(theme: Choice, cx: &mut App) {
    write_setting(settings_file(), OFFICE_THEME, theme.word());
    *THEME_SESSION.lock().unwrap_or_else(|e| e.into_inner()) = Some(theme);
    cx.refresh_windows();
    // Deferred: the window whose menu made the pick is being updated
    // now, and could not have its own menu bar rebuilt until it is done.
    cx.defer(super::refresh_menus);
}

/// File > Office Theme: Excel's "Use system setting", White and Black,
/// the one in force marked. Under a contrast theme of the system the
/// choice is kept but not drawn, as in Excel.
pub fn office_theme_menu() -> MenuItem {
    let chosen = office_theme();
    let mark = |on: bool| if on { "✓ " } else { "" };
    let items = [
        ("Use system setting", Choice::System),
        ("White", Choice::Light),
        ("Black", Choice::Dark),
    ]
    .into_iter()
    .map(|(name, theme)| {
        MenuItem::action(
            format!("{}{name}", mark(chosen == theme)),
            SetOfficeTheme { theme },
        )
    })
    .collect();
    MenuItem::submenu(Menu {
        disabled: false,
        name: "Office Theme".into(),
        items,
    })
}

const USER_NAME: &str = "user-name";

/// The user name a settings file has, `None` for the system's account.
fn user_name_in(settings: Vec<(String, String)>) -> Option<String> {
    let last = settings.into_iter().rev().find(|(k, _)| k == USER_NAME);
    last.map(|(_, v)| v).filter(|v| !v.is_empty())
}

/// The user name set in Options, `None` when it is the system's account.
/// Tests have the account's, whatever the settings of the machine say.
pub fn user_name() -> Option<String> {
    if cfg!(test) {
        return None;
    }
    user_name_in(read_settings(settings_file()))
}

/// Options > General > User name: who new workbooks, notes and comments
/// are by from now on. An empty name is the system's account again.
pub fn set_user_name(name: &str) {
    let name = name.trim();
    if cfg!(not(test)) {
        write_setting(settings_file(), USER_NAME, name);
    }
    crate::state::set_user_name((!name.is_empty()).then(|| name.to_owned()));
}

const AUTORECOVER: &str = "autorecover";
const AUTORECOVER_MINUTES: &str = "autorecover-minutes";

/// Whether unsaved changes are written to a recovery copy, and how
/// often. Every minute unless the settings say otherwise, as zcel did
/// before it was a setting (Excel's own default is 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutoRecover {
    pub on: bool,
    pub minutes: u32,
}

impl Default for AutoRecover {
    fn default() -> Self {
        Self {
            on: true,
            minutes: 1,
        }
    }
}

fn autorecover_in(settings: Vec<(String, String)>) -> AutoRecover {
    let mut found = AutoRecover::default();
    for (key, value) in settings {
        match key.as_str() {
            AUTORECOVER => match value.to_ascii_lowercase().as_str() {
                "on" => found.on = true,
                "off" => found.on = false,
                _ => {}
            },
            AUTORECOVER_MINUTES => {
                if let Some(minutes) = value.parse().ok().filter(|m| (1..=120).contains(m)) {
                    found.minutes = minutes;
                }
            }
            _ => {}
        }
    }
    found
}

/// AutoRecover as the settings have it. Tests have the default,
/// whatever the settings of the machine say.
pub fn autorecover() -> AutoRecover {
    if cfg!(test) {
        return AutoRecover::default();
    }
    autorecover_in(read_settings(settings_file()))
}

/// Keeps AutoRecover as chosen in Options; the windows open take it up
/// at their next turn.
pub fn set_autorecover(to: AutoRecover) {
    if cfg!(not(test)) {
        let file = settings_file();
        write_setting(file.clone(), AUTORECOVER, if to.on { "on" } else { "off" });
        write_setting(file, AUTORECOVER_MINUTES, &to.minutes.to_string());
    }
}

/// How long to wait between recovery copies, and whether to write one
/// then: the environment's seconds if it gives any, else the setting.
pub(super) fn resolve_autosave(
    env: Option<u64>,
    setting: AutoRecover,
) -> (std::time::Duration, bool) {
    match env {
        Some(seconds) => (std::time::Duration::from_secs(seconds), true),
        None => (
            std::time::Duration::from_secs(u64::from(setting.minutes) * 60),
            setting.on,
        ),
    }
}

const ERROR_CHECKING: &str = "error-checking";
const ERROR_CHECKS_OFF: &str = "error-checks-off";

/// The word for a rule in the settings: the one a file has for it.
fn error_check_word(check: ErrorCheck) -> &'static str {
    check.file_attribute().unwrap_or("misleadingFormat")
}

fn error_checks_in(settings: Vec<(String, String)>) -> ErrorCheckOptions {
    let mut found = ErrorCheckOptions::default();
    for (key, value) in settings {
        match key.as_str() {
            ERROR_CHECKING => match value.to_ascii_lowercase().as_str() {
                "on" => found.background = true,
                "off" => found.background = false,
                _ => {}
            },
            ERROR_CHECKS_OFF => {
                let off: Vec<&str> = value.split(',').map(str::trim).collect();
                for check in ErrorCheck::ALL {
                    let word = error_check_word(check);
                    found.set(check, !off.iter().any(|w| w.eq_ignore_ascii_case(word)));
                }
            }
            _ => {}
        }
    }
    found
}

/// The rules switched off, as their setting has them.
fn error_checks_off(options: &ErrorCheckOptions) -> String {
    ErrorCheck::ALL
        .into_iter()
        .filter(|check| !options.checks(*check))
        .map(error_check_word)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Error checking as the settings have it. Tests have the default,
/// whatever the settings of the machine say.
pub fn error_checks() -> ErrorCheckOptions {
    if cfg!(test) {
        return ErrorCheckOptions::default();
    }
    error_checks_in(read_settings(settings_file()))
}

/// Keeps error checking as chosen in Options, and puts it in force in
/// the other windows; the one with the dialog has it already.
pub fn set_error_checks(options: ErrorCheckOptions, cx: &mut App) {
    if cfg!(not(test)) {
        let file = settings_file();
        let on = if options.background { "on" } else { "off" };
        write_setting(file.clone(), ERROR_CHECKING, on);
        write_setting(file, ERROR_CHECKS_OFF, &error_checks_off(&options));
    }
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<super::Workbook>() {
            let _ = handle.update(cx, |wb, _, cx| {
                wb.state.set_error_options(options);
                cx.notify();
            });
        }
    }
}

/// "Use GetPivotData functions for PivotTable references".
const PIVOT_FORMULAS: &str = "getpivotdata";

fn pivot_formulas_in(settings: Vec<(String, String)>) -> bool {
    let chosen = settings
        .into_iter()
        .rev()
        .find(|(k, _)| k == PIVOT_FORMULAS);
    chosen.is_none_or(|(_, v)| !v.eq_ignore_ascii_case("off"))
}

/// Whether a PivotTable's value clicked in a formula is written as
/// GETPIVOTDATA, as the settings have it; tests have the default.
pub fn pivot_formulas() -> bool {
    cfg!(test) || pivot_formulas_in(read_settings(settings_file()))
}

/// Keeps that choice, and puts it in force in the other windows; the one
/// it is made in has it already.
pub fn set_pivot_formulas(on: bool, cx: &mut App) {
    if cfg!(not(test)) {
        let word = if on { "on" } else { "off" };
        write_setting(settings_file(), PIVOT_FORMULAS, word);
    }
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<super::Workbook>() {
            let _ = handle.update(cx, |wb, _, cx| {
                wb.state.set_pivot_formulas(on);
                cx.notify();
            });
        }
    }
}

/// The buttons at cells pasted and filled, and at cells inserted.
const PASTE_BUTTON: &str = "paste-options-button";
const INSERT_BUTTON: &str = "insert-options-button";

fn helper_buttons_in(settings: &[(String, String)]) -> (bool, bool) {
    let on = |key: &str| {
        let chosen = settings.iter().rev().find(|(k, _)| k == key);
        chosen.is_none_or(|(_, v)| !v.eq_ignore_ascii_case("off"))
    };
    (on(PASTE_BUTTON), on(INSERT_BUTTON))
}

/// Whether the Paste Options (and AutoFill Options) and the Insert Options
/// buttons come up, as the settings have it; tests have them.
pub(super) fn helper_buttons() -> (bool, bool) {
    if cfg!(test) {
        return (true, true);
    }
    helper_buttons_in(&read_settings(settings_file()))
}

/// Keeps that choice, and puts it in force in the other windows; the one
/// it is made in has it already.
pub(super) fn set_helper_buttons((paste, insert): (bool, bool), cx: &mut App) {
    if cfg!(not(test)) {
        for (key, on) in [(PASTE_BUTTON, paste), (INSERT_BUTTON, insert)] {
            write_setting(settings_file(), key, if on { "on" } else { "off" });
        }
    }
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<super::Workbook>() {
            let _ = handle.update(cx, |wb, _, cx| {
                (wb.helpers.paste, wb.helpers.insert) = (paste, insert);
                cx.notify();
            });
        }
    }
}

const QUICK_ANALYSIS_BUTTON: &str = "quick-analysis-button";

/// Whether the button of Quick Analysis comes up at cells selected, as it
/// does unless the settings say not to; in tests it does.
pub(super) fn quick_analysis_button() -> bool {
    let settings = match cfg!(test) {
        true => Vec::new(),
        false => read_settings(settings_file()),
    };
    quick_analysis_button_in(&settings)
}

fn quick_analysis_button_in(settings: &[(String, String)]) -> bool {
    let mut chosen = settings.iter().rev();
    let chosen = chosen.find(|(k, _)| k == QUICK_ANALYSIS_BUTTON);
    chosen.is_none_or(|(_, v)| !v.eq_ignore_ascii_case("off"))
}

/// Keeps that choice, and puts it in force in the other windows.
pub(super) fn set_quick_analysis_button(on: bool, cx: &mut App) {
    if cfg!(not(test)) {
        let value = if on { "on" } else { "off" };
        write_setting(settings_file(), QUICK_ANALYSIS_BUTTON, value);
    }
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<super::Workbook>() {
            let _ = handle.update(cx, |wb, _, cx| {
                wb.quick.button = on;
                cx.notify();
            });
        }
    }
}

const FORMULA_BAR: &str = "formula-bar";

/// Whether the settings show the formula bar, as they do unless told not
/// to.
fn formula_bar_in(settings: Vec<(String, String)>) -> bool {
    settings
        .into_iter()
        .rev()
        .find(|(k, _)| k == FORMULA_BAR)
        .is_none_or(|(_, v)| !v.eq_ignore_ascii_case("off"))
}

/// Whether the formula bar shows. Tests have it, whatever the settings of
/// the machine say.
pub fn formula_bar() -> bool {
    cfg!(test) || formula_bar_in(read_settings(settings_file()))
}

/// Keeps whether the formula bar shows, and has the other windows show
/// it or not; the one that asked has it so already.
pub fn set_formula_bar(show: bool, cx: &mut App) {
    if cfg!(not(test)) {
        write_setting(
            settings_file(),
            FORMULA_BAR,
            if show { "on" } else { "off" },
        );
    }
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<super::Workbook>() {
            let _ = handle.update(cx, |wb, _, cx| {
                wb.formula_bar.shown = show;
                cx.notify();
            });
        }
    }
}

const STATUS_BAR: &str = "status-bar";

/// The statistics the settings have the status bar show, in its order;
/// Average, Count and Sum unless they say otherwise.
fn status_stats_in(settings: Vec<(String, String)>) -> Vec<Stat> {
    let Some((_, value)) = settings.into_iter().rev().find(|(k, _)| k == STATUS_BAR) else {
        return Stat::DEFAULT.to_vec();
    };
    let words: Vec<&str> = value.split(',').map(str::trim).collect();
    let shown = |stat: &Stat| words.iter().any(|w| w.eq_ignore_ascii_case(stat.word()));
    Stat::ALL.into_iter().filter(shown).collect()
}

/// The setting [`status_stats_in`] reads.
fn status_stats_value(stats: &[Stat]) -> String {
    if stats.is_empty() {
        return "none".to_owned();
    }
    let words: Vec<&str> = stats.iter().map(|s| s.word()).collect();
    words.join(", ")
}

/// The statistics the status bar shows. Tests have the default, whatever
/// the settings of the machine say.
pub fn status_stats() -> Vec<Stat> {
    if cfg!(test) {
        return Stat::DEFAULT.to_vec();
    }
    status_stats_in(read_settings(settings_file()))
}

/// Keeps the statistics the status bar shows, and has the other windows
/// show them; the one that asked does already.
pub fn set_status_stats(stats: &[Stat], cx: &mut App) {
    if cfg!(not(test)) {
        write_setting(settings_file(), STATUS_BAR, &status_stats_value(stats));
    }
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<super::Workbook>() {
            let _ = handle.update(cx, |wb, _, cx| {
                wb.stats_shown = stats.to_vec();
                cx.notify();
            });
        }
    }
}

const CUSTOM_LISTS: &str = "custom-lists";
const RECENT_FUNCTIONS: &str = "recent-functions";

/// The user's custom lists as one setting's value: the entries of a
/// list separated by commas, the lists by semicolons; a comma, a
/// semicolon or a backslash inside an entry has a backslash before it.
pub(super) fn format_custom_lists(lists: &[Vec<String>]) -> String {
    let entry = |e: &String| {
        let mut out = String::new();
        for c in e.chars() {
            if matches!(c, ',' | ';' | '\\') {
                out.push('\\');
            }
            out.push(c);
        }
        out
    };
    lists
        .iter()
        .map(|list| list.iter().map(entry).collect::<Vec<_>>().join(", "))
        .collect::<Vec<_>>()
        .join("; ")
}

/// The lists [`format_custom_lists`] wrote. Empty entries and empty
/// lists are dropped.
pub(super) fn parse_custom_lists(value: &str) -> Vec<Vec<String>> {
    let mut lists = vec![vec![String::new()]];
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        let list = lists.last_mut().expect("never empty");
        match c {
            '\\' => {
                if let Some(next) = chars.next() {
                    list.last_mut().expect("never empty").push(next);
                }
            }
            ',' => list.push(String::new()),
            ';' => lists.push(vec![String::new()]),
            c => list.last_mut().expect("never empty").push(c),
        }
    }
    lists
        .into_iter()
        .map(|list| {
            list.into_iter()
                .map(|e| e.trim().to_owned())
                .filter(|e| !e.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|list| !list.is_empty())
        .collect()
}

/// The user's own custom lists (Custom Lists dialog), which fills and
/// sorts step through after the days and months. Tests have none,
/// whatever the settings of the machine say.
pub fn custom_lists() -> Vec<Vec<String>> {
    if cfg!(test) {
        return Vec::new();
    }
    read_settings(settings_file())
        .into_iter()
        .rev()
        .find(|(k, _)| k == CUSTOM_LISTS)
        .map(|(_, v)| parse_custom_lists(&v))
        .unwrap_or_default()
}

/// The functions used last, the latest first, for Insert Function and
/// Recently Used; at first the ten Excel starts with. Tests have those,
/// whatever the settings of the machine say.
pub fn recent_functions() -> Vec<String> {
    let kept = if cfg!(test) {
        None
    } else {
        read_settings(settings_file())
            .into_iter()
            .rev()
            .find(|(k, _)| k == RECENT_FUNCTIONS)
            .map(|(_, v)| v)
    };
    kept.as_deref()
        .unwrap_or("SUM, AVERAGE, IF, HYPERLINK, COUNT, MAX, SIN, SUMIF, PMT, STDEV")
        .split(',')
        .map(|name| name.trim().to_owned())
        .filter(|name| zcel_core::formula::function_info(name).is_some())
        .collect()
}

/// Keeps the functions used last.
pub fn set_recent_functions(names: &[String]) {
    if cfg!(not(test)) {
        write_setting(settings_file(), RECENT_FUNCTIONS, &names.join(", "));
    }
}

const RECENT_SYMBOLS: &str = "recent-symbols";

/// The symbols inserted last, as the Symbol dialog writes them. Tests have
/// none.
pub fn recent_symbols() -> Option<String> {
    if cfg!(test) {
        return None;
    }
    let settings = read_settings(settings_file()).into_iter().rev();
    let mut kept = settings.filter(|(k, _)| k == RECENT_SYMBOLS);
    kept.next().map(|(_, v)| v)
}

/// Keeps the symbols inserted last.
pub fn set_recent_symbols(symbols: &str) {
    if cfg!(not(test)) {
        write_setting(settings_file(), RECENT_SYMBOLS, symbols);
    }
}

const AUTOCORRECT_OFF: &str = "autocorrect-off";
const AUTOCORRECT_ADDED: &str = "autocorrect-added";
const AUTOCORRECT_REMOVED: &str = "autocorrect-removed";

/// What AutoCorrect does, each by the name the settings know it by.
fn autocorrect_flags(o: &mut AutoCorrect) -> [(&'static str, &mut bool); 8] {
    [
        ("two-capitals", &mut o.two_capitals),
        ("sentences", &mut o.sentences),
        ("days", &mut o.days),
        ("replace", &mut o.replace),
        ("links", &mut o.links),
        ("grow-tables", &mut o.grow_tables),
        ("fill-columns", &mut o.fill_columns),
        ("extend-lists", &mut o.extend),
    ]
}

fn autocorrect_in(settings: Vec<(String, String)>) -> AutoCorrect {
    let lists = |key: &str| {
        let set = settings.iter().rev().find(|(k, _)| k == key);
        set.map(|(_, v)| parse_custom_lists(v)).unwrap_or_default()
    };
    let mut options = AutoCorrect::default();
    let off = lists(AUTOCORRECT_OFF).concat();
    for (name, flag) in autocorrect_flags(&mut options) {
        *flag = !off.iter().any(|o| o == name);
    }
    let removed = lists(AUTOCORRECT_REMOVED).concat();
    options.entries.retain(|(from, _)| !removed.contains(from));
    for entry in lists(AUTOCORRECT_ADDED) {
        if let [from, to] = entry.as_slice() {
            options.entries.retain(|(f, _)| f != from);
            options.entries.push((from.clone(), to.clone()));
        }
    }
    options
}

/// The settings that say what differs from zcel's own list and choices.
fn autocorrect_settings(options: &AutoCorrect) -> [(&'static str, String); 3] {
    let own = AutoCorrect::own_entries();
    let off: Vec<String> = autocorrect_flags(&mut options.clone())
        .into_iter()
        .filter(|(_, on)| !**on)
        .map(|(name, _)| name.to_owned())
        .collect();
    let added: Vec<Vec<String>> = options
        .entries
        .iter()
        .filter(|e| !own.contains(e))
        .map(|(from, to)| vec![from.clone(), to.clone()])
        .collect();
    let removed: Vec<String> = own
        .into_iter()
        .map(|(from, _)| from)
        .filter(|from| !options.entries.iter().any(|(f, _)| f == from))
        .collect();
    [
        (AUTOCORRECT_OFF, off.join(", ")),
        (AUTOCORRECT_ADDED, format_custom_lists(&added)),
        (AUTOCORRECT_REMOVED, format_custom_lists(&[removed])),
    ]
}

/// What is corrected while typing. Tests have what zcel starts with,
/// whatever the settings of the machine say.
pub fn autocorrect() -> AutoCorrect {
    if cfg!(test) {
        return AutoCorrect::default();
    }
    autocorrect_in(read_settings(settings_file()))
}

pub fn set_autocorrect(options: &AutoCorrect) {
    if cfg!(not(test)) {
        for (key, value) in autocorrect_settings(options) {
            write_setting(settings_file(), key, &value);
        }
    }
}

const SPELLING_OFF: &str = "spelling-off";
const SPELLING_LANGUAGE: &str = "spelling-language";

fn spelling_flags(o: &mut SpellingOptions) -> [(&'static str, &mut bool); 5] {
    [
        ("ignore-uppercase", &mut o.ignore_uppercase),
        ("ignore-numbers", &mut o.ignore_numbers),
        ("ignore-addresses", &mut o.ignore_addresses),
        ("repeated-words", &mut o.flag_repeated),
        ("custom-suggestions", &mut o.main_only),
    ]
}

/// Whether a flag's name in `spelling-off` means it is set: that of the
/// one Excel has the other way round, "Suggest from main dictionary only".
fn off_value(name: &str) -> bool {
    name == "custom-suggestions"
}

fn spelling_in(settings: Vec<(String, String)>) -> SpellingChoices {
    let last = |key: &str| settings.iter().rev().find(|(k, _)| k == key);
    let mut choices = SpellingChoices::default();
    if let Some((_, off)) = last(SPELLING_OFF) {
        let off: Vec<&str> = off.split(',').map(str::trim).collect();
        for (name, flag) in spelling_flags(&mut choices.options) {
            *flag = off.contains(&name) == off_value(name);
        }
    }
    if let Some((_, language)) = last(SPELLING_LANGUAGE) {
        choices.language.clone_from(language);
    }
    choices
}

fn spelling_settings(choices: &SpellingChoices) -> [(&'static str, String); 2] {
    let off: Vec<&str> = spelling_flags(&mut choices.options.clone())
        .into_iter()
        .filter(|(name, flag)| **flag == off_value(name))
        .map(|(name, _)| name)
        .collect();
    [
        (SPELLING_OFF, off.join(", ")),
        (SPELLING_LANGUAGE, choices.language.clone()),
    ]
}

/// How words are checked. Tests have what zcel starts with, whatever the
/// settings of the machine say.
pub(super) fn spelling() -> SpellingChoices {
    if cfg!(test) {
        return SpellingChoices::default();
    }
    spelling_in(read_settings(settings_file()))
}

pub(super) fn set_spelling(choices: &SpellingChoices) {
    if cfg!(not(test)) {
        for (key, value) in spelling_settings(choices) {
            write_setting(settings_file(), key, &value);
        }
    }
}

/// Keeps the user's custom lists.
pub fn set_custom_lists(lists: &[Vec<String>]) {
    if cfg!(not(test)) {
        write_setting(settings_file(), CUSTOM_LISTS, &format_custom_lists(lists));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_checking_reads_back_as_it_was_kept() {
        assert_eq!(error_checks_in(Vec::new()), ErrorCheckOptions::default());
        assert!(pivot_formulas_in(Vec::new()));
        assert!(!pivot_formulas_in(parse_settings("getpivotdata = off")));
        assert_eq!(helper_buttons_in(&[]), (true, true));
        let off = parse_settings("paste-options-button = off\ninsert-options-button = on");
        assert_eq!(helper_buttons_in(&off), (false, true));
        assert!(quick_analysis_button_in(&off));
        let off = parse_settings("quick-analysis-button = off");
        assert!(!quick_analysis_button_in(&off));
        let mut options = ErrorCheckOptions::default();
        options.background = false;
        options.set(ErrorCheck::EmptyCellReference, true);
        options.set(ErrorCheck::NumberAsText, false);
        options.set(ErrorCheck::MisleadingFormat, false);
        let text = format!(
            "{ERROR_CHECKING} = off\n{ERROR_CHECKS_OFF} = {}\n",
            error_checks_off(&options)
        );
        assert_eq!(error_checks_in(parse_settings(&text)), options, "{text}");
        // Every rule on leaves nothing after the sign.
        for check in ErrorCheck::ALL {
            options.set(check, true);
        }
        let text = format!("{ERROR_CHECKS_OFF} = {}\n", error_checks_off(&options));
        assert_eq!(
            error_checks_off(&error_checks_in(parse_settings(&text))),
            ""
        );
    }

    #[test]
    fn autocorrect_reads_back_as_it_was_kept() {
        assert_eq!(autocorrect_in(Vec::new()), AutoCorrect::default());
        let mut options = AutoCorrect {
            days: false,
            extend: false,
            ..AutoCorrect::default()
        };
        // One word taken out, one replaced by something else, one added.
        options.entries.retain(|(f, _)| f != "teh" && f != "(r)");
        options.entries.push(("(r)".into(), "a, b; c".into()));
        options.entries.push(("zc".into(), "zcel".into()));
        let text: String = autocorrect_settings(&options)
            .iter()
            .map(|(k, v)| format!("{k} = {v}\n"))
            .collect();
        assert_eq!(autocorrect_in(parse_settings(&text)), options, "{text}");
    }

    #[test]
    fn spelling_reads_back_as_it_was_kept() {
        assert_eq!(spelling_in(Vec::new()), SpellingChoices::default());
        let choices = SpellingChoices {
            options: SpellingOptions {
                ignore_numbers: false,
                flag_repeated: false,
                main_only: true,
                ..SpellingOptions::default()
            },
            language: "en_GB".into(),
        };
        for choices in [choices, SpellingChoices::default()] {
            let text: String = spelling_settings(&choices)
                .iter()
                .map(|(k, v)| format!("{k} = {v}\n"))
                .collect();
            assert_eq!(spelling_in(parse_settings(&text)), choices, "{text}");
        }
    }

    #[test]
    fn the_status_bars_statistics_round_trip_through_one_setting() {
        assert_eq!(status_stats_in(Vec::new()), Stat::DEFAULT);
        for shown in [&Stat::ALL[..], &[Stat::NumericalCount, Stat::Max], &[]] {
            let text = format!("status-bar = {}", status_stats_value(shown));
            assert_eq!(status_stats_in(parse_settings(&text)), shown, "{text}");
        }
        // In the bar's order, past words it does not know.
        let read = status_stats_in(parse_settings("status-bar = Sum, median, minimum"));
        assert_eq!(read, [Stat::Min, Stat::Sum]);
    }

    #[test]
    fn the_formula_bar_shows_unless_the_settings_hide_it() {
        assert!(formula_bar_in(Vec::new()));
        assert!(formula_bar_in(parse_settings("formula-bar = on")));
        assert!(!formula_bar_in(parse_settings("formula-bar = Off")));
    }

    #[test]
    fn custom_lists_round_trip_through_one_setting() {
        let lists = vec![
            vec!["North".to_owned(), "South".to_owned()],
            vec!["a, b".to_owned(), "c; d".to_owned(), "e\\f".to_owned()],
        ];
        let value = format_custom_lists(&lists);
        assert_eq!(value, "North, South; a\\, b, c\\; d, e\\\\f");
        assert_eq!(parse_custom_lists(&value), lists);
        assert_eq!(parse_custom_lists(" x ,, y ;; "), [["x", "y"]]);
    }

    #[test]
    fn the_office_theme_round_trips_through_the_file() {
        let dir = crate::test_folder::Folder::new("theme");
        let file = || Some(dir.join("settings.txt"));
        assert_eq!(theme_in(read_settings(file())), None);
        write_setting(file(), FORMULA_LANGUAGE, "de-DE");
        for theme in [Choice::Dark, Choice::Light, Choice::System] {
            write_setting(file(), OFFICE_THEME, theme.word());
            assert_eq!(theme_in(read_settings(file())), Some(theme));
        }
        assert_eq!(chosen_in(read_settings(file())), Some(FormulaLocale::DeDe));
        let text = std::fs::read_to_string(dir.join("settings.txt")).unwrap();
        assert_eq!(text, "formula-language = de-DE\noffice-theme = system\n");
        // Contrast and unknown words are not settings.
        for word in ["contrast", "blue"] {
            write_setting(file(), OFFICE_THEME, word);
            assert_eq!(theme_in(read_settings(file())), None);
        }
    }

    #[test]
    fn a_theme_picked_beats_the_environment_which_beats_the_file() {
        use Choice::{Contrast, Dark, Light, System};
        assert_eq!(resolve_theme(None, None, None), System);
        assert_eq!(resolve_theme(None, None, Some(Dark)), Dark);
        assert_eq!(resolve_theme(None, Some(Light), Some(Dark)), Light);
        assert_eq!(resolve_theme(None, Some(Contrast), Some(Dark)), Contrast);
        assert_eq!(resolve_theme(Some(System), Some(Light), Some(Dark)), System);
    }

    #[test]
    fn the_menu_offers_excels_three_and_marks_the_one_in_force() {
        let MenuItem::Submenu(menu) = office_theme_menu() else {
            panic!("a submenu");
        };
        assert_eq!(menu.name.as_ref(), "Office Theme");
        let names: Vec<String> = menu
            .items
            .iter()
            .map(|i| match i {
                MenuItem::Action { name, .. } => name.to_string(),
                _ => String::new(),
            })
            .collect();
        assert_eq!(names.len(), 3);
        assert_eq!(names.iter().filter(|n| n.starts_with('✓')).count(), 1);
        for (name, word) in names.iter().zip(["Use system setting", "White", "Black"]) {
            assert!(name.ends_with(word), "{name}");
        }
    }

    #[test]
    fn the_setting_round_trips_through_the_file() {
        // The folder zcel keeps the file in is made when a setting is.
        let folder = crate::test_folder::Folder::new("settings");
        let dir = folder.join("zcel");
        let file = || Some(dir.join("settings.txt"));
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

    #[test]
    fn autorecover_round_trips_and_defaults_to_every_minute() {
        let dir = crate::test_folder::Folder::new("autorecover");
        let file = || Some(dir.join("settings.txt"));
        assert_eq!(
            autorecover_in(read_settings(file())),
            AutoRecover {
                on: true,
                minutes: 1
            }
        );
        write_setting(file(), AUTORECOVER, "off");
        write_setting(file(), AUTORECOVER_MINUTES, "10");
        assert_eq!(
            autorecover_in(read_settings(file())),
            AutoRecover {
                on: false,
                minutes: 10
            }
        );
        // Minutes out of Excel's bounds and other words are not settings.
        write_setting(file(), AUTORECOVER_MINUTES, "0");
        write_setting(file(), AUTORECOVER, "maybe");
        assert_eq!(
            autorecover_in(read_settings(file())),
            AutoRecover::default()
        );
    }

    #[test]
    fn the_environments_seconds_beat_the_autorecover_setting() {
        use std::time::Duration;
        let off = AutoRecover {
            on: false,
            minutes: 10,
        };
        assert_eq!(
            resolve_autosave(None, off),
            (Duration::from_secs(600), false)
        );
        assert_eq!(
            resolve_autosave(Some(5), off),
            (Duration::from_secs(5), true)
        );
        assert_eq!(
            resolve_autosave(None, AutoRecover::default()),
            (Duration::from_secs(60), true)
        );
    }

    #[test]
    fn a_hand_edited_file_keeps_its_other_settings() {
        // A comment saved in the system's code page is no UTF-8, and
        // Notepad may start the file with a byte order mark.
        let text: &[u8] =
            b"\xEF\xBB\xBFribbon = tabs-only\r\n# caf\xE9\r\nautorecover = off\r\nautorecover-minutes = 7\r\n";
        let read = parse_settings(&decode(text));
        assert_eq!(ribbon_mode_in(read.clone()), Mode::TabsOnly);
        assert_eq!(
            autorecover_in(read),
            AutoRecover {
                on: false,
                minutes: 7
            }
        );
        // Setting one replaces its line and keeps every other byte.
        let out = with_setting_in(text, AUTORECOVER, "on");
        assert_eq!(
            out,
            b"\xEF\xBB\xBFribbon = tabs-only\r\n# caf\xE9\r\nautorecover = on\r\nautorecover-minutes = 7\r\n"
        );
        // The first line's key is found past the mark, not set twice.
        let out = with_setting_in(text, RIBBON, "always");
        assert!(out.starts_with(b"\xEF\xBB\xBFribbon = always\r\n# caf\xE9"));
        assert_eq!(
            parse_settings(&decode(&out))
                .iter()
                .filter(|(k, _)| k == RIBBON)
                .count(),
            1
        );
    }

    #[test]
    fn a_file_is_kept_or_left_alone_when_a_setting_is_written() {
        let dir = crate::test_folder::Folder::new("unreadable");
        // A folder where the file would be: reading it fails, and so
        // must writing over it.
        let file = dir.join("settings.txt");
        std::fs::create_dir_all(&file).unwrap();
        write_setting(Some(file.clone()), AUTORECOVER, "off");
        assert!(file.is_dir());
        // One that is no UTF-8 is read and kept.
        let latin = dir.join("latin.txt");
        std::fs::write(&latin, b"# caf\xE9\nribbon = tabs-only\n").unwrap();
        write_setting(Some(latin.clone()), AUTORECOVER, "off");
        assert_eq!(
            std::fs::read(&latin).unwrap(),
            b"# caf\xE9\nribbon = tabs-only\nautorecover = off\n"
        );
        // A file that is not there yet is made.
        let other = dir.join("other.txt");
        write_setting(Some(other.clone()), AUTORECOVER, "off");
        assert_eq!(
            std::fs::read_to_string(&other).unwrap(),
            "autorecover = off\n"
        );
    }

    #[test]
    fn the_user_name_is_the_last_one_set_and_none_when_empty() {
        let name = |text: &str| user_name_in(parse_settings(text));
        assert_eq!(name("ribbon = always"), None);
        assert_eq!(name("user-name = Jo Doe\n").as_deref(), Some("Jo Doe"));
        assert_eq!(name("user-name = Jo\nuser-name =\n"), None);
    }
}
