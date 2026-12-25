//! The search box of the title bar: Excel's "Search" (Alt+Q), which here
//! finds zcel's commands by name and runs the one chosen.
//!
//! The commands are the ribbon's, each with its tab and group and the
//! menu that leads to it (`ribbon_command_menus`), or, where the menu
//! bar is drawn in the window (`ZCEL_MENU_BAR`), the actions of the
//! menus as the menus list them (`menus()`), each with its path. Finding
//! them is plain functions of that list ([`commands`], [`search`]),
//! tested without a window. The box is a text field: typing lists the
//! matches under it, Up and Down move among them, Enter runs the one
//! highlighted and Escape gives the grid the keyboard back.
//!
//! Excel's box also finds text in the workbook, help articles and recent
//! files; zcel's finds commands only (`docs/limitations.md`).

use std::rc::Rc;

use gpui::accesskit::{HasPopup, Role};
use gpui::{
    Action, AnyElement, Context, Div, FocusHandle, KeyBinding, MouseButton, MouseDownEvent,
    OwnedMenu, OwnedMenuItem, SharedString, Stateful, Window, actions, deferred, div, prelude::*,
    px,
};
use zcel_core::TextBuffer;

use super::a11y_shell::{Access, Press, on_expand, on_press, on_set_text};
use super::chrome::icon;
use super::keyboard::Part;
use super::shell_keys::Control;
use super::text_input::{Surface, TextTarget};
use super::tokens::{self, TokenStyle};
use super::{
    CONTEXT, Cancel, Confirm, LINE_H, MoveDown, MoveUp, Redo, TabNext, TabPrev, Undo, Workbook,
};
use super::{colors, dialog};

actions!(zcel, [Search]);

const SEARCH_CONTEXT: &str = "CommandSearch";
/// The most commands listed under the box.
const MAX_RESULTS: usize = 8;
/// Height of a command in the list: that of an item of a flyout
/// (`docs/design.md`, 3.11).
const RESULT_H: f32 = 30.;
/// Where a command's name starts in the list.
const RESULT_PAD: f32 = 11.;
/// The least width of the list, which is otherwise the box's.
const RESULTS_MIN_W: f32 = 320.;
/// The gap between the box and its list.
const RESULTS_GAP: f32 = 2.;
/// Side of the magnifier, and where it and the text start in the box.
const GLASS: f32 = tokens::ICON;
const GLASS_LEFT: f32 = 15.;
const TEXT_LEFT: f32 = 42.;

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    // Excel for Mac searches with Cmd+Ctrl+U; Alt+Q there types a letter.
    let keys = if cfg!(target_os = "macos") {
        "cmd-ctrl-u"
    } else {
        "alt-q"
    };
    vec![KeyBinding::new(keys, Search, Some(CONTEXT))]
}

/// A command the search finds.
pub(super) struct Command {
    /// Its name as its menu shows it, without the dots of an item that
    /// opens a dialog.
    pub name: String,
    /// The menus that lead to it, outermost first ("Edit › Clear").
    pub path: String,
    pub action: Box<dyn Action>,
    /// Its item, or a menu on the way to it, is disabled.
    pub disabled: bool,
}

/// The separator of a command's path.
const PATH_SEP: &str = " \u{203a} ";

/// A menu's or an item's name without the dots that say it opens a
/// dialog.
fn plain(name: &str) -> String {
    name.trim()
        .trim_end_matches('\u{2026}')
        .trim_end()
        .to_owned()
}

/// Every command of `menus`, in the order the menus list them.
pub(super) fn commands(menus: &[OwnedMenu]) -> Vec<Command> {
    fn walk(items: &[OwnedMenuItem], path: &str, off: bool, out: &mut Vec<Command>) {
        for item in items {
            match item {
                OwnedMenuItem::Action {
                    name,
                    action,
                    disabled,
                    ..
                } => out.push(Command {
                    name: plain(name),
                    path: path.to_owned(),
                    action: action.boxed_clone(),
                    disabled: off || *disabled,
                }),
                OwnedMenuItem::Submenu(menu) => {
                    let path = format!("{path}{PATH_SEP}{}", plain(&menu.name));
                    walk(&menu.items, &path, off || menu.disabled, out);
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for menu in menus {
        walk(&menu.items, &plain(&menu.name), menu.disabled, &mut out);
    }
    out
}

/// `text` in lower case with single spaces, as names are compared.
fn fold(text: &str) -> String {
    text.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The words of folded text: its runs of letters and digits.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
}

/// How well `command` answers the folded `query`, best first, or `None`
/// when it does not: its name is the query, starts with it, has a word
/// that starts with it, or holds it; then every word of the query starts
/// a word of its path or name ("clear formats" finds Edit › Clear ›
/// Formats); then its path and name hold the query.
fn rank(command: &Command, query: &str) -> Option<u8> {
    let name = fold(&command.name);
    let full = format!("{} {name}", fold(&command.path));
    if name == query {
        Some(0)
    } else if name.starts_with(query) {
        Some(1)
    } else if words(&name).any(|w| w.starts_with(query)) {
        Some(2)
    } else if name.contains(query) {
        Some(3)
    } else if words(query).all(|q| words(&full).any(|w| w.starts_with(q))) {
        Some(4)
    } else if full.contains(query) {
        Some(5)
    } else {
        None
    }
}

/// The commands of `commands` that answer `query`, as indices, the best
/// first and those as good in the menus' order; at most [`MAX_RESULTS`],
/// and none for an empty query.
pub(super) fn search(commands: &[Command], query: &str) -> Vec<usize> {
    let query = fold(query);
    if query.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(u8, usize)> = commands
        .iter()
        .enumerate()
        .filter_map(|(i, c)| rank(c, &query).map(|r| (r, i)))
        .collect();
    found.sort_unstable();
    found.truncate(MAX_RESULTS);
    found.into_iter().map(|(_, i)| i).collect()
}

/// The search box: what is typed in it, and which match is highlighted.
pub(super) struct SearchUi {
    pub(super) text: TextBuffer,
    pub(super) focus: FocusHandle,
    /// The match highlighted, among those listed.
    pub(super) selected: usize,
    /// A click landed somewhere while the box had the keyboard; unless
    /// the box or its list takes it, the box closes as the window is
    /// next drawn.
    pub(super) click_away: bool,
}

impl SearchUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            text: TextBuffer::new(""),
            focus: cx.focus_handle(),
            selected: 0,
            click_away: false,
        }
    }
}

impl Workbook {
    pub(super) fn search_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &Search, window, cx| this.open_search(window, cx)))
    }

    /// Gives the search box the keyboard, with what it holds selected.
    /// An entry in progress is committed first; a dialog keeps the
    /// keyboard.
    pub(super) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        self.close_menu(cx);
        self.shell.at = None;
        self.search.text.select_all();
        self.search.selected = 0;
        self.search.click_away = false;
        window.focus(&self.search.focus, cx);
        cx.notify();
    }

    /// Empties the box and gives the grid the keyboard back.
    pub(super) fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.text = TextBuffer::new("");
        self.search.selected = 0;
        self.search.click_away = false;
        if self.search.focus.is_focused(window) {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// Whether the search box has the keyboard.
    pub(super) fn search_open(&self, window: &Window) -> bool {
        self.search.focus.is_focused(window)
    }

    /// As the window is drawn: a box that lost the keyboard, or beside
    /// which a click landed, forgets what was typed.
    pub(super) fn settle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.search_open(window);
        if self.search.click_away {
            self.close_search(window, cx);
        } else if !open && !self.search.text.text().is_empty() {
            self.search.text = TextBuffer::new("");
            self.search.selected = 0;
        }
    }

    /// The commands the box lists for what is typed in it.
    fn search_results(&self) -> Vec<Command> {
        let mut all = if super::menu::wants_menu_bar() {
            commands(&self.menu_bar)
        } else {
            commands(&super::menu::owned_menus(self.ribbon_command_menus()))
        };
        let found = search(&all, self.search.text.text());
        // Taken out from the last, so the indices before stay good.
        let mut picked: Vec<(usize, Command)> = Vec::with_capacity(found.len());
        let mut order: Vec<(usize, usize)> = found.iter().copied().enumerate().collect();
        order.sort_unstable_by_key(|a| std::cmp::Reverse(a.1));
        for (place, index) in order {
            picked.push((place, all.swap_remove(index)));
        }
        picked.sort_unstable_by_key(|(place, _)| *place);
        picked.into_iter().map(|(_, c)| c).collect()
    }

    /// Whether `command` can run in this window now, as a menu greys out
    /// an item that cannot.
    fn command_enabled(&self, command: &Command, window: &Window, cx: &mut Context<Self>) -> bool {
        !command.disabled
            && (window.is_action_available_in(command.action.as_ref(), &self.focus)
                || cx.is_action_available(command.action.as_ref()))
    }

    /// Moves the highlight among the matches, stopping at the ends.
    fn step_search(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = self.search_results().len();
        if count > 0 {
            let at = self.search.selected.min(count - 1) as isize + by;
            self.search.selected = at.clamp(0, count as isize - 1) as usize;
        }
        cx.notify();
    }

    /// Runs the `index`th match listed, as choosing it from its menu
    /// does: the grid takes the keyboard back and the action is
    /// dispatched from it. A match that cannot run now stays.
    fn run_search(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let mut results = self.search_results();
        if index >= results.len() {
            return;
        }
        let command = results.swap_remove(index);
        if !self.command_enabled(&command, window, cx) {
            return;
        }
        self.close_search(window, cx);
        window.focus(&self.focus, cx);
        window.dispatch_action(command.action, cx);
    }

    /// The search box, `width` by `height` pixels: a search field named
    /// "Search" that holds what is typed and has the focus while it is
    /// typed in, with the list of matches under it.
    pub(super) fn render_search_box(
        &self,
        (width, height): (f32, f32),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let open = self.search_open(window);
        let active = window.is_window_active();
        let typed = self.search.text.text().to_owned();
        let listed = open && !typed.is_empty();
        // The ring of the keyboard among the bars (F6).
        let ring = self.ring_on(Control::Search);
        let content = if open {
            self.text_view(Surface::Field(TextTarget::Search), LINE_H, window, cx)
                .text_color(colors::fg1())
        } else {
            div().text_color(colors::fg3()).child("Search")
        };
        let start: Press = Rc::new(|this, window, cx| this.open_search(window, cx));
        // Expanded, it takes the typing its list is for; collapsed, it
        // forgets what was typed.
        let toggle: Press = if listed {
            Rc::new(|this, window, cx| this.close_search(window, cx))
        } else {
            start.clone()
        };
        let el = Access::new(Role::SearchInput, "Search")
            .value(typed)
            .popup(HasPopup::Listbox)
            .expanded(listed)
            .shortcut(Some(if cfg!(target_os = "macos") {
                "Cmd+Ctrl+U"
            } else {
                "Alt+Q"
            }))
            .editable()
            .current(ring)
            .apply(div().id("search-box"));
        let el = on_set_text(on_expand(el, listed, cx, toggle), cx, start)
            .key_context(SEARCH_CONTEXT)
            .track_focus(&self.search.focus)
            .relative()
            .w(px(width))
            .h(px(height))
            .flex()
            .items_center()
            // Over the part of the title bar that drags the window.
            .occlude()
            .radius_medium()
            .border_1()
            .cursor_text()
            .map(|d| match (open, active) {
                (true, _) => d.bg(colors::bg1()).border_color(colors::stroke_focus()),
                (false, true) => d.bg(colors::bg2()).border_color(colors::stroke_search()),
                // A window that is not the active one: less contrast.
                (false, false) => d.bg(colors::bg3()).border_color(colors::stroke2()),
            })
            .when(!ring, |d| d.elevation(tokens::SHADOW2))
            .map(|d| dialog::focus_ring(d, ring))
            .child(
                div()
                    .absolute()
                    .left(px(GLASS_LEFT.min((width - GLASS) / 2.).max(0.)))
                    .top(px((height - GLASS) / 2. - tokens::STROKE_THIN))
                    .child(icon("search", GLASS, colors::fg3())),
            )
            .child(
                div()
                    .ml(px(TEXT_LEFT.min(width / 3.) - tokens::STROKE_THIN))
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(content),
            )
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                let at = this.search.selected;
                this.run_search(at, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_search(window, cx)))
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| this.step_search(-1, cx)))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| this.step_search(1, cx)))
            // The grid's Undo and Redo are not the box's: what is typed
            // here has none.
            .on_action(cx.listener(|_, _: &Undo, _, _| {}))
            .on_action(cx.listener(|_, _: &Redo, _, _| {}))
            // Tab leaves the box for the buttons beside it.
            .on_action(cx.listener(|this, _: &TabNext, window, cx| {
                this.leave_search_for_buttons(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &TabPrev, window, cx| {
                this.leave_search_for_buttons(false, window, cx);
            }));
        // After the field's own, so it runs before it: a click in the box
        // is not a click away from it.
        let el = self.text_field(el, TextTarget::Search, cx).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _: &MouseDownEvent, _, _| this.search.click_away = false),
        );
        if !listed {
            return el;
        }
        let list = self.render_search_results(width.max(RESULTS_MIN_W), height, window, cx);
        // Drawn after the rest of the window, over what lies under the box.
        el.child(deferred(list).with_priority(1))
    }

    /// The matches, listed under the box: a list box whose options are
    /// the commands, the highlighted one selected.
    fn render_search_results(
        &self,
        width: f32,
        below: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let results = self.search_results();
        let count = results.len();
        let selected = self.search.selected.min(count.saturating_sub(1));
        // The matches are the search box's, which holds the keyboard
        // while they are listed; the box itself is the title bar's.
        let rows: Vec<AnyElement> = super::keyboard::drawing(Part::Search, || {
            results
                .into_iter()
                .enumerate()
                .map(|(i, command)| {
                    let enabled = self.command_enabled(&command, window, cx);
                    let lit = i == selected;
                    let press: Press =
                        Rc::new(move |this, window, cx| this.run_search(i, window, cx));
                    let el = Access::new(Role::ListBoxOption, command.name.clone())
                        .description(command.path.clone())
                        .selected(lit)
                        .disabled(!enabled)
                        .place(i, count)
                        .current(lit)
                        .apply(div().id(("search-result", i)));
                    let el = on_press(el, cx, press.clone())
                        .h(px(RESULT_H))
                        .px(px(RESULT_PAD))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .radius_medium()
                        .when(!enabled, |d| d.text_color(colors::fg_disabled()))
                        .when(lit, |d| d.bg(colors::bg1_hover()))
                        .when(enabled, |d| {
                            d.cursor_pointer().hover(|d| d.bg(colors::bg1_hover()))
                        })
                        .child(
                            div()
                                .flex_none()
                                .whitespace_nowrap()
                                .child(SharedString::from(command.name)),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(if enabled {
                                    colors::fg3()
                                } else {
                                    colors::fg_disabled()
                                })
                                .child(SharedString::from(command.path)),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.search.click_away = false;
                                press(this, window, cx);
                            }),
                        );
                    dialog::focus_ring(el, lit).into_any_element()
                })
                .collect()
        });
        Access::new(Role::ListBox, "Search results")
            .apply(div().id("search-results"))
            .absolute()
            .left(px(-tokens::STROKE_THIN))
            .top(px(below - tokens::STROKE_THIN + RESULTS_GAP))
            .w(px(width))
            .p_1()
            .flex()
            .flex_col()
            .occlude()
            .cursor_default()
            .bg(colors::bg1())
            .border_1()
            .border_color(colors::stroke_accessible())
            .radius_medium()
            .elevation(tokens::SHADOW16)
            .text_color(colors::fg1())
            .type_body()
            .children(rows)
            .when(count == 0, |d| {
                d.child(
                    div()
                        .h(px(RESULT_H))
                        .px(px(RESULT_PAD))
                        .flex()
                        .items_center()
                        .text_color(colors::fg3())
                        .child("No commands found"),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.search.click_away = false;
                }),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Menu, MenuItem};

    use super::*;
    use crate::workbook::menu::owned_menus;
    use crate::workbook::{Copy, Find, Paste, Save, SaveAs, menus};
    // Only the tests that are off on macOS, and their helpers, use these.
    #[cfg(not(target_os = "macos"))]
    use {
        crate::workbook::{a11y_shell::seen, key_bindings},
        gpui::{Entity, TestAppContext, VisualTestContext},
        zcel_core::{Book, CellRef},
    };

    fn bar() -> Vec<OwnedMenu> {
        owned_menus(vec![
            Menu {
                disabled: false,
                name: "File".into(),
                items: vec![
                    MenuItem::action("Save", Save),
                    MenuItem::action("Save As…", SaveAs),
                    MenuItem::separator(),
                    MenuItem::action("Find…", Find).disabled(true),
                ],
            },
            Menu {
                disabled: false,
                name: "Edit".into(),
                items: vec![
                    MenuItem::action("Copy", Copy),
                    MenuItem::submenu(Menu {
                        disabled: false,
                        name: "Paste Special…".into(),
                        items: vec![
                            MenuItem::action("Values", Paste),
                            MenuItem::action("As Saved", Paste),
                        ],
                    }),
                ],
            },
        ])
    }

    fn names(commands: &[Command], query: &str) -> Vec<String> {
        search(commands, query)
            .into_iter()
            .map(|i| commands[i].name.clone())
            .collect()
    }

    #[test]
    fn the_commands_are_the_menus_actions_with_the_path_to_each() {
        let all = commands(&bar());
        let listed: Vec<(&str, &str, bool)> = all
            .iter()
            .map(|c| (c.name.as_str(), c.path.as_str(), c.disabled))
            .collect();
        assert_eq!(
            listed,
            [
                ("Save", "File", false),
                ("Save As", "File", false),
                ("Find", "File", true),
                ("Copy", "Edit", false),
                ("Values", "Edit \u{203a} Paste Special", false),
                ("As Saved", "Edit \u{203a} Paste Special", false),
            ]
        );
        assert!(all[0].action.partial_eq(&Save));
    }

    #[test]
    fn a_query_finds_names_best_match_first_whatever_its_case() {
        let all = commands(&bar());
        // The name itself, then names that start with it, then a word
        // that does.
        assert_eq!(names(&all, "save"), ["Save", "Save As", "As Saved"]);
        // Every word of the query starts a word, in any order.
        assert_eq!(names(&all, "  SAVE  as "), ["Save As", "As Saved"]);
        // Last, a part of a word of the path ("Paste").
        assert_eq!(names(&all, "as"), ["As Saved", "Save As", "Values"]);
        // Part of a word.
        assert_eq!(names(&all, "op"), ["Copy"]);
        // The words of the path count: a submenu's commands by its name.
        assert_eq!(names(&all, "paste val"), ["Values"]);
        assert_eq!(names(&all, "special"), ["Values", "As Saved"]);
        assert_eq!(names(&all, "edit"), ["Copy", "Values", "As Saved"]);
        assert!(names(&all, "pivot").is_empty());
        assert!(names(&all, "   ").is_empty());
    }

    #[test]
    fn the_list_is_capped_and_keeps_the_menus_order_among_equals() {
        let items = (0..20)
            .map(|i| MenuItem::action(format!("Format {i}"), Save))
            .collect();
        let all = commands(&owned_menus(vec![Menu {
            disabled: false,
            name: "Format".into(),
            items,
        }]));
        let found = names(&all, "format");
        assert_eq!(found.len(), MAX_RESULTS);
        assert_eq!(found[0], "Format 0");
        assert_eq!(found[7], "Format 7");
    }

    #[test]
    fn every_command_of_the_real_menus_is_found_by_its_own_name() {
        let all = commands(&owned_menus(menus()));
        assert!(all.len() > 60, "the menus' actions: {}", all.len());
        for command in &all {
            // Its own name is the best match there is.
            let first = search(&all, &command.name)
                .first()
                .map(|&i| fold(&all[i].name));
            assert_eq!(
                first,
                Some(fold(&command.name)),
                "{} \u{203a} {}",
                command.path,
                command.name
            );
        }
        assert_eq!(names(&all, "freeze top")[0], "Freeze Top Row");
        assert_eq!(names(&all, "save as")[0], "Save As");
    }

    /// A workbook in a headless window, its grid with the keyboard.
    #[cfg(not(target_os = "macos"))]
    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    #[cfg(not(target_os = "macos"))]
    fn find(name: &str) -> Access {
        seen::last_frame()
            .into_iter()
            .find(|a| a.label == name)
            .unwrap_or_else(|| panic!("nothing named {name:?}"))
    }

    #[cfg(not(target_os = "macos"))]
    fn options() -> Vec<Access> {
        seen::last_frame_but_previews()
            .into_iter()
            .filter(|a| a.role == Role::ListBoxOption)
            .collect()
    }

    #[cfg(not(target_os = "macos"))]
    #[gpui::test]
    fn alt_q_searches_the_commands_and_enter_runs_the_one_chosen(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let search = find("Search");
        assert_eq!(search.role, Role::SearchInput);
        assert_eq!(search.expanded, Some(false));
        assert_eq!(search.shortcut.as_deref(), Some("Alt+Q"));

        vcx.simulate_keystrokes("alt-q");
        assert!(vcx.update(|window, cx| wb.read(cx).search.focus.is_focused(window)));
        vcx.simulate_input("bold");
        let search = find("Search");
        assert_eq!(search.value.as_deref(), Some("bold"));
        assert_eq!(search.expanded, Some(true));
        let listed = options();
        assert_eq!(listed[0].label, "Bold");
        assert_eq!(listed[0].selected, Some(true));
        assert_eq!(listed[0].description.as_deref(), Some("Home \u{203a} Font"));
        assert!(listed[0].current && !listed[0].disabled);

        // Enter runs it on the selection and hands the keyboard back.
        vcx.simulate_keystrokes("enter");
        assert!(vcx.update(|window, cx| wb.read(cx).focus.is_focused(window)));
        wb.read_with(vcx, |wb, _| {
            assert!(wb.state.style_at(CellRef::new(0, 0)).bold, "Bold ran on A1");
            assert_eq!(wb.search.text.text(), "");
        });
        assert!(options().is_empty());
        assert_eq!(find("Search").expanded, Some(false));
    }

    #[cfg(not(target_os = "macos"))]
    #[gpui::test]
    fn down_moves_among_the_matches_and_escape_gives_the_grid_the_keyboard(
        cx: &mut TestAppContext,
    ) {
        let (wb, vcx) = open(cx);
        vcx.simulate_keystrokes("alt-q");
        vcx.simulate_input("freeze");
        let listed = options();
        assert!(listed.len() >= 3, "the freeze commands: {}", listed.len());
        assert_eq!(listed[0].selected, Some(true));
        vcx.simulate_keystrokes("down");
        let listed = options();
        assert_eq!(
            (listed[0].selected, listed[1].selected),
            (Some(false), Some(true))
        );
        // Up stops at the first.
        vcx.simulate_keystrokes("up up");
        assert_eq!(options()[0].selected, Some(true));

        // Nothing answers: the list says so, and Enter does nothing.
        vcx.simulate_keystrokes("escape");
        assert!(vcx.update(|window, cx| wb.read(cx).focus.is_focused(window)));
        vcx.simulate_keystrokes("alt-q");
        vcx.simulate_input("zzzz");
        assert!(options().is_empty());
        vcx.simulate_keystrokes("enter");
        assert!(vcx.update(|window, cx| wb.read(cx).search.focus.is_focused(window)));
        vcx.simulate_keystrokes("escape");
        assert!(vcx.update(|window, cx| wb.read(cx).focus.is_focused(window)));
        wb.read_with(vcx, |wb, _| assert_eq!(wb.search.text.text(), ""));
        // The arrows are the grid's again.
        vcx.simulate_keystrokes("down");
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.active(), CellRef::new(1, 0))
        });
    }

    #[cfg(not(target_os = "macos"))]
    #[gpui::test]
    fn the_box_keeps_its_keys_from_the_grid(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        // Something for the grid to undo.
        vcx.simulate_input("5");
        vcx.simulate_keystrokes("enter");
        let at = wb.read_with(vcx, |wb, _| wb.state.active());
        fn a1(wb: &Workbook) -> Option<String> {
            wb.state
                .book
                .input(wb.state.sheet(), CellRef::new(0, 0))
                .map(|s| s.to_string())
        }
        vcx.simulate_keystrokes("alt-q");
        vcx.simulate_input("bold");
        // Editing keys work on what is typed, and the grid sees none of
        // them: Ctrl+Z, the arrows across the text, Home, End, Delete.
        for key in [
            "left",
            "shift-left",
            "home",
            "end",
            "backspace",
            "ctrl-z",
            "ctrl-y",
            "delete",
            "ctrl-a",
            "backspace",
        ] {
            vcx.simulate_keystrokes(key);
            let now = wb.read_with(vcx, |wb, _| (wb.state.active(), a1(wb)));
            assert_eq!(now, (at, Some("5".into())), "the grid saw {key}");
        }
        assert!(vcx.update(|window, cx| wb.read(cx).search.focus.is_focused(window)));
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.search.text.text(), "");
            assert_eq!(a1(wb).as_deref(), Some("5"), "the grid's undo did not run");
            assert_eq!(wb.state.active(), at);
            assert!(wb.state.editor().is_none());
        });
        // Up and Down with nothing listed stay in the box.
        vcx.simulate_keystrokes("down up");
        wb.read_with(vcx, |wb, _| assert_eq!(wb.state.active(), at));
        assert!(vcx.update(|window, cx| wb.read(cx).search.focus.is_focused(window)));
        // Escape gives the keyboard back, and Ctrl+Z is the grid's again.
        vcx.simulate_keystrokes("escape ctrl-z");
        wb.read_with(vcx, |wb, _| assert_eq!(a1(wb), None));
    }

    #[cfg(not(target_os = "macos"))]
    #[gpui::test]
    fn a_command_that_cannot_run_reads_as_disabled_and_stays(cx: &mut TestAppContext) {
        // The menus are searched where the menu bar is drawn.
        crate::workbook::menu::shown_in_tests::set(true);
        let (wb, vcx) = open(cx);
        wb.update(vcx, |wb, cx| {
            wb.menu_bar = owned_menus(vec![Menu {
                disabled: false,
                name: "Test".into(),
                items: vec![MenuItem::action("Greyed Out", Save).disabled(true)],
            }]);
            cx.notify();
        });
        vcx.simulate_keystrokes("alt-q");
        vcx.simulate_input("greyed");
        let listed = options();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].disabled);
        vcx.simulate_keystrokes("enter");
        assert!(vcx.update(|window, cx| wb.read(cx).search.focus.is_focused(window)));
    }
}
