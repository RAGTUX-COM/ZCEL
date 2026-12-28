//! The Navigation pane (View > Navigation): the sheets of the book, and
//! under each its tables, PivotTables, names, charts, pictures and
//! shapes and its other cells, to go to by a click, docked at the right
//! (`task_pane.rs`). A sheet lists what is on it from the first time it
//! is shown, until its arrow closes it. What is typed in the box at the
//! top narrows the list. Rows and measures are Excel's; which rows there
//! are is in `state/navigation.rs`.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::accesskit::{Action as A11yAction, Role};
use gpui::{
    App, ClickEvent, Context, Div, ElementId, FocusHandle, KeyDownEvent, SharedString, Stateful,
    Task, Window, actions, div, prelude::*, px,
};
use zcel_core::{SheetId, SheetItemKind, SheetItemPlace, TextBuffer};

use super::a11y_shell::{Access, Press, guarded, on_press};
use super::chrome::{icon, icon_of};
use super::controls::{self, Glyph};
use super::dialog_keys::Kind;
use super::document::Notice;
use super::task_pane::{self, PaneId};
use super::text_input::TextTarget;
use super::tokens::{self, TokenStyle};
use super::{Cancel, Confirm, MoveLeft, MoveRight, Workbook, colors, dialog};
use crate::icons::Set;
use crate::state::{NavRow, SheetLists};

actions!(zcel, [ToggleNavigation]);

/// The rows' ids are this and their place in the list.
const ROW_ID: &str = "nav-row";

/// Excel's measures: the box's height, a row's, and from the pane's body
/// how far in are the arrow of a sheet, its name with the pictures of
/// what is on it, and the names of those.
const SEARCH_H: f32 = 33.;
const ROW_H: f32 = 40.;
const ARROW_X: f32 = 15.;
const ARROW: f32 = 14.;
const NAME_X: f32 = 47.;
const PICTURE_W: f32 = 25.;
/// The line under the name of the sheet shown.
const UNDERLINE: f32 = 4.;

/// A sheet with more cells than this is read off the UI thread, and the
/// list shows what it had until then.
const MOST_AT_ONCE: u64 = 20_000;

/// The document a list was read from.
type Stamp = (u64, usize, usize, bool, bool);

/// A row, by what it stands for: the sheet, and the thing on it.
type Lit = (SheetId, Option<SheetItemPlace>);

/// The Navigation pane of one window.
pub(super) struct NavUi {
    pub(super) focus: FocusHandle,
    pub(super) search: TextBuffer,
    /// The sheets open in the list.
    open: HashSet<SheetId>,
    /// The sheet that was shown when the pane was last drawn.
    shown: Option<SheetId>,
    /// The row the keyboard is on.
    lit: Option<Lit>,
    /// What is on the sheets, as last read.
    lists: SheetLists,
    /// The document as it is now, and the sheets whose lists are of it.
    read_from: Option<Stamp>,
    fresh: HashSet<SheetId>,
    /// Large sheets being read.
    reading: Option<Task<()>>,
}

impl NavUi {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            focus: cx.focus_handle(),
            search: TextBuffer::default(),
            open: HashSet::new(),
            shown: None,
            lit: None,
            lists: SheetLists::new(),
            read_from: None,
            fresh: HashSet::new(),
            reading: None,
        }
    }

    /// Another book is in the window.
    pub(super) fn forget(&mut self) {
        *self = Self {
            focus: self.focus.clone(),
            search: std::mem::take(&mut self.search),
            open: HashSet::new(),
            shown: None,
            lit: None,
            lists: SheetLists::new(),
            read_from: None,
            fresh: HashSet::new(),
            reading: None,
        };
    }
}

/// The row's picture.
fn picture(kind: SheetItemKind, dim: bool) -> gpui::Svg {
    let color = if dim { colors::fg3() } else { colors::fg2() };
    let (set, name) = match kind {
        SheetItemKind::Table => (Set::Fluent, "table"),
        SheetItemKind::PivotTable => (Set::Zcel, "pivot_table"),
        SheetItemKind::Cells | SheetItemKind::Name => (Set::Fluent, "grid"),
        SheetItemKind::Chart => (Set::Fluent, "data_histogram"),
        SheetItemKind::Picture => (Set::Fluent, "image"),
        SheetItemKind::Shape => (Set::Fluent, "shapes"),
    };
    icon_of(set, name, tokens::ICON, color)
}

/// What the kind is called, for a screen reader.
fn kind_name(kind: SheetItemKind) -> &'static str {
    match kind {
        SheetItemKind::Table => "Table",
        SheetItemKind::PivotTable => "PivotTable",
        SheetItemKind::Cells => "Range",
        SheetItemKind::Name => "Named range",
        SheetItemKind::Chart => "Chart",
        SheetItemKind::Picture => "Picture",
        SheetItemKind::Shape => "Shape",
    }
}

/// The row's key among the pane's.
fn lit_of(row: &NavRow) -> Option<Lit> {
    match row {
        NavRow::Sheet { sheet, .. } => Some((*sheet, None)),
        NavRow::Item { sheet, item } => Some((*sheet, Some(item.place))),
        NavRow::More { .. } => None,
    }
}

/// Each row's place among those it is told apart from, and how many they
/// are: a sheet among the sheets, a thing among those on its sheet.
fn tree_places(rows: &[NavRow]) -> Vec<(usize, usize)> {
    let sheets = rows
        .iter()
        .filter(|r| matches!(r, NavRow::Sheet { .. }))
        .count();
    let mut on: HashMap<SheetId, usize> = HashMap::new();
    for row in rows {
        match row {
            NavRow::Item { sheet, .. } => *on.entry(*sheet).or_default() += 1,
            // The sheet has these too, though they are not shown.
            NavRow::More { sheet, count } => *on.entry(*sheet).or_default() += count,
            NavRow::Sheet { .. } => {}
        }
    }
    let (mut sheet_at, mut item_at) = (0, 0);
    rows.iter()
        .map(|row| match row {
            NavRow::Sheet { .. } => {
                sheet_at += 1;
                item_at = 0;
                (sheet_at - 1, sheets)
            }
            NavRow::Item { sheet, .. } | NavRow::More { sheet, .. } => {
                item_at += 1;
                (item_at - 1, on[sheet])
            }
        })
        .collect()
}

impl Workbook {
    pub(super) fn navigation_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ToggleNavigation, window, cx| {
            this.toggle_task_pane(PaneId::Navigation, window, cx);
        }))
    }

    /// Reads again what is on the sheets the list needs, if the document
    /// changed. Large sheets are read behind it, one reading at a time.
    fn read_nav_lists(&mut self, cx: &mut Context<Self>) {
        let nav = &mut self.task_panes.nav;
        let shown = self.state.sheet();
        if nav.shown != Some(shown) {
            nav.shown = Some(shown);
            nav.open.insert(shown);
        }
        let stamp = self.state.doc_stamp();
        if nav.read_from != Some(stamp) {
            nav.read_from = Some(stamp);
            nav.fresh.clear();
        }
        let all = !nav.search.text().trim().is_empty();
        let mut large = Vec::new();
        for sheet in self.state.nav_sheets() {
            if !(all || nav.open.contains(&sheet)) || nav.fresh.contains(&sheet) {
                continue;
            }
            if self.state.book.contents_size(sheet) > MOST_AT_ONCE {
                large.push(sheet);
            } else {
                let list = Rc::new(self.state.book.sheet_contents(sheet));
                nav.lists.insert(sheet, list);
                nav.fresh.insert(sheet);
            }
        }
        if large.is_empty() || nav.reading.is_some() {
            return;
        }
        let book = self.state.book.clone();
        let read = cx.background_executor().spawn(async move {
            let lists = large.into_iter().map(|s| (s, book.sheet_contents(s)));
            lists.collect::<Vec<_>>()
        });
        nav.reading = Some(cx.spawn(async move |this, cx| {
            let lists = read.await;
            let _ = this.update(cx, |wb, cx| {
                let nav = &mut wb.task_panes.nav;
                nav.reading = None;
                for (sheet, list) in lists {
                    nav.lists.insert(sheet, Rc::new(list));
                    // Changed meanwhile, it is read again by the next frame.
                    if nav.read_from == Some(stamp) {
                        nav.fresh.insert(sheet);
                    }
                }
                cx.notify();
            });
        }));
    }

    /// Goes to a row: the grid shows it, and the pane keeps the keyboard.
    fn go_to_nav(&mut self, to: Lit, cx: &mut Context<Self>) {
        self.task_panes.nav.lit = Some(to);
        let mut result = Ok(());
        self.update(cx, |s| result = s.go_to_item(to.0, to.1));
        if let Err(e) = result {
            self.notice = Some(Notice::info(e));
        }
        cx.notify();
    }

    /// Opens or closes a sheet in the list.
    fn open_nav_sheet(&mut self, sheet: SheetId, open: bool, cx: &mut Context<Self>) {
        let nav = &mut self.task_panes.nav;
        if open {
            nav.open.insert(sheet);
        } else {
            nav.open.remove(&sheet);
        }
        nav.lit = Some((sheet, None));
        cx.notify();
    }

    /// The row of the list the keyboard is on.
    fn lit_row(&self) -> Option<Lit> {
        let on_row = matches!(self.focused_stop_kind(), Some(Kind::Row { .. }));
        self.task_panes.nav.lit.filter(|_| on_row)
    }

    fn turn_lit(&mut self, open: bool, cx: &mut Context<Self>) {
        if let Some((sheet, _)) = self.lit_row() {
            self.open_nav_sheet(sheet, open, cx);
            cx.stop_propagation();
        }
    }

    /// The box at the top: what is typed narrows the list.
    fn nav_search(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        const NAME: &str = "Search for tables, charts, and more...";
        let nav = &self.task_panes.nav;
        let current = !self.dialog_keys.on_control();
        let text = nav.search.text().to_owned();
        let field = self
            .dialog_field(
                TextTarget::Navigation,
                NAME,
                &text,
                current,
                false,
                window,
                cx,
                |this, window, cx| {
                    let focus = this.task_panes.nav.focus.clone();
                    window.focus(&focus, cx);
                    cx.notify();
                },
            )
            .h(px(SEARCH_H))
            .w_full()
            .pl(px(28.));
        div()
            .relative()
            .mt(px(task_pane::BODY_INSET))
            .mx(px(5.))
            .flex_none()
            .child(field)
            .children(text.is_empty().then(|| {
                div()
                    .absolute()
                    .left(px(29.))
                    .top_0()
                    .h(px(SEARCH_H))
                    .flex()
                    .items_center()
                    .text_color(colors::fg3())
                    .child(NAME)
            }))
            .child(
                div()
                    .absolute()
                    .left(px(8.))
                    .top_0()
                    .h(px(SEARCH_H))
                    .flex()
                    .items_center()
                    .child(icon("filter", tokens::ICON, colors::fg2())),
            )
    }

    /// A row of the list. The list is one stop of Tab; Up and Down move
    /// in it, Enter and a click go to the row's thing, and Right and Left
    /// open and close a sheet.
    fn nav_row(
        &self,
        index: usize,
        (place, count): (usize, usize),
        row: &NavRow,
        lit: Option<Lit>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = ElementId::from((ROW_ID, index));
        let Some(to) = lit_of(row) else {
            let NavRow::More { count, .. } = row else {
                return div().id(id);
            };
            let text = format!("{count} more. Search to find them.");
            return Access::new(Role::Label, text.clone())
                .apply(div().id(id))
                .h(px(ROW_H))
                .flex()
                .flex_none()
                .items_center()
                .pl(px(NAME_X))
                .text_color(colors::fg3())
                .child(text);
        };
        let select: Press = Rc::new(move |this, _, cx| {
            this.task_panes.nav.lit = Some(to);
            cx.notify();
        });
        let go: Press = Rc::new(move |this, _, cx| this.go_to_nav(to, cx));
        let kind = Kind::Row {
            selected: lit == Some(to),
            list: 0,
        };
        let (focused, stop) = dialog::stop(&id, kind, false, select);
        let access = match row {
            NavRow::Sheet {
                name,
                hidden,
                active,
                open,
                ..
            } => Access::new(Role::TreeItem, name.clone())
                .level(1)
                .selected(*active)
                .expanded(*open)
                .description(if *hidden { "Hidden sheet" } else { "Sheet" }),
            NavRow::Item { item, .. } => {
                let kind = kind_name(item.kind);
                let description = if item.hidden {
                    format!("{kind}, hidden")
                } else {
                    kind.to_owned()
                };
                Access::new(Role::TreeItem, item.name.clone())
                    .level(2)
                    .description(description)
            }
            NavRow::More { .. } => Access::new(Role::Label, ""),
        };
        let el = access.place(place, count).current(focused);
        let el = on_press(
            dialog::focusable(el.apply(div().id(id)), &stop, cx),
            cx,
            go.clone(),
        );
        let el = dialog::revealed(controls::focus_ring(el, focused), focused)
            .h(px(ROW_H))
            .w_full()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .hover(|d| d.bg(colors::bg1_hover()))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                go(this, window, cx);
            }));
        match row {
            NavRow::Sheet {
                sheet,
                name,
                hidden,
                active,
                open,
            } => {
                let (sheet, open) = (*sheet, *open);
                let glyph = if open {
                    Glyph::ChevronDown
                } else {
                    Glyph::ChevronRight
                };
                let toggle: Press = guarded(Rc::new(move |this, _, cx| {
                    this.open_nav_sheet(sheet, !open, cx);
                }));
                let turn = {
                    let listener = cx.listener(move |this, _: &(), window, cx| {
                        toggle(this, window, cx);
                    });
                    Rc::new(listener)
                };
                let action = if open {
                    A11yAction::Collapse
                } else {
                    A11yAction::Expand
                };
                let by_reader = turn.clone();
                el.on_a11y_action(action, move |_, window, cx: &mut App| {
                    by_reader(&(), window, cx);
                })
                .child(
                    div()
                        .id(("nav-arrow", index))
                        .absolute()
                        .left_0()
                        .top_0()
                        .h(px(ROW_H))
                        .w(px(NAME_X))
                        .pl(px(ARROW_X))
                        .flex()
                        .items_center()
                        .child(controls::glyph(glyph, ARROW))
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            turn(&(), window, cx);
                        }),
                )
                .child(
                    div()
                        .ml(px(NAME_X))
                        .min_w_0()
                        .relative()
                        .when(*hidden, |d| d.text_color(colors::fg3()))
                        .map(|d| {
                            if *active {
                                d.type_sheet_selected()
                            } else {
                                d.type_sheet()
                            }
                        })
                        .child(div().truncate().child(SharedString::from(name.clone())))
                        .children(active.then(|| {
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .bottom(px(-UNDERLINE))
                                .h(px(UNDERLINE))
                                .bg(colors::brand_stroke())
                        })),
                )
            }
            NavRow::Item { item, .. } => el
                .pl(px(NAME_X))
                .child(
                    div()
                        .w(px(PICTURE_W))
                        .flex_none()
                        .child(picture(item.kind, item.hidden)),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .when(item.hidden, |d| d.text_color(colors::fg3()))
                        .child(SharedString::from(item.name.clone())),
                ),
            NavRow::More { .. } => el,
        }
    }

    /// The Navigation pane.
    pub(super) fn render_navigation(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.read_nav_lists(cx);
        let nav = &self.task_panes.nav;
        let rows = self
            .state
            .nav_rows(&nav.lists, &nav.open, nav.search.text());
        // The list's one stop of Tab is the row last gone to, or that of
        // the sheet shown, or the first.
        let shown = (self.state.sheet(), None);
        let has = |lit: Lit| rows.iter().any(|row| lit_of(row) == Some(lit));
        let lit = nav
            .lit
            .filter(|l| has(*l))
            .or(Some(shown).filter(|l| has(*l)))
            .or_else(|| rows.first().and_then(lit_of));
        self.task_panes.nav.lit = lit;
        // Rows come and go above the one the keyboard is on, or with it:
        // the keyboard stays on the thing, not on the place in the list.
        if let Some((ElementId::NamedInteger(name, _), _)) = self.dialog_keys.held()
            && name.as_ref() == ROW_ID
            && let Some(now) = rows.iter().position(|r| lit.is_some() && lit_of(r) == lit)
        {
            let row = ElementId::from((ROW_ID, now));
            self.dialog_keys.hold(Some((row, false)));
        }
        let focus = self.task_panes.nav.focus.clone();
        let scroll = self.task_panes.scroll.clone();
        let search = self.nav_search(window, cx);
        let places = tree_places(&rows);
        let listed: Vec<Stateful<Div>> = dialog::scrolled(&scroll, || {
            dialog::new_set();
            rows.iter()
                .enumerate()
                .map(|(i, row)| self.nav_row(i, places[i], row, lit, cx))
                .collect()
        });
        let empty = listed.is_empty().then(|| {
            Access::new(Role::Label, "No results")
                .apply(div().id("nav-nothing"))
                .p(px(tokens::SPACE_12))
                .text_color(colors::fg3())
                .child("No results")
        });
        let list = Access::new(Role::Tree, "Sheets and what is on them")
            .apply(task_pane::body("nav-list"))
            .mt(px(tokens::SPACE_6))
            .track_scroll(&scroll)
            .children(listed)
            .children(empty);
        // The box has the keyboard when the pane opens, as in Excel.
        self.task_panes.entering = false;
        let pane = self
            .task_pane(PaneId::Navigation, &focus, None, window, cx)
            .child(search)
            .child(list)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                if let Some(lit) = this.lit_row() {
                    this.go_to_nav(lit, cx);
                } else if this.dialog_keys.on_control() {
                    this.dialog_space(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                // Escape empties the box before it leaves the pane.
                let nav = &mut this.task_panes.nav;
                if !this.dialog_keys.on_control() && !nav.search.text().is_empty() {
                    nav.search = TextBuffer::default();
                    cx.notify();
                } else {
                    this.leave_task_pane(window, cx);
                }
            }))
            // Right and Left open and close the sheet of the row the
            // keyboard is on, before the box or the list takes them.
            .capture_action(cx.listener(|this, _: &MoveRight, _, cx| this.turn_lit(true, cx)))
            .capture_action(cx.listener(|this, _: &MoveLeft, _, cx| this.turn_lit(false, cx)))
            // Space, which is typing and no command, goes to the row.
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let keystroke = &event.keystroke;
                if keystroke.key == "space"
                    && !keystroke.modifiers.modified()
                    && let Some(lit) = this.lit_row()
                {
                    this.go_to_nav(lit, cx);
                    cx.stop_propagation();
                }
            }));
        self.text_keys(pane, TextTarget::Navigation, cx)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext, size};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::{Access as Seen, seen};
    use crate::workbook::key_bindings;

    fn at(cell: &str) -> CellRef {
        cell.parse().unwrap()
    }

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let first = book.first_sheet();
        book.set_input(first, at("B2"), "5").unwrap();
        book.define_name("Rate", None, "=Sheet1!$D$4").unwrap();
        let second = book.add_sheet(Some("Other"), None).unwrap();
        book.set_input(second, at("C3"), "5").unwrap();
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.simulate_resize(size(px(1280.), px(800.)));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn rows() -> Vec<Seen> {
        seen::last_frame()
            .into_iter()
            .filter(|a| a.role == Role::TreeItem)
            .collect()
    }

    fn names() -> Vec<String> {
        rows().into_iter().map(|a| a.label.to_string()).collect()
    }

    fn focused_row() -> Option<String> {
        let row = rows().into_iter().find(|a| a.current);
        row.map(|a| a.label.to_string())
    }

    #[gpui::test]
    fn the_pane_lists_searches_and_goes_to_things(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(ToggleNavigation);
        vcx.run_until_parked();
        assert!(
            seen::last_frame()
                .iter()
                .any(|a| a.role == Role::Pane && a.label == "Navigation")
        );
        assert_eq!(names(), ["Sheet1", "Sheet1!B2", "Rate", "Other"]);
        let sheets: Vec<_> = rows().iter().map(|a| (a.selected, a.expanded)).collect();
        assert_eq!(sheets[0], (Some(true), Some(true)));
        assert_eq!(sheets[3], (Some(false), Some(false)));
        // A reader hears each thing's place on its sheet.
        let tree: Vec<_> = rows().iter().map(|a| (a.level, a.place)).collect();
        assert_eq!(
            tree,
            [
                (Some(1), Some((1, 2))),
                (Some(2), Some((1, 2))),
                (Some(2), Some((2, 2))),
                (Some(1), Some((2, 2))),
            ]
        );
        // The box has the keyboard, and what is typed narrows the list.
        vcx.simulate_input("c3");
        vcx.run_until_parked();
        assert_eq!(names(), ["Other", "Other!C3"]);
        // Tab to the list, down to the cells, Enter.
        vcx.simulate_keystrokes("tab");
        vcx.run_until_parked();
        assert_eq!(focused_row().as_deref(), Some("Other"));
        vcx.simulate_keystrokes("down enter");
        vcx.run_until_parked();
        let place = wb.read_with(vcx, |wb, _| {
            let sheet = wb.state.book.sheet_name(wb.state.sheet()).to_owned();
            (sheet, wb.state.active())
        });
        assert_eq!(place, ("Other".to_owned(), at("C3")));
        // The pane keeps the keyboard. Escape in the box empties it, and
        // the sheet gone to stays open like the first.
        vcx.simulate_keystrokes("shift-tab escape");
        vcx.run_until_parked();
        assert_eq!(
            names(),
            ["Sheet1", "Sheet1!B2", "Rate", "Other", "Other!C3"]
        );
        // Left closes the sheet and Right opens it.
        vcx.simulate_keystrokes("tab left");
        vcx.run_until_parked();
        assert_eq!(names(), ["Sheet1", "Sheet1!B2", "Rate", "Other"]);
        vcx.simulate_keystrokes("right");
        vcx.run_until_parked();
        assert_eq!(names().len(), 5);
        // An edit shows at once.
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.select(at("H8"), false);
                s.type_text("7");
                s.confirm(true);
            });
        });
        vcx.run_until_parked();
        assert_eq!(names()[5], "Other!H8");
        // Escape leaves the pane open, and the command closes it.
        vcx.simulate_keystrokes("escape");
        let grid = wb.update_in(vcx, |wb, window, _| wb.focus.is_focused(window));
        assert!(grid);
        vcx.dispatch_action(ToggleNavigation);
        vcx.run_until_parked();
        assert!(rows().is_empty());
    }

    #[gpui::test]
    fn a_large_sheet_is_read_behind_the_pane(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update(vcx, |wb, _| {
            let sheet = wb.state.sheet();
            for i in 0..MOST_AT_ONCE as u32 + 1 {
                let cell = CellRef::new(10 + i, 0);
                let one = zcel_core::CellValue::Number(1.);
                wb.state.book.load_value(sheet, cell, "1", one);
            }
        });
        vcx.dispatch_action(ToggleNavigation);
        vcx.run_until_parked();
        let block = format!("Sheet1!A11:A{}", 11 + MOST_AT_ONCE);
        assert_eq!(names(), ["Sheet1", "Sheet1!B2", "Rate", &block, "Other"]);
        // Until an edit is read the pane has what it had.
        let type_in = |vcx: &mut VisualTestContext, cell: &str| {
            wb.update(vcx, |wb, cx| {
                wb.apply(cx, |s| {
                    s.select(at(cell), false);
                    s.type_text("7");
                    s.confirm(true);
                });
                wb.read_nav_lists(cx);
                assert!(wb.task_panes.nav.reading.is_some());
                assert_eq!(wb.task_panes.nav.lists.len(), 1);
            });
        };
        type_in(vcx, "D2");
        // Another edit meanwhile is not lost.
        type_in(vcx, "F2");
        vcx.run_until_parked();
        let listed = names();
        for cell in ["Sheet1!D2", "Sheet1!F2"] {
            assert!(listed.iter().any(|n| n == cell), "{listed:?}");
        }
        assert!(wb.read_with(vcx, |wb, _| wb.task_panes.nav.reading.is_none()));
    }
}
