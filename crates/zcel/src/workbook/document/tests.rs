use std::path::{Path, PathBuf};

use gpui::{TestAppContext, VisualTestContext, WindowHandle};
use zcel_core::Book;

use super::*;
use crate::test_folder::Folder;
use crate::workbook::key_bindings;

/// A folder of its own for a test, with a file `name` in it.
fn file_in(test: &str, name: &str) -> (Folder, PathBuf) {
    let dir = Folder::new(test);
    let file = dir.join(name);
    std::fs::write(&file, b"x").unwrap();
    (dir, file)
}

#[test]
fn a_file_is_the_same_whatever_its_path_looks_like() {
    let (dir, file) = file_in("same-file", "Book.xlsx");
    let canonical = std::fs::canonicalize(&file).unwrap();
    assert!(same_file(&file, &canonical));
    assert!(same_file(&file, &dir.join(".").join("Book.xlsx")));
    let parent = dir.file_name().unwrap();
    assert!(same_file(
        &file,
        &dir.join("..").join(parent).join("Book.xlsx")
    ));
    if cfg!(windows) {
        assert!(same_file(&file, &dir.join("BOOK.XLSX")));
        // Windows takes either slash.
        let slashed = PathBuf::from(file.display().to_string().replace('\\', "/"));
        assert!(same_file(&file, &slashed));
    }
    assert!(!same_file(&file, &dir.join("Other.xlsx")));
}

/// The UNC path of a file on a local drive, through the drive's
/// administrative share (`\\localhost\C$\…`), when the share is there.
#[cfg(windows)]
fn unc_of(path: &Path) -> Option<PathBuf> {
    let text = path.display().to_string();
    let (drive, rest) = text.split_once(":\\")?;
    let unc = PathBuf::from(format!(r"\\localhost\{drive}$\{rest}"));
    unc.exists().then_some(unc)
}

#[cfg(windows)]
#[test]
fn a_drive_and_its_unc_path_reach_one_file() {
    let (_dir, file) = file_in("unc", "Book.xlsx");
    match unc_of(&file) {
        Some(unc) => assert!(same_file(&file, &unc), "{unc:?}"),
        None => eprintln!("no administrative share here: the UNC case was not run"),
    }
    // A mapped network drive and its share, where the machine has one:
    // `ZCEL_TEST_SAME_FILE=Z:\a\b.txt|\\server\share\a\b.txt`.
    if let Ok(pair) = std::env::var("ZCEL_TEST_SAME_FILE")
        && let Some((a, b)) = pair.split_once('|')
    {
        assert!(same_file(Path::new(a), Path::new(b)), "{pair}");
    }
}

#[cfg(windows)]
#[test]
fn a_symbolic_link_and_its_file_are_one_file() {
    let (dir, file) = file_in("link", "Book.xlsx");
    let link = dir.join("Link.xlsx");
    // Making a link needs Developer Mode or an administrator.
    match std::os::windows::fs::symlink_file(&file, &link) {
        Ok(()) => {
            assert!(same_file(&file, &link));
            assert!(same_file(&link, &file));
        }
        Err(e) => eprintln!("no symbolic link could be made ({e}): the case was not run"),
    }
}

fn open(cx: &mut TestAppContext) -> (WindowHandle<Workbook>, &mut VisualTestContext) {
    cx.update(|cx| {
        cx.bind_keys(key_bindings());
        super::super::draw_prompts(cx);
    });
    let window = cx.add_window(|_, cx| Workbook::new(Book::new(), None, None, cx));
    let vcx = VisualTestContext::from_window(*window, cx).into_mut();
    vcx.run_until_parked();
    (window, vcx)
}

/// The test's windows are drawn as the app's are, outside any window's
/// turn: [`window_with_file`] reads every window.
/// A window on `path`, as if read from it, with `edited` changes.
fn window_on(vcx: &mut VisualTestContext, path: &Path, edited: bool) -> WindowHandle<Workbook> {
    let path = path.to_path_buf();
    let handle = vcx.update(|_, cx| {
        cx.open_window(Default::default(), |_, cx| {
            cx.new(|cx| Workbook::new(Book::new(), Some(path), None, cx))
        })
        .unwrap()
    });
    if edited {
        let _ = handle.update(vcx, |wb, _, cx| {
            wb.apply(cx, |s| {
                s.type_text("x");
                s.commit();
            });
        });
    }
    vcx.run_until_parked();
    handle
}

fn windows(vcx: &mut VisualTestContext) -> usize {
    vcx.update(|_, cx| cx.windows().len())
}

#[gpui::test]
fn a_file_open_in_a_window_is_not_opened_again_however_it_is_reached(cx: &mut TestAppContext) {
    let (dir, file) = file_in("open-twice", "Open.xlsx");
    let (first, vcx) = open(cx);
    let _other = window_on(vcx, &file, false);
    let count = windows(vcx);
    #[allow(unused_mut)]
    let mut spellings = vec![
        file.clone(),
        std::fs::canonicalize(&file).unwrap(),
        dir.join(".").join("Open.xlsx"),
    ];
    // Another case names the same file only where file names ignore case.
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    spellings.push(dir.join(".").join("OPEN.XLSX"));
    for path in spellings {
        // Browse, the recent list and a drop, from a window.
        let _ = first.update(vcx, |wb, window, cx| wb.open_path(path.clone(), window, cx));
        vcx.run_until_parked();
        assert_eq!(windows(vcx), count, "{path:?}");
        // The command line.
        let again = path.clone();
        vcx.update(|_, cx| cx.defer(move |cx| open_path_in_new_window(cx, again)));
        vcx.run_until_parked();
        assert_eq!(windows(vcx), count, "{path:?}");
    }
    // The window asked to open it did not start reading it either.
    let idle = first
        .read_with(vcx, |wb, _| wb.loading.is_none() && wb.path.is_none())
        .unwrap();
    assert!(idle);
}

#[cfg(windows)]
#[gpui::test]
fn a_launch_from_explorer_brings_the_window_with_the_file_forward(cx: &mut TestAppContext) {
    let (dir, file) = file_in("handed-off", "Handed.xlsx");
    let other = dir.join("Other.xlsx");
    let book = Book::new();
    zcel_io::save_as(&book, book.first_visible_sheet(), &other, None).unwrap();
    let (first, vcx) = open(cx);
    let _has = window_on(vcx, &file, false);
    let count = windows(vcx);
    // A second launch hands its files to this one (`single_instance.rs`):
    // the open one is not read again, the other goes to the untouched
    // window.
    let paths = vec![file.clone(), other.clone()];
    vcx.update(|_, cx| cx.defer(move |cx| open_handed_off(cx, paths)));
    vcx.run_until_parked();
    assert_eq!(windows(vcx), count);
    let has = first.read_with(vcx, |wb, _| wb.path.clone()).unwrap();
    assert_eq!(has.as_deref(), Some(other.as_path()));
}

#[gpui::test]
fn a_file_open_with_changes_asks_before_it_is_read_again(cx: &mut TestAppContext) {
    let (_dir, file) = file_in("reopen", "Edited.xlsx");
    let (_first, vcx) = open(cx);
    let edited = window_on(vcx, &file, true);
    let count = windows(vcx);
    let again = file.clone();
    vcx.update(|_, cx| cx.defer(move |cx| open_path_in_new_window(cx, again)));
    vcx.run_until_parked();
    assert_eq!(windows(vcx), count);
    // Excel's question, in the window that has the file; its changes stay
    // until it is answered.
    let (drawn, dirty) = edited
        .update(vcx, |wb, window, _| {
            (window.has_active_prompt(), wb.is_dirty())
        })
        .unwrap();
    // macOS asks in the system's alert, which the window does not draw
    // (`prompt.rs`); elsewhere zcel draws the question in the window.
    let asked = if cfg!(target_os = "macos") {
        vcx.pending_prompt()
            .is_some_and(|(message, _)| message.contains("is already open"))
    } else {
        drawn
    };
    assert!(asked && dirty);
}

#[gpui::test]
fn a_template_starts_a_new_workbook_and_open_opens_the_template(cx: &mut TestAppContext) {
    let (dir, _) = file_in("template", "other.txt");
    let template = dir.join("Invoice form.xltx");
    let mut book = Book::new();
    let sheet = book.first_visible_sheet();
    book.set_input(sheet, zcel_core::CellRef::new(0, 0), "Total")
        .unwrap();
    zcel_io::save_as(&book, sheet, &template, None).unwrap();
    let (first, vcx) = open(cx);
    let count = windows(vcx);
    // New from the template, into the untouched window.
    let path = template.clone();
    let _ = first.update(vcx, |wb, window, cx| wb.new_from_template(path, window, cx));
    vcx.run_until_parked();
    assert_eq!(windows(vcx), count);
    let (name, path, dirty, pristine) = first
        .read_with(vcx, |wb, _| {
            (
                wb.display_name(),
                wb.path.clone(),
                wb.is_dirty(),
                wb.is_pristine(),
            )
        })
        .unwrap();
    assert_eq!(name, "Invoice form1");
    assert_eq!(path, None);
    assert!(!dirty && !pristine);
    // The command line and Explorer start another, however many there are.
    for _ in 0..2 {
        let path = template.clone();
        vcx.update(|_, cx| cx.defer(move |cx| open_path_in_new_window(cx, path)));
        vcx.run_until_parked();
    }
    assert_eq!(windows(vcx), count + 2);
    // The first save gives it a file, which holds what the template did
    // though that is gone, and is no template.
    std::fs::remove_file(&template).unwrap();
    let saved = dir.join("Invoice.xlsx");
    let to = saved.clone();
    let _ = first.update(vcx, |wb, window, cx| {
        wb.save_to(to, window, cx).detach();
    });
    vcx.run_until_parked();
    let (path, template_left) = first
        .read_with(vcx, |wb, _| (wb.path.clone(), wb.template.is_some()))
        .unwrap();
    assert_eq!(path.as_deref(), Some(saved.as_path()));
    assert!(!template_left);
    let loaded = zcel_io::load(&saved).unwrap().book;
    assert_eq!(
        loaded.display(loaded.first_visible_sheet(), zcel_core::CellRef::new(0, 0)),
        Some("Total".to_owned())
    );
    // Open opens the template itself.
    zcel_io::save_as(&book, sheet, &template, None).unwrap();
    let path = template.clone();
    let _ = first.update(vcx, |wb, window, cx| wb.open_path(path, window, cx));
    vcx.run_until_parked();
    let on_it = vcx.update(|_, cx| window_with_file(cx, &template).is_some());
    assert!(on_it);
}

/// A book read in place of another starts none of its caches from the
/// other's: a sparkline shows the numbers of the file read last.
#[gpui::test]
fn a_file_read_again_is_drawn_again(cx: &mut TestAppContext) {
    let (_dir, file) = file_in("read-again", "Trend.xlsx");
    let write = |numbers: [&str; 3]| {
        let mut state = crate::state::GridState::new(Book::new());
        for (row, number) in numbers.into_iter().enumerate() {
            state
                .set_cell(zcel_core::CellRef::new(row as u32, 0), number)
                .unwrap();
        }
        state.select("A1".parse().unwrap(), false);
        state.select("A3".parse().unwrap(), true);
        state
            .insert_sparklines(zcel_core::SparklineKind::Line)
            .unwrap();
        zcel_io::save_as(&state.book, state.sheet(), &file, None).unwrap();
    };
    write(["1", "2", "3"]);
    let (window, vcx) = open(cx);
    let read = |vcx: &mut VisualTestContext| {
        let _ = window.update(vcx, |wb, window, cx| {
            wb.load_in_place(file.clone(), window, cx);
        });
        vcx.run_until_parked();
        window
            .read_with(vcx, |wb, _| {
                assert!(!wb.is_dirty());
                wb.drawings.sparkline_marks()
            })
            .unwrap()
    };
    let up = read(vcx);
    assert_eq!(up.len(), 1);
    write(["3", "2", "1"]);
    let down = read(vcx);
    assert_eq!(down.len(), 1);
    assert_ne!(up, down);
}

/// An OpenDocument spreadsheet saved where it is asks each time, as Excel
/// does, and No leaves the file as it was; Save As makes one without a
/// word when the file holds all there is, and says what it will not when
/// there is something.
#[gpui::test]
fn saving_as_ods_asks_what_excel_asks(cx: &mut TestAppContext) {
    let (dir, file) = file_in("ods", "Plan.ods");
    let _ = std::fs::remove_file(&file);
    let (window, vcx) = open(cx);
    // Asked of the test's platform, which can be read and answered, and not
    // drawn in the window.
    vcx.update(|_, cx| cx.reset_prompt_builder());
    let save = |vcx: &mut VisualTestContext, value: &str, to: Option<&Path>| {
        let _ = window.update(vcx, |wb, window, cx| {
            wb.apply(cx, |s| {
                s.select("A1".parse().unwrap(), false);
                s.type_text(value);
                s.commit();
            });
            match to {
                Some(path) => wb.save_to(path.to_owned(), window, cx).detach(),
                None => wb.save(false, window, cx).detach(),
            }
        });
        vcx.run_until_parked();
    };
    let dirty = |vcx: &VisualTestContext| {
        window
            .read_with(vcx, |wb, _| {
                assert!(!wb.is_busy() || vcx.has_pending_prompt());
                wb.is_dirty()
            })
            .unwrap()
    };
    let held = || {
        let book = zcel_io::load(&file).unwrap().book;
        let input = book.input(book.first_sheet(), zcel_core::CellRef::new(0, 0));
        input.map(|text| text.into_owned())
    };
    save(vcx, "first", Some(&file));
    assert!(!vcx.has_pending_prompt() && !dirty(vcx));
    assert_eq!(held().as_deref(), Some("first"));

    save(vcx, "second", None);
    let (question, detail) = vcx.pending_prompt().unwrap();
    assert!(question.starts_with("Plan.ods may contain features"));
    assert_eq!(detail, "");
    vcx.simulate_prompt_answer("No");
    vcx.run_until_parked();
    assert!(dirty(vcx));
    assert_eq!(held().as_deref(), Some("first"));
    save(vcx, "third", None);
    vcx.simulate_prompt_answer("Yes");
    vcx.run_until_parked();
    assert!(!dirty(vcx));
    assert_eq!(held().as_deref(), Some("third"));

    // Sparklines have no place in the format.
    let _ = window.update(vcx, |wb, _, _| {
        wb.state.select("A1".parse().unwrap(), false);
        wb.state.select("A3".parse().unwrap(), true);
        wb.state
            .insert_sparklines(zcel_core::SparklineKind::Line)
            .unwrap();
    });
    save(vcx, "1", Some(&dir.join("Copy.ods")));
    let (_, detail) = vcx.pending_prompt().unwrap();
    assert!(detail.contains("sparklines"), "{detail}");
    vcx.simulate_prompt_answer("Yes");
    vcx.run_until_parked();
    assert!(!dirty(vcx) && dir.join("Copy.ods").exists());
}

/// An .xlsb holds what an .xlsx does, so it is saved without a question,
/// in place too.
#[gpui::test]
fn saving_as_xlsb_asks_nothing(cx: &mut TestAppContext) {
    let (_dir, file) = file_in("xlsb", "Plan.xlsb");
    let _ = std::fs::remove_file(&file);
    let (window, vcx) = open(cx);
    vcx.update(|_, cx| cx.reset_prompt_builder());
    let save = |vcx: &mut VisualTestContext, value: &str, to: Option<&Path>| {
        let _ = window.update(vcx, |wb, window, cx| {
            wb.apply(cx, |s| {
                s.select("A1".parse().unwrap(), false);
                s.type_text(value);
                s.commit();
            });
            match to {
                Some(path) => wb.save_to(path.to_owned(), window, cx).detach(),
                None => wb.save(false, window, cx).detach(),
            }
        });
        vcx.run_until_parked();
    };
    let held = || {
        let book = zcel_io::load(&file).unwrap().book;
        let input = book.input(book.first_sheet(), zcel_core::CellRef::new(0, 0));
        input.map(|text| text.into_owned())
    };
    save(vcx, "first", Some(&file));
    assert!(!vcx.has_pending_prompt());
    assert_eq!(held().as_deref(), Some("first"));
    save(vcx, "second", None);
    assert!(!vcx.has_pending_prompt());
    assert_eq!(held().as_deref(), Some("second"));
}

/// An .xls is saved where it is without a question while it holds all there
/// is; for what it cannot hold it says so first, and No leaves the file as
/// it was.
#[gpui::test]
fn saving_as_xls_says_what_is_lost(cx: &mut TestAppContext) {
    let (_dir, file) = file_in("xls", "Plan.xls");
    let _ = std::fs::remove_file(&file);
    let (window, vcx) = open(cx);
    vcx.update(|_, cx| cx.reset_prompt_builder());
    let save = |vcx: &mut VisualTestContext, cell: &str, value: &str, to: Option<&Path>| {
        let _ = window.update(vcx, |wb, window, cx| {
            wb.apply(cx, |s| {
                s.select(cell.parse().unwrap(), false);
                s.type_text(value);
                s.commit();
            });
            match to {
                Some(path) => wb.save_to(path.to_owned(), window, cx).detach(),
                None => wb.save(false, window, cx).detach(),
            }
        });
        vcx.run_until_parked();
    };
    let held = |at: &str| {
        let book = zcel_io::load(&file).unwrap().book;
        let input = book.input(book.first_sheet(), at.parse().unwrap());
        input.map(|text| text.into_owned())
    };
    save(vcx, "A1", "first", Some(&file));
    assert!(!vcx.has_pending_prompt());
    save(vcx, "A1", "second", None);
    assert!(!vcx.has_pending_prompt());
    assert_eq!(held("A1").as_deref(), Some("second"));

    // Past the last column the format has.
    save(vcx, "IW1", "far", None);
    let (question, detail) = vcx.pending_prompt().unwrap();
    assert!(question.starts_with("Plan.xls may contain features"));
    assert!(detail.contains("column IV"), "{detail}");
    vcx.simulate_prompt_answer("No");
    vcx.run_until_parked();
    save(vcx, "A1", "third", None);
    vcx.simulate_prompt_answer("Yes");
    vcx.run_until_parked();
    assert_eq!(held("A1").as_deref(), Some("third"));
    assert_eq!(held("IW1"), None);
}

/// Before a save that writes a damaged part anew the question says what
/// goes; No leaves the file as it was, and once saved it asks nothing.
#[gpui::test]
fn saving_a_damaged_file_says_what_is_lost(cx: &mut TestAppContext) {
    use std::io::{Read, Write};

    let (_dir, file) = file_in("damaged", "Plan.xlsx");
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for row in 0..50 {
        let _ = book.set_input(sheet, zcel_core::CellRef::new(row, 0), "7");
    }
    zcel_io::save_as(&book, sheet, &file, None).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&file).unwrap()).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for at in 0..zip.len() {
        let mut part = zip.by_index(at).unwrap();
        let name = part.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        part.read_to_end(&mut bytes).unwrap();
        if name == "xl/worksheets/sheet1.xml" {
            bytes.truncate(bytes.len() / 2);
        }
        let options = zip::write::SimpleFileOptions::default();
        out.start_file(name, options).unwrap();
        out.write_all(&bytes).unwrap();
    }
    drop(zip);
    let damaged = out.finish().unwrap().into_inner();
    std::fs::write(&file, &damaged).unwrap();

    let (window, vcx) = open(cx);
    vcx.update(|_, cx| cx.reset_prompt_builder());
    let _ = window.update(vcx, |wb, window, cx| {
        wb.load_in_place(file.clone(), window, cx);
    });
    vcx.run_until_parked();
    let save = |vcx: &mut VisualTestContext| {
        let _ = window.update(vcx, |wb, window, cx| {
            wb.apply(cx, |s| {
                s.select("B1".parse().unwrap(), false);
                s.type_text("8");
                s.commit();
            });
            wb.save(false, window, cx).detach();
        });
        vcx.run_until_parked();
    };
    save(vcx);
    let (question, detail) = vcx.pending_prompt().unwrap();
    assert!(question.starts_with("Parts of Plan.xlsx are damaged"));
    assert!(detail.contains("xl/worksheets/sheet1.xml"), "{detail}");
    vcx.simulate_prompt_answer("No");
    vcx.run_until_parked();
    assert_eq!(std::fs::read(&file).unwrap(), damaged);
    save(vcx);
    vcx.simulate_prompt_answer("Yes");
    vcx.run_until_parked();
    assert!(zcel_io::load(&file).unwrap().report.is_empty());
    save(vcx);
    assert!(!vcx.has_pending_prompt());
}

/// What the drawings of a deleted sheet were made of is remembered when the
/// workbook is saved: the copy of the sheet has its shapes at every save.
#[gpui::test]
fn a_copy_of_a_deleted_sheet_keeps_its_shapes(cx: &mut TestAppContext) {
    let (dir, file) = file_in("copied-shapes", "Shapes.xlsx");
    let from = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../zcel_io/tests/fixtures/excel-oracle/old-shapes.xlsx");
    std::fs::copy(from, &file).unwrap();
    let (window, vcx) = open(cx);
    let path = file.clone();
    let _ = window.update(vcx, |wb, window, cx| wb.load_in_place(path, window, cx));
    vcx.run_until_parked();
    let first = window.read_with(vcx, |wb, _| wb.state.sheet()).unwrap();
    let count = window
        .update(vcx, |wb, _, cx| {
            wb.apply(cx, |s| {
                s.book.duplicate_sheet(first).unwrap();
            });
            wb.state.book.drawings(first).count()
        })
        .unwrap();
    for round in 0..3 {
        let to = dir.join("Saved.xlsx");
        let _ = window.update(vcx, |wb, window, cx| {
            if round == 1 {
                wb.apply(cx, |s| s.book.remove_sheet(first).unwrap());
            }
            wb.save_to(to, window, cx).detach();
        });
        vcx.run_until_parked();
        let book = zcel_io::load(&dir.join("Saved.xlsx")).unwrap().book;
        let last = *book.sheet_ids().last().unwrap();
        assert_eq!(book.sheet_ids().len(), if round == 0 { 2 } else { 1 });
        assert_eq!(book.drawings(last).count(), count, "{round}");
    }
}

/// A workbook whose file was deleted meanwhile is saved without what only
/// the file held, which is asked first.
#[gpui::test]
fn saving_after_the_file_went_away_asks_first(cx: &mut TestAppContext) {
    let (_dir, file) = file_in("gone", "Plan.xlsx");
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let _ = book.set_input(sheet, zcel_core::CellRef::new(0, 0), "7");
    zcel_io::save_as(&book, sheet, &file, None).unwrap();
    let (window, vcx) = open(cx);
    vcx.update(|_, cx| cx.reset_prompt_builder());
    let _ = window.update(vcx, |wb, window, cx| {
        wb.load_in_place(file.clone(), window, cx);
    });
    vcx.run_until_parked();
    std::fs::remove_file(&file).unwrap();
    let save = |vcx: &mut VisualTestContext| {
        let _ = window.update(vcx, |wb, window, cx| {
            wb.save(false, window, cx).detach();
        });
        vcx.run_until_parked();
    };
    save(vcx);
    let (question, detail) = vcx.pending_prompt().unwrap();
    assert!(question.contains("can no longer read"), "{question}");
    assert!(detail.contains("macros"), "{detail}");
    vcx.simulate_prompt_answer("No");
    vcx.run_until_parked();
    assert!(!file.exists());
    save(vcx);
    vcx.simulate_prompt_answer("Yes");
    vcx.run_until_parked();
    assert!(file.exists());
    save(vcx);
    assert!(!vcx.has_pending_prompt());
}
