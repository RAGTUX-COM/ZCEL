//! The workbook's file in the hands of others: one that somebody else has
//! open is opened read-only, as Excel does it, and one that another program
//! has written since this window read it is not written over in silence.
//!
//! How a file is kept from others, and who has one, is `zcel_io`'s
//! (`owner_file.rs`): the windows on a book share one [`Held`], and the file
//! is free when the last of them has closed.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AsyncWindowContext, Context, PromptLevel, Task, WeakEntity, Window};

use zcel_io::delimited::ImportOptions;
use zcel_io::{Expected, Held, Password, Prepared, Taken, Written};

use super::document::file_name;
use super::{Notice, Workbook};

/// Whether a window may write the workbook's file.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) enum Access {
    /// There is no file yet, or none that can be kept from others.
    #[default]
    Free,
    Ours(Held),
    ReadOnly {
        /// Somebody else has it, whose name this is if they left it.
        in_use: Option<Option<String>>,
        /// The person wants to be told when it is free.
        notify: bool,
    },
}

/// Who has the files this process has open, for others to read: the user
/// name, as in Excel. Nobody has one in a test that does not ask for it, as
/// most of them write files behind a window's back.
pub(super) fn user() -> Option<String> {
    #[cfg(test)]
    if !tests::KEEPS_FILES.get() {
        return None;
    }
    Some(crate::state::account_name().unwrap_or_default())
}

impl Access {
    /// Takes the file at `path` for `user`.
    pub(super) fn take(path: &Path, user: &str, notify: bool) -> Self {
        match Held::take(path, user) {
            Taken::Held(held) => Self::Ours(held),
            Taken::InUse(by) => Self::ReadOnly {
                in_use: Some(by),
                notify,
            },
            Taken::ReadOnly => Self::ReadOnly {
                in_use: None,
                notify: false,
            },
            Taken::Not => Self::Free,
        }
    }

    pub(super) fn is_read_only(&self) -> bool {
        matches!(self, Self::ReadOnly { .. })
    }

    /// Whether the person is to be told when the file is free.
    pub(super) fn is_awaited(&self) -> bool {
        matches!(self, Self::ReadOnly { notify: true, .. })
    }

    /// Opens the window's file again if it could not be after a save.
    pub(super) fn keep(&self) {
        if let Self::Ours(held) = self {
            held.keep();
        }
    }

    /// Writes `file` to `path`, which this is the access to, or
    /// [`Access::Free`] for a file that is not the workbook's yet. Gives the
    /// access to it from then on, for `user`.
    pub(super) fn write(
        &self,
        file: &Prepared,
        path: &Path,
        expected: Expected,
        user: Option<String>,
    ) -> Result<(Written, Self), zcel_io::Error> {
        let taken = match (self, &user) {
            (Self::Free, Some(user)) => Self::take(path, user, false),
            _ => self.clone(),
        };
        match taken {
            Self::Ours(held) => {
                let written = held.write(file, path, expected)?;
                let access = match user {
                    // Another name of the file, which is one of its own now.
                    Some(user) if matches!(written, Written::Done { .. }) && !held.is_at(path) => {
                        Self::take(path, &user, false)
                    }
                    // A program that looks at new files may have it still.
                    // That makes it nobody else's: the window tries again
                    // to keep it, and a save says what is in its way.
                    _ => Self::Ours(held),
                };
                Ok((written, access))
            }
            Self::ReadOnly { in_use, .. } => {
                let why = match in_use {
                    Some(by) => format!("the file is {}", locked_by(by.as_deref())),
                    None => "the file is read-only".to_owned(),
                };
                Err(std::io::Error::other(why).into())
            }
            Self::Free => {
                let written = file.write_over(path, expected)?;
                let access = user.map_or(Self::Free, |user| Self::take(path, &user, false));
                Ok((written, access))
            }
        }
    }
}

/// Excel's words for who has a file.
fn locked_by(by: Option<&str>) -> String {
    match by {
        Some(name) => format!("locked for editing by \u{201c}{name}\u{201d}"),
        None => "locked for editing by another user".to_owned(),
    }
}

/// The answer to [`Workbook::ask_in_use`], while the file is read.
#[derive(Debug, Clone)]
pub(super) struct ReadOnlyAnyway {
    path: PathBuf,
    notify: bool,
}

/// How a file about to be read is got hold of.
pub(super) struct Taking {
    user: Option<String>,
    /// The window has it already.
    had: Option<Access>,
    /// The person wants it read-only if somebody has it, and to be told or
    /// not when it is free.
    anyway: Option<bool>,
}

impl Taking {
    /// The access to `file`, or who has it when the person is to be asked
    /// first. Nobody is asked about the file of `recovered` changes, which
    /// are not in it.
    pub(super) fn take(
        self,
        file: Option<&Path>,
        recovered: bool,
    ) -> Result<Access, Option<String>> {
        if let Some(had) = self.had {
            return Ok(had);
        }
        let (Some(file), Some(user)) = (file, self.user) else {
            return Ok(Access::Free);
        };
        match Access::take(file, &user, self.anyway.unwrap_or(false)) {
            Access::ReadOnly {
                in_use: Some(by), ..
            } if self.anyway.is_none() && !recovered => Err(by),
            access => Ok(access),
        }
    }
}

/// What a file is read with, to begin again once the person has answered.
type Reading = (
    PathBuf,
    Option<(ImportOptions, Option<Arc<Vec<u8>>>)>,
    Option<Password>,
);

/// What to do about a file somebody else has written since this window read
/// or saved it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OnChanged {
    /// Leave it and save this workbook under another name.
    SaveCopy,
    Overwrite,
    Cancel,
}

/// Excel's question before a save over such a file, with its two choices.
pub(super) async fn ask_changed(
    this: &WeakEntity<Workbook>,
    path: &Path,
    cx: &mut AsyncWindowContext,
) -> OnChanged {
    let name = file_name(path);
    let answer = this.update_in(cx, |_, window, cx| {
        window.prompt(
            PromptLevel::Warning,
            &format!(
                "The file \u{201c}{name}\u{201d} may have been changed by another user since you \
                 last saved it. In that case, what do you want to do?"
            ),
            Some(
                "Overwriting puts this workbook in place of what is in the file now. What zcel \
                 does not show of a workbook, such as macros, is then taken from the file as it \
                 is now.",
            ),
            &["Save a Copy", "Overwrite Changes", "Cancel"],
            cx,
        )
    });
    match answer {
        Ok(answer) => match answer.await {
            Ok(0) => OnChanged::SaveCopy,
            Ok(1) => OnChanged::Overwrite,
            _ => OnChanged::Cancel,
        },
        Err(_) => OnChanged::Cancel,
    }
}

impl Workbook {
    /// How the window gets hold of `file`, which it is about to read.
    pub(super) fn taking(&self, file: Option<&Path>) -> Taking {
        let own = file.is_some() && self.path.as_deref() == file;
        let anyway = (self.read_only_anyway.as_ref())
            .filter(|answer| Some(answer.path.as_path()) == file)
            .map(|answer| answer.notify)
            // The window's own file read again is as it was, or free now.
            .or_else(|| (own && self.access.is_read_only()).then(|| self.access.is_awaited()));
        Taking {
            user: user(),
            had: (own && matches!(self.access, Access::Ours(_))).then(|| self.access.clone()),
            anyway,
        }
    }

    /// Excel's File in Use: somebody else, `by`, has the file about to be
    /// read. It is read once the person has chosen to have it read-only.
    pub(super) fn ask_in_use(
        &mut self,
        (path, text, password): Reading,
        by: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = file_name(&path);
        let by = locked_by(by.as_deref());
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("\u{201c}{name}\u{201d} is {by}."),
            Some(
                "Open it read-only, or choose Notify to open it read-only and be told when it is \
                 no longer in use.",
            ),
            &["Read-Only", "Notify", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let choice = answer.await;
            let _ = this.update_in(cx, |wb, window, cx| {
                if wb.loading.as_deref() != Some(path.as_path()) {
                    return;
                }
                let notify = match choice {
                    Ok(0) => false,
                    Ok(1) => true,
                    _ => {
                        wb.loading = None;
                        wb.notice = Some(Notice::info(format!("Did not open {name}.")));
                        cx.notify();
                        return;
                    }
                };
                wb.read_only_anyway = Some(ReadOnlyAnyway {
                    path: path.clone(),
                    notify,
                });
                wb.load_opened(path, text, password, window, cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// Says that the file just read is not this window's to write, beside
    /// what the notice says already.
    pub(super) fn say_read_only(&mut self) {
        let Access::ReadOnly { in_use, .. } = &self.access else {
            return;
        };
        let why = match in_use {
            Some(by) => format!("it is {}", locked_by(by.as_deref())),
            None => "it cannot be written to".to_owned(),
        };
        let name = self.path.as_deref().map(file_name).unwrap_or_default();
        let text = format!("{name} is read-only: {why}. Save it under another name.");
        self.notice = Some(match self.notice.take() {
            Some(before) => Notice {
                text: format!("{} {text}", before.text),
                ..before
            },
            None => Notice::info(text),
        });
    }

    /// Excel's File Now Available: `taken` is the file, which the person
    /// asked to be told about. Without an answer it is let go of again.
    /// `changed` since it was read, it is read again to be edited.
    pub(super) fn offer_editing(
        &mut self,
        taken: Access,
        changed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.path.clone() else {
            return;
        };
        self.reload_prompt_open = true;
        let name = file_name(&path);
        let detail = match changed && self.is_dirty() {
            true => {
                "Choose Read-Write to open it for editing. It was changed since you opened it, and \
                 the changes made here will be lost."
            }
            false => "Choose Read-Write to open it for editing.",
        };
        let answer = window.prompt(
            PromptLevel::Info,
            &format!("\u{201c}{name}\u{201d} is now available for editing."),
            Some(detail),
            &["Read-Write", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let choice = answer.await;
            let _ = this.update_in(cx, |wb, window, cx| {
                wb.reload_prompt_open = false;
                if choice == Ok(0) {
                    wb.access = taken;
                    wb.notice = None;
                    if changed {
                        wb.reload(window, cx);
                    }
                } else if let Access::ReadOnly { notify, .. } = &mut wb.access {
                    *notify = false;
                }
                wb.sync_siblings(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// What Excel says of a save into a read-only file, and Save As after
    /// it. Resolves to whether a copy was saved.
    pub(super) fn refuse_read_only(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let name = self.path.as_deref().map(file_name).unwrap_or_default();
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("We can\u{2019}t save \u{201c}{name}\u{201d} because the file is read-only."),
            Some(
                "To keep your changes, you\u{2019}ll need to save the workbook with a new name or \
                 in a different location.",
            ),
            &["OK", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await != Ok(0) {
                return false;
            }
            match this.update_in(cx, |wb, window, cx| wb.save_copy(window, cx)) {
                Ok(saved) => saved.await,
                Err(_) => false,
            }
        })
    }

    /// Saves under a name of its own what may not go into the workbook's
    /// file, offering Excel's "Copy of".
    pub(super) fn save_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        let name = format!("Copy of {}", self.suggested_name());
        self.save_as(&name, window, cx)
    }

    /// Ends a save that is not to go over the file it was for, and starts
    /// that of a copy when the person chose one. Whether that was saved.
    pub(super) async fn save_elsewhere(
        this: &WeakEntity<Self>,
        choice: OnChanged,
        cx: &mut AsyncWindowContext,
    ) -> bool {
        let copy = this.update_in(cx, |wb, window, cx| {
            wb.saving = false;
            wb.notice = None;
            cx.notify();
            (choice == OnChanged::SaveCopy).then(|| wb.save_copy(window, cx))
        });
        match copy {
            Ok(Some(saved)) => saved.await,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::test_folder::Folder;
    use crate::workbook::key_bindings;

    thread_local! {
        /// Whether this test's windows keep their files from others.
        pub(super) static KEEPS_FILES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    fn cell(at: &str) -> CellRef {
        at.parse().unwrap()
    }

    /// A workbook with `value` in A1, written to `path` as another program
    /// would.
    fn write(path: &Path, value: &str) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, cell("A1"), value).unwrap();
        zcel_io::save(&book, sheet, path).unwrap();
    }

    fn held(path: &Path, at: &str) -> String {
        let book = zcel_io::load(path).unwrap().book;
        let sheet = book.first_sheet();
        book.input(sheet, cell(at)).unwrap_or_default().into_owned()
    }

    /// A window that has read `path`.
    fn open<'a>(
        path: &Path,
        cx: &'a mut TestAppContext,
    ) -> (Entity<Workbook>, &'a mut VisualTestContext) {
        cx.update(|cx| {
            cx.bind_keys(key_bindings());
            super::super::prompt::draw_prompts(cx);
        });
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        let from = path.to_path_buf();
        wb.update_in(vcx, |wb, window, cx| {
            window.focus(&wb.focus, cx);
            wb.load_in_place(from, window, cx);
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn type_in(vcx: &mut VisualTestContext, text: &str) {
        vcx.simulate_input(text);
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
    }

    fn save(vcx: &mut VisualTestContext) {
        vcx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-s"
        } else {
            "ctrl-s"
        });
        vcx.run_until_parked();
    }

    fn asks(vcx: &mut VisualTestContext) -> bool {
        vcx.update(|window, _| window.has_active_prompt())
    }

    fn a_book(test: &str) -> (Folder, PathBuf) {
        let dir = Folder::new(test);
        let path = dir.join("Plan.xlsx");
        write(&path, "first");
        (dir, path)
    }

    /// The watcher looks every two seconds; a save in between looks too.
    #[gpui::test]
    fn a_file_written_by_another_is_not_saved_over_unasked(cx: &mut TestAppContext) {
        let (dir, path) = a_book("changed-elsewhere");
        let (wb, vcx) = open(&path, cx);
        type_in(vcx, "mine");
        save(vcx);
        assert!(!asks(vcx));
        assert_eq!(held(&path, "A1"), "mine");

        write(&path, "somebody else's work");
        type_in(vcx, "more");
        save(vcx);
        assert!(asks(vcx));
        // Escape cancels: neither is lost.
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(!asks(vcx) && wb.read_with(vcx, |wb, _| wb.is_dirty() && !wb.is_busy()));
        assert_eq!(held(&path, "A1"), "somebody else's work");

        // The first choice saves a copy, which the window has from then on.
        let copy = dir.join("Copy of Plan.xlsx");
        save(vcx);
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(vcx.did_prompt_for_new_path());
        vcx.simulate_new_path_selection(|folder| {
            assert!(super::super::document::same_file(folder, &dir));
            Some(copy.clone())
        });
        vcx.run_until_parked();
        assert_eq!(held(&path, "A1"), "somebody else's work");
        assert_eq!(held(&copy, "A2"), "more");
        wb.read_with(vcx, |wb, _| {
            assert!(!wb.is_dirty());
            assert_eq!(wb.path.as_deref(), Some(copy.as_path()));
        });
        // And its own saves ask nothing.
        type_in(vcx, "again");
        save(vcx);
        assert!(!asks(vcx));
        assert_eq!(held(&copy, "A3"), "again");
    }

    #[gpui::test]
    fn overwriting_is_a_choice_and_is_asked_once(cx: &mut TestAppContext) {
        let (_dir, path) = a_book("overwrite-elsewhere");
        let (wb, vcx) = open(&path, cx);
        write(&path, "somebody else's work");
        type_in(vcx, "mine");
        save(vcx);
        vcx.simulate_keystrokes("tab enter");
        vcx.run_until_parked();
        assert!(!asks(vcx) && wb.read_with(vcx, |wb, _| !wb.is_dirty()));
        assert_eq!(held(&path, "A1"), "mine");
        type_in(vcx, "more");
        save(vcx);
        assert!(!asks(vcx));
        assert_eq!(held(&path, "A2"), "more");
    }

    /// Kept over a change that was asked about, the file may be written
    /// over; one that changed again may not.
    #[gpui::test]
    fn keeping_this_version_is_of_the_change_asked_about(cx: &mut TestAppContext) {
        let (_dir, path) = a_book("keep-elsewhere");
        let (_wb, vcx) = open(&path, cx);
        type_in(vcx, "mine");
        let look = |vcx: &mut VisualTestContext| {
            vcx.executor()
                .advance_clock(std::time::Duration::from_secs(3));
            vcx.run_until_parked();
        };
        write(&path, "somebody else's work");
        look(vcx);
        assert!(asks(vcx));
        write(&path, "somebody else's work, once more");
        vcx.simulate_keystrokes("tab enter");
        vcx.run_until_parked();
        look(vcx);
        assert!(asks(vcx));
        vcx.simulate_keystrokes("tab enter");
        vcx.run_until_parked();
        save(vcx);
        assert!(!asks(vcx));
        assert_eq!(held(&path, "A1"), "mine");
    }

    /// Gives the file another time, as a program that copies it to a server
    /// may.
    fn touch(path: &Path, seconds: u64) {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
        file.set_modified(at).unwrap();
    }

    #[gpui::test]
    fn a_file_given_another_time_only_is_not_asked_about(cx: &mut TestAppContext) {
        let (_dir, path) = a_book("touched-elsewhere");
        let (_wb, vcx) = open(&path, cx);
        // Read, and saved: by a save, and by the look every two seconds.
        for n in 0..3 {
            touch(&path, 1_000_000_000 + n);
            type_in(vcx, "mine");
            save(vcx);
            assert!(!asks(vcx), "{n}");
            touch(&path, 1_000_000_010 + n);
            vcx.executor()
                .advance_clock(std::time::Duration::from_secs(3));
            vcx.run_until_parked();
            assert!(!asks(vcx), "{n}");
        }
        assert_eq!(held(&path, "A3"), "mine");
        // One with other content is, whatever its time.
        write(&path, "somebody else's work");
        type_in(vcx, "more");
        save(vcx);
        assert!(asks(vcx));
    }

    /// `Plan` is saved as `Plan.xlsx`, which the system did not ask about.
    #[gpui::test]
    fn a_name_without_an_extension_does_not_go_over_a_file_unasked(cx: &mut TestAppContext) {
        let (dir, path) = a_book("no-extension");
        let (wb, vcx) = open_plainly(&dir.join("none.xlsx"), cx);
        type_in(vcx, "mine");
        for (answer, after) in [("No", "first"), ("Yes", "mine")] {
            wb.update_in(vcx, |wb, window, cx| {
                wb.save_as("Book1", window, cx).detach();
            });
            let chosen = dir.join("Plan");
            vcx.simulate_new_path_selection(|_| Some(chosen));
            vcx.run_until_parked();
            assert_eq!(question(vcx), "Plan.xlsx already exists.");
            vcx.simulate_prompt_answer(answer);
            vcx.run_until_parked();
            assert_eq!(held(&path, "A1"), after);
        }
    }

    /// Changes opened again after a crash were made to the file as it was
    /// then.
    #[gpui::test]
    fn recovered_changes_do_not_go_over_a_file_written_since(cx: &mut TestAppContext) {
        let (_dir, path) = a_book("recovered-elsewhere");
        let (wb, vcx) = open(&path, cx);
        type_in(vcx, "mine");
        let copy = wb.update(vcx, |wb, cx| {
            wb.autosave_now(cx);
            wb.recovery_path().unwrap()
        });
        vcx.run_until_parked();
        write(&path, "somebody else's work");

        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| {
            window.focus(&wb.focus, cx);
            wb.restoring = Some((Some(path.clone()), copy.clone()));
            wb.load_in_place(copy.clone(), window, cx);
        });
        vcx.run_until_parked();
        save(vcx);
        assert!(asks(vcx));
        assert_eq!(held(&path, "A1"), "somebody else's work");
        vcx.simulate_keystrokes("tab enter");
        vcx.run_until_parked();
        assert_eq!(held(&path, "A1"), "mine");
        assert!(!copy.exists() && !copy.with_extension("seen").exists());
    }

    /// What only the file held is taken from the recovery copy when the
    /// file is gone, and missed aloud when there is none.
    #[gpui::test]
    fn a_file_that_vanished_is_made_again_from_the_recovery_copy(cx: &mut TestAppContext) {
        let dir = Folder::new("vanished");
        let path = dir.join("Macros.xlsm");
        let from = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zcel_io/tests/fixtures/corpus/macros.xlsm");
        std::fs::copy(from, &path).unwrap();
        let (wb, vcx) = open(&path, cx);
        type_in(vcx, "mine");
        wb.update(vcx, |wb, cx| wb.autosave_now(cx));
        vcx.run_until_parked();
        std::fs::remove_file(&path).unwrap();
        save(vcx);
        assert!(!asks(vcx));
        assert!(zcel_io::file_has_macros(&path, None));

        type_in(vcx, "more");
        std::fs::remove_file(&path).unwrap();
        save(vcx);
        assert!(asks(vcx));
        vcx.simulate_keystrokes("tab enter");
        vcx.run_until_parked();
        assert!(!path.exists() && wb.read_with(vcx, |wb, _| wb.is_dirty()));
        save(vcx);
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(path.exists() && !zcel_io::file_has_macros(&path, None));
    }

    /// Has this test's windows keep their files, as zcel's do.
    fn keep_files() {
        KEEPS_FILES.set(true);
        crate::state::set_user_name(Some("Excel User".to_owned()));
    }

    /// Another program that has the file at `path`.
    fn other_program(path: &Path) -> Held {
        match Held::take(path, "Somebody Else") {
            Taken::Held(held) => held,
            other => panic!("{other:?}"),
        }
    }

    fn is_free(path: &Path) -> bool {
        matches!(Held::take(path, "Somebody Else"), Taken::Held(_))
    }

    fn question(vcx: &mut VisualTestContext) -> String {
        vcx.pending_prompt()
            .map_or_else(String::new, |(question, _)| question)
    }

    fn title(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> String {
        wb.read_with(vcx, |wb, _| wb.window_title())
    }

    /// Asked of the test's platform, whose questions can be read.
    fn open_plainly<'a>(
        path: &Path,
        cx: &'a mut TestAppContext,
    ) -> (Entity<Workbook>, &'a mut VisualTestContext) {
        let (wb, vcx) = open(&path.with_file_name("none.xlsx"), cx);
        vcx.update(|_, cx| cx.reset_prompt_builder());
        let from = path.to_path_buf();
        wb.update_in(vcx, |wb, window, cx| wb.load_in_place(from, window, cx));
        vcx.run_until_parked();
        (wb, vcx)
    }

    #[gpui::test]
    fn a_workbook_s_file_is_its_window_s_until_it_closes(cx: &mut TestAppContext) {
        keep_files();
        let (dir, path) = a_book("held");
        let owner = dir.join("~$Plan.xlsx");
        let (wb, vcx) = open(&path, cx);
        assert!(owner.exists() && !is_free(&path));
        type_in(vcx, "mine");
        save(vcx);
        assert!(!asks(vcx) && owner.exists() && !is_free(&path));
        assert_eq!(held(&path, "A1"), "mine");
        // Read again it stays so.
        wb.update_in(vcx, |wb, window, cx| wb.reload(window, cx));
        vcx.run_until_parked();
        assert!(!asks(vcx) && !is_free(&path));
        assert!(!title(&wb, vcx).contains("Read-Only"));

        // Under another name the first file is free.
        let copy = dir.join("Other.xlsx");
        let to = copy.clone();
        wb.update_in(vcx, |wb, window, cx| {
            wb.save_to(to, window, cx).detach();
        });
        vcx.run_until_parked();
        assert!(!owner.exists() && is_free(&path) && !is_free(&copy));

        // Another window on the book has it too, and keeps it.
        wb.update_in(vcx, |wb, window, cx| wb.open_sibling(window, cx));
        vcx.run_until_parked();
        vcx.update(|window, _| window.remove_window());
        drop(wb);
        vcx.run_until_parked();
        assert!(!is_free(&copy));
        let last = cx.windows()[0];
        last.update(cx, |_, window, _| window.remove_window())
            .unwrap();
        cx.run_until_parked();
        assert!(is_free(&copy));
        assert_eq!(std::fs::read_dir(&*dir).unwrap().count(), 2);
    }

    /// Two names of one file are two files once one of them is saved to.
    #[gpui::test]
    fn save_as_to_another_name_of_the_file_writes_that_one(cx: &mut TestAppContext) {
        keep_files();
        let (dir, path) = a_book("two-names");
        let second = dir.join("Second.xlsx");
        if std::fs::hard_link(&path, &second).is_err() {
            eprintln!("no hard link could be made: the case was not run");
            return;
        }
        let (wb, vcx) = open(&path, cx);
        type_in(vcx, "mine");
        let to = second.clone();
        wb.update_in(vcx, |wb, window, cx| {
            wb.save_to(to, window, cx).detach();
        });
        vcx.run_until_parked();
        assert_eq!(held(&second, "A1"), "mine");
        assert_eq!(held(&path, "A1"), "first");
        assert!(is_free(&path) && !is_free(&second));
        type_in(vcx, "more");
        save(vcx);
        assert!(!asks(vcx));
        assert_eq!(held(&second, "A2"), "more");
    }

    /// A program that looks at every new file has it as the save ends.
    #[cfg(windows)]
    #[gpui::test]
    fn a_file_looked_at_after_a_save_is_still_the_window_s(cx: &mut TestAppContext) {
        use std::os::windows::fs::OpenOptionsExt;
        keep_files();
        let (_dir, path) = a_book("looked-at");
        let (wb, vcx) = open(&path, cx);
        // Shared for deleting and not for writing: it can be replaced, but
        // not kept from others while this has it.
        const SHARE_READ_DELETE: u32 = 5;
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let looks = std::thread::spawn({
            let (path, stop) = (path.clone(), stop.clone());
            move || {
                let mut open = None;
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    if open.is_none() {
                        let mut look = std::fs::OpenOptions::new();
                        look.read(true).share_mode(SHARE_READ_DELETE);
                        open = look.open(&path).ok();
                    }
                }
            }
        });
        type_in(vcx, "mine");
        save(vcx);
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        looks.join().unwrap();
        assert!(!title(&wb, vcx).contains("Read-Only"));
        assert_eq!(held(&path, "A1"), "mine");
        type_in(vcx, "more");
        save(vcx);
        assert!(!asks(vcx) && !is_free(&path));
        assert_eq!(held(&path, "A2"), "more");
    }

    #[gpui::test]
    fn a_file_somebody_has_opens_read_only_and_saves_as_a_copy(cx: &mut TestAppContext) {
        keep_files();
        let (dir, path) = a_book("in-use");
        let other = other_program(&path);
        let (wb, vcx) = open_plainly(&path, cx);
        assert_eq!(
            question(vcx),
            "\u{201c}Plan.xlsx\u{201d} is locked for editing by \u{201c}Somebody Else\u{201d}."
        );
        // Cancel opens nothing.
        vcx.simulate_prompt_answer("Cancel");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| assert!(wb.path.is_none() && !wb.is_busy()));

        let from = path.clone();
        wb.update_in(vcx, |wb, window, cx| wb.load_in_place(from, window, cx));
        vcx.run_until_parked();
        vcx.simulate_prompt_answer("Read-Only");
        vcx.run_until_parked();
        assert!(title(&wb, vcx).contains("Read-Only"));
        wb.read_with(vcx, |wb, _| {
            let notice = &wb.notice.as_ref().unwrap().text;
            assert!(notice.contains("Somebody Else"), "{notice}");
        });
        // It can be changed, and saved under another name only.
        type_in(vcx, "mine");
        save(vcx);
        assert!(question(vcx).contains("because the file is read-only"));
        vcx.simulate_prompt_answer("OK");
        vcx.run_until_parked();
        let copy = dir.join("Copy of Plan.xlsx");
        vcx.simulate_new_path_selection(|_| Some(copy.clone()));
        vcx.run_until_parked();
        assert_eq!(held(&copy, "A1"), "mine");
        assert_eq!(held(&path, "A1"), "first");
        assert!(!title(&wb, vcx).contains("Read-Only"));
        assert!(!is_free(&copy));

        // Nor does Save As go over somebody's file.
        let to = path.clone();
        wb.update_in(vcx, |wb, window, cx| {
            wb.save_to(to, window, cx).detach();
        });
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            let notice = &wb.notice.as_ref().unwrap().text;
            assert!(notice.starts_with("Couldn't save"), "{notice}");
            assert!(notice.contains("Somebody Else"), "{notice}");
            assert_eq!(wb.path.as_deref(), Some(copy.as_path()));
        });
        assert_eq!(held(&path, "A1"), "first");
        drop(other);
    }

    #[gpui::test]
    fn notify_tells_when_the_file_is_free(cx: &mut TestAppContext) {
        keep_files();
        let (_dir, path) = a_book("notify");
        let other = other_program(&path);
        let (wb, vcx) = open_plainly(&path, cx);
        vcx.simulate_prompt_answer("Notify");
        vcx.run_until_parked();
        let look = |vcx: &mut VisualTestContext| {
            vcx.executor()
                .advance_clock(std::time::Duration::from_secs(3));
            vcx.run_until_parked();
        };
        look(vcx);
        assert!(!vcx.has_pending_prompt());
        drop(other);
        write(&path, "somebody else's work");
        look(vcx);
        assert!(question(vcx).contains("now available for editing"));
        vcx.simulate_prompt_answer("Read-Write");
        vcx.run_until_parked();
        // What was written meanwhile is read, and the file is this window's.
        assert!(!title(&wb, vcx).contains("Read-Only"));
        assert!(!is_free(&path));
        wb.read_with(vcx, |wb, _| {
            let sheet = wb.state.sheet();
            let first = wb.state.book.input(sheet, cell("A1")).unwrap();
            assert_eq!(first, "somebody else's work");
        });
        type_in(vcx, "mine");
        save(vcx);
        assert!(!vcx.has_pending_prompt());
        assert_eq!(held(&path, "A1"), "mine");
    }

    /// A file its rights or its attribute keep from being written.
    #[cfg(windows)]
    #[gpui::test]
    fn a_read_only_file_is_opened_as_one(cx: &mut TestAppContext) {
        keep_files();
        let (_dir, path) = a_book("read-only");
        let set = |on: bool| {
            let mut rights = std::fs::metadata(&path).unwrap().permissions();
            rights.set_readonly(on);
            std::fs::set_permissions(&path, rights).unwrap();
        };
        set(true);
        let (wb, vcx) = open_plainly(&path, cx);
        assert!(!vcx.has_pending_prompt());
        assert!(title(&wb, vcx).contains("Read-Only"));
        save(vcx);
        assert!(question(vcx).contains("because the file is read-only"));
        vcx.simulate_prompt_answer("Cancel");
        vcx.run_until_parked();
        set(false);
    }

    /// The file recovered changes belong to may be somebody's by now: they
    /// are shown all the same.
    #[gpui::test]
    fn changes_are_recovered_though_somebody_has_the_file(cx: &mut TestAppContext) {
        keep_files();
        let (_dir, path) = a_book("recovered-in-use");
        let (wb, vcx) = open(&path, cx);
        type_in(vcx, "mine");
        let copy = wb.update(vcx, |wb, cx| {
            wb.autosave_now(cx);
            wb.recovery_path().unwrap()
        });
        vcx.run_until_parked();
        wb.update(vcx, |wb, _| wb.access = Access::default());
        let _other = other_program(&path);
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| {
            wb.restoring = Some((Some(path.clone()), copy.clone()));
            wb.load_in_place(copy.clone(), window, cx);
        });
        vcx.run_until_parked();
        assert!(!asks(vcx) && title(&wb, vcx).contains("Read-Only"));
        wb.read_with(vcx, |wb, _| {
            assert!(wb.is_dirty());
            let notice = &wb.notice.as_ref().unwrap().text;
            assert!(notice.contains("Recovered") && notice.contains("Somebody Else"));
        });
    }
}
