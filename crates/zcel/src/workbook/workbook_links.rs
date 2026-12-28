//! Workbook Links (Data > Workbook Links): the other workbooks the
//! formulas read, each with what reads it again, leads it elsewhere or
//! breaks it, and what opening the workbook does about them.
//!
//! A link's file is read (`link_sources.rs`) only when the person asks: by refreshing or changing the link here, by
//! typing a formula that reads it, by answering Update when the workbook
//! opens, or because they have it open. A path that came with a file is
//! not so much as looked for before that: it may lead to another computer,
//! which would learn who asks, and one that does is asked about again by
//! that computer's name. What is shown, typed and undone is
//! `state/book_links.rs`'s.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::accesskit::{Action as A11yAction, Role};
use gpui::{
    App, Context, Div, ElementId, PathPromptOptions, PromptLevel, SharedString, Stateful, Window,
    WindowHandle, WindowId, actions, div, prelude::*, px,
};
use zcel_core::formula::book_file_name;
use zcel_core::{LinkUpdate, LinkUse};

use super::a11y_shell::{Access, guarded};
use super::backstage::shown_folder;
use super::controls::Button;
use super::document::{Notice, same_file};
use super::link_sources::Sources;
use super::task_pane::{self, PaneId};
use super::tokens::{self, TokenStyle};
use super::{Cancel, Confirm, Workbook, arrange, colors, dialog};

actions!(zcel, [WorkbookLinks]);

/// The message bar, as `final_mark.rs` has its own.
const BAR_H: f32 = 27.;
const BAR_BUTTON_H: f32 = 21.;

/// How many workbooks may hand a change on to one another. Workbooks that
/// read each other in a circle would go on for ever.
const MOST_HANDED_ON: u8 = 32;

/// How a link's source was found the last time it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Status {
    Reading,
    Refreshed,
    Failed(String),
}

#[derive(Default)]
pub(super) struct LinksUi {
    /// By the link's path.
    pub(super) status: HashMap<String, Status>,
    /// The link whose commands show: the first until one is chosen, and
    /// none for a path no link has.
    expanded: Option<String>,
    /// The workbook opened with links that wait to be updated, which the
    /// message bar says.
    pub(super) waiting: bool,
    /// The links being read.
    pub(super) sources: Sources,
    /// The question asked when this workbook opened.
    asked: Option<Arc<()>>,
    /// The revision last handed to the workbooks that read this one.
    handed_on: Option<u64>,
    /// The revision another workbook's change made here, and how many
    /// workbooks it came through.
    handed: Option<(u64, u8)>,
    /// What links to this workbook call it while it has no file, once
    /// another has any (`move_copy.rs`).
    pub(super) called: Option<String>,
}

/// Whether two paths are written alike. Nothing is asked of the disk.
pub(super) fn same_text(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn folder(path: &str) -> &str {
    path[..path.len() - book_file_name(path).len()].trim_end_matches(['/', '\\'])
}

/// A workbook's path as links to it hold it.
pub(super) fn link_path(path: &Path) -> String {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    shown_folder(&path.display().to_string())
}

pub(super) fn other_windows(cx: &App) -> impl Iterator<Item = WindowHandle<Workbook>> {
    let windows = cx.windows().into_iter();
    windows.filter_map(|w| w.downcast::<Workbook>())
}

impl Workbook {
    pub(super) fn workbook_links_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &WorkbookLinks, window, cx| {
            this.toggle_task_pane(PaneId::WorkbookLinks, window, cx);
        }))
    }

    /// Before the window is drawn: takes note of the workbooks open,
    /// reads the links formulas just typed need, and hands what changed
    /// here to the workbooks that read this one.
    pub(super) fn settle_links(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let here = window.window_handle().window_id();
        let mine = self.path.as_deref().map(link_path);
        if let (Some(path), Some(_)) = (&mine, &self.links_ui.called)
            && !self.is_busy()
            && !self.is_calculating()
        {
            let was = self.links_ui.called.take().expect("just looked at");
            self.lead_readers(was, path.clone(), cx);
        }
        let mine = mine.or_else(|| self.links_ui.called.clone());
        let links = self.state.book.external_books().iter();
        let links = links
            .filter(|b| !b.broken && !b.path.is_empty())
            .map(|b| b.path.clone())
            .collect();
        // One still being read has nothing to give yet.
        let ready = mine.clone().filter(|_| self.loading.is_none());
        let mut open: Vec<String> = Vec::new();
        for path in arrange::say_book(cx, here, ready, links) {
            let own = mine.as_deref().is_some_and(|m| same_text(m, &path));
            if !own && !open.iter().any(|p| same_text(p, &path)) {
                open.push(path);
            }
        }
        self.state.set_open_books(open);
        self.state.set_own_file(mine.clone());
        let wanted = self.state.take_wanted_links();
        if !wanted.is_empty() {
            let this = cx.entity().downgrade();
            // Another window's workbook is not read while this is drawn.
            window.defer(cx, move |window, cx| {
                let _ = this.update(cx, |wb, cx| wb.read_links(wanted, window, cx));
            });
        }
        self.hand_on(here, mine, cx);
    }

    /// Hands the book to the open workbooks whose formulas read it, once
    /// for every change.
    fn hand_on(&mut self, here: WindowId, path: Option<String>, cx: &mut Context<Self>) {
        let revision = self.state.revision();
        // Values of a calculation under way are handed on when it is done.
        if self.links_ui.handed_on == Some(revision)
            || self.loading.is_some()
            || self.is_calculating()
        {
            return;
        }
        self.links_ui.handed_on = Some(revision);
        let renamed = self.state.take_renamed();
        let through = match self.links_ui.handed {
            Some((at, through)) if at == revision => through,
            _ => 0,
        };
        let Some(path) = path.filter(|_| through < MOST_HANDED_ON) else {
            return;
        };
        if !arrange::is_read_by_others(cx, here, &path) {
            return;
        }
        let book = self.state.book.clone();
        cx.defer(move |cx| {
            for handle in other_windows(cx).collect::<Vec<_>>() {
                let _ = handle.update(cx, |wb, _, cx| {
                    if !wb.reads_book(&path) {
                        return;
                    }
                    // Names before what they stand for: the link is read by
                    // the names the formulas use now.
                    let followed = wb.state.follow_renamed(&path, &renamed);
                    if wb.state.refresh_link(&path, &book) || followed {
                        wb.links_ui.handed = Some((wb.state.revision(), through + 1));
                        wb.links_ui.status.insert(path.clone(), Status::Refreshed);
                        cx.notify();
                    }
                });
            }
        });
    }

    /// Leads the links of open workbooks to this one, which was saved for
    /// the first time and was called `was`, to its file, as Excel does.
    fn lead_readers(&mut self, was: String, path: String, cx: &mut Context<Self>) {
        let book = self.state.book.clone();
        cx.defer(move |cx| {
            for handle in other_windows(cx).collect::<Vec<_>>() {
                let _ = handle.update(cx, |wb, _, cx| {
                    let read = wb.state.book.external_index(&was);
                    // One of several windows on it does it for all.
                    if let Some(index) = read.filter(|_| wb.leads_siblings()) {
                        wb.apply(cx, |s| s.change_link_source(index, &path, &book));
                    }
                });
            }
        });
    }

    /// Whether a link leads to the workbook at `path`.
    fn reads_book(&self, path: &str) -> bool {
        let mut links = self.state.book.external_books().iter();
        links.any(|b| !b.broken && same_text(&b.path, path))
    }

    fn refresh_all_links(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let links = self.state.book_links();
        let paths = links.iter().map(|u| u.path.clone()).collect();
        self.read_links(paths, window, cx);
    }

    /// What a workbook just opened does about its links, by its own
    /// setting: asks, waits in the message bar, or nothing. A file that
    /// says to update without asking is not taken at its word, since
    /// whoever made it wrote that.
    pub(super) fn links_on_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.links_ui = LinksUi::default();
        let links = self.state.book_links();
        if links.is_empty() {
            return;
        }
        match self.state.book.link_update() {
            LinkUpdate::Never => return,
            LinkUpdate::Ask if !window.has_active_prompt() => {}
            LinkUpdate::Ask | LinkUpdate::Always => {
                self.links_ui.waiting = true;
                return;
            }
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            "This workbook contains links to one or more external sources that could be unsafe.",
            Some(
                "If you trust the links, update them to get the latest data. Otherwise, you can \
                 keep working with the data you have.",
            ),
            &["Update", "Don\u{2019}t Update"],
            cx,
        );
        // Another file may have been opened here meanwhile, whose links
        // nobody was asked about.
        let asked = Arc::new(());
        self.links_ui.asked = Some(asked.clone());
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update_in(cx, |wb, window, cx| {
                    let now = wb.links_ui.asked.take();
                    if now.is_some_and(|now| Arc::ptr_eq(&now, &asked)) {
                        wb.refresh_all_links(window, cx);
                    }
                });
            }
        })
        .detach();
    }

    /// The bar that says links wait to be read, until it is closed.
    pub(super) fn render_links_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let slow = self.links_ui.sources.slow();
        if slow.is_none() && !self.links_ui.waiting && !self.state.has_unread_links() {
            return None;
        }
        let stop = dialog::button("Stop", cx, |this, _, cx| this.stop_links(cx));
        let update = dialog::button("Update Links", cx, |this, window, cx| {
            this.refresh_all_links(window, cx);
        });
        let close = dialog::button("Close", cx, |this, _, cx| {
            this.links_ui.waiting = false;
            this.state.leave_links_unread();
            cx.notify();
        });
        const TITLE: &str = "Links";
        let text: SharedString = if let Some(name) = slow {
            format!("Reading {name}\u{2026}").into()
        } else if self.links_ui.waiting {
            "Links to other workbooks have not been updated. Update them if you trust their sources."
                .into()
        } else {
            "Some formulas read cells of other workbooks that have not been read yet.".into()
        };
        Some(
            Access::new(Role::Alert, format!("{TITLE}. {text}"))
                .apply(div().id("links-bar"))
                .h(px(BAR_H))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(tokens::SPACE_12))
                .px(px(tokens::SPACE_12))
                .bg(colors::bg4())
                .border_b_1()
                .border_color(colors::stroke1())
                .type_body()
                .text_color(colors::fg1())
                .child(div().flex_none().semibold().child(TITLE))
                .child(div().min_w_0().truncate().child(text))
                .map(|bar| {
                    let small = |button: Stateful<Div>| button.h(px(BAR_BUTTON_H)).flex_none();
                    if slow.is_some() {
                        return bar.child(small(stop));
                    }
                    bar.child(small(update))
                        .child(div().flex_1())
                        .child(small(close))
                }),
        )
    }

    /// Change Source: asks for the workbook, reads it and leads the link
    /// to it.
    fn change_source(&mut self, link: String, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Change Source".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |wb, window, cx| {
                wb.change_source_to(link, path, window, cx);
            });
        })
        .detach();
    }

    fn change_source_to(
        &mut self,
        link: String,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .path
            .as_deref()
            .is_some_and(|own| same_file(own, &path))
        {
            self.notice = Some(Notice::error(
                "A workbook can\u{2019}t be the source of its own links.",
            ));
            cx.notify();
            return;
        }
        let path = link_path(&path);
        let read = self.read_chosen(&path, cx);
        cx.spawn_in(window, async move |this, cx| {
            let source = read.await;
            let _ = this.update(cx, |wb, cx| match source {
                Ok(book) => {
                    let links = wb.state.book_links();
                    let Some(index) = links.iter().find(|u| u.path == link).map(|u| u.index) else {
                        return;
                    };
                    wb.apply(cx, |s| s.change_link_source(index, &path, &book));
                    wb.links_ui.status.remove(&link);
                    wb.links_ui.status.insert(path.clone(), Status::Refreshed);
                    wb.links_ui.expanded = Some(path);
                    cx.notify();
                }
                Err(why) => {
                    let name = book_file_name(&path);
                    let said = format!("Couldn\u{2019}t read {name}. {why}");
                    wb.notice = Some(Notice::error(said));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Formulas become the values they show, so not before they are worked
    /// out.
    fn break_links(&mut self, links: &[usize], cx: &mut Context<Self>) {
        if !self.is_calculating() {
            self.apply(cx, |s| s.break_links(links));
        }
    }

    fn find_next_link(&mut self, link: &LinkUse, cx: &mut Context<Self>) {
        let mut found = false;
        self.apply(cx, |s| found = s.find_next_link(link.index));
        if !found {
            self.notice = Some(Notice::info(if link.in_name {
                "No cell that shows reads this link. A name does: see the Name Manager."
            } else {
                "No cell that shows reads this link."
            }));
        }
    }

    pub(super) fn render_links_pane(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let links = self.state.book_links();
        let update = self.state.book.link_update();
        let scroll = self.task_panes.scroll.clone();
        let first = ElementId::from(if links.is_empty() {
            "links-setting-0"
        } else {
            "links-refresh-all"
        });
        let expanded = match &links[..] {
            [only] => Some(only.path.clone()),
            [first, ..] => {
                let chosen = self.links_ui.expanded.clone();
                Some(chosen.unwrap_or_else(|| first.path.clone()))
            }
            [] => None,
        };
        let parts: Vec<gpui::AnyElement> = dialog::scrolled(&scroll, || {
            let mut parts: Vec<gpui::AnyElement> = Vec::new();
            if links.is_empty() {
                let said = "This workbook has no links to other workbooks.";
                parts.push(label("links-none", said).into_any_element());
            } else {
                let all: Vec<usize> = links.iter().map(|l| l.index).collect();
                let refresh = command(("links-refresh-all").into(), "Refresh all", cx, {
                    |this, window, cx| this.refresh_all_links(window, cx)
                });
                let stop = self.links_ui.sources.is_reading().then(|| {
                    command(("links-stop").into(), "Stop", cx, |this, _, cx| {
                        this.stop_links(cx);
                    })
                });
                let break_all = command(("links-break-all").into(), "Break all", cx, {
                    move |this, _, cx| this.break_links(&all, cx)
                });
                let row = div().flex().gap(px(tokens::SPACE_8));
                let row = row.child(refresh).child(break_all).children(stop);
                parts.push(row.into_any_element());
                let list = Access::new(Role::List, "Links")
                    .apply(div().id("links-list"))
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SPACE_8));
                let count = links.len();
                let cards = links.iter().enumerate().map(|(i, link)| {
                    let open = expanded.as_deref() == Some(link.path.as_str());
                    self.link_card(i, count, link, open, cx)
                });
                parts.push(list.children(cards).into_any_element());
            }
            parts.push(settings(update, cx).into_any_element());
            parts
        });
        let body = task_pane::body("links-body")
            .track_scroll(&scroll)
            .pt(px(task_pane::BODY_INSET))
            .gap(px(tokens::SPACE_12))
            .items_start()
            .children(parts);
        let focus = self.task_panes.focus.clone();
        self.task_pane(PaneId::WorkbookLinks, &focus, Some(first), window, cx)
            .child(body)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.dialog_space(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.leave_task_pane(window, cx);
            }))
    }

    /// A link: its file name, which shows and hides the rest, its folder,
    /// what became of reading it, and its commands.
    fn link_card(
        &self,
        i: usize,
        count: usize,
        link: &LinkUse,
        open: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = book_file_name(&link.path).to_owned();
        let path = link.path.clone();
        let toggle = {
            let path = path.clone();
            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                this.links_ui.expanded = Some(if open { String::new() } else { path.clone() });
                cx.notify();
            }
        };
        let head = task_pane::button(
            ("links-head", i),
            Access::new(Role::Button, name.clone()).expanded(open),
            Button::Subtle { on: false },
            cx,
            toggle.clone(),
        )
        .w_full()
        .justify_start()
        .child(
            div()
                .min_w_0()
                .truncate()
                .semibold()
                .child(SharedString::from(name.clone())),
        );
        // A screen reader opens and closes it rather than presses it.
        let toggle = guarded(std::rc::Rc::new(toggle));
        let by_reader = cx.listener(move |this, _: &(), window, cx| toggle(this, window, cx));
        let action = if open {
            A11yAction::Collapse
        } else {
            A11yAction::Expand
        };
        let head = head.on_a11y_action(action, move |_, window, cx| by_reader(&(), window, cx));
        let card = Access::new(Role::ListItem, name.clone())
            .place(i, count)
            .apply(div().id(("links-card", i)))
            .w_full()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_8))
            .child(head);
        if !open {
            return card;
        }
        let status = match self.links_ui.status.get(&link.path) {
            None => "The linked workbook hasn\u{2019}t been refreshed. For updated data, \
                     refresh it."
                .to_owned(),
            Some(Status::Reading) => "Refreshing\u{2026}".to_owned(),
            Some(Status::Refreshed) => "Refreshed.".to_owned(),
            Some(Status::Failed(why)) => why.clone(),
        };
        let web = zcel_io::links::is_web(&path);
        let mut commands: Vec<Stateful<Div>> = Vec::new();
        let mut add = |id: &'static str, text: &'static str, press: LinkPress| {
            let link = link.clone();
            commands.push(command(
                (id, i).into(),
                text,
                cx,
                move |this, window, cx| {
                    press(this, &link, window, cx);
                },
            ));
        };
        if !link.cells.is_empty() {
            add("links-find", "Find next", |this, link, _, cx| {
                this.find_next_link(link, cx);
            });
        }
        add("links-refresh", "Refresh", |this, link, window, cx| {
            this.read_links(vec![link.path.clone()], window, cx);
        });
        if !web {
            add("links-open", "Open workbook", |this, link, window, cx| {
                this.open_link(link.path.clone(), window, cx);
            });
        }
        add("links-change", "Change source", |this, link, window, cx| {
            this.change_source(link.path.clone(), window, cx);
        });
        add("links-break", "Break links", |this, link, _, cx| {
            this.break_links(&[link.index], cx);
        });
        let mut more = Vec::new();
        if link.in_name {
            more.push("A name reads this link; breaking it leaves the name as it is.");
        }
        if link.elsewhere {
            more.push("Something besides cells reads this link, such as a chart.");
        }
        let place = match folder(&path) {
            "" => "Folder not known".to_owned(),
            folder => folder.to_owned(),
        };
        card.child(label(("links-folder", i), place).text_color(colors::fg2()))
            .child(label(("links-status", i), status))
            .children(
                more.into_iter()
                    .enumerate()
                    .map(|(n, said)| label(("links-more", i * 2 + n), said)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(tokens::SPACE_8))
                    .children(commands),
            )
    }
}

/// What a button of a link's card does.
type LinkPress = fn(&mut Workbook, &LinkUse, &mut Window, &mut Context<Workbook>);

fn label(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    let text = text.into();
    Access::new(Role::Label, text.clone())
        .apply(div().id(id.into()))
        .w_full()
        .child(text)
}

fn command(
    id: ElementId,
    text: &'static str,
    cx: &mut Context<Workbook>,
    press: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let access = Access::new(Role::Button, text);
    task_pane::button(id, access, Button::Standard, cx, press).child(text)
}

/// Refresh settings: what opening the workbook does about its links.
fn settings(now: LinkUpdate, cx: &mut Context<Workbook>) -> Stateful<Div> {
    let choices = [
        (LinkUpdate::Ask, "Ask before refreshing links"),
        (
            LinkUpdate::Always,
            "Offer to refresh links in the message bar",
        ),
        (LinkUpdate::Never, "Don\u{2019}t refresh links"),
    ];
    let choices = choices.into_iter().enumerate().map(|(i, (update, text))| {
        let on = update == now;
        task_pane::button(
            ElementId::from(SharedString::from(format!("links-setting-{i}"))),
            Access::new(Role::RadioButton, text).toggled(on).place(i, 3),
            Button::Subtle { on },
            cx,
            move |this, _, cx| this.apply(cx, |s| s.set_link_update(update)),
        )
        .w_full()
        .justify_start()
        .child(text)
    });
    Access::new(Role::RadioGroup, "When this workbook opens")
        .apply(div().id("links-settings"))
        .w_full()
        .flex()
        .flex_col()
        .child(div().type_body_strong().child("When this workbook opens"))
        .children(choices)
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext, size};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::test_folder::Folder;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn labels() -> Vec<String> {
        let frame = seen::last_frame().into_iter();
        frame.map(|a| a.label.to_string()).collect()
    }

    fn says(text: &str) -> bool {
        labels().iter().any(|l| l.contains(text))
    }

    fn numbers(n: f64) -> Book {
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_input(s, at("A1"), &n.to_string()).unwrap();
        book
    }

    fn write(book: &Book, path: &Path) {
        zcel_io::save(book, book.first_sheet(), path).unwrap();
    }

    /// A folder with `Source.xlsx`, whose A1 is 5, and `Book.xlsx`, whose
    /// A1 reads it and was saved when it was 1.
    fn pair(update: LinkUpdate) -> (Folder, PathBuf, PathBuf) {
        let dir = Folder::new("book-links");
        let (source, path) = (dir.join("Source.xlsx"), dir.join("Book.xlsx"));
        write(&numbers(5.), &source);
        let mut book = Book::new();
        let link = book.add_external(&link_path(&source));
        let sheet = book.first_sheet();
        let folder = dir.display();
        let sep = std::path::MAIN_SEPARATOR;
        book.set_input(
            sheet,
            at("A1"),
            &format!("='{folder}{sep}[Source.xlsx]Sheet1'!A1"),
        )
        .unwrap();
        book.update_link(link, &numbers(1.));
        book.set_link_update(update);
        write(&book, &path);
        (dir, source, path)
    }

    fn window(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        cx.executor().allow_parking();
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.simulate_resize(size(px(1280.), px(800.)));
        wb.update_in(vcx, |wb, window, cx| {
            let focus = wb.focus.clone();
            window.focus(&focus, cx);
        });
        (wb, vcx)
    }

    fn open(wb: &Entity<Workbook>, path: &Path, vcx: &mut VisualTestContext) {
        wb.update_in(vcx, |wb, window, cx| {
            wb.load_in_place(path.to_path_buf(), window, cx);
        });
        vcx.run_until_parked();
    }

    fn shown(wb: &Entity<Workbook>, cell: &str, vcx: &mut VisualTestContext) -> String {
        wb.update(vcx, |wb, _| {
            let sheet = wb.state.sheet();
            let value = wb.state.book.get(sheet, at(cell));
            value.map_or_else(String::new, ToString::to_string)
        })
    }

    #[gpui::test]
    fn opening_asks_and_reads_the_source_only_on_update(cx: &mut TestAppContext) {
        let (_dir, _, path) = pair(LinkUpdate::Ask);
        let (wb, vcx) = window(cx);
        open(&wb, &path, vcx);
        assert!(vcx.has_pending_prompt());
        assert_eq!(shown(&wb, "A1", vcx), "1");
        vcx.simulate_prompt_answer("Don\u{2019}t Update");
        vcx.run_until_parked();
        assert_eq!(shown(&wb, "A1", vcx), "1");
        assert!(!wb.update(vcx, |wb, _| wb.is_dirty()));

        open(&wb, &path, vcx);
        vcx.simulate_prompt_answer("Update");
        vcx.run_until_parked();
        assert_eq!(shown(&wb, "A1", vcx), "5");
        assert!(wb.update(vcx, |wb, _| wb.is_dirty()));
    }

    #[gpui::test]
    fn a_file_cannot_have_its_links_read_unasked(cx: &mut TestAppContext) {
        let (_dir, _, path) = pair(LinkUpdate::Always);
        let (wb, vcx) = window(cx);
        open(&wb, &path, vcx);
        assert!(!vcx.has_pending_prompt());
        assert_eq!(shown(&wb, "A1", vcx), "1");
        assert!(says("have not been updated"));
        wb.update_in(vcx, |wb, window, cx| wb.refresh_all_links(window, cx));
        vcx.run_until_parked();
        assert_eq!(shown(&wb, "A1", vcx), "5");
        assert!(!says("have not been updated"));

        let (_dir, _, path) = pair(LinkUpdate::Never);
        open(&wb, &path, vcx);
        assert!(!vcx.has_pending_prompt());
        assert!(!says("have not been updated"));
        assert_eq!(shown(&wb, "A1", vcx), "1");
    }

    #[gpui::test]
    fn the_pane_lists_refreshes_changes_and_breaks_links(cx: &mut TestAppContext) {
        let (dir, _, path) = pair(LinkUpdate::Never);
        let (wb, vcx) = window(cx);
        open(&wb, &path, vcx);
        vcx.dispatch_action(WorkbookLinks);
        vcx.run_until_parked();
        for label in ["Source.xlsx", "Refresh all", "Find next", "Change source"] {
            assert!(labels().iter().any(|l| l == label), "{label}");
        }
        assert!(says("hasn\u{2019}t been refreshed"));
        wb.update_in(vcx, |wb, window, cx| wb.refresh_all_links(window, cx));
        vcx.run_until_parked();
        assert!(says("Refreshed."));
        assert_eq!(shown(&wb, "A1", vcx), "5");

        let other = dir.join("Other.xlsx");
        write(&numbers(9.), &other);
        wb.update_in(vcx, |wb, window, cx| {
            let link = wb.state.book_links()[0].path.clone();
            wb.change_source_to(link, other, window, cx);
        });
        vcx.run_until_parked();
        assert_eq!(shown(&wb, "A1", vcx), "9");
        assert!(says("Other.xlsx"));

        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.break_links(&[0])));
        vcx.run_until_parked();
        assert_eq!(shown(&wb, "A1", vcx), "9");
        assert!(says("no links to other workbooks"));
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.undo();
                s.undo();
            });
        });
        vcx.run_until_parked();
        assert!(says("Source.xlsx"));
        assert_eq!(shown(&wb, "A1", vcx), "5");
    }

    #[gpui::test]
    fn a_source_that_is_gone_leaves_the_values(cx: &mut TestAppContext) {
        let (_dir, source, path) = pair(LinkUpdate::Never);
        std::fs::remove_file(source).unwrap();
        let (wb, vcx) = window(cx);
        open(&wb, &path, vcx);
        vcx.dispatch_action(WorkbookLinks);
        wb.update_in(vcx, |wb, window, cx| wb.refresh_all_links(window, cx));
        vcx.run_until_parked();
        assert_eq!(shown(&wb, "A1", vcx), "1");
        assert!(says("moved, renamed or deleted"));
    }

    #[gpui::test]
    fn an_open_source_is_followed(cx: &mut TestAppContext) {
        let (_dir, source, path) = pair(LinkUpdate::Never);
        let (from, vcx) = window(cx);
        open(&from, &source, vcx);
        let (wb, vcx) = window(vcx);
        open(&wb, &path, vcx);
        let formula = wb.update(vcx, |wb, cx| {
            cx.notify();
            wb.state.select(at("A1"), false);
            wb.state.formula_text().into_owned()
        });
        assert_eq!(formula, "=[Source.xlsx]Sheet1!A1");
        from.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.select(at("A1"), false);
                s.type_text("44");
                s.commit();
            });
        });
        vcx.run_until_parked();
        assert_eq!(shown(&wb, "A1", vcx), "44");
        // A reference typed by the file name alone.
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.select(at("B1"), false);
                s.type_text("=[Source.xlsx]Sheet1!A1*2");
                assert!(s.commit(), "{:?}", s.error());
            });
        });
        vcx.run_until_parked();
        assert_eq!(shown(&wb, "B1", vcx), "88");
    }

    /// Excel 16: a workbook that is open follows a name renamed in another,
    /// and the renaming taken back.
    #[gpui::test]
    fn a_name_renamed_in_an_open_source_is_followed(cx: &mut TestAppContext) {
        let (_dir, source, path) = pair(LinkUpdate::Never);
        let (from, vcx) = window(cx);
        open(&from, &source, vcx);
        from.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.define_name("Rate", None, "Sheet1!$A$1").unwrap();
            });
        });
        let (wb, vcx) = window(vcx);
        open(&wb, &path, vcx);
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.select(at("B1"), false);
                s.type_text("=Source.xlsx!Rate*2");
                assert!(s.commit(), "{:?}", s.error());
                s.select(at("B1"), false);
            });
        });
        vcx.run_until_parked();
        assert_eq!(shown(&wb, "B1", vcx), "10");
        let formula = |vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| wb.state.formula_text().into_owned())
        };
        let change = |vcx: &mut VisualTestContext, f: &dyn Fn(&mut crate::state::GridState)| {
            from.update(vcx, |wb, cx| wb.apply(cx, |s| f(s)));
            vcx.run_until_parked();
        };
        change(vcx, &|s| {
            s.edit_name(("Rate", None), "Tax", None, "Sheet1!$A$1")
                .unwrap();
        });
        assert_eq!(formula(vcx), "=Source.xlsx!Tax*2");
        assert_eq!(shown(&wb, "B1", vcx), "10");
        change(vcx, &|s| {
            s.select(at("A1"), false);
            s.type_text("7");
            assert!(s.commit());
        });
        assert_eq!(shown(&wb, "B1", vcx), "14");
        change(vcx, &|s| {
            s.undo();
            s.undo();
        });
        assert_eq!(formula(vcx), "=Source.xlsx!Rate*2");
        assert_eq!(shown(&wb, "B1", vcx), "10");
    }

    /// A workbook at a path of its own whose A1 reads the workbook at
    /// `source`, which is no file here, and says to update `update`.
    fn linked_to(source: &str, update: LinkUpdate) -> (Folder, PathBuf) {
        let dir = Folder::new("book-links");
        let path = dir.join("Book.xlsx");
        let mut book = Book::new();
        let link = book.add_external(source);
        let sheet = book.first_sheet();
        let name = book_file_name(source);
        let place = &source[..source.len() - name.len()];
        book.set_input(sheet, at("A1"), &format!("='{place}[{name}]Sheet1'!A1"))
            .unwrap();
        book.update_link(link, &numbers(1.));
        book.set_link_update(update);
        write(&book, &path);
        (dir, path)
    }

    fn touched(host: &str) -> bool {
        let touched = super::super::link_sources::TOUCHED.lock().unwrap();
        touched.iter().any(|p| p.contains(host))
    }

    #[gpui::test]
    fn another_computer_is_asked_about_by_name_and_left_alone_till_then(cx: &mut TestAppContext) {
        const HOST: &str = "zcel-test-no-such-1";
        let source = format!(r"\\{HOST}\share\Source.xlsx");
        for update in [LinkUpdate::Ask, LinkUpdate::Always, LinkUpdate::Never] {
            let (_dir, path) = linked_to(&source, update);
            let (wb, vcx) = window(cx);
            open(&wb, &path, vcx);
            if update == LinkUpdate::Ask {
                vcx.simulate_prompt_answer("Update");
                vcx.run_until_parked();
            } else {
                assert!(!vcx.has_pending_prompt());
                // Nothing an open workbook does reads it.
                vcx.dispatch_action(WorkbookLinks);
                wb.update_in(vcx, |wb, _, cx| {
                    let link = wb.state.book_links()[0].clone();
                    wb.find_next_link(&link, cx);
                    wb.apply(cx, |s| {
                        s.begin_edit();
                        s.commit();
                        s.copy(false);
                        s.select(at("C3"), false);
                        s.paste(None);
                        s.undo();
                        s.redo();
                    });
                });
                vcx.run_until_parked();
                assert!(!vcx.has_pending_prompt());
                assert!(!touched(HOST));
                wb.update_in(vcx, |wb, window, cx| wb.refresh_all_links(window, cx));
                vcx.run_until_parked();
            }
            let (question, detail) = vcx.pending_prompt().expect("asks");
            assert!(question.contains(HOST), "{question}");
            assert!(detail.contains(&source), "{detail}");
            assert!(!touched(HOST));
            vcx.simulate_prompt_answer("Don\u{2019}t Connect");
            vcx.run_until_parked();
            assert!(!vcx.has_pending_prompt());
            assert!(!touched(HOST));
            assert_eq!(shown(&wb, "A1", vcx), "1");
            let status = wb.update(vcx, |wb, _| wb.links_ui.status.get(&source).cloned());
            assert!(matches!(status, Some(Status::Failed(why)) if why.contains(HOST)));
            // To open it is to connect too.
            wb.update_in(vcx, |wb, window, cx| {
                wb.open_link(source.clone(), window, cx)
            });
            assert!(vcx.pending_prompt().unwrap().0.contains(HOST));
            vcx.simulate_prompt_answer("Don\u{2019}t Connect");
            vcx.run_until_parked();
        }
    }

    #[cfg(windows)]
    #[gpui::test]
    fn a_drive_that_is_another_computers_is_asked_about_too(cx: &mut TestAppContext) {
        let (_dir, source, path) = pair(LinkUpdate::Never);
        let link = link_path(&source);
        let drive = zcel_io::links::drive_of(&link).unwrap();
        // As if the drive the source is on were mapped, and the workbook
        // had come from another.
        let open_from = |from: &Path, wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
            open(wb, &path, vcx);
            wb.update(vcx, |wb, _| {
                wb.links_ui.sources.disks.0 = |_| false;
                wb.path = Some(from.to_path_buf());
            });
        };
        let refresh = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
            wb.update_in(vcx, |wb, window, cx| wb.refresh_all_links(window, cx));
            vcx.run_until_parked();
        };
        let (wb, vcx) = window(cx);
        open_from(Path::new(r"\\nas\books\Book.xlsx"), &wb, vcx);
        refresh(&wb, vcx);
        let (question, detail) = vcx.pending_prompt().expect("asks");
        assert!(question.contains(&format!("drive {drive}:")), "{question}");
        assert!(detail.contains(&link), "{detail}");
        assert!(!touched(&link));
        vcx.simulate_prompt_answer("Don\u{2019}t Connect");
        vcx.run_until_parked();
        assert!(!touched(&link));
        let status = wb.update(vcx, |wb, _| wb.links_ui.status.get(&link).cloned());
        assert!(matches!(status, Some(Status::Failed(why)) if why.contains("drive")));
        wb.update_in(vcx, |wb, window, cx| wb.open_link(link.clone(), window, cx));
        assert!(vcx.has_pending_prompt(), "to open it is to connect too");
        vcx.simulate_prompt_answer("Don\u{2019}t Connect");
        vcx.run_until_parked();
        // So is one that names no drive: it is on the one zcel is in.
        let bare = "/zcel-no-such-folder/Source.xlsx";
        wb.update_in(vcx, |wb, window, cx| {
            wb.read_links(vec![bare.into()], window, cx)
        });
        vcx.run_until_parked();
        assert!(vcx.has_pending_prompt(), "a path without a drive");
        vcx.simulate_prompt_answer("Don\u{2019}t Connect");
        vcx.run_until_parked();
        assert!(!touched("zcel-no-such-folder"));

        // Agreed to once, it is not asked about again.
        refresh(&wb, vcx);
        vcx.simulate_prompt_answer("Connect");
        vcx.run_until_parked();
        assert_eq!(shown(&wb, "A1", vcx), "5");
        refresh(&wb, vcx);
        assert!(!vcx.has_pending_prompt());

        // The drive the workbook itself is on was agreed to by opening it.
        open_from(&path, &wb, vcx);
        assert_eq!(shown(&wb, "A1", vcx), "1");
        refresh(&wb, vcx);
        assert!(!vcx.has_pending_prompt());
        assert_eq!(shown(&wb, "A1", vcx), "5");
    }

    #[gpui::test]
    fn the_other_place_of_a_link_is_asked_about_too(cx: &mut TestAppContext) {
        const HOST: &str = "zcel-test-no-such-2";
        let (_dir, source, path) = pair(LinkUpdate::Never);
        std::fs::remove_file(&source).unwrap();
        let (wb, vcx) = window(cx);
        open(&wb, &path, vcx);
        // As a file can have it: near by, and else far away.
        wb.update(vcx, |wb, _| {
            let mut books = wb.state.book.external_books().to_vec();
            books[0].alternate = Some(format!(r"\\{HOST}\share\Source.xlsx"));
            wb.state.book.set_external_books(books);
        });
        wb.update_in(vcx, |wb, window, cx| wb.refresh_all_links(window, cx));
        vcx.run_until_parked();
        assert!(vcx.pending_prompt().unwrap().0.contains(HOST));
        assert!(!touched(HOST));
        vcx.simulate_prompt_answer("Don\u{2019}t Connect");
        vcx.run_until_parked();
        assert!(!touched(HOST));
        let link = link_path(&source);
        let status = wb.update(vcx, |wb, _| wb.links_ui.status.get(&link).cloned());
        assert!(matches!(status, Some(Status::Failed(why)) if why.contains("moved")));
    }

    #[gpui::test]
    fn an_answer_is_about_the_workbook_that_asked(cx: &mut TestAppContext) {
        let (_dir, _, first) = pair(LinkUpdate::Ask);
        let (_other, _, second) = pair(LinkUpdate::Never);
        let (wb, vcx) = window(cx);
        open(&wb, &first, vcx);
        assert!(vcx.has_pending_prompt());
        open(&wb, &second, vcx);
        vcx.simulate_prompt_answer("Update");
        vcx.run_until_parked();
        assert_eq!(shown(&wb, "A1", vcx), "1", "nobody asked for its links");
    }

    #[gpui::test]
    fn what_is_no_file_is_refused_and_reading_can_be_stopped(cx: &mut TestAppContext) {
        let (_dir, path) = linked_to(r"\\.\pipe\zcel-test-pipe.xlsx", LinkUpdate::Never);
        let (wb, vcx) = window(cx);
        open(&wb, &path, vcx);
        wb.update_in(vcx, |wb, window, cx| {
            wb.refresh_all_links(window, cx);
            let link = wb.state.book_links()[0].path.clone();
            wb.open_link(link, window, cx);
        });
        vcx.run_until_parked();
        assert!(!vcx.has_pending_prompt());
        assert!(!touched("zcel-test-pipe"));

        let (_dir, _, path) = pair(LinkUpdate::Never);
        open(&wb, &path, vcx);
        wb.update_in(vcx, |wb, window, cx| {
            wb.refresh_all_links(window, cx);
            assert!(wb.links_ui.sources.is_reading());
            wb.stop_links(cx);
            assert!(!wb.links_ui.sources.is_reading());
        });
        vcx.run_until_parked();
        assert_eq!(shown(&wb, "A1", vcx), "1");
        wb.update_in(vcx, |wb, window, cx| wb.refresh_all_links(window, cx));
        vcx.run_until_parked();
        assert_eq!(shown(&wb, "A1", vcx), "5");
    }
}
