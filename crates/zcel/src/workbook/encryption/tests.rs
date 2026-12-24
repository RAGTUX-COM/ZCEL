use gpui::accesskit::Role;
use gpui::{Entity, TestAppContext, VisualTestContext};
use zcel_core::{Book, CellRef};

use super::*;
use crate::workbook::a11y_shell::seen;
use crate::workbook::key_bindings;

const KEY: &str = "zcel-test-1";

fn fixture(name: &str) -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../zcel_io/tests/fixtures/encrypted"
    ))
    .join(name)
}

fn folder(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zcel-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn password(text: &str) -> Option<Password> {
    Password::new(text.to_owned())
}

/// A workbook in a headless window, its grid with the keyboard.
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

fn dialog_shown(name: &str) -> bool {
    seen::last_frame()
        .iter()
        .any(|a| a.role == Role::Dialog && a.label == name)
}

/// Types a password in the field with the keyboard, checking that nothing
/// the window tells an assistive program holds it.
fn type_password(vcx: &mut VisualTestContext, text: &str) {
    vcx.simulate_input(text);
    vcx.run_until_parked();
    let said = seen::last_frame();
    assert!(said.iter().any(|a| a.role == Role::PasswordInput));
    for a in said {
        let words = [Some(&a.label), a.value.as_ref(), a.description.as_ref()];
        assert!(
            words.into_iter().flatten().all(|w| !w.contains(text)),
            "{:?} {}",
            a.role,
            a.label
        );
    }
}

fn a1(wb: &Workbook) -> Option<String> {
    let book = &wb.state.book;
    book.display(book.first_visible_sheet(), CellRef::new(0, 0))
}

#[gpui::test]
fn an_encrypted_file_asks_for_its_password_until_it_is_right(cx: &mut TestAppContext) {
    let dir = folder("ask-password");
    let path = dir.join("Secret.xlsx");
    std::fs::copy(fixture("ascii.xlsx"), &path).unwrap();
    let (wb, vcx) = open(cx);
    let to_open = path.clone();
    wb.update_in(vcx, |wb, window, cx| wb.load_in_place(to_open, window, cx));
    vcx.run_until_parked();
    assert!(dialog_shown("Password"));
    // The window is waiting: it takes no other file, and the file is not
    // opened a second time.
    wb.read_with(vcx, |wb, _| {
        assert_eq!(wb.asking_to_open(), Some(path.as_path()));
        assert!(wb.path.is_none() && wb.loading.is_none());
        assert!(wb.protection.dialog_error().is_none());
    });

    type_password(vcx, "zcel-wrong");
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert!(dialog_shown("Password"));
    wb.read_with(vcx, |wb, _| {
        assert_eq!(
            wb.protection.dialog_error(),
            Some(
                "The password you supplied is not correct. Verify that the CAPS LOCK key is off \
                 and be sure to use the correct capitalization."
            )
        );
        assert!(wb.path.is_none());
    });

    type_password(vcx, KEY);
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    wb.read_with(vcx, |wb, _| {
        assert_eq!(wb.path.as_deref(), Some(path.as_path()));
        assert_eq!(a1(wb).as_deref(), Some("locked away"));
        assert!(wb.is_encrypted() && !wb.is_dirty() && wb.asked.is_none());
        assert_eq!(wb.keys.file, password(KEY));
    });
    // Reading it again (it changed on disk, say) asks nothing.
    let again = path.clone();
    wb.update_in(vcx, |wb, window, cx| wb.load_in_place(again, window, cx));
    vcx.run_until_parked();
    assert!(!dialog_shown("Password"));

    // Saved, it is still encrypted, under the same password.
    wb.update_in(vcx, |wb, window, cx| {
        wb.apply(cx, |s| {
            s.type_text("changed");
            s.commit();
        });
        wb.save(false, window, cx).detach();
    });
    vcx.run_until_parked();
    assert!(matches!(
        zcel_io::load(&path),
        Err(zcel_io::Error::Encrypted)
    ));
    let saved = zcel_io::load_with_password(&path, password(KEY).as_ref()).unwrap();
    let sheet = saved.book.first_visible_sheet();
    assert_eq!(
        saved.book.display(sheet, CellRef::new(0, 0)).as_deref(),
        Some("changed")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn a_password_not_given_opens_nothing(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    wb.update_in(vcx, |wb, window, cx| {
        wb.load_in_place(fixture("ascii.xlsx"), window, cx);
    });
    vcx.run_until_parked();
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert!(!dialog_shown("Password"));
    wb.read_with(vcx, |wb, _| {
        assert!(wb.path.is_none() && wb.asked.is_none() && !wb.is_encrypted());
        assert_eq!(wb.notice.as_ref().unwrap().text, "Did not open ascii.xlsx.");
    });
}

#[gpui::test]
fn encrypt_with_password_sets_changes_and_takes_off_the_password(cx: &mut TestAppContext) {
    let dir = folder("set-password");
    let path = dir.join("Book.xlsx");
    let (wb, vcx) = open(cx);
    let save = |vcx: &mut VisualTestContext, path: &Path| {
        let path = path.to_path_buf();
        wb.update_in(vcx, |wb, window, cx| wb.save_to(path, window, cx).detach());
        vcx.run_until_parked();
    };
    save(vcx, &path);
    vcx.dispatch_action(EncryptWithPassword);
    vcx.run_until_parked();
    assert!(dialog_shown("Encrypt Document"));
    type_password(vcx, KEY);
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    // Not typed twice.
    wb.read_with(vcx, |wb, _| {
        assert_eq!(
            wb.protection.dialog_error(),
            Some("The passwords don't match.")
        );
        assert!(!wb.is_encrypted());
    });
    vcx.simulate_keystrokes("tab");
    type_password(vcx, KEY);
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    wb.read_with(vcx, |wb, _| {
        assert!(wb.protection.dialog.is_none());
        assert!(wb.is_encrypted() && wb.is_dirty());
    });
    assert!(zcel_io::load(&path).is_ok(), "the file waits for a save");
    save(vcx, &path);
    assert!(matches!(
        zcel_io::load(&path),
        Err(zcel_io::Error::Encrypted)
    ));
    wb.read_with(vcx, |wb, _| assert!(!wb.is_dirty()));

    // A copy as text is not encrypted, and says so.
    save(vcx, &dir.join("Book.csv"));
    wb.read_with(vcx, |wb, _| {
        let said = &wb.notice.as_ref().unwrap().text;
        assert!(said.contains("CSV can't be encrypted"), "{said}");
    });
    save(vcx, &path);

    // Cleared, the password is taken off with the next save.
    vcx.dispatch_action(EncryptWithPassword);
    vcx.run_until_parked();
    vcx.simulate_keystrokes("backspace enter");
    vcx.run_until_parked();
    wb.read_with(vcx, |wb, _| {
        assert!(wb.protection.dialog.is_none());
        assert!(!wb.is_encrypted() && wb.is_dirty());
        assert_eq!(wb.keys.file, password(KEY));
    });
    save(vcx, &path);
    assert!(!zcel_io::load(&path).unwrap().encrypted);
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn a_password_too_long_is_refused_and_none_is_copied(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    wb.update_in(vcx, |wb, _, cx| {
        assert!(wb.set_password(password(&"x".repeat(256)), cx).is_err());
        assert!(!wb.is_encrypted() && !wb.is_dirty());
        assert!(wb.set_password(password(&"x".repeat(255)), cx).is_ok());
    });
    vcx.update(|_, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".to_owned()));
    });
    vcx.dispatch_action(EncryptWithPassword);
    vcx.run_until_parked();
    vcx.dispatch_action(crate::workbook::SelectAll);
    vcx.dispatch_action(crate::workbook::Copy);
    vcx.run_until_parked();
    let held = vcx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()));
    assert_eq!(held.as_deref(), Some("before"));
}

/// Changes recovered from a crash, made after the password was changed:
/// the workbook's own file still has the old one, which a save asks for.
#[gpui::test]
fn a_save_asks_for_the_password_of_a_file_it_cannot_open(cx: &mut TestAppContext) {
    let dir = folder("source-password");
    let path = dir.join("Book.xlsx");
    std::fs::copy(fixture("ascii.xlsx"), &path).unwrap();
    let copy = dir.join("0000000000000001.xlsx");
    let book = zcel_io::load_with_password(&path, password(KEY).as_ref())
        .unwrap()
        .book;
    let sheet = book.first_sheet();
    let options = SaveOptions {
        password: password("zcel-test-2"),
        source_password: password(KEY),
        ..Default::default()
    };
    zcel_io::save_with(&book, sheet, &copy, Some(&path), options).unwrap();

    let (wb, vcx) = open(cx);
    let (original, from) = (path.clone(), copy.clone());
    wb.update_in(vcx, |wb, window, cx| {
        wb.restoring = Some((Some(original), from.clone()));
        wb.load_in_place(from, window, cx);
    });
    vcx.run_until_parked();
    assert!(dialog_shown("Password"));
    wb.read_with(vcx, |wb, _| {
        assert_eq!(wb.asked.as_ref().unwrap().name(), "Book.xlsx");
    });
    assert!(copy.exists(), "kept until it is read");
    type_password(vcx, "zcel-test-2");
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert!(!copy.exists());

    wb.update_in(vcx, |wb, window, cx| wb.save(false, window, cx).detach());
    vcx.run_until_parked();
    assert!(dialog_shown("Password"));
    type_password(vcx, KEY);
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    wb.read_with(vcx, |wb, _| assert!(!wb.is_dirty()));
    assert!(zcel_io::load_with_password(&path, password("zcel-test-2").as_ref()).is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A recovery copy written before the workbook had a password is not left
/// for anybody to read, and one of a workbook whose password is taken off
/// is under it until the file is saved without.
#[gpui::test]
fn the_recovery_copy_is_never_plainer_than_the_file(cx: &mut TestAppContext) {
    let dir = folder("recovery-plain");
    let path = dir.join("Book.xlsx");
    let (wb, vcx) = open(cx);
    let copy = wb.update(vcx, |wb, cx| {
        wb.apply(cx, |s| {
            s.type_text("secret");
            s.commit();
        });
        wb.autosave_now(cx);
        wb.recovery_path().unwrap()
    });
    vcx.run_until_parked();
    assert!(zcel_io::load(&copy).is_ok());
    let under = |copy: &Path, key: &str| {
        assert!(matches!(
            zcel_io::load(copy),
            Err(zcel_io::Error::Encrypted)
        ));
        zcel_io::load_with_password(copy, password(key).as_ref()).unwrap();
    };
    // At once, and not at the next turn of AutoRecover, also with an older
    // copy still on its way.
    wb.update(vcx, |wb, cx| {
        wb.state.mark_changed();
        wb.autosave_now(cx);
        wb.set_password(password(KEY), cx).unwrap();
    });
    vcx.run_until_parked();
    under(&copy, KEY);
    let to = path.clone();
    wb.update_in(vcx, |wb, window, cx| wb.save_to(to, window, cx).detach());
    vcx.run_until_parked();
    assert!(!copy.exists());

    wb.update(vcx, |wb, cx| {
        wb.set_password(None, cx).unwrap();
        wb.autosave_now(cx);
    });
    vcx.run_until_parked();
    under(&copy, KEY);
    // One given up is not written after.
    wb.update(vcx, |wb, cx| {
        wb.state.mark_changed();
        wb.autosave_now(cx);
        wb.clear_recovery();
    });
    vcx.run_until_parked();
    assert!(!copy.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The password reaches the disk nowhere: not in the recovery copy, its
/// sidecar, the settings or the recent list.
#[gpui::test]
fn the_recovery_copy_is_encrypted_and_no_file_holds_the_password(cx: &mut TestAppContext) {
    let dir = folder("recovery-password");
    let path = dir.join("Book.xlsx");
    std::fs::copy(fixture("ascii.xlsx"), &path).unwrap();
    let (wb, vcx) = open(cx);
    let from = path.clone();
    wb.update_in(vcx, |wb, window, cx| wb.load_in_place(from, window, cx));
    vcx.run_until_parked();
    type_password(vcx, KEY);
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    let copy = wb.update(vcx, |wb, cx| {
        wb.apply(cx, |s| {
            s.type_text("not to be seen");
            s.commit();
        });
        wb.autosave_now(cx);
        wb.recovery_path().unwrap()
    });
    vcx.run_until_parked();
    assert!(matches!(
        zcel_io::load(&copy),
        Err(zcel_io::Error::Encrypted)
    ));
    assert!(zcel_io::load_with_password(&copy, password(KEY).as_ref()).is_ok());
    let wide: Vec<u8> = KEY.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut folders = vec![crate::workbook::recent::config_dir().unwrap(), dir.clone()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            // Another test's file may go meanwhile.
            let bytes = std::fs::read(&path).unwrap_or_default();
            for text in [KEY.as_bytes(), &wide] {
                assert!(
                    !bytes.windows(text.len()).any(|w| w == text),
                    "{}",
                    path.display()
                );
            }
        }
    }
    wb.update(vcx, |wb, _| wb.clear_recovery());
    let _ = std::fs::remove_dir_all(&dir);
}
