//! Move or Copy: the sheets selected, or copies of them, before another
//! sheet of the workbook, in another workbook that is open or in a new
//! one. What goes along is `zcel_core`'s `book/across.rs`; what the sheets
//! have in their workbook's file is read off the window's thread while the
//! dialog waits.
//!
//! Excel cannot undo a move or copy to another workbook. Here it is a step
//! in each of the two workbooks, and undoing one leaves the other as it is.
//! A sheet moved is never in neither: it is undone where it came from first
//! (`state/move_copy.rs`), and leaves only once the other workbook has it.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    App, AsyncWindowContext, Context, MouseButton, MouseDownEvent, PromptLevel, SharedString,
    Stateful, WeakEntity, Window, WindowHandle, div, prelude::*,
};
use zcel_core::{
    Arrival, Book, CarriedSheet, DateSystem, NameChoice, SheetId, SheetVisibility, SheetsCopied,
};

use crate::state::{ENTRY_OPEN, Moved};

use super::dialog_field::column;
use super::document::Notice;
use super::forms::Form;
use super::templates::Source;
use super::workbook_links::{link_path, other_windows, same_text};
use super::{Cancel, Confirm, Workbook, controls, dialog, document, widgets};

/// Width of Excel's Move or Copy dialog, and the height of its list.
const WIDTH: f32 = 260.;
const LIST_H: f32 = 150.;

/// Move or Copy, open.
pub(super) struct MoveOrCopyDialog {
    /// A new workbook, and those open; `book` is the one chosen.
    books: Vec<ToBook>,
    book: usize,
    /// The place in the list of the sheet to go before.
    picked: usize,
    copy: bool,
}

/// A workbook of "To book".
struct ToBook {
    name: SharedString,
    place: Place,
    /// Its sheets with a tab, each by its place in tab order, and after
    /// them the end. A new one has none.
    before: Vec<(usize, SharedString)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Place {
    New,
    Here,
    Window(WindowHandle<Workbook>),
}

impl MoveOrCopyDialog {
    fn before(&self) -> &[(usize, SharedString)] {
        &self.books[self.book].before
    }
}

/// The sheets of `book` to go before.
fn before(book: &Book) -> Vec<(usize, SharedString)> {
    let ids = book.sheet_ids();
    let shown = |id: &SheetId| book.sheet_visibility(*id) == SheetVisibility::Visible;
    let tabs = ids.iter().enumerate().filter(|(_, id)| shown(id));
    let mut before: Vec<(usize, SharedString)> = tabs
        .map(|(index, id)| (index, book.sheet_name(*id).to_owned().into()))
        .collect();
    before.push((ids.len(), "(move to end)".into()));
    before
}

/// Sheets on their way to another workbook.
struct Sent {
    sheets: Vec<SheetId>,
    to: Place,
    before: usize,
    moved: bool,
    /// What they have in their workbook's file.
    parts: HashMap<SheetId, Arc<CarriedSheet>>,
    /// The macros stay behind.
    macros: bool,
}

/// What the workbook that gets them is told.
struct Handed {
    sent: Sent,
    from: Book,
    from_path: String,
    names: HashMap<String, NameChoice>,
}

/// What came of it there.
struct Taken {
    sheets: Vec<(SheetId, SheetId)>,
    book: Book,
    path: String,
    /// Something of them stays behind.
    left: bool,
    step: Moved,
}

impl Handed {
    fn arrival<'a>(&'a self, path: Option<&'a str>) -> Arrival<'a> {
        Arrival {
            from: &self.from,
            from_path: &self.from_path,
            path,
            moved: self.sent.moved,
            names: &self.names,
            parts: &self.sent.parts,
        }
    }

    /// What to say of what did not come along, or is not as it was.
    fn said(
        &self,
        left: &[&'static str],
        renamed: &[(String, String)],
        to: DateSystem,
    ) -> Option<Notice> {
        let mut said = Vec::new();
        if !left.is_empty() {
            said.push(format!("Not brought along: {}.", left.join("; ")));
        }
        if self.sent.macros {
            said.push("Macros stay with the workbook the sheets are from.".to_owned());
        }
        let mut renamed: Vec<&str> = renamed.iter().map(|(_, new)| new.as_str()).collect();
        renamed.sort_unstable();
        if !renamed.is_empty() {
            said.push(format!("Names brought along as {}.", renamed.join(", ")));
        }
        match (self.from.date_system(), to) {
            (DateSystem::From1900, DateSystem::From1904) => said.push(LATER.to_owned()),
            (DateSystem::From1904, DateSystem::From1900) => said.push(EARLIER.to_owned()),
            _ => {}
        }
        (!said.is_empty()).then(|| Notice::warning(said.join(" ")))
    }
}

/// Excel keeps the numbers too, and says nothing.
const LATER: &str = "This workbook counts days from 1904 and the other from 1900: dates on the \
     sheets brought are four years and a day later here.";
const EARLIER: &str = "This workbook counts days from 1900 and the other from 1904: dates on the \
     sheets brought are four years and a day earlier here.";

impl Workbook {
    pub(super) fn open_move_or_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let here = window.window_handle().window_id();
        let mut books = vec![ToBook {
            name: "(new book)".into(),
            place: Place::New,
            before: Vec::new(),
        }];
        let mut listed: Vec<WindowHandle<Self>> = Vec::new();
        for handle in other_windows(cx) {
            if handle.window_id() == here {
                books.push(ToBook {
                    name: self.display_name().into(),
                    place: Place::Here,
                    before: before(&self.state.book),
                });
                continue;
            }
            let Ok(other) = handle.read(cx) else { continue };
            // A workbook in several windows is one.
            let known = |w: &WindowHandle<Self>| {
                (w.read(cx)).is_ok_and(|seen| seen.shares_book_with(other))
            };
            if other.loading.is_some() || self.shares_book_with(other) || listed.iter().any(known) {
                continue;
            }
            books.push(ToBook {
                name: other.display_name().into(),
                place: Place::Window(handle),
                before: before(&other.state.book),
            });
            listed.push(handle);
        }
        let own = books.iter().position(|b| b.place == Place::Here);
        let book = own.unwrap_or(0);
        let shown = self.state.book.sheet_index(self.state.sheet());
        let mut tabs = books[book].before.iter();
        let picked = tabs.position(|(index, _)| Some(*index) == shown);
        let form = Form::MoveOrCopy(MoveOrCopyDialog {
            picked: picked.unwrap_or(0),
            books,
            book,
            copy: false,
        });
        self.open_form(form, window, cx);
    }

    fn edit_move_or_copy(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut MoveOrCopyDialog)) {
        if let Some(Form::MoveOrCopy(d)) = &mut self.forms.dialog {
            f(d);
            cx.notify();
        }
    }

    fn apply_move_or_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::MoveOrCopy(d)) = &self.forms.dialog else {
            return;
        };
        let (copy, to) = (d.copy, d.books[d.book].place);
        let before = d.before().get(d.picked).map_or(0, |(index, _)| *index);
        if to != Place::Here {
            self.send_sheets(to, before, !copy, window, cx);
            return;
        }
        self.close_form(window, cx);
        self.copy_or_move_here(copy, before, cx);
    }

    /// Copies or moves the sheets selected within the workbook.
    pub(super) fn copy_or_move_here(&mut self, copy: bool, before: usize, cx: &mut Context<Self>) {
        let made = self.state.steps_made();
        let mut result = Ok(());
        self.update(cx, |s| {
            if copy {
                result = s.copy_sheet_to(before);
            } else {
                s.move_sheet_before(before);
            }
        });
        if let Err(e) = result {
            self.notice = Some(Notice::error(e.to_string()));
        } else if copy && self.state.steps_made() != made {
            self.say_code_stays();
        }
    }

    /// Says after copying a sheet that code of its own was not copied,
    /// which Excel does.
    pub(super) fn say_code_stays(&mut self) {
        if self.has_macros() {
            self.notice = Some(Notice::info(
                "Macros that belong to a sheet itself are not copied with it.",
            ));
        }
    }

    /// Takes the sheets selected, or copies of them, to another workbook.
    fn send_sheets(
        &mut self,
        to: Place,
        before: usize,
        moved: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sheets = self.state.picked_sheets();
        let refused = match moved {
            true => self.state.keeps_sheets(&sheets, to == Place::New),
            false => None,
        };
        let refused = refused.or_else(|| match to {
            Place::Window(there) => there
                .read(cx)
                .map_or(Some(GONE.to_owned()), Self::takes_none),
            _ => None,
        });
        if let Some(why) = refused {
            self.close_form(window, cx);
            self.notice = Some(Notice::error(why));
            return;
        }
        let sent = Sent {
            macros: self.has_macros(),
            sheets,
            to,
            before,
            moved,
            parts: HashMap::new(),
        };
        let Some(form) = self.forms.dialog.take() else {
            return;
        };
        let book = self.state.book.clone();
        let source = (sent.sheets.iter())
            .any(|s| book.has_file_part(*s))
            .then(|| self.save_source())
            .flatten();
        let password = self.keys.file.clone();
        let job = move |_: &mut dyn FnMut(f64) -> bool| {
            let bytes = match source {
                Some(Source::Package(bytes)) => Some(bytes.to_vec()),
                Some(Source::File(path)) => std::fs::read(path).ok(),
                None => None,
            };
            let package = bytes.and_then(|b| zcel_io::as_package(b, password));
            let part =
                |s: &SheetId| Some((*s, zcel_io::carried_sheet(&book, *s, package.as_ref())?));
            let parts = sent.sheets.iter().filter_map(part).collect();
            Sent { parts, ..sent }
        };
        self.work(
            "Move or Copy",
            form,
            job,
            |this, sent, _, window, cx| {
                this.close_form(window, cx);
                cx.spawn_in(window, async move |this, cx| {
                    if let Err(why) = hand_over(&this, sent, cx).await {
                        let _ = this.update(cx, |wb, cx| {
                            wb.notice = Some(Notice::error(why));
                            cx.notify();
                        });
                    }
                })
                .detach();
            },
            window,
            cx,
        );
    }

    /// What to say while this workbook cannot change.
    fn is_waiting(&self) -> String {
        format!(
            "{} is busy: a dialog is open there, or it is being read, saved or calculated. Try \
             again when that is done.",
            self.display_name()
        )
    }

    /// Why this workbook takes no sheets of another now.
    fn takes_none(&self) -> Option<String> {
        if self.is_busy() || self.is_modal() {
            return Some(self.is_waiting());
        }
        self.state.takes_no_sheets()
    }

    /// The workbook with the sheets that are on their way, unless they may
    /// not leave any more: asked last thing before the other workbook gets
    /// them, as no more than a copy would come of it.
    fn sends(&mut self, sent: &Sent, cx: &mut Context<Self>) -> Result<Book, String> {
        if sent.moved {
            if self.is_busy() || self.is_modal() {
                return Err(self.is_waiting());
            }
            if let Some(why) = self.state.keeps_sheets(&sent.sheets, sent.to == Place::New) {
                return Err(why);
            }
            let mut done = false;
            self.update(cx, |s| done = s.commit());
            if !done {
                return Err(ENTRY_OPEN.to_owned());
            }
        }
        // They are looked at there as they are here.
        self.state.store_views();
        Ok(self.state.book.clone())
    }

    /// What links to this workbook say: its path, or the name it goes by
    /// until it has one, which no other open workbook then has.
    pub(super) fn link_name(&mut self, cx: &mut Context<Self>) -> String {
        if let Some(path) = &self.path {
            return link_path(path);
        }
        if let Some(name) = &self.links_ui.called {
            return name.clone();
        }
        let mut taken: Vec<String> = Vec::new();
        for handle in other_windows(cx) {
            // This one, which is being updated, cannot be read.
            let Ok(other) = handle.read(cx) else { continue };
            if other.shares_book_with(self) {
                continue;
            }
            taken.extend(other.settled_name());
            let links = other.state.book.external_books().iter();
            taken.extend(links.map(|b| b.path.clone()));
        }
        let name = free_book_name(&self.unsaved_name(), &taken);
        self.links_ui.called = Some(name.clone());
        for other in self.others(cx) {
            let _ = other.update(cx, |wb, cx| {
                wb.links_ui.called = Some(name.clone());
                cx.notify();
            });
        }
        name
    }

    /// What it is called, if by a file or a link; an unsaved workbook that
    /// nothing links to may yet get another name.
    fn settled_name(&self) -> Option<String> {
        let settled = self.path.is_some() || self.links_ui.called.is_some();
        settled.then(|| self.display_name())
    }

    /// Puts sheets of another workbook in this one and shows them.
    fn take_sheets(&mut self, handed: &Handed, cx: &mut Context<Self>) -> Result<Taken, String> {
        if let Some(why) = self.takes_none() {
            return Err(why);
        }
        let path = self.link_name(cx);
        let arrival = handed.arrival(Some(&path));
        let mut made = Err(String::new());
        self.update(cx, |s| {
            made = s.bring_sheets(&arrival, &handed.sent.sheets, handed.sent.before);
        });
        let made = made?;
        let book = self.state.book.clone();
        self.notice = handed.said(&made.left, &made.renamed, book.date_system());
        if handed.sent.moved {
            // They may be in no file from now on.
            self.autosave_now(cx);
        }
        cx.notify();
        Ok(Taken {
            sheets: made.sheets,
            book,
            path,
            left: !made.left.is_empty() || handed.sent.macros,
            step: made.moved,
        })
    }

    /// Takes out the sheets that went to another workbook. A workbook with
    /// none left closes, as in Excel.
    fn give_sheets(&mut self, taken: &Taken, window: &mut Window, cx: &mut Context<Self>) {
        let gone = |s: &SheetId| taken.sheets.iter().any(|(old, _)| old == s);
        if self.state.book.sheet_ids().iter().all(gone) {
            // What stays behind would go with the window, unless a file has
            // it.
            if taken.left && self.is_dirty() {
                self.notice = Some(Notice::warning(COPIED_ONLY));
                cx.notify();
                return;
            }
            taken.step.leave();
            self.saved_revision = self.state.kept_revision();
            self.clear_recovery();
            for other in self.others(cx) {
                cx.defer(move |cx| {
                    let windows: Vec<_> = other_windows(cx).collect();
                    let id = other.entity_id();
                    let its =
                        |w: &&WindowHandle<Self>| w.entity(cx).is_ok_and(|e| e.entity_id() == id);
                    if let Some(its) = windows.iter().find(its) {
                        let _ = its.update(cx, |_, window, _| window.remove_window());
                    }
                });
            }
            window.remove_window();
            return;
        }
        let mut made = Err(self.is_waiting());
        self.update(cx, |s| {
            made = s.give_sheets(&taken.sheets, &taken.book, &taken.path, &taken.step)
        });
        if let Err(why) = made {
            let text = format!("The sheets were copied, but they are still here too. {why}");
            self.notice = Some(Notice::error(text));
        }
        cx.notify();
    }

    pub(super) fn move_or_copy_panel(
        &self,
        d: &MoveOrCopyDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        // Each label is made before what it names, so that its letter
        // reaches that and not the button made after it.
        let to_book = dialog::label("&To book:");
        let names: Vec<SharedString> = d.books.iter().map(|b| b.name.clone()).collect();
        let wide = WIDTH - 24.;
        let book = widgets::combo(
            "To book:",
            &names,
            Some(d.book),
            &[],
            wide,
            cx,
            |this, i, _, cx| {
                this.edit_move_or_copy(cx, |d| {
                    if d.book != i {
                        (d.book, d.picked) = (i, 0);
                    }
                });
            },
        );
        let before = dialog::label("&Before sheet:");
        let rows: Vec<_> = d
            .before()
            .iter()
            .enumerate()
            .map(|(i, (_, name))| {
                let picked = d.picked == i;
                let pick = move |this: &mut Self, cx: &mut Context<Self>| {
                    this.edit_move_or_copy(cx, |d| d.picked = i);
                };
                let option = dialog::option(
                    div(),
                    i,
                    name.clone(),
                    picked,
                    picked,
                    cx,
                    move |this, _, cx| pick(this, cx),
                );
                controls::list_row(option, picked, false)
                    .truncate()
                    .child(name.clone())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            pick(this, cx);
                            if event.click_count >= 2 {
                                this.apply_move_or_copy(window, cx);
                            }
                        }),
                    )
            })
            .collect();
        let list = widgets::list_box("Before sheet", LIST_H).children(rows);
        let copy = dialog::checkbox("&Create a copy", d.copy, cx, |this, _, cx| {
            this.edit_move_or_copy(cx, |d| d.copy = !d.copy);
        });
        self.form_panel("Move or Copy", WIDTH, window, cx)
            .child(
                column()
                    .gap_1()
                    .child("Move selected sheets")
                    .child(to_book)
                    .child(book)
                    .child(before)
                    .child(list)
                    .child(copy),
            )
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_move_or_copy),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.apply_move_or_copy(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

const COPIED_ONLY: &str = "The sheets are in the other workbook now, and here too: not all they \
     had went along, and this workbook has changes that are not saved.";

const GONE: &str = "That workbook is not open any more.";

/// `name`, or with a number after it if a workbook is called that.
fn free_book_name(name: &str, taken: &[String]) -> String {
    let names = (2..).map(|n| format!("{name} {n}"));
    std::iter::once(name.to_owned())
        .chain(names)
        .find(|new| !taken.iter().any(|t| same_text(t, new)))
        .expect("some number is free")
}

/// Asks about the names both workbooks have, then puts the sheets where
/// they go and, if they are moved, takes them from where they were.
async fn hand_over(
    from: &WeakEntity<Workbook>,
    sent: Sent,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    let gone = |_| GONE.to_owned();
    let (book, from_path) = from
        .update_in(cx, |wb, _, cx| {
            let path = wb.link_name(cx);
            (wb.state.book.clone(), path)
        })
        .map_err(gone)?;
    let mut names = HashMap::new();
    if let Place::Window(there) = sent.to {
        let mut all = false;
        // Another name may be given there while a question is open.
        loop {
            let to = cx
                .update(|_, cx: &mut App| there.read(cx).map(|wb| wb.state.book.clone()))
                .map_err(gone)?
                .map_err(gone)?;
            let mut clashes = to.name_clashes(&book, &sent.sheets);
            clashes.retain(|name| !names.contains_key(&name.to_lowercase()));
            if clashes.is_empty() {
                break;
            }
            for (i, name) in clashes.iter().enumerate() {
                if !all {
                    let several = i + 1 < clashes.len();
                    let answers: &[&str] = match several {
                        true => &["Yes", "Yes to All", "No", "Cancel"],
                        false => &["Yes", "No", "Cancel"],
                    };
                    let answer = from
                        .update_in(cx, |_, window, cx| {
                            window.prompt(
                                PromptLevel::Warning,
                                &format!("The name \u{201c}{name}\u{201d} already exists."),
                                Some(
                                    "Click Yes to use that version of the name, or No to bring the \
                                 one you're moving or copying along under another name.",
                                ),
                                answers,
                                cx,
                            )
                        })
                        .map_err(gone)?;
                    match answer.await.ok().and_then(|i| answers.get(i).copied()) {
                        Some("Yes") => {}
                        Some("Yes to All") => all = true,
                        Some("No") => {
                            let new = to.free_name(&book, name);
                            names.insert(name.to_lowercase(), NameChoice::Rename(new));
                            continue;
                        }
                        _ => return Ok(()),
                    }
                }
                names.insert(name.to_lowercase(), NameChoice::UseTheirs);
            }
        }
    }
    let to = sent.to;
    // Either workbook may have changed while the questions were open.
    let book = from
        .update_in(cx, |wb, _, cx| wb.sends(&sent, cx))
        .map_err(gone)??;
    let handed = Handed {
        sent,
        from: book,
        from_path,
        names,
    };
    let taken = match to {
        Place::Window(there) => there
            .update(cx, |wb, window, cx| {
                let taken = wb.take_sheets(&handed, cx)?;
                window.activate_window();
                Ok::<_, String>(taken)
            })
            .map_err(gone)??,
        _ => cx
            .update(|_, cx: &mut App| in_a_new_book(&handed, cx))
            .map_err(gone)??,
    };
    if handed.sent.moved {
        from.update_in(cx, |wb, window, cx| wb.give_sheets(&taken, window, cx))
            .map_err(gone)?;
    }
    Ok(())
}

/// Opens a new workbook with the sheets in it.
fn in_a_new_book(handed: &Handed, cx: &mut App) -> Result<Taken, String> {
    // The window the sheets are from cannot be read now.
    let mut taken: Vec<String> = vec![handed.from_path.clone()];
    for handle in other_windows(cx) {
        if let Ok(wb) = handle.read(cx) {
            taken.extend(wb.settled_name());
            let links = wb.state.book.external_books().iter();
            taken.extend(links.map(|b| b.path.clone()));
        }
    }
    let path = free_book_name(super::templates::UNTITLED, &taken);
    let (book, made) = Book::of_sheets(&handed.arrival(Some(&path)), &handed.sent.sheets)
        .map_err(|e| e.to_string())?;
    let SheetsCopied {
        sheets,
        left,
        renamed,
        ..
    } = made;
    let notice = handed.said(&left, &renamed, book.date_system());
    let taken = Taken {
        sheets,
        book: book.clone(),
        path: path.clone(),
        left: !left.is_empty() || handed.sent.macros,
        step: Moved::default(),
    };
    document::open_window_with(cx, None, move |cx| {
        let mut wb = Workbook::new(book, None, notice, cx);
        wb.links_ui.called = Some(path);
        // Nothing of it is in a file.
        wb.saved_revision = u64::MAX;
        wb.autosave_now(cx);
        wb
    });
    Ok(taken)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui::TestAppContext;
    use gpui::accesskit::Role;
    use zcel_core::{CellRef, DrawingKind, WorkbookProtection};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::commands::MoveOrCopySheet;
    use crate::workbook::key_bindings;

    type Handle = WindowHandle<Workbook>;

    fn at(cell: &str) -> CellRef {
        cell.parse().unwrap()
    }

    /// A book with the sheets `names`, each with its place in A1, and with
    /// `=First!A1*2` in B1 but on the first.
    fn book(names: &[&str]) -> Book {
        let mut book = Book::new();
        book.rename_sheet(book.first_sheet(), names[0]).unwrap();
        for name in &names[1..] {
            book.add_sheet(Some(name), None).unwrap();
        }
        for (i, sheet) in book.sheet_ids().into_iter().enumerate() {
            let number = (i + 1).to_string();
            book.set_input(sheet, at("A1"), &number).unwrap();
            if i > 0 {
                let formula = format!("={}!A1*2", names[0]);
                book.set_input(sheet, at("B1"), &formula).unwrap();
            }
        }
        book
    }

    fn window(book: Book, cx: &mut TestAppContext) -> Handle {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let handle = cx.add_window(|window, cx| {
            let wb = Workbook::new(book, None, None, cx);
            window.focus(&wb.focus, cx);
            wb
        });
        cx.run_until_parked();
        handle
    }

    fn show(handle: Handle, name: &str, cx: &mut TestAppContext) {
        let show = |wb: &mut Workbook, _: &mut Window, cx: &mut Context<Workbook>| {
            let ids = wb.state.book.sheet_ids();
            let of = |s: &&SheetId| wb.state.book.sheet_name(**s) == name;
            let sheet = *ids.iter().find(of).unwrap();
            wb.apply(cx, |s| s.switch_sheet(sheet));
        };
        handle.update(cx, show).unwrap();
    }

    fn ask(handle: Handle, cx: &mut TestAppContext) {
        let ask = |_: &mut Workbook, window: &mut Window, cx: &mut Context<Workbook>| {
            window.activate_window();
            window.dispatch_action(Box::new(MoveOrCopySheet), cx);
        };
        handle.update(cx, ask).unwrap();
        cx.run_until_parked();
    }

    fn keys(handle: Handle, keys: &str, cx: &mut TestAppContext) {
        cx.simulate_keystrokes(handle.into(), keys);
        cx.run_until_parked();
    }

    fn sheets(handle: Handle, cx: &mut TestAppContext) -> Vec<String> {
        let names = |wb: &Workbook| {
            let ids = wb.state.book.sheet_ids().into_iter();
            let names = ids.map(|s| wb.state.book.sheet_name(s).to_owned());
            names.collect()
        };
        handle.read_with(cx, |wb, _| names(wb)).unwrap()
    }

    /// The formula and the value of a cell of the sheet shown.
    fn cell(handle: Handle, cell: &str, cx: &mut TestAppContext) -> (String, String) {
        let read = |wb: &Workbook| {
            let sheet = wb.state.sheet();
            let input = wb.state.book.input(sheet, at(cell));
            let input = input.unwrap_or_default().into_owned();
            (input, wb.state.display(at(cell)).unwrap_or_default())
        };
        handle.read_with(cx, |wb, _| read(wb)).unwrap()
    }

    fn notice(handle: Handle, cx: &mut TestAppContext) -> String {
        let said = |wb: &Workbook| wb.notice.as_ref().map(|n| n.text.clone());
        let said = handle.read_with(cx, |wb, _| said(wb)).unwrap();
        said.unwrap_or_default()
    }

    fn undo(handle: Handle, cx: &mut TestAppContext) {
        let undo = |wb: &mut Workbook, _: &mut Window, cx: &mut Context<Workbook>| {
            wb.apply(cx, |s| {
                s.undo();
            });
        };
        handle.update(cx, undo).unwrap();
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_sheet_is_copied_to_another_book_and_reads_the_first(cx: &mut TestAppContext) {
        let from = window(book(&["First", "Second"]), cx);
        let to = window(book(&["Other", "Second"]), cx);
        show(from, "Second", cx);
        ask(from, cx);
        let combo = seen::last_frame()
            .into_iter()
            .find(|a| a.label == "To book");
        let combo = combo.expect("a list of the workbooks");
        assert_eq!(combo.role, Role::ComboBox);
        assert_eq!(combo.shortcut.as_deref(), Some("Alt+T"));
        // The workbook itself, and after it the other.
        keys(from, "alt-t down alt-c enter", cx);
        assert_eq!(sheets(to, cx), ["Second (2)", "Other", "Second"]);
        assert_eq!(sheets(from, cx), ["First", "Second"]);
        let (formula, value) = cell(to, "B1", cx);
        assert_eq!(formula, "=[Untitled]First!A1*2");
        assert_eq!(value, "2");

        // The link follows the workbook that is open.
        show(from, "First", cx);
        let set = |wb: &mut Workbook, _: &mut Window, cx: &mut Context<Workbook>| {
            wb.apply(cx, |s| {
                s.select(at("A1"), false);
                s.type_text("21");
                s.commit();
            });
        };
        from.update(cx, set).unwrap();
        cx.run_until_parked();
        assert_eq!(cell(to, "B1", cx).1, "42");
        // Neither has a file, and they are told apart now.
        let name = |handle: Handle, cx: &mut TestAppContext| {
            handle.read_with(cx, |wb, _| wb.display_name()).unwrap()
        };
        assert_eq!(name(from, cx), "Untitled");
        assert_eq!(name(to, cx), "Untitled 2");

        undo(to, cx);
        assert_eq!(sheets(to, cx), ["Other", "Second"]);
    }

    #[gpui::test]
    fn a_moved_sheet_leaves_links_and_each_book_undoes_its_own(cx: &mut TestAppContext) {
        let from = window(book(&["First", "Second"]), cx);
        let to = window(book(&["Other"]), cx);
        ask(from, cx);
        keys(from, "alt-t down enter", cx);
        assert_eq!(sheets(to, cx), ["First", "Other"]);
        assert_eq!(sheets(from, cx), ["Second"]);
        let (formula, value) = cell(from, "B1", cx);
        assert_eq!(formula, "='[Untitled 2]First'!A1*2");
        assert_eq!(value, "2");
        undo(from, cx);
        assert_eq!(sheets(from, cx), ["First", "Second"]);
        assert_eq!(sheets(to, cx), ["First", "Other"]);
        show(from, "Second", cx);
        assert_eq!(cell(from, "B1", cx).0, "=First!A1*2");
    }

    #[gpui::test]
    fn sheets_go_to_a_new_book_that_is_not_saved(cx: &mut TestAppContext) {
        let from = window(book(&["First", "Second", "Third"]), cx);
        let group = |wb: &mut Workbook, _: &mut Window, cx: &mut Context<Workbook>| {
            let ids = wb.state.book.sheet_ids();
            wb.apply(cx, |s| s.shift_click_sheet(ids[1]));
        };
        from.update(cx, group).unwrap();
        ask(from, cx);
        keys(from, "alt-t up", cx);
        let options = seen::last_frame().into_iter();
        let options = options.filter(|a| a.role == Role::ListBoxOption);
        assert!(!options.map(|a| a.label).any(|l| l == "(move to end)"));
        keys(from, "alt-c enter", cx);
        let all: Vec<Handle> = cx.update(|cx| other_windows(cx).collect());
        let new = *all.iter().find(|w| **w != from).unwrap();
        assert_eq!(sheets(new, cx), ["First", "Second"]);
        let dirty = new.read_with(cx, |wb, _| wb.is_dirty()).unwrap();
        assert!(dirty, "closing asks to save it");
        show(new, "Second", cx);
        assert_eq!(cell(new, "B1", cx).0, "=First!A1*2");
    }

    #[gpui::test]
    fn a_book_all_of_whose_sheets_moved_closes(cx: &mut TestAppContext) {
        let from = window(book(&["First"]), cx);
        let to = window(book(&["Other"]), cx);
        // Not to a new one, which would leave this one empty.
        ask(from, cx);
        keys(from, "alt-t up enter", cx);
        assert!(notice(from, cx).contains("at least one visible worksheet"));
        assert_eq!(sheets(from, cx), ["First"]);
        ask(from, cx);
        keys(from, "alt-t down enter", cx);
        assert_eq!(sheets(to, cx), ["First", "Other"]);
        let all: Vec<Handle> = cx.update(|cx| other_windows(cx).collect());
        assert_eq!(all, [to]);
    }

    #[gpui::test]
    fn a_protected_book_gives_copies_and_takes_nothing(cx: &mut TestAppContext) {
        let mut locked = book(&["First", "Second"]);
        locked.set_workbook_protection(Some(WorkbookProtection {
            structure: true,
            ..WorkbookProtection::default()
        }));
        let from = window(locked, cx);
        let to = window(book(&["Other"]), cx);
        ask(from, cx);
        keys(from, "alt-t down enter", cx);
        assert!(notice(from, cx).contains("structure is protected"));
        ask(from, cx);
        keys(from, "alt-t down alt-c enter", cx);
        assert_eq!(sheets(to, cx), ["First", "Other"]);
        ask(to, cx);
        let chosen = seen::last_frame()
            .into_iter()
            .find(|a| a.label == "To book");
        assert_eq!(chosen.unwrap().value.as_deref(), Some("Untitled 2"));
        keys(to, "alt-t up alt-c enter", cx);
        assert!(notice(to, cx).contains("protected and cannot be changed"));
        assert_eq!(sheets(from, cx), ["First", "Second"]);
    }

    /// Copies a sheet with a name to a workbook that has it too, and gives
    /// `answer` to the question.
    fn same_name(answer: &str, cx: &mut TestAppContext) -> (String, String, String) {
        let mut ours = book(&["First", "Second"]);
        ours.define_name("Rate", None, "3").unwrap();
        ours.set_input(ours.first_sheet(), at("C1"), "=Rate")
            .unwrap();
        let mut theirs = book(&["Other"]);
        theirs.define_name("Rate", None, "7").unwrap();
        let from = window(ours, cx);
        let to = window(theirs, cx);
        ask(from, cx);
        keys(from, "alt-t down alt-c enter", cx);
        assert_eq!(sheets(to, cx), ["Other"], "it waits for the answer");
        cx.simulate_prompt_answer(answer);
        cx.run_until_parked();
        assert_eq!(sheets(to, cx), ["First", "Other"]);
        let (formula, value) = cell(to, "C1", cx);
        (formula, value, notice(to, cx))
    }

    #[gpui::test]
    fn yes_uses_the_name_that_is_there(cx: &mut TestAppContext) {
        let (formula, value, said) = same_name("Yes", cx);
        assert_eq!((formula.as_str(), value.as_str()), ("=Rate", "7"));
        assert_eq!(said, "");
    }

    /// Excel asks for the other name.
    #[gpui::test]
    fn no_brings_the_name_under_another(cx: &mut TestAppContext) {
        let (formula, value, said) = same_name("No", cx);
        assert_eq!((formula.as_str(), value.as_str()), ("=Rate_2", "3"));
        assert!(said.contains("Rate_2"));
    }

    #[gpui::test]
    fn dates_from_another_system_are_told_of(cx: &mut TestAppContext) {
        let mut mac = book(&["First"]);
        mac.set_date_system(DateSystem::From1904);
        let from = window(mac, cx);
        let to = window(book(&["Other"]), cx);
        ask(from, cx);
        keys(from, "alt-t down alt-c enter", cx);
        assert_eq!(cell(to, "A1", cx).0, "1");
        assert!(notice(to, cx).contains("four years and a day earlier"));
    }

    /// Both have files: what zcel shows nowhere is read from the first's,
    /// and the links say where it is.
    #[gpui::test]
    fn sheets_of_a_file_bring_their_parts(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zcel_io/tests/fixtures/metafiles/objects.xlsx");
        let from = window(zcel_io::load(&file).unwrap().book, cx);
        let set = |wb: &mut Workbook, _: &mut Window, _: &mut Context<Workbook>| {
            wb.path = Some(file.clone());
        };
        from.update(cx, set).unwrap();
        let to = window(book(&["Other"]), cx);
        ask(from, cx);
        keys(from, "alt-t down alt-c enter", cx);
        assert_eq!(sheets(to, cx).len(), 2);
        let has = |wb: &Workbook| {
            let sheet = wb.state.sheet();
            let objects = wb.state.book.drawings(sheet);
            let objects = objects.filter(|d| matches!(d.kind, DrawingKind::Embedded(_)));
            (objects.count(), wb.state.book.has_file_part(sheet))
        };
        let (objects, part) = to.read_with(cx, |wb, _| has(wb)).unwrap();
        assert!(objects > 0 && part);
    }

    #[gpui::test]
    fn links_follow_a_book_saved_for_the_first_time(cx: &mut TestAppContext) {
        let from = window(book(&["First", "Second"]), cx);
        let to = window(book(&["Other"]), cx);
        show(from, "Second", cx);
        ask(from, cx);
        keys(from, "alt-t down alt-c enter", cx);
        assert_eq!(cell(to, "B1", cx).0, "=[Untitled]First!A1*2");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Rates.xlsx");
        let saved = |wb: &mut Workbook, _: &mut Window, cx: &mut Context<Workbook>| {
            wb.path = Some(path.clone());
            cx.notify();
        };
        from.update(cx, saved).unwrap();
        cx.run_until_parked();
        let (formula, value) = cell(to, "B1", cx);
        assert!(formula.contains("[Rates.xlsx]First'!A1"), "{formula}");
        assert_eq!(value, "2");
    }

    fn redo(handle: Handle, cx: &mut TestAppContext) {
        let redo = |wb: &mut Workbook, _: &mut Window, cx: &mut Context<Workbook>| {
            wb.apply(cx, |s| s.redo());
        };
        handle.update(cx, redo).unwrap();
        cx.run_until_parked();
    }

    /// Undone where they went first, sheets that moved would be in no
    /// workbook, and so they would if they were taken out anew.
    #[gpui::test]
    fn a_moved_sheet_is_never_in_neither_book(cx: &mut TestAppContext) {
        let from = window(book(&["First", "Second"]), cx);
        let to = window(book(&["Other"]), cx);
        ask(from, cx);
        keys(from, "alt-t down enter", cx);
        undo(to, cx);
        assert_eq!(sheets(to, cx), ["First", "Other"]);
        assert!(notice(to, cx).contains("in no other workbook"));
        undo(from, cx);
        assert_eq!(sheets(from, cx), ["First", "Second"]);
        undo(to, cx);
        assert_eq!(sheets(to, cx), ["Other"]);
        redo(from, cx);
        assert_eq!(sheets(from, cx), ["First", "Second"]);
        assert!(notice(from, cx).contains("not moved again with Redo"));
        redo(to, cx);
        assert_eq!(sheets(to, cx), ["First", "Other"]);
    }

    #[gpui::test]
    fn sheets_of_a_closed_book_are_not_undone_away(cx: &mut TestAppContext) {
        let from = window(book(&["First"]), cx);
        let to = window(book(&["Other"]), cx);
        ask(from, cx);
        keys(from, "alt-t down enter", cx);
        undo(to, cx);
        assert_eq!(sheets(to, cx), ["First", "Other"]);
    }

    /// Asks to move a sheet with a name both workbooks have, and has the
    /// first changed by `meanwhile` before the question is answered.
    fn moved_meanwhile(
        meanwhile: impl FnOnce(&mut Book),
        cx: &mut TestAppContext,
    ) -> (Handle, Handle) {
        let mut ours = book(&["First", "Second"]);
        ours.define_name("Rate", None, "3").unwrap();
        ours.set_input(ours.first_sheet(), at("C1"), "=Rate")
            .unwrap();
        let mut theirs = book(&["Other"]);
        theirs.define_name("Rate", None, "7").unwrap();
        let (from, to) = (window(ours, cx), window(theirs, cx));
        ask(from, cx);
        keys(from, "alt-t down enter", cx);
        from.update(cx, |wb, _, _| meanwhile(&mut wb.state.book))
            .unwrap();
        cx.simulate_prompt_answer("Yes");
        cx.run_until_parked();
        (from, to)
    }

    #[gpui::test]
    fn what_changed_during_the_question_goes_along(cx: &mut TestAppContext) {
        let change = |book: &mut Book| {
            book.set_input(book.first_sheet(), at("A1"), "99").unwrap();
        };
        let (from, to) = moved_meanwhile(change, cx);
        assert_eq!(sheets(from, cx), ["Second"]);
        assert_eq!(cell(to, "A1", cx).0, "99");
    }

    #[gpui::test]
    fn sheets_that_may_not_leave_any_more_stay(cx: &mut TestAppContext) {
        let lock = |book: &mut Book| {
            book.set_workbook_protection(Some(WorkbookProtection {
                structure: true,
                ..WorkbookProtection::default()
            }));
        };
        let (from, to) = moved_meanwhile(lock, cx);
        assert_eq!(sheets(from, cx), ["First", "Second"]);
        assert_eq!(sheets(to, cx), ["Other"]);
        assert!(notice(from, cx).contains("structure is protected"));
    }

    /// What did not go along is in no file: closing would lose it.
    #[gpui::test]
    fn a_book_with_something_left_behind_stays_open(cx: &mut TestAppContext) {
        let ours = book(&["First", "Second"]);
        let taken = Taken {
            sheets: ours.sheet_ids().into_iter().map(|s| (s, s)).collect(),
            book: ours.clone(),
            path: "Untitled 2".to_owned(),
            left: true,
            step: Moved::default(),
        };
        let from = window(ours, cx);
        let give = |wb: &mut Workbook, window: &mut Window, cx: &mut Context<Workbook>| {
            wb.saved_revision = u64::MAX;
            wb.give_sheets(&taken, window, cx);
        };
        from.update(cx, give).unwrap();
        cx.run_until_parked();
        assert_eq!(sheets(from, cx), ["First", "Second"]);
        assert!(notice(from, cx).contains("here too"));
    }

    #[test]
    fn a_book_without_a_file_has_a_name_of_its_own() {
        let taken = ["Untitled".to_owned(), "untitled 2".to_owned()];
        assert_eq!(free_book_name("Untitled", &taken), "Untitled 3");
        assert_eq!(free_book_name("Budget", &taken), "Budget");
    }
}
