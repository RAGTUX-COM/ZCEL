//! Menus drawn in the window: the popup a right-click opens on cells,
//! headers and sheet tabs, and on platforms without a system menu bar the
//! menu bar itself. Items are GPUI menu items, so the same definitions
//! serve the system menu bar on macOS.
//!
//! The keyboard works them as Windows menus do: Alt or F10 gives the bar
//! the keyboard, Alt and a menu's access letter opens it, the arrows move
//! along the bar and down a menu, Enter or an item's letter chooses it and
//! Escape closes a level at a time.

use std::rc::Rc;

use gpui::accesskit::{HasPopup, Role};
use gpui::{
    Action, AnyElement, Context, Div, FocusHandle, HighlightStyle, Keystroke, Menu, MenuItem,
    MouseButton, MouseDownEvent, OwnedMenu, OwnedMenuItem, Pixels, Point, SharedString, Stateful,
    StyledText, UnderlineStyle, Window, actions, anchored, canvas, deferred, div, point,
    prelude::*, px,
};

use super::a11y_shell::{Access, Press, on_expand, on_press};
use super::flyout::{self, ITEM_H, MENU_MIN_W, SEPARATOR_H};
use super::{Workbook, colors};
use crate::workbook::tokens::{self, TokenStyle};

actions!(
    zcel,
    [
        /// Alt or F10 on its own: the menu bar takes the keyboard, or lets
        /// it go.
        FocusMenuBar
    ]
);

/// Height of the in-window menu bar.
pub(super) const MENU_BAR_H: f32 = 26.;

/// A menu that is open: its items, where its top-left corner is, the
/// chain of submenus open under it (by item index at each level), the
/// item highlighted in the deepest level open, which title of the menu
/// bar it hangs from, if any, and which ribbon control opened it, if
/// one did, so that dropdown reads as expanded.
pub(super) struct OpenMenu {
    items: Vec<OwnedMenuItem>,
    position: Point<Pixels>,
    open_subs: Vec<usize>,
    selected: Option<usize>,
    bar_index: Option<usize>,
    owner: Option<&'static str>,
    /// Where the mini toolbar stands, when the menu is the cells' context
    /// menu.
    mini: Option<Point<Pixels>>,
}

impl OpenMenu {
    fn new(items: Vec<OwnedMenuItem>, position: Point<Pixels>, bar_index: Option<usize>) -> Self {
        Self {
            items,
            position,
            open_subs: Vec::new(),
            selected: None,
            bar_index,
            owner: None,
            mini: None,
        }
    }

    /// The items of the deepest level open.
    fn level(&self) -> &[OwnedMenuItem] {
        let mut items: &[OwnedMenuItem] = &self.items;
        for &sub in &self.open_subs {
            match items.get(sub) {
                Some(OwnedMenuItem::Submenu(menu)) => items = &menu.items,
                _ => break,
            }
        }
        items
    }

    /// Opens the submenu at `index` of the deepest level, with its first
    /// item highlighted.
    fn open_sub(&mut self, index: usize, enabled: &mut dyn FnMut(&OwnedMenuItem) -> bool) {
        self.open_subs.push(index);
        self.selected = step(self.level(), None, 1, enabled);
    }
}

/// The menus' state: the popup open, if any, and the menu bar's hold on
/// the keyboard.
#[derive(Default)]
pub(super) struct Menus {
    open: Option<OpenMenu>,
    /// The menu bar has the keyboard (after Alt or F10) with this title
    /// highlighted and no menu open.
    bar_focus: Option<usize>,
    /// The keyboard opened what is open, so access letters are
    /// underlined, as Windows shows them only once Alt is pressed.
    cues: bool,
    /// The keyboard put the highlight where it is, so the lit item has
    /// the focus ring; the pointer's highlight has none.
    by_keys: bool,
    /// How wide each level of the open menu was drawn, from the last
    /// frame, for a submenu to open beside it.
    widths: Vec<f32>,
    /// Where each title of the bar starts, from the last frame.
    title_x: Vec<f32>,
    /// Where the bar starts from the top of the window: under the title
    /// bar, where zcel draws one.
    pub(super) bar_top: f32,
    /// Watches the keys while a menu is open (see `watch_menu_keys`).
    interceptor: Option<gpui::Subscription>,
    /// Held by the deepest menu open, so a screen reader is told the
    /// menu has the focus (its highlighted item claiming it), and what
    /// had the focus before, for when the menus close. The keys reach
    /// the menus through `watch_menu_keys` either way.
    pub(super) focus: Option<FocusHandle>,
    focus_before: Option<FocusHandle>,
}

/// A key the menus act on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum NavKey {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    Enter,
    Escape,
    /// A letter or digit, lower case: an access key.
    Char(char),
    /// Any other key, which an open menu swallows.
    Other,
}

impl NavKey {
    /// The key `keystroke` is to a menu, or `None` for a shortcut (with
    /// Ctrl or Cmd), which closes the menus and goes on to its command.
    fn of(keystroke: &Keystroke) -> Option<Self> {
        let m = &keystroke.modifiers;
        if m.control || m.platform || m.function {
            return None;
        }
        Some(match keystroke.key.as_str() {
            "up" => Self::Up,
            "down" => Self::Down,
            "left" => Self::Left,
            "right" => Self::Right,
            "home" => Self::Home,
            "end" => Self::End,
            "enter" => Self::Enter,
            "escape" => Self::Escape,
            k => {
                let mut chars = k.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) if c.is_alphanumeric() => {
                        Self::Char(c.to_lowercase().next().unwrap_or(c))
                    }
                    _ => Self::Other,
                }
            }
        })
    }
}

/// What a key did to the menus.
pub(super) enum Outcome {
    /// Nothing is open: the key is not the menus'.
    Ignored,
    /// The menus took the key.
    Handled,
    /// The menus closed; the keyboard goes back to the grid.
    Closed,
    /// An item was chosen: the menus closed and this is to run.
    Run(Box<dyn Action>),
}

/// Access letters Excel and Windows give these names, as `&` marks them
/// in their menus (Excel 2003's menu bar and its File and Edit menus);
/// the rest are chosen by [`access_keys`]. Formulas has the ribbon's M.
const CONVENTIONAL: &[(&str, char)] = &[
    ("File", 'f'),
    ("Edit", 'e'),
    ("View", 'v'),
    ("Insert", 'i'),
    ("Format", 'o'),
    ("Tools", 't'),
    ("Data", 'd'),
    ("Window", 'w'),
    ("Help", 'h'),
    ("Formulas", 'm'),
    ("New", 'n'),
    ("Open", 'o'),
    ("Close", 'c'),
    ("Save", 's'),
    ("Save As", 'a'),
    ("Page Setup", 'u'),
    ("Print Preview", 'v'),
    ("Print", 'p'),
    ("Exit", 'x'),
    ("Undo", 'u'),
    ("Redo", 'r'),
    ("Cut", 't'),
    ("Copy", 'c'),
    ("Paste", 'p'),
    ("Paste Special", 's'),
    ("Clear", 'a'),
    ("Find", 'f'),
    ("Replace", 'e'),
    ("Go To", 'g'),
];

/// The byte offset of the access letter in each name (`None` for a
/// separator). A name takes its conventional letter if it has one, else
/// the first letter of one of its words not already taken, else any
/// letter not taken, else (in a long menu) its first letter again.
pub(super) fn access_keys(names: &[Option<&str>]) -> Vec<Option<usize>> {
    access_keys_given(names, |_| None)
}

/// [`access_keys`], with the letters `given` names first: those Excel
/// gives the items of a ribbon control's menu.
fn access_keys_given(
    names: &[Option<&str>],
    given: impl Fn(&str) -> Option<char>,
) -> Vec<Option<usize>> {
    let mut used: Vec<char> = Vec::new();
    let mut out: Vec<Option<usize>> = vec![None; names.len()];
    let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
    // Where `letter` is in `name`, preferring the start of a word.
    let find = |name: &str, letter: char| {
        let mut first = None;
        let mut prev = ' ';
        for (i, c) in name.char_indices() {
            if lower(c) == letter {
                if !prev.is_alphanumeric() {
                    return Some(i);
                }
                first.get_or_insert(i);
            }
            prev = c;
        }
        first
    };
    for (i, name) in names.iter().enumerate() {
        if let Some(name) = name
            && let Some(letter) = given(name)
            && let Some(at) = find(name, letter)
        {
            used.push(letter);
            out[i] = Some(at);
        }
    }
    for (i, name) in names.iter().enumerate() {
        let Some(name) = name else { continue };
        if out[i].is_some() {
            continue;
        }
        let bare = name.trim_end_matches(['\u{2026}', '.']);
        if let Some(&(_, letter)) = CONVENTIONAL.iter().find(|(n, _)| *n == bare)
            && !used.contains(&letter)
            && let Some(at) = find(name, letter)
        {
            used.push(letter);
            out[i] = Some(at);
        }
    }
    for word_starts in [true, false] {
        for (i, name) in names.iter().enumerate() {
            let Some(name) = name else { continue };
            if out[i].is_some() {
                continue;
            }
            let mut prev = ' ';
            for (at, c) in name.char_indices() {
                let start = !prev.is_alphanumeric();
                prev = c;
                if c.is_alphanumeric() && (start || !word_starts) && !used.contains(&lower(c)) {
                    used.push(lower(c));
                    out[i] = Some(at);
                    break;
                }
            }
        }
    }
    // A long menu runs out of letters: the rest share their first, which
    // then moves between them, as Windows does with a letter used twice.
    for (i, name) in names.iter().enumerate() {
        if let Some(name) = name
            && out[i].is_none()
        {
            out[i] = name
                .char_indices()
                .find(|(_, c)| c.is_alphanumeric())
                .map(|(at, _)| at);
        }
    }
    out
}

/// The name an item shows, if it has one.
fn item_name(item: &OwnedMenuItem) -> Option<&str> {
    match item {
        OwnedMenuItem::Action { name, .. } => Some(name),
        OwnedMenuItem::Submenu(menu) => Some(&menu.name),
        OwnedMenuItem::Separator | OwnedMenuItem::SystemMenu(_) => None,
    }
}

/// The access letters of a menu's items; in the menu of the ribbon
/// control `owner`, Excel's where they were read.
fn item_keys(items: &[OwnedMenuItem], owner: Option<&str>) -> Vec<Option<usize>> {
    let names = items.iter().map(item_name).collect::<Vec<_>>();
    match owner {
        Some(owner) => access_keys_given(&names, |name| {
            crate::ribbon::letters::excel_letter(owner, name)
        }),
        None => access_keys(&names),
    }
}

/// The access letter at byte `at` of `name`, lower case.
fn letter_at(name: &str, at: usize) -> Option<char> {
    name[at..]
        .chars()
        .next()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
}

/// The next item from `from` in direction `dir` (1 or -1) that can be
/// chosen, wrapping round; from nothing, the first (or the last).
/// Separators and disabled items are passed over.
fn step(
    items: &[OwnedMenuItem],
    from: Option<usize>,
    dir: isize,
    enabled: &mut dyn FnMut(&OwnedMenuItem) -> bool,
) -> Option<usize> {
    let n = items.len() as isize;
    if n == 0 {
        return None;
    }
    let start = match from {
        Some(i) => i as isize,
        None if dir > 0 => -1,
        None => n,
    };
    (1..=n)
        .map(|k| (start + dir * k).rem_euclid(n) as usize)
        .find(|&i| item_can_be_chosen(&items[i], enabled))
}

fn item_can_be_chosen(
    item: &OwnedMenuItem,
    enabled: &mut dyn FnMut(&OwnedMenuItem) -> bool,
) -> bool {
    match item {
        OwnedMenuItem::Separator | OwnedMenuItem::SystemMenu(_) => false,
        OwnedMenuItem::Submenu(menu) => !menu.items.is_empty() && enabled(item),
        OwnedMenuItem::Action { .. } => enabled(item),
    }
}

impl Menus {
    /// Whether the menus have the keyboard: a menu is open or the bar
    /// is focused.
    pub(super) fn active(&self) -> bool {
        self.open.is_some() || self.bar_focus.is_some()
    }

    fn close_all(&mut self) {
        self.open = None;
        self.bar_focus = None;
        self.cues = false;
        self.by_keys = false;
        self.widths.clear();
    }

    /// Where the `index`th menu of the bar opens.
    fn bar_position(&self, index: usize) -> Point<Pixels> {
        let x = self
            .title_x
            .get(index)
            .copied()
            .unwrap_or(4. + 48. * index as f32);
        point(px(x), px(self.bar_top + MENU_BAR_H))
    }

    /// Opens the `index`th menu of `bar` from the keyboard, with its
    /// first (or, going up, last) item highlighted.
    fn open_bar(
        &mut self,
        bar: &[OwnedMenu],
        index: usize,
        dir: isize,
        enabled: &mut dyn FnMut(&OwnedMenuItem) -> bool,
    ) {
        let Some(menu) = bar.get(index) else {
            return;
        };
        let mut open = OpenMenu::new(menu.items.clone(), self.bar_position(index), Some(index));
        open.selected = step(&open.items, None, dir, enabled);
        self.open = Some(open);
        self.bar_focus = None;
        self.cues = true;
        self.by_keys = true;
    }

    /// Alt or F10 alone: the bar takes the keyboard with its first title
    /// highlighted, or, if the menus have it, lets it go.
    pub(super) fn toggle_bar(&mut self, bar: &[OwnedMenu]) -> Outcome {
        if self.active() {
            self.close_all();
            Outcome::Closed
        } else if bar.is_empty() {
            Outcome::Ignored
        } else {
            self.bar_focus = Some(0);
            self.cues = true;
            Outcome::Handled
        }
    }

    /// Alt and a letter with nothing open: opens the bar's menu with that
    /// access letter.
    pub(super) fn alt_letter(
        &mut self,
        c: char,
        bar: &[OwnedMenu],
        enabled: &mut dyn FnMut(&OwnedMenuItem) -> bool,
    ) -> Outcome {
        match bar_with_letter(bar, c) {
            Some(index) => {
                self.open_bar(bar, index, 1, enabled);
                Outcome::Handled
            }
            None => Outcome::Ignored,
        }
    }

    /// What `key` does with the menus as they are.
    pub(super) fn key(
        &mut self,
        key: NavKey,
        bar: &[OwnedMenu],
        enabled: &mut dyn FnMut(&OwnedMenuItem) -> bool,
    ) -> Outcome {
        if let Some(focus) = self.bar_focus {
            let n = bar.len();
            match key {
                NavKey::Left => self.bar_focus = Some((focus + n - 1) % n),
                NavKey::Right => self.bar_focus = Some((focus + 1) % n),
                NavKey::Down | NavKey::Enter => self.open_bar(bar, focus, 1, enabled),
                NavKey::Up => self.open_bar(bar, focus, -1, enabled),
                NavKey::Escape => {
                    self.close_all();
                    return Outcome::Closed;
                }
                NavKey::Char(c) => {
                    if let Some(index) = bar_with_letter(bar, c) {
                        self.open_bar(bar, index, 1, enabled);
                    }
                }
                NavKey::Home | NavKey::End | NavKey::Other => {}
            }
            return Outcome::Handled;
        }
        let Some(open) = &mut self.open else {
            return Outcome::Ignored;
        };
        self.by_keys = true;
        let selected = open.selected;
        match key {
            NavKey::Down => open.selected = step(open.level(), selected, 1, enabled),
            NavKey::Up => open.selected = step(open.level(), selected, -1, enabled),
            NavKey::Home => open.selected = step(open.level(), None, 1, enabled),
            NavKey::End => open.selected = step(open.level(), None, -1, enabled),
            NavKey::Right => {
                let on_sub = selected
                    .filter(|&i| matches!(open.level().get(i), Some(OwnedMenuItem::Submenu(_))));
                match (on_sub, open.bar_index) {
                    (Some(i), _) => open.open_sub(i, enabled),
                    (None, Some(b)) => {
                        let next = (b + 1) % bar.len().max(1);
                        self.open_bar(bar, next, 1, enabled);
                    }
                    (None, None) => {}
                }
            }
            NavKey::Left => {
                if let Some(parent) = open.open_subs.pop() {
                    open.selected = Some(parent);
                } else if let Some(b) = open.bar_index {
                    let n = bar.len().max(1);
                    self.open_bar(bar, (b + n - 1) % n, 1, enabled);
                }
            }
            NavKey::Enter => {
                if let Some(i) = selected {
                    return self.choose(i, enabled);
                }
            }
            NavKey::Escape => {
                if let Some(parent) = open.open_subs.pop() {
                    open.selected = Some(parent);
                } else if let Some(b) = open.bar_index {
                    // Windows leaves the bar with the keyboard.
                    self.open = None;
                    self.bar_focus = Some(b);
                    self.cues = true;
                } else {
                    self.close_all();
                    return Outcome::Closed;
                }
            }
            NavKey::Char(c) => {
                let owner = open.owner;
                let items = open.level();
                let matching: Vec<usize> = item_keys(items, owner)
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, at)| {
                        let name = item_name(&items[i])?;
                        (letter_at(name, at?) == Some(c)).then_some(i)
                    })
                    .filter(|&i| item_can_be_chosen(&items[i], enabled))
                    .collect();
                match matching.as_slice() {
                    [] => {}
                    [only] => return self.choose(*only, enabled),
                    // Several share the letter: it moves between them.
                    several => {
                        let next = several
                            .iter()
                            .copied()
                            .find(|&i| Some(i) > selected)
                            .unwrap_or(several[0]);
                        open.selected = Some(next);
                    }
                }
            }
            NavKey::Other => {}
        }
        Outcome::Handled
    }

    /// Chooses item `index` of the deepest level: runs an action, opens
    /// a submenu.
    fn choose(&mut self, index: usize, enabled: &mut dyn FnMut(&OwnedMenuItem) -> bool) -> Outcome {
        let Some(open) = &mut self.open else {
            return Outcome::Ignored;
        };
        match open.level().get(index) {
            Some(item @ OwnedMenuItem::Action { action, .. }) if enabled(item) => {
                let action = action.boxed_clone();
                self.close_all();
                Outcome::Run(action)
            }
            Some(OwnedMenuItem::Submenu(_)) => {
                open.open_sub(index, enabled);
                Outcome::Handled
            }
            _ => Outcome::Handled,
        }
    }
}

/// The menu of `bar` whose access letter is `c`.
fn bar_with_letter(bar: &[OwnedMenu], c: char) -> Option<usize> {
    let names: Vec<Option<&str>> = bar.iter().map(|m| Some(m.name.as_ref())).collect();
    access_keys(&names)
        .into_iter()
        .enumerate()
        .find(|(i, at)| at.and_then(|at| letter_at(&bar[*i].name, at)) == Some(c))
        .map(|(i, _)| i)
}

/// A menu label, its access letter underlined when `cues` are on.
fn label(name: &str, key: Option<usize>, cues: bool) -> StyledText {
    let text = StyledText::new(SharedString::from(name.to_owned()));
    match key.filter(|_| cues) {
        Some(at) => {
            let end = at + name[at..].chars().next().map_or(0, char::len_utf8);
            text.with_highlights([(
                at..end,
                HighlightStyle {
                    underline: Some(UnderlineStyle {
                        thickness: px(tokens::STROKE_THIN),
                        color: None,
                        wavy: false,
                    }),
                    ..Default::default()
                },
            )])
        }
        None => text,
    }
}

/// Whether to draw a menu bar in the window: only when `ZCEL_MENU_BAR`
/// is set, to compare it with the ribbon, which has taken its place.
/// (macOS keeps the system's menu bar either way.)
pub(super) fn wants_menu_bar() -> bool {
    #[cfg(test)]
    if shown_in_tests::get() {
        return true;
    }
    std::env::var_os("ZCEL_MENU_BAR").is_some()
}

/// Lets a test have the menu bar drawn, as `ZCEL_MENU_BAR` does.
#[cfg(test)]
pub(super) mod shown_in_tests {
    use std::cell::Cell;

    thread_local! {
        static SHOWN: Cell<bool> = const { Cell::new(false) };
    }

    pub fn get() -> bool {
        SHOWN.with(Cell::get)
    }

    // Only tests that are off on macOS set it.
    #[cfg(not(target_os = "macos"))]
    pub fn set(shown: bool) {
        SHOWN.with(|s| s.set(shown));
    }
}

/// A key binding as a menu shows it: `⌘⇧V` on macOS, `Ctrl+Shift+V`
/// elsewhere.
pub(super) fn shortcut_label(keystrokes: &str) -> String {
    let mac = cfg!(target_os = "macos");
    let mut out = String::new();
    for (i, stroke) in keystrokes.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let mut parts: Vec<&str> = stroke.split('-').collect();
        // A key of `-` itself splits into empty parts.
        if parts.last() == Some(&"") {
            parts.pop();
            parts.pop();
            parts.push("-");
        }
        let (key, mods) = parts.split_last().unwrap_or((&"", &[]));
        for m in mods {
            out.push_str(match (*m, mac) {
                ("cmd", true) => "\u{2318}",
                ("cmd", false) => "Cmd+",
                ("ctrl", true) => "\u{2303}",
                ("ctrl", false) => "Ctrl+",
                ("alt", true) => "\u{2325}",
                ("alt", false) => "Alt+",
                ("shift", true) => "\u{21e7}",
                ("shift", false) => "Shift+",
                (other, _) => other,
            });
        }
        let key = match *key {
            "enter" => "\u{21a9}".to_owned(),
            "escape" => "Esc".to_owned(),
            "backspace" => "\u{232b}".to_owned(),
            "delete" => "\u{2326}".to_owned(),
            "up" => "\u{2191}".to_owned(),
            "down" => "\u{2193}".to_owned(),
            "left" => "\u{2190}".to_owned(),
            "right" => "\u{2192}".to_owned(),
            "pageup" => "PgUp".to_owned(),
            "pagedown" => "PgDn".to_owned(),
            "space" => "Space".to_owned(),
            k if k.len() == 1 => k.to_uppercase(),
            k => {
                let mut c = k.chars();
                c.next()
                    .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                    .unwrap_or_default()
            }
        };
        out.push_str(&key);
    }
    out
}

/// Pixel height of `item` in a menu.
/// The most a menu keeps from the window's edges.
const EDGE: f32 = 4.;

/// How high a menu of `items` is drawn: its items, its padding and its
/// border.
fn list_height(items: &[OwnedMenuItem]) -> f32 {
    items.iter().map(item_height).sum::<f32>() + 2. * (flyout::MENU_PAD_Y + 1.)
}

/// Where a menu `size` big asked for at `at` is drawn in a window `view`
/// big: moved in to keep it inside, as far as it fits.
fn snapped(at: Point<Pixels>, size: (f32, f32), view: (f32, f32)) -> Point<Pixels> {
    let keep = |x: f32, len: f32, room: f32| x.min(room - len - EDGE).max(EDGE.min(x));
    point(
        px(keep(f32::from(at.x), size.0, view.0)),
        px(keep(f32::from(at.y), size.1, view.1)),
    )
}

/// Where a submenu `size` big goes, for its item `y_offset` down a menu
/// drawn at `parent`, `width` wide: on the menu's right, or on its left
/// when the window has no room on the right; level with its item, or as
/// low as the window lets it.
fn beside(
    parent: Point<Pixels>,
    width: f32,
    y_offset: f32,
    size: (f32, f32),
    view: (f32, f32),
) -> Point<Pixels> {
    let (x, y) = (f32::from(parent.x), f32::from(parent.y));
    let right = x + width;
    let x = if right + size.0 + EDGE > view.0 && x - size.0 >= EDGE {
        x - size.0
    } else {
        right
    };
    snapped(point(px(x), px(y + y_offset)), size, view)
}

fn item_height(item: &OwnedMenuItem) -> f32 {
    match item {
        OwnedMenuItem::Separator => SEPARATOR_H,
        _ => ITEM_H,
    }
}

/// Whether `item` can be chosen in this window: it is not disabled and
/// its action has a handler here or in the app, as the macOS menu bar
/// greys out those without. "Here" is from `root`, the workbook, where a
/// chosen item's action is dispatched; the open menu holds the focus.
fn item_enabled(
    item: &OwnedMenuItem,
    root: &FocusHandle,
    window: &Window,
    cx: &mut gpui::App,
) -> bool {
    match item {
        OwnedMenuItem::Action {
            action, disabled, ..
        } => {
            !disabled
                && (window.is_action_available_in(action.as_ref(), root)
                    || cx.is_action_available(action.as_ref()))
        }
        OwnedMenuItem::Submenu(menu) => !menu.disabled,
        _ => true,
    }
}

impl Workbook {
    /// Opens `items` as a popup with its top-left corner at `position`.
    pub(super) fn open_menu(
        &mut self,
        items: Vec<MenuItem>,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.menu.close_all();
        self.menu.open = Some(OpenMenu::new(
            items.into_iter().map(MenuItem::owned).collect(),
            position,
            None,
        ));
        cx.notify();
    }

    /// Opens `items` as the cells' context menu for a right-click at
    /// `position`, with the mini toolbar over it.
    pub(super) fn open_cell_menu(
        &mut self,
        items: Vec<MenuItem>,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let (bar, menu) = flyout::mini_places(position);
        self.open_menu(items, menu, cx);
        if let Some(open) = &mut self.menu.open {
            open.mini = Some(bar);
        }
    }

    /// The item lit in the deepest level of the menu open.
    #[cfg(test)]
    pub(super) fn menu_lit(&self) -> Option<usize> {
        self.menu.open.as_ref().and_then(|m| m.selected)
    }

    /// Whether the mini toolbar is showing.
    #[cfg(test)]
    pub(super) fn mini_toolbar_shown(&self) -> bool {
        self.menu.open.as_ref().is_some_and(|m| m.mini.is_some())
    }

    /// Opens `items` as a menu at `position` for the ribbon control
    /// named `owner`, which reads as expanded while it is open.
    pub(super) fn open_menu_from(
        &mut self,
        owner: &'static str,
        items: Vec<MenuItem>,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.open_menu(items, position, cx);
        if let Some(open) = &mut self.menu.open {
            open.owner = Some(owner);
        }
    }

    /// Whether the menu that is open is the one opened from `owner`.
    pub(super) fn menu_of(&self, owner: &str) -> bool {
        let open = self.menu.open.as_ref();
        open.is_some_and(|m| m.owner == Some(owner))
    }

    /// The keyboard opened the menu that is open (a KeyTip of the
    /// ribbon did): its first item that can run is highlighted and its access letters
    /// are underlined, as after Alt.
    pub(super) fn show_menu_cues(&mut self) {
        if let Some(open) = &mut self.menu.open {
            self.menu.cues = true;
            self.menu.by_keys = true;
            if open.selected.is_none() {
                // Not one that is always greyed, as a heading is.
                let mut enabled = |item: &OwnedMenuItem| {
                    !matches!(item, OwnedMenuItem::Action { disabled: true, .. })
                };
                open.selected = step(open.level(), None, 1, &mut enabled);
            }
        }
    }

    /// Whether the menu open is the one the ribbon control `owner`
    /// opened.
    pub(super) fn menu_from(&self, owner: &str) -> bool {
        self.menu.open.as_ref().and_then(|m| m.owner) == Some(owner)
    }

    /// Opens the `index`th menu of the menu bar under its title.
    fn open_bar_menu(&mut self, index: usize, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(menu) = self.menu_bar.get(index) else {
            return;
        };
        self.menu.close_all();
        self.menu.open = Some(OpenMenu::new(menu.items.clone(), position, Some(index)));
        cx.notify();
    }

    pub(super) fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.active() {
            self.menu.close_all();
            // A menu of the ribbon's that goes takes with it what the
            // ribbon showed over the grid, and its hold on the keyboard.
            self.ribbon_ran(cx);
            cx.notify();
        }
    }

    /// Whether the menu bar has the keyboard with no menu open.
    pub(super) fn menu_bar_has_keyboard(&self) -> bool {
        self.menu.open.is_none() && self.menu.bar_focus.is_some()
    }

    /// Whether a popup menu is open, or the menu bar has the keyboard.
    pub(super) fn menu_open(&self) -> bool {
        self.menu.active()
    }

    /// Sends the window's keys to the menus while they have them, ahead
    /// of the grid's bindings, and Alt with a letter to the menu bar.
    pub(super) fn watch_menu_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.interceptor.is_some() {
            return;
        }
        let handle = window.window_handle();
        let this = cx.entity().downgrade();
        self.menu.interceptor = Some(cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != handle {
                return;
            }
            let Some(this) = this.upgrade() else {
                return;
            };
            let handled = this.update(cx, |wb, cx| wb.menu_keystroke(&event.keystroke, window, cx));
            if handled {
                cx.stop_propagation();
            }
        }));
    }

    /// Gives an open menu the focus, and what had it before back when the
    /// menus close, so a screen reader follows the menus. Run as the
    /// window is drawn, which is after whatever opened or closed them.
    pub(super) fn menu_is_open(&self) -> bool {
        self.menu.open.is_some()
    }

    pub(super) fn sync_menu_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A question asked in the window (`prompt.rs`) has the keyboard
        // until it is answered, and gives it back where it was: a menu
        // open under it closes rather than take it.
        if window.has_active_prompt() {
            self.menu.close_all();
            return;
        }
        let focus = self
            .menu
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        if self.menu.open.is_some() {
            if !focus.is_focused(window) {
                self.menu.focus_before = window.focused(cx);
                window.focus(&focus, cx);
            }
        } else if focus.is_focused(window) {
            let back = self
                .menu
                .focus_before
                .take()
                .unwrap_or_else(|| self.focus.clone());
            window.focus(&back, cx);
        } else {
            self.menu.focus_before = None;
        }
    }

    /// Gives `keystroke` to the menus; whether they took it.
    fn menu_keystroke(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // The keys are the question's while one is asked in the window.
        if window.has_active_prompt() {
            self.close_menu(cx);
            return false;
        }
        // The ribbon has the keyboard after F6, F10 or Alt, until a menu
        // of its own opens.
        if !self.menu.active()
            && let Some(taken) = self.ribbon_keystroke(keystroke, window, cx)
        {
            return taken;
        }
        if !self.menu.active()
            && (self.slicer_keystroke(keystroke, window, cx)
                || self.timeline_keystroke(keystroke, window, cx))
        {
            return true;
        }
        let Some(key) = NavKey::of(keystroke) else {
            // A shortcut closes the menus and runs.
            self.close_menu(cx);
            return false;
        };
        let root = self.focus.clone();
        let mut enabled = |item: &OwnedMenuItem| item_enabled(item, &root, window, cx);
        let owner = self.menu.open.as_ref().and_then(|m| m.owner);
        let outcome = if self.menu.active() {
            let outcome = self.menu.key(key, &self.menu_bar, &mut enabled);
            if let Outcome::Run(action) = &outcome {
                self.ribbon_chose(owner, action.as_ref());
            }
            outcome
        } else if let NavKey::Char(c) = key
            && keystroke.modifiers.alt
            && !keystroke.modifiers.shift
            && wants_menu_bar()
            && !self.is_modal()
            && !self.dialog_has_keyboard(window)
        {
            self.menu.alt_letter(c, &self.menu_bar, &mut enabled)
        } else if let NavKey::Char(c) = key
            && keystroke.modifiers.alt
            && !keystroke.modifiers.shift
            && !wants_menu_bar()
            && !self.dialog_has_keyboard(window)
        {
            // Alt with a tab's KeyTip goes to that tab of the ribbon.
            return self.ribbon_alt_letter(c, window, cx);
        } else {
            Outcome::Ignored
        };
        self.menu_outcome(outcome, window, cx)
    }

    /// Alt or F10 on its own.
    pub(super) fn toggle_menu_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !wants_menu_bar() || self.is_modal() {
            cx.propagate();
            return;
        }
        let outcome = self.menu.toggle_bar(&self.menu_bar);
        self.menu_outcome(outcome, window, cx);
    }

    /// Acts on what a key did to the menus; whether they took it.
    fn menu_outcome(
        &mut self,
        outcome: Outcome,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match outcome {
            Outcome::Ignored => false,
            Outcome::Handled => {
                cx.notify();
                true
            }
            Outcome::Closed => {
                window.focus(&self.focus, cx);
                self.ribbon_menu_escaped();
                cx.notify();
                true
            }
            Outcome::Run(action) => {
                self.ribbon_ran(cx);
                window.focus(&self.focus, cx);
                cx.notify();
                window.dispatch_action(action, cx);
                true
            }
        }
    }

    /// A click anywhere lets the bar's hold on the keyboard go.
    pub(super) fn release_menu_bar(&mut self, cx: &mut Context<Self>) {
        self.release_ribbon(cx);
        if self.menu.bar_focus.is_some() {
            self.menu.close_all();
            cx.notify();
        }
    }

    /// The menu bar, when the platform has none of its own.
    pub(super) fn render_menu_bar(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !wants_menu_bar() {
            return None;
        }
        let open_index = self.menu.open.as_ref().and_then(|m| m.bar_index);
        let lit = open_index.or(self.menu.bar_focus);
        let names: Vec<Option<&str>> = self
            .menu_bar
            .iter()
            .map(|m| Some(m.name.as_ref()))
            .collect();
        let keys = access_keys(&names);
        let cues = self.menu.cues;
        let entity = cx.entity().downgrade();
        let count = self.menu_bar.len();
        let titles = self.menu_bar.iter().enumerate().map(|(i, menu)| {
            let entity = entity.clone();
            // A title is a menu item that opens its menu; while the bar has
            // the keyboard with no menu open, the highlighted one has the
            // focus.
            let el = Access::new(Role::MenuItem, menu.name.clone())
                .popup(HasPopup::Menu)
                .expanded(open_index == Some(i))
                .place(i, count)
                .current(self.menu.open.is_none() && self.menu.bar_focus == Some(i))
                .apply(div().id(("menu-title", i)));
            let open: Press = Rc::new(move |this, _, cx| {
                if this.menu.open.as_ref().and_then(|m| m.bar_index) == Some(i) {
                    this.close_menu(cx);
                } else {
                    let at = this.menu.bar_position(i);
                    this.open_bar_menu(i, at, cx);
                }
            });
            on_expand(el, open_index == Some(i), cx, open)
                .relative()
                .px_2()
                .h_full()
                .flex()
                .items_center()
                .radius_medium()
                .cursor_pointer()
                .when(lit == Some(i), |d| d.bg(colors::bg1_hover()))
                .hover(|d| d.bg(colors::bg1_hover()))
                .child(label(&menu.name, keys[i], cues))
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, (), _, cx| {
                            entity
                                .update(cx, |wb, _| {
                                    let x = f32::from(bounds.origin.x);
                                    let xs = &mut wb.menu.title_x;
                                    if xs.len() <= i {
                                        xs.resize(i + 1, 0.);
                                    }
                                    xs[i] = x;
                                })
                                .ok();
                        },
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        if this.menu.open.as_ref().and_then(|m| m.bar_index) == Some(i) {
                            this.close_menu(cx);
                        } else {
                            let at = this.menu.bar_position(i);
                            this.open_bar_menu(i, at, cx);
                        }
                    }),
                )
                .on_mouse_move(cx.listener(move |this, _: &gpui::MouseMoveEvent, _, cx| {
                    // Sliding along the bar while a menu is open switches menus.
                    if let Some(open) = this.menu.open.as_ref().and_then(|m| m.bar_index)
                        && open != i
                    {
                        let at = this.menu.bar_position(i);
                        this.open_bar_menu(i, at, cx);
                    }
                }))
        });
        Some(
            Access::new(Role::MenuBar, "Menu Bar")
                .apply(div().id("menu-bar"))
                .h(px(MENU_BAR_H))
                .px_1()
                .flex()
                .items_center()
                .gap_1()
                .bg(colors::bg4())
                .border_b_1()
                .border_color(colors::stroke1())
                .type_tab()
                .children(titles),
        )
    }

    /// The open popup menu and its submenus, over a backdrop that closes
    /// them when clicked.
    pub(super) fn render_menu(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let menu = self.menu.open.as_ref()?;
        let mut popups = Vec::new();
        let mut items = &menu.items;
        let view = window.viewport_size();
        let view = (f32::from(view.width), f32::from(view.height));
        let width_of = |depth: usize| {
            self.menu
                .widths
                .get(depth)
                .copied()
                .filter(|w| *w > 0.)
                .unwrap_or(MENU_MIN_W)
        };
        // Each level is placed where it is drawn, inside the window, so a
        // submenu opens beside its item as drawn.
        let mut position = snapped(menu.position, (width_of(0), list_height(&menu.items)), view);
        let mut path: Vec<usize> = Vec::new();
        let mut name: SharedString = match menu.bar_index.and_then(|i| self.menu_bar.get(i)) {
            Some(title) => title.name.clone(),
            None => "Context Menu".into(),
        };
        loop {
            let open_sub = menu.open_subs.get(path.len()).copied();
            let lit = match open_sub {
                Some(sub) => Some(sub),
                None if path.len() == menu.open_subs.len() => menu.selected,
                None => None,
            };
            let deepest = path.len() == menu.open_subs.len()
                || !matches!(
                    open_sub.and_then(|sub| items.get(sub)),
                    Some(OwnedMenuItem::Submenu(_))
                );
            let list = MenuList {
                name: name.clone(),
                path: &path,
                lit,
                deepest,
            };
            popups.push(self.render_menu_list(items, position, list, window, cx));
            let Some(sub) = open_sub else {
                break;
            };
            let Some(OwnedMenuItem::Submenu(submenu)) = items.get(sub) else {
                break;
            };
            name = submenu.name.clone();
            // The submenu opens beside its item, at the edge of the level
            // it hangs from as that was last drawn: on its right, or on
            // its left where the window has no room on the right.
            let y_offset: f32 = items[..sub].iter().map(item_height).sum();
            let size = (width_of(path.len() + 1), list_height(&submenu.items));
            position = beside(position, width_of(path.len()), y_offset, size, view);
            path.push(sub);
            items = &submenu.items;
        }
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.close_menu(cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.close_menu(cx);
                    }),
                )
                .children(menu.mini.map(|at| self.render_mini_toolbar(at, cx)))
                .children(popups),
        )
    }

    /// One level of a menu: a list of its items at `position`. `path` is
    /// the chain of submenu indices that led here, so hovering an item
    /// can open its submenu in the right place; `lit` is the item
    /// highlighted. To a screen reader it is a menu named after its title,
    /// and the deepest open has the focus, its highlighted item claiming
    /// it.
    fn render_menu_list(
        &self,
        items: &[OwnedMenuItem],
        position: Point<Pixels>,
        list: MenuList<'_>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let MenuList {
            name,
            path,
            lit,
            deepest,
        } = list;
        let depth = path.len();
        let path: Vec<usize> = path.to_vec();
        let owner = self.menu.open.as_ref().and_then(|m| m.owner);
        let keys = item_keys(items, owner);
        let cues = self.menu.cues;
        let count = items
            .iter()
            .filter(|i| matches!(i, OwnedMenuItem::Action { .. } | OwnedMenuItem::Submenu(_)))
            .count();
        let ring = self.menu.by_keys && deepest;
        let mut place = 0;
        let rows: Vec<AnyElement> = items
            .iter()
            .enumerate()
            .map(|(i, item)| match item {
                OwnedMenuItem::Separator => flyout::separator().into_any_element(),
                OwnedMenuItem::Submenu(submenu) => {
                    let path = path.clone();
                    let open = self
                        .menu
                        .open
                        .as_ref()
                        .is_some_and(|m| m.open_subs.get(depth) == Some(&i));
                    let enabled = !submenu.disabled && !submenu.items.is_empty();
                    let el = Access::new(Role::MenuItem, submenu.name.clone())
                        .popup(HasPopup::Menu)
                        .expanded(open)
                        .disabled(!enabled)
                        .place(place, count)
                        .current(deepest && lit == Some(i))
                        .apply(div().id(("menu-item", i)));
                    place += 1;
                    // A screen reader's Expand opens the submenu as the
                    // pointer over the row does, and its Collapse closes it.
                    let depth_here = path.len();
                    let toggle: Press = Rc::new(move |this, _, cx| {
                        if let Some(menu) = &mut this.menu.open {
                            let was_open = menu.open_subs.get(depth_here) == Some(&i);
                            menu.open_subs.truncate(depth_here);
                            if !was_open {
                                menu.open_subs.push(i);
                            }
                            menu.selected = None;
                            cx.notify();
                        }
                    });
                    let el = if enabled {
                        on_expand(el, open, cx, toggle)
                    } else {
                        el
                    };
                    let shown = flyout::Item {
                        icon: None,
                        label: label(&submenu.name, keys[i], cues),
                        shortcut: None,
                        submenu: true,
                        checked: false,
                        enabled,
                        lit: lit == Some(i),
                        ring: ring && !open,
                    };
                    flyout::item(el, shown)
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            this.menu.by_keys = false;
                            if !enabled {
                                return;
                            }
                            if let Some(menu) = &mut this.menu.open
                                && menu.open_subs.get(path.len()) != Some(&i)
                            {
                                menu.open_subs.truncate(path.len());
                                menu.open_subs.push(i);
                                menu.selected = None;
                                cx.notify();
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
                        )
                        .into_any_element()
                }
                OwnedMenuItem::SystemMenu(_) => div().into_any_element(),
                OwnedMenuItem::Action {
                    name,
                    action,
                    checked,
                    ..
                } => {
                    let shortcut = {
                        // GPUI gives the action's name for an unbound action.
                        let keys = window.keystroke_text_for(action.as_ref(), cx);
                        (!keys.is_empty() && keys != action.name()).then(|| shortcut_label(&keys))
                    };
                    let enabled = item_enabled(item, &self.focus, window, cx);
                    let action = action.boxed_clone();
                    let path = path.clone();
                    // A checked item reads as a checkbox that is on.
                    let access = if *checked {
                        Access::new(Role::MenuItemCheckBox, name.clone()).toggled(true)
                    } else {
                        Access::new(Role::MenuItem, name.clone())
                    };
                    let el = access
                        .shortcut(shortcut.clone())
                        .disabled(!enabled)
                        .place(place, count)
                        .current(deepest && lit == Some(i))
                        .apply(div().id(("menu-item", i)));
                    place += 1;
                    let run: Press = {
                        let action = action.boxed_clone();
                        Rc::new(move |this, window, cx| {
                            if enabled {
                                let owner = this.menu.open.as_ref().and_then(|m| m.owner);
                                this.ribbon_chose(owner, action.as_ref());
                                this.close_menu(cx);
                                window.focus(&this.focus, cx);
                                window.dispatch_action(action.boxed_clone(), cx);
                            }
                        })
                    };
                    let shown = flyout::Item {
                        icon: flyout::icon_for(action.as_ref()),
                        label: label(name, keys[i], cues),
                        shortcut: shortcut.map(SharedString::from),
                        submenu: false,
                        checked: *checked,
                        enabled,
                        lit: lit == Some(i),
                        ring,
                    };
                    flyout::item(on_press(el, cx, run.clone()), shown)
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            // The pointer highlights the item, and leaving a
                            // submenu's item closes the submenu.
                            this.menu.by_keys = false;
                            if let Some(menu) = &mut this.menu.open {
                                let here = enabled.then_some(i);
                                if menu.open_subs.len() > path.len() || menu.selected != here {
                                    menu.open_subs.truncate(path.len());
                                    menu.selected = here;
                                    cx.notify();
                                }
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                run(this, window, cx);
                            }),
                        )
                        .into_any_element()
                }
            })
            .collect();
        let focus = self.menu.focus.clone().filter(|_| deepest);
        let list = Access::new(Role::Menu, name).apply(div().id(("menu", depth)));
        // How wide the level is drawn, for its submenu to open beside it.
        let entity = cx.entity().downgrade();
        let measure = canvas(
            |_, _, _| {},
            move |bounds, (), _, cx| {
                entity
                    .update(cx, |wb, cx| {
                        let width = f32::from(bounds.size.width);
                        let widths = &mut wb.menu.widths;
                        if widths.len() <= depth {
                            widths.resize(depth + 1, 0.);
                        }
                        if widths[depth] != width {
                            widths[depth] = width;
                            cx.notify();
                        }
                    })
                    .ok();
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        deferred(
            anchored()
                .position(position)
                .snap_to_window_with_margin(px(4.))
                .child(
                    flyout::menu_box(list.when_some(focus, |d, focus| d.track_focus(&focus)))
                        .relative()
                        .children(rows)
                        .child(measure)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
                        ),
                ),
        )
    }
}

/// Which level of the open menu `render_menu_list` draws: its name, the
/// submenu indices that lead to it, the item highlighted, and whether it
/// is the deepest open, which has the focus.
struct MenuList<'a> {
    name: SharedString,
    path: &'a [usize],
    lit: Option<usize>,
    deepest: bool,
}

/// The menus as the window draws them.
pub(super) fn owned_menus(menus: Vec<Menu>) -> Vec<OwnedMenu> {
    menus.into_iter().map(Menu::owned).collect()
}

#[cfg(test)]
mod tests {
    use gpui::{Keystroke, Menu, MenuItem, OwnedMenu, OwnedMenuItem, actions, point, px};

    use super::{
        Menus, NavKey, OpenMenu, Outcome, access_keys, beside, item_keys, shortcut_label, snapped,
    };

    actions!(
        menu_test,
        [New, Open, Close, Cut, Copy, Paste, Grey, Bold, Italic]
    );

    /// A bar like the app's: File (with a separator and a disabled item),
    /// Edit (with a submenu) and View.
    fn bar() -> Vec<OwnedMenu> {
        super::owned_menus(vec![
            Menu {
                disabled: false,
                name: "File".into(),
                items: vec![
                    MenuItem::action("New", New),
                    MenuItem::action("Open\u{2026}", Open),
                    MenuItem::separator(),
                    MenuItem::action("Greyed", Grey),
                    MenuItem::action("Close", Close),
                ],
            },
            Menu {
                disabled: false,
                name: "Edit".into(),
                items: vec![
                    MenuItem::action("Cut", Cut),
                    MenuItem::action("Copy", Copy),
                    MenuItem::submenu(Menu {
                        disabled: false,
                        name: "Font".into(),
                        items: vec![
                            MenuItem::action("Bold", Bold),
                            MenuItem::action("Italic", Italic),
                        ],
                    }),
                    MenuItem::action("Paste", Paste),
                ],
            },
            Menu {
                disabled: false,
                name: "View".into(),
                items: vec![MenuItem::action("Bold", Bold)],
            },
        ])
    }

    /// Everything but Greyed can be chosen.
    fn enabled(item: &OwnedMenuItem) -> bool {
        !matches!(item, OwnedMenuItem::Action { name, .. } if name == "Greyed")
    }

    fn press(menus: &mut Menus, bar: &[OwnedMenu], key: NavKey) -> Outcome {
        menus.key(key, bar, &mut enabled)
    }

    /// Which title of the bar is lit, which menu is open (by its title)
    /// and the name of the item highlighted in its deepest level.
    fn shown(menus: &Menus, bar: &[OwnedMenu]) -> (Option<usize>, Option<String>, Option<String>) {
        let open = menus.open.as_ref();
        let item = open.and_then(|o| {
            let i = o.selected?;
            super::item_name(&o.level()[i]).map(str::to_owned)
        });
        let title = open
            .and_then(|o| o.bar_index)
            .map(|i| bar[i].name.to_string());
        (menus.bar_focus, title, item)
    }

    fn ran(outcome: Outcome) -> Option<&'static str> {
        match outcome {
            Outcome::Run(action) => action.name().rsplit("::").next(),
            _ => None,
        }
    }

    fn s(text: &str) -> Option<String> {
        Some(text.to_owned())
    }

    #[test]
    fn alt_gives_the_bar_the_keyboard_with_the_first_menu_highlighted_and_again_lets_it_go() {
        let bar = bar();
        let mut menus = Menus::default();
        assert!(matches!(menus.toggle_bar(&bar), Outcome::Handled));
        assert_eq!(shown(&menus, &bar), (Some(0), None, None));
        assert!(menus.cues, "access letters are underlined");
        assert!(matches!(menus.toggle_bar(&bar), Outcome::Closed));
        assert!(!menus.active());
    }

    #[test]
    fn left_and_right_move_between_menus_and_wrap_round() {
        let bar = bar();
        let mut menus = Menus::default();
        menus.toggle_bar(&bar);
        press(&mut menus, &bar, NavKey::Left);
        assert_eq!(shown(&menus, &bar).0, Some(2), "from File back to View");
        press(&mut menus, &bar, NavKey::Right);
        assert_eq!(shown(&menus, &bar).0, Some(0));
        // With a menu open they open the next one, its first item lit.
        press(&mut menus, &bar, NavKey::Down);
        assert_eq!(shown(&menus, &bar), (None, s("File"), s("New")));
        press(&mut menus, &bar, NavKey::Right);
        assert_eq!(shown(&menus, &bar), (None, s("Edit"), s("Cut")));
        press(&mut menus, &bar, NavKey::Right);
        press(&mut menus, &bar, NavKey::Right);
        assert_eq!(shown(&menus, &bar), (None, s("File"), s("New")));
        press(&mut menus, &bar, NavKey::Left);
        assert_eq!(shown(&menus, &bar), (None, s("View"), s("Bold")));
    }

    #[test]
    fn down_and_up_pass_over_separators_and_disabled_items_and_wrap_round() {
        let bar = bar();
        let mut menus = Menus::default();
        menus.alt_letter('f', &bar, &mut enabled);
        let mut seen = Vec::new();
        for _ in 0..4 {
            press(&mut menus, &bar, NavKey::Down);
            seen.push(shown(&menus, &bar).2.unwrap());
        }
        assert_eq!(seen, ["Open\u{2026}", "Close", "New", "Open\u{2026}"]);
        press(&mut menus, &bar, NavKey::Up);
        press(&mut menus, &bar, NavKey::Up);
        assert_eq!(shown(&menus, &bar).2, s("Close"), "up wraps to the last");
        press(&mut menus, &bar, NavKey::Home);
        assert_eq!(shown(&menus, &bar).2, s("New"));
        press(&mut menus, &bar, NavKey::End);
        assert_eq!(shown(&menus, &bar).2, s("Close"));
    }

    #[test]
    fn right_opens_a_submenu_and_left_closes_it() {
        let bar = bar();
        let mut menus = Menus::default();
        menus.alt_letter('e', &bar, &mut enabled);
        press(&mut menus, &bar, NavKey::Down);
        press(&mut menus, &bar, NavKey::Down);
        assert_eq!(shown(&menus, &bar).2, s("Font"));
        press(&mut menus, &bar, NavKey::Right);
        assert_eq!(shown(&menus, &bar), (None, s("Edit"), s("Bold")));
        press(&mut menus, &bar, NavKey::Down);
        assert_eq!(shown(&menus, &bar).2, s("Italic"));
        press(&mut menus, &bar, NavKey::Left);
        assert_eq!(shown(&menus, &bar), (None, s("Edit"), s("Font")));
        // Enter opens a submenu too.
        press(&mut menus, &bar, NavKey::Enter);
        assert_eq!(shown(&menus, &bar).2, s("Bold"));
    }

    #[test]
    fn enter_or_an_access_letter_runs_the_item_and_closes_the_menus() {
        let bar = bar();
        let mut menus = Menus::default();
        menus.alt_letter('f', &bar, &mut enabled);
        press(&mut menus, &bar, NavKey::Down);
        assert_eq!(ran(press(&mut menus, &bar, NavKey::Enter)), Some("Open"));
        assert!(!menus.active());
        menus.alt_letter('e', &bar, &mut enabled);
        // Edit: Cut is t, Copy c, Font f, Paste p.
        assert_eq!(ran(press(&mut menus, &bar, NavKey::Char('t'))), Some("Cut"));
        menus.alt_letter('e', &bar, &mut enabled);
        assert!(matches!(
            press(&mut menus, &bar, NavKey::Char('f')),
            Outcome::Handled
        ));
        assert_eq!(
            shown(&menus, &bar).2,
            s("Bold"),
            "a submenu's letter opens it"
        );
        assert_eq!(
            ran(press(&mut menus, &bar, NavKey::Char('i'))),
            Some("Italic")
        );
        // A disabled item's letter does nothing.
        menus.alt_letter('f', &bar, &mut enabled);
        assert!(matches!(
            press(&mut menus, &bar, NavKey::Char('g')),
            Outcome::Handled
        ));
        assert!(menus.open.is_some());
    }

    #[test]
    fn a_letter_several_items_share_moves_between_them() {
        let bar = super::owned_menus(vec![Menu {
            disabled: false,
            name: "File".into(),
            items: vec![
                MenuItem::action("Bold", Bold),
                MenuItem::action("B", Italic),
                MenuItem::action("Close", Close),
            ],
        }]);
        // Bold takes b; B has no other letter and shares it.
        let mut menus = Menus::default();
        menus.alt_letter('f', &bar, &mut enabled);
        press(&mut menus, &bar, NavKey::Char('b'));
        assert_eq!(shown(&menus, &bar).2, s("B"));
        press(&mut menus, &bar, NavKey::Char('b'));
        assert_eq!(shown(&menus, &bar).2, s("Bold"));
        assert!(menus.open.is_some(), "nothing ran");
    }

    #[test]
    fn escape_closes_a_submenu_then_the_menu_then_the_bar() {
        let bar = bar();
        let mut menus = Menus::default();
        menus.toggle_bar(&bar);
        press(&mut menus, &bar, NavKey::Right);
        press(&mut menus, &bar, NavKey::Enter);
        press(&mut menus, &bar, NavKey::Char('f'));
        assert_eq!(shown(&menus, &bar), (None, s("Edit"), s("Bold")));
        assert!(matches!(
            press(&mut menus, &bar, NavKey::Escape),
            Outcome::Handled
        ));
        assert_eq!(shown(&menus, &bar), (None, s("Edit"), s("Font")));
        assert!(matches!(
            press(&mut menus, &bar, NavKey::Escape),
            Outcome::Handled
        ));
        assert_eq!(
            shown(&menus, &bar),
            (Some(1), None, None),
            "the bar keeps Edit lit"
        );
        assert!(matches!(
            press(&mut menus, &bar, NavKey::Escape),
            Outcome::Closed
        ));
        assert!(!menus.active());
    }

    #[test]
    fn a_submenu_opens_beside_its_item_as_drawn_and_left_where_the_right_has_no_room() {
        let view = (1000., 600.);
        // In the open, on the right of its menu, level with its item.
        let menu = snapped(point(px(100.), px(100.)), (200., 300.), view);
        assert_eq!(menu, point(px(100.), px(100.)));
        assert_eq!(
            beside(menu, 200., 60., (180., 90.), view),
            point(px(300.), px(160.))
        );
        // A menu near the right edge is moved in; its submenu opens on its
        // left rather than over it.
        let menu = snapped(point(px(900.), px(100.)), (200., 300.), view);
        assert_eq!(menu, point(px(796.), px(100.)));
        assert_eq!(
            beside(menu, 200., 60., (180., 90.), view),
            point(px(616.), px(160.))
        );
        // Near the bottom the menu is moved up and the submenu follows
        // its item, as low as the window lets it.
        let menu = snapped(point(px(100.), px(500.)), (200., 300.), view);
        assert_eq!(menu, point(px(100.), px(296.)));
        assert_eq!(
            beside(menu, 200., 270., (180., 90.), view),
            point(px(300.), px(506.))
        );
    }

    #[test]
    fn alt_and_a_letter_opens_the_menu_with_that_access_key() {
        let bar = bar();
        let mut menus = Menus::default();
        assert!(matches!(
            menus.alt_letter('v', &bar, &mut enabled),
            Outcome::Handled
        ));
        assert_eq!(shown(&menus, &bar), (None, s("View"), s("Bold")));
        assert!(menus.cues);
        let mut menus = Menus::default();
        assert!(matches!(
            menus.alt_letter('q', &bar, &mut enabled),
            Outcome::Ignored
        ));
        // With the bar focused, the letter alone opens it.
        menus.toggle_bar(&bar);
        press(&mut menus, &bar, NavKey::Char('e'));
        assert_eq!(shown(&menus, &bar).1, s("Edit"));
    }

    #[test]
    fn popups_from_the_toolbar_take_up_down_enter_and_escape() {
        let bar = bar();
        let mut menus = Menus {
            open: Some(OpenMenu::new(
                bar[1].items.clone(),
                point(px(0.), px(0.)),
                None,
            )),
            ..Menus::default()
        };
        assert_eq!(
            shown(&menus, &bar).2,
            None,
            "opened by the mouse, nothing lit"
        );
        press(&mut menus, &bar, NavKey::Down);
        assert_eq!(shown(&menus, &bar).2, s("Cut"));
        press(&mut menus, &bar, NavKey::Up);
        assert_eq!(shown(&menus, &bar).2, s("Paste"));
        press(&mut menus, &bar, NavKey::Right);
        press(&mut menus, &bar, NavKey::Left);
        assert_eq!(shown(&menus, &bar).2, s("Paste"), "no bar to move along");
        assert_eq!(ran(press(&mut menus, &bar, NavKey::Enter)), Some("Paste"));
        menus.open = Some(OpenMenu::new(
            bar[1].items.clone(),
            point(px(0.), px(0.)),
            None,
        ));
        assert!(matches!(
            press(&mut menus, &bar, NavKey::Escape),
            Outcome::Closed
        ));
        assert!(!menus.active());
    }

    #[test]
    fn keys_read_as_menu_keys_and_shortcuts_pass_by() {
        let key = |k: &'static str| NavKey::of(&Keystroke::parse(k).unwrap());
        assert_eq!(key("down"), Some(NavKey::Down));
        assert_eq!(key("escape"), Some(NavKey::Escape));
        assert_eq!(key("alt-f"), Some(NavKey::Char('f')));
        assert_eq!(key("shift-F"), Some(NavKey::Char('f')));
        assert_eq!(key("f5"), Some(NavKey::Other));
        assert_eq!(key("ctrl-c"), None);
    }

    /// The letters each name of `items` gets, as the menu underlines them.
    fn letters(items: &[OwnedMenuItem]) -> Vec<(String, char)> {
        item_keys(items, None)
            .into_iter()
            .zip(items)
            .filter_map(|(at, item)| {
                let name = super::item_name(item)?;
                Some((name.to_owned(), super::letter_at(name, at?)?))
            })
            .collect()
    }

    #[test]
    fn the_menu_bar_takes_the_access_letters_excel_and_windows_use() {
        let menus = super::owned_menus(super::super::menus());
        let names: Vec<Option<&str>> = menus.iter().map(|m| Some(m.name.as_ref())).collect();
        let keys = access_keys(&names);
        let letter = |title: &str| {
            let i = menus.iter().position(|m| m.name == title).unwrap();
            super::letter_at(title, keys[i].unwrap()).unwrap()
        };
        for (title, want) in [
            ("File", 'f'),
            ("Edit", 'e'),
            ("View", 'v'),
            ("Format", 'o'),
            ("Data", 'd'),
            ("Window", 'w'),
            ("Formulas", 'm'),
        ] {
            assert_eq!(letter(title), want, "{title}");
        }
        let file = &menus.iter().find(|m| m.name == "File").unwrap().items;
        let file = letters(file);
        for (name, want) in [
            ("New", 'n'),
            ("Open\u{2026}", 'o'),
            ("Save As\u{2026}", 'a'),
        ] {
            assert!(
                file.contains(&(name.to_owned(), want)),
                "{name} in {file:?}"
            );
        }
    }

    #[test]
    fn every_item_of_every_menu_gets_a_letter_and_the_titles_one_each() {
        fn check(name: &str, items: &[OwnedMenuItem]) {
            let named = items
                .iter()
                .filter(|i| super::item_name(i).is_some())
                .count();
            let mut got: Vec<char> = letters(items).into_iter().map(|(_, c)| c).collect();
            assert_eq!(got.len(), named, "{name}: every item has a letter");
            got.sort_unstable();
            got.dedup();
            // Which files are recent, and so which letters there are to
            // choose from, is up to the tests that ran before.
            if name == "the bar" || named <= 12 && name != "Open Recent" {
                assert_eq!(got.len(), named, "{name}: no letter twice");
            }
            for item in items {
                // Open Recent has whatever files other tests opened.
                if let OwnedMenuItem::Submenu(sub) = item
                    && sub.name != "Open Recent"
                {
                    check(&sub.name, &sub.items);
                }
            }
        }
        // Not the files the tests beside this one open and save.
        let menus = super::owned_menus(super::super::menus_with(&[]));
        let titles: Vec<OwnedMenuItem> =
            menus.iter().cloned().map(OwnedMenuItem::Submenu).collect();
        check("the bar", &titles);
    }

    #[test]
    fn recent_files_of_one_name_share_a_letter_that_goes_from_one_to_the_next() {
        let files = ["a", "b", "c"].map(|dir| std::path::Path::new(dir).join("x.x"));
        let menu = super::owned_menus(vec![Menu {
            disabled: false,
            name: "Recent".into(),
            items: vec![super::super::recent::menu(&files)],
        }]);
        let Some(OwnedMenuItem::Submenu(recent)) = menu[0].items.first() else {
            panic!("no Open Recent");
        };
        let bar = vec![recent.clone()];
        let mut menus = Menus::default();
        let first = letters(&recent.items)[0].1;
        menus.alt_letter(
            super::letter_at(&recent.name, 0).unwrap(),
            &bar,
            &mut enabled,
        );
        for want in [1, 2, 0] {
            assert!(matches!(
                press(&mut menus, &bar, NavKey::Char(first)),
                Outcome::Handled
            ));
            assert_eq!(menus.open.as_ref().unwrap().selected, Some(want));
        }
    }

    #[test]
    fn shortcuts_read_as_menus_show_them() {
        let label = shortcut_label("cmd-shift-v");
        if cfg!(target_os = "macos") {
            assert_eq!(label, "\u{2318}\u{21e7}V");
        } else {
            assert_eq!(label, "Cmd+Shift+V");
        }
        assert!(shortcut_label("ctrl--").ends_with('-'));
        assert!(shortcut_label("f4").ends_with("F4"));
    }
}
