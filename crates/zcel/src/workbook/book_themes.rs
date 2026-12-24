//! The workbook's theme on the Page Layout tab: the Themes, Colors and
//! Fonts lists, each of Excel's built-in ones by name with the current
//! one ticked.

use gpui::{Action, Context, Div, InteractiveElement, MenuItem};
use zcel_core::theme::{COLOR_SETS, FONT_SETS, THEMES};

use super::Workbook;
use crate::ribbon::facts::Facts;
use crate::state::ThemeChoice;

/// Gives the workbook the built-in theme, colours or fonts of `choice`.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct ApplyTheme {
    pub choice: ThemeChoice,
}

fn item(label: &str, choice: ThemeChoice, facts: &Facts) -> MenuItem {
    MenuItem::Action {
        name: label.to_owned().into(),
        action: Box::new(ApplyTheme { choice }),
        os_action: None,
        checked: facts.theme.contains(&choice),
        disabled: false,
    }
}

/// The Themes list: Excel's themes that are installed with it.
pub fn themes_menu(facts: &Facts) -> Vec<MenuItem> {
    let themes = THEMES.iter().enumerate();
    themes
        .map(|(i, t)| item(t.label, ThemeChoice::Theme(i), facts))
        .collect()
}

/// The Colors list.
pub fn colors_menu(facts: &Facts) -> Vec<MenuItem> {
    let sets = COLOR_SETS.iter().enumerate();
    sets.map(|(i, s)| item(s.label, ThemeChoice::Colors(i), facts))
        .collect()
}

/// The Fonts list: each pair by its name and its heading and body fonts.
pub fn fonts_menu(facts: &Facts) -> Vec<MenuItem> {
    let sets = FONT_SETS.iter().enumerate();
    sets.map(|(i, s)| {
        let label = if s.major == s.minor {
            format!("{}: {}", s.label, s.major)
        } else {
            format!("{}: {}, {}", s.label, s.major, s.minor)
        };
        item(&label, ThemeChoice::Fonts(i), facts)
    })
    .collect()
}

impl Workbook {
    pub(super) fn theme_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, action: &ApplyTheme, _, cx| {
            let choice = action.choice;
            this.update(cx, |s| s.apply_theme_choice(choice));
        }))
    }
}
