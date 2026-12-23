//! KeyTips: the letters Alt shows on the ribbon, and what typing them
//! does. Alt alone shows a badge on File, the Quick Access buttons and
//! every tab; a tab's letters select it and show the badges of its
//! commands; a folded group's letters open it and show those of the
//! commands inside. This is the state of that, free of the window: the
//! view says which badges the level has ([`Tip`]) and acts on what a key
//! chose ([`Outcome`]).
//!
//! The rules are Excel's, read from Excel 365 for Windows
//! (`docs/design-ribbon.md`, "KeyTips, as built").

use gpui::Action;

use crate::workbook as wb;
use crate::workbook::ribbon_actions as ra;

/// What the badges are on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// File, the Quick Access buttons and the tabs.
    Tabs,
    /// The commands of the selected tab, and its folded groups.
    Commands,
    /// The commands in the popup of the folded group with this id.
    Popup(&'static str),
}

/// One badge: the keys that choose it, what it is on, and whether that
/// can be chosen now. A badge on something disabled is drawn dimmed and
/// its keys do nothing.
#[derive(Debug, Clone, PartialEq)]
pub struct Tip<T> {
    pub keys: &'static str,
    pub target: T,
    pub enabled: bool,
}

/// A key as KeyTips take it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A letter or a digit.
    Char(char),
    Escape,
    /// An arrow or Tab: the badges go and the key moves along the ribbon.
    Move,
    /// Anything else, which KeyTips swallow.
    Other,
}

/// What a key did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome<T> {
    /// The key was taken and the badges stay, perhaps fewer of them.
    Handled,
    /// The keys typed chose this. The view acts on it and then says
    /// where the badges are now ([`KeyTips::enter`]) or drops them.
    Press(T),
    /// Escape went back to this level.
    Back(Level),
    /// Escape at the tabs: the badges go and the grid has the keyboard.
    Closed,
    /// The badges go and the key is given to the ribbon's own keys.
    Navigate,
}

/// KeyTip mode: where the badges are, and what has been typed of a
/// KeyTip of several keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyTips {
    level: Level,
    typed: String,
}

impl Default for KeyTips {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyTips {
    /// Alt alone: the badges of the tabs.
    pub fn new() -> Self {
        Self::at(Level::Tabs)
    }

    pub fn at(level: Level) -> Self {
        Self {
            level,
            typed: String::new(),
        }
    }

    pub fn level(&self) -> Level {
        self.level
    }

    /// The keys typed so far of a KeyTip of several.
    #[cfg(test)]
    pub fn typed(&self) -> &str {
        &self.typed
    }

    /// The badges move to `level`: a tab was chosen, or a folded group
    /// opened.
    pub fn enter(&mut self, level: Level) {
        self.level = level;
        self.typed.clear();
    }

    /// Whether the badge with `keys` is drawn: all are until a key is
    /// typed, then those that start with what was typed.
    pub fn shows(&self, keys: &str) -> bool {
        !keys.is_empty() && keys.starts_with(self.typed.as_str())
    }

    /// What `key` does, given the badges of the level.
    pub fn key<T: Copy>(&mut self, key: Key, tips: &[Tip<T>]) -> Outcome<T> {
        match key {
            Key::Char(c) => {
                let mut typed = self.typed.clone();
                typed.extend(c.to_uppercase());
                let mut live = tips
                    .iter()
                    .filter(|t| !t.keys.is_empty() && t.keys.starts_with(typed.as_str()))
                    .peekable();
                // A key no badge goes on with is swallowed.
                if live.peek().is_none() {
                    return Outcome::Handled;
                }
                // Of two badges with the same keys the first is chosen.
                match live.find(|t| t.keys == typed) {
                    Some(tip) if tip.enabled => {
                        self.typed.clear();
                        Outcome::Press(tip.target)
                    }
                    Some(_) => {
                        self.typed.clear();
                        Outcome::Handled
                    }
                    None => {
                        self.typed = typed;
                        Outcome::Handled
                    }
                }
            }
            Key::Escape => {
                // Part of a KeyTip typed: all the badges come back.
                if !self.typed.is_empty() {
                    self.typed.clear();
                    return Outcome::Back(self.level);
                }
                match self.level {
                    Level::Popup(_) => self.level = Level::Commands,
                    Level::Commands => self.level = Level::Tabs,
                    Level::Tabs => return Outcome::Closed,
                }
                Outcome::Back(self.level)
            }
            Key::Move => Outcome::Navigate,
            Key::Other => Outcome::Handled,
        }
    }
}

/// Builds the command a sequence runs.
pub type Command = fn() -> Box<dyn Action>;

/// The key sequences of Excel 2003's menus that Excel still takes after
/// Alt with the menu's letter: the keys after it, and the command they
/// run. (Excel shows a box, "Office access key: ALT, E,", and waits for
/// the rest.) Only sequences whose command zcel has are listed. Tried
/// in Excel 365: Alt+E, S; Alt+E, A, A; Alt+D, S; Alt+D, F, F; Alt+I,
/// R; Alt+O, E; Alt+T, O; Alt+V, Z.
/// The others are the same menus' keys, not tried.
pub const LEGACY: &[(char, &str, Command)] = &[
    ('E', "S", || Box::new(ra::PasteSpecialDialog)),
    ('E', "F", || Box::new(wb::Find)),
    ('E', "E", || Box::new(wb::Replace)),
    ('E', "G", || Box::new(wb::GoTo)),
    ('E', "AA", || Box::new(wb::ClearAll)),
    ('E', "AC", || Box::new(wb::ClearContents)),
    ('D', "S", || Box::new(ra::SortDialog)),
    ('D', "FF", || Box::new(wb::ToggleFilter)),
    ('D', "L", || Box::new(ra::ValidateData)),
    ('D', "P", || Box::new(ra::InsertPivotTable)),
    ('I', "R", || Box::new(wb::InsertRows)),
    ('I', "C", || Box::new(wb::InsertColumns)),
    ('I', "W", || Box::new(wb::InsertSheet)),
    ('I', "ND", || Box::new(ra::NameManager)),
    ('I', "I", || Box::new(ra::InsertHyperlink)),
    ('O', "E", || Box::new(ra::FormatCells)),
    ('O', "CW", || Box::new(ra::ColumnWidthDialog)),
    ('O', "RE", || Box::new(ra::RowHeightDialog)),
    ('V', "Z", || Box::new(ra::OpenZoom)),
    ('T', "PP", || Box::new(ra::ProtectSheet)),
    ('T', "O", || Box::new(ra::OpenOptions)),
];

/// A legacy sequence in progress: the menu's letter and the keys typed
/// after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Legacy {
    menu: char,
    typed: String,
}

/// What a key did to a legacy sequence.
#[derive(Clone, Copy)]
pub enum LegacyOutcome {
    /// More keys are awaited.
    Handled,
    /// The sequence is complete: this builds the command to run.
    Run(Command),
    /// No sequence goes on like this, or Escape: it is dropped.
    Closed,
}

impl Legacy {
    /// Alt with `letter`: a sequence begins if Excel 2003 had a menu
    /// with that letter that no tab of the ribbon took over.
    pub fn begin(letter: char) -> Option<Self> {
        let menu = letter.to_ascii_uppercase();
        LEGACY.iter().any(|(m, _, _)| *m == menu).then(|| Self {
            menu,
            typed: String::new(),
        })
    }

    /// What the box says: the keys so far, as Excel writes them.
    pub fn text(&self) -> String {
        let mut text = format!("Office access key: ALT, {},", self.menu);
        for c in self.typed.chars() {
            text.push_str(&format!(" {c},"));
        }
        text
    }

    pub fn key(&mut self, key: Key) -> LegacyOutcome {
        let Key::Char(c) = key else {
            return LegacyOutcome::Closed;
        };
        self.typed.extend(c.to_uppercase());
        let mut live = LEGACY
            .iter()
            .filter(|(m, keys, _)| *m == self.menu && keys.starts_with(self.typed.as_str()));
        match live.next() {
            None => LegacyOutcome::Closed,
            Some((_, keys, run)) if *keys == self.typed => LegacyOutcome::Run(*run),
            Some(_) => LegacyOutcome::Handled,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tips() -> Vec<Tip<&'static str>> {
        let tip = |keys, target, enabled| Tip {
            keys,
            target,
            enabled,
        };
        vec![
            tip("V", "paste", true),
            tip("1", "bold", true),
            tip("FP", "painter", false),
            tip("FF", "font", true),
            tip("FS", "size", true),
            tip("ZL", "clipboard", true),
            tip("", "no tip", true),
            tip("SP", "page setup", true),
            tip("SP", "scale to fit", true),
        ]
    }

    #[test]
    fn a_key_of_one_letter_is_chosen_at_once() {
        let mut k = KeyTips::at(Level::Commands);
        assert_eq!(k.key(Key::Char('1'), &tips()), Outcome::Press("bold"));
        assert_eq!(k.key(Key::Char('v'), &tips()), Outcome::Press("paste"));
        assert_eq!(k.level(), Level::Commands);
    }

    #[test]
    fn several_letters_narrow_the_badges_until_one_is_left() {
        let mut k = KeyTips::at(Level::Commands);
        assert!(k.shows("V") && k.shows("FP") && !k.shows(""));
        assert_eq!(k.key(Key::Char('f'), &tips()), Outcome::Handled);
        assert_eq!(k.typed(), "F");
        assert!(k.shows("FP") && k.shows("FF") && !k.shows("V") && !k.shows("ZL"));
        assert_eq!(k.key(Key::Char('s'), &tips()), Outcome::Press("size"));
        assert_eq!(k.typed(), "");
    }

    #[test]
    fn a_key_no_badge_has_is_swallowed_and_changes_nothing() {
        let mut k = KeyTips::at(Level::Commands);
        assert_eq!(k.key(Key::Char('q'), &tips()), Outcome::Handled);
        assert_eq!(k.key(Key::Char('f'), &tips()), Outcome::Handled);
        assert_eq!(k.key(Key::Char('q'), &tips()), Outcome::Handled);
        assert_eq!(k.typed(), "F", "what was typed stays");
        assert_eq!(k.key(Key::Other, &tips()), Outcome::Handled);
    }

    #[test]
    fn a_disabled_commands_keys_do_nothing() {
        let mut k = KeyTips::at(Level::Commands);
        k.key(Key::Char('f'), &tips());
        assert_eq!(k.key(Key::Char('p'), &tips()), Outcome::Handled);
        assert_eq!(k.typed(), "");
        assert_eq!(k.level(), Level::Commands);
    }

    #[test]
    fn of_two_badges_with_the_same_keys_the_first_is_chosen() {
        let mut k = KeyTips::at(Level::Commands);
        k.key(Key::Char('s'), &tips());
        assert_eq!(k.key(Key::Char('p'), &tips()), Outcome::Press("page setup"));
    }

    #[test]
    fn escape_steps_back_a_level_at_a_time() {
        let mut k = KeyTips::new();
        k.enter(Level::Commands);
        k.enter(Level::Popup("home.clipboard"));
        assert_eq!(
            k.key::<&str>(Key::Escape, &[]),
            Outcome::Back(Level::Commands)
        );
        // Part of a KeyTip typed: Escape brings all the badges back.
        k.key(Key::Char('f'), &tips());
        assert_eq!(
            k.key::<&str>(Key::Escape, &[]),
            Outcome::Back(Level::Commands)
        );
        assert_eq!(k.typed(), "");
        assert_eq!(k.key::<&str>(Key::Escape, &[]), Outcome::Back(Level::Tabs));
        assert_eq!(k.key::<&str>(Key::Escape, &[]), Outcome::Closed);
    }

    #[test]
    fn an_arrow_leaves_the_badges_for_the_ribbons_own_keys() {
        let mut k = KeyTips::new();
        assert_eq!(k.key(Key::Move, &tips()), Outcome::Navigate);
    }

    fn ran(outcome: LegacyOutcome) -> Option<&'static str> {
        match outcome {
            LegacyOutcome::Run(action) => Some(action().name()),
            LegacyOutcome::Handled => Some("more"),
            LegacyOutcome::Closed => None,
        }
    }

    #[test]
    fn a_legacy_sequence_runs_its_command_or_is_dropped() {
        assert!(Legacy::begin('h').is_none(), "H is Home's");
        let mut e = Legacy::begin('e').unwrap();
        assert_eq!(e.text(), "Office access key: ALT, E,");
        assert_eq!(ran(e.key(Key::Char('s'))), Some("zcel::PasteSpecialDialog"));
        let mut d = Legacy::begin('d').unwrap();
        assert_eq!(ran(d.key(Key::Char('f'))), Some("more"));
        assert_eq!(d.text(), "Office access key: ALT, D, F,");
        assert_eq!(ran(d.key(Key::Char('f'))), Some("zcel::ToggleFilter"));
        let mut d = Legacy::begin('d').unwrap();
        assert_eq!(ran(d.key(Key::Char('q'))), None);
        let mut d = Legacy::begin('d').unwrap();
        assert_eq!(ran(d.key(Key::Escape)), None);
    }

    #[test]
    fn no_legacy_sequence_begins_another_and_none_takes_a_tabs_letter() {
        for (i, (menu, keys, _)) in LEGACY.iter().enumerate() {
            for (j, (m, k, _)) in LEGACY.iter().enumerate() {
                assert!(
                    i == j || menu != m || !k.starts_with(keys),
                    "Alt+{menu}, {keys} begins {k}"
                );
            }
            let taken = crate::ribbon::content::TABS
                .iter()
                .any(|t| t.keytip.starts_with(*menu));
            assert!(!taken && *menu != 'F', "Alt+{menu} is a tab's");
        }
    }
}
