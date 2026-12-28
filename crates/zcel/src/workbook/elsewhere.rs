//! The workbook's file in the hands of others: one that another program has
//! written since this window read it is not written over in silence.

use std::path::Path;

use gpui::{AsyncWindowContext, Context, PromptLevel, Task, WeakEntity, Window};

use super::Workbook;
use super::document::file_name;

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
            super::super::draw_prompts(cx);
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
}
