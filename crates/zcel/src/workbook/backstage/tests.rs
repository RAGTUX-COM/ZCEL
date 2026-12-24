use std::path::{Path, PathBuf};

use gpui::accesskit::Role;
use gpui::{Entity, MenuItem, TestAppContext, VisualTestContext, px, size};
use zcel_core::Book;

use super::save_as::{Question, SaveFormat, folders, formats, questions, target};
use super::*;
use crate::workbook::a11y_shell::{Access as Seen, seen};
use crate::workbook::key_bindings;

#[test]
fn the_navigation_is_excels_in_excels_order() {
    let labels: Vec<_> = Item::NAV.iter().map(|i| i.label()).collect();
    assert_eq!(
        labels,
        [
            "Home", "New", "Open", "Info", "Save", "Save As", "Print", "Export", "Close", "Options"
        ]
    );
    // Each has its own KeyTip letter, for Alt, F and the letter.
    let mut tips: Vec<_> = Item::NAV.iter().map(|i| i.keytip()).collect();
    tips.sort_unstable();
    tips.dedup();
    assert_eq!(tips.len(), Item::NAV.len());
    // Info starts the commands on the open workbook; Options is at the
    // foot of the column.
    assert!(Item::Info.starts_group() && Item::Options.at_foot());
    assert_eq!(Item::from_word("saveas"), Some(Item::SaveAs));
    assert_eq!(Item::from_word(" Print "), Some(Item::Print));
    assert_eq!(Item::from_word("share"), None);
}

#[test]
fn an_item_shows_its_page_or_runs_and_leaves() {
    for page in [
        Item::Home,
        Item::New,
        Item::Open,
        Item::Info,
        Item::SaveAs,
        Item::Print,
        Item::Export,
    ] {
        assert_eq!(landing(page, true), Landing::Page(page));
    }
    assert_eq!(landing(Item::Save, true), Landing::Save);
    // A workbook with no file it can be written to is asked where.
    assert_eq!(landing(Item::Save, false), Landing::Page(Item::SaveAs));
    assert_eq!(landing(Item::Close, true), Landing::Close);
    assert_eq!(landing(Item::Options, false), Landing::Options);
}

#[test]
fn the_greeting_follows_the_hour() {
    assert_eq!(greeting(0), "Good morning");
    assert_eq!(greeting(11), "Good morning");
    assert_eq!(greeting(12), "Good afternoon");
    assert_eq!(greeting(17), "Good afternoon");
    assert_eq!(greeting(18), "Good evening");
    assert_eq!(greeting(23), "Good evening");
}

#[test]
fn a_time_reads_as_an_iso_stamp() {
    use std::time::{Duration, UNIX_EPOCH};
    assert_eq!(iso_utc(UNIX_EPOCH), "1970-01-01T00:00:00");
    // 2024-02-29 12:34:56 UTC, a leap day.
    let leap = UNIX_EPOCH + Duration::from_secs(1_709_210_096);
    assert_eq!(iso_utc(leap), "2024-02-29T12:34:56");
    let end = UNIX_EPOCH + Duration::from_secs(1_798_761_599);
    assert_eq!(iso_utc(end), "2026-12-31T23:59:59");
}

#[test]
fn a_folder_is_shown_without_windows_prefix() {
    assert_eq!(shown_folder(r"\\?\C:\Books"), r"C:\Books");
    assert_eq!(shown_folder(r"\\?\UNC\server\share"), r"\\server\share");
    assert_eq!(shown_folder("/home/me"), "/home/me");
}

#[test]
fn a_name_takes_the_types_extension_once() {
    let dir = Path::new("books");
    let at = |name: &str, format| target(dir, name, format);
    assert_eq!(at("Budget", SaveFormat::Xlsx), Ok(dir.join("Budget.xlsx")));
    assert_eq!(
        at(" Budget.XLSX ", SaveFormat::Xlsx),
        Ok(dir.join("Budget.XLSX"))
    );
    // Another type's extension is part of the name, as in Excel.
    assert_eq!(
        at("Budget.xlsx", SaveFormat::Pdf),
        Ok(dir.join("Budget.xlsx.pdf"))
    );
    assert_eq!(at("v1.2", SaveFormat::Csv), Ok(dir.join("v1.2.csv")));
    assert_eq!(at("t", SaveFormat::Tsv), Ok(dir.join("t.tsv")));
    assert!(at("  ", SaveFormat::Xlsx).is_err());
    assert!(at("a/b", SaveFormat::Xlsx).is_err());
    assert!(at("what?", SaveFormat::Xlsx).is_err());
    // Windows drops dots and spaces at the end of a name.
    assert_eq!(at("foo.", SaveFormat::Xlsx), Ok(dir.join("foo.xlsx")));
    assert_eq!(at("foo. . ", SaveFormat::Xlsx), Ok(dir.join("foo.xlsx")));
    assert_eq!(at("foo.xlsx.", SaveFormat::Xlsx), Ok(dir.join("foo.xlsx")));
    assert!(at("...", SaveFormat::Xlsx).is_err());
}

#[test]
fn a_path_longer_than_excel_saves_to_is_refused() {
    let dir = Path::new(r"C:\books");
    // `C:\books\` and `.xlsx` around the name.
    let room = super::save_as::MAX_PATH_CHARS - r"C:\books\".len() - ".xlsx".len();
    let fits = "a".repeat(room);
    assert_eq!(
        target(dir, &fits, SaveFormat::Xlsx),
        Ok(dir.join(format!("{fits}.xlsx")))
    );
    let error = target(dir, &format!("{fits}a"), SaveFormat::Xlsx).unwrap_err();
    assert!(error.contains("256 characters"), "{error}");
    // Counted as Windows counts, in UTF-16 units, not bytes.
    let wide = "\u{e9}".repeat(room);
    assert!(target(dir, &wide, SaveFormat::Xlsx).is_ok());
}

#[gpui::test]
fn ctrl_s_in_the_view_saves_and_returns_to_the_workbook(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("zcel-ctrl-s-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Saved.xlsx");
    let (wb, vcx) = open(cx);
    // A workbook with no file shows Save As, as Save does.
    show(&wb, vcx, Item::Info);
    vcx.simulate_keystrokes(crate::workbook::primary("s"));
    assert_eq!(page(&wb, vcx), Some(Item::SaveAs));
    // One with a file is saved there, and the view closes.
    wb.update_in(vcx, |wb, _, cx| {
        wb.path = Some(file.clone());
        wb.apply(cx, |s| {
            s.type_text("x");
            s.commit();
        });
    });
    show(&wb, vcx, Item::Info);
    vcx.simulate_keystrokes(crate::workbook::primary("s"));
    vcx.run_until_parked();
    assert_eq!(page(&wb, vcx), None);
    assert!(file.exists());
    assert!(!wb.read_with(vcx, |wb, _| wb.is_dirty()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_types_are_those_zcel_writes() {
    let plain = formats(false);
    assert!(!plain.contains(&SaveFormat::Xlsm) && !plain.contains(&SaveFormat::Xltm));
    assert!(plain.contains(&SaveFormat::Xltx));
    assert_eq!(plain.len(), SaveFormat::ALL.len() - 2);
    assert_eq!(formats(true), SaveFormat::ALL);
    // A file is saved again as what it was; one zcel only reads becomes
    // an Excel Workbook.
    let of = |name: &str, mark| SaveFormat::of(Path::new(name), mark);
    assert_eq!(of("a.xlsx", false), SaveFormat::Xlsx);
    assert_eq!(of("a.xlsm", false), SaveFormat::Xlsm);
    assert_eq!(of("a.xltx", false), SaveFormat::Xltx);
    assert_eq!(of("a.xltm", false), SaveFormat::Xltm);
    assert_eq!(of("a.csv", true), SaveFormat::CsvUtf8);
    assert_eq!(of("a.csv", false), SaveFormat::Csv);
    assert_eq!(of("a.tsv", false), SaveFormat::Tsv);
    assert_eq!(of("a.xls", false), SaveFormat::Xlsx);
    assert_eq!(of("a.ods", false), SaveFormat::Xlsx);
    for format in SaveFormat::ALL {
        assert!(
            format
                .label()
                .contains(&format!("*.{}", format.extension()))
        );
    }
}

#[test]
fn the_folders_are_the_books_own_then_known_then_recent_each_once() {
    let p = PathBuf::from;
    let listed = folders(
        Some(Path::new("own")),
        &[p("docs"), p("desk")],
        [p("docs"), p("r1"), p("own"), p(""), p("r1"), p("r2")],
    );
    assert_eq!(listed, [p("own"), p("docs"), p("desk"), p("r1"), p("r2")]);
    assert_eq!(folders(None, &[], []), Vec::<PathBuf>::new());
    // The same folder under Windows' canonical prefix is listed once.
    let twice = folders(Some(Path::new(r"C:\Books")), &[], [p(r"\\?\C:\Books")]);
    assert_eq!(twice, [p(r"C:\Books")]);
}

/// Every command a menu holds, by its action's name.
fn names(items: &[MenuItem], into: &mut Vec<String>) {
    for item in items {
        match item {
            MenuItem::Action { action, .. } => into.push(action.name().to_owned()),
            MenuItem::Submenu(menu) => names(&menu.items, into),
            _ => {}
        }
    }
}

#[test]
fn the_search_box_is_given_the_views_commands_and_the_settings() {
    let mut found = Vec::new();
    names(&command_menu(), &mut found);
    for name in [
        ShowBackstage { item: Item::Home }.name(),
        crate::workbook::NewWindow.name(),
        crate::workbook::Open.name(),
        crate::workbook::Save.name(),
        crate::workbook::SaveAs.name(),
        crate::workbook::print::PrintPreview.name(),
        crate::workbook::print::ExportPdf.name(),
        crate::workbook::print::OpenPageSetup.name(),
        crate::workbook::CloseWindow.name(),
        crate::workbook::options::OpenOptions.name(),
        crate::workbook::breaks::TogglePageBreaks.name(),
    ] {
        assert!(found.iter().any(|f| f == name), "{name} is not listed");
    }
    // The settings the interim menu's Options held are still commands.
    assert!(found.iter().any(|f| f.contains("SetOfficeTheme")));
    assert!(found.iter().any(|f| f.contains("SetFormulaLanguage")));
    // Each page is listed by its name.
    let labels: Vec<String> = command_menu()
        .iter()
        .filter_map(|item| match item {
            MenuItem::Action { name, .. } => Some(name.to_string()),
            _ => None,
        })
        .collect();
    for item in Item::NAV {
        assert!(labels.iter().any(|l| l == item.label()), "{}", item.label());
    }
}

/// A workbook in a headless window, its grid with the keyboard.
fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
    vcx.simulate_resize(size(px(1280.), px(800.)));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    vcx.run_until_parked();
    (wb, vcx)
}

fn try_find(role: Role, name: &str) -> Option<Seen> {
    seen::last_frame()
        .into_iter()
        .find(|a| a.role == role && a.label == name)
}

fn find(role: Role, name: &str) -> Seen {
    try_find(role, name).unwrap_or_else(|| {
        let names: Vec<_> = seen::last_frame()
            .into_iter()
            .filter(|a| a.role == role)
            .map(|a| a.label.to_string())
            .collect();
        panic!("no {role:?} named {name:?} among {names:?}")
    })
}

fn page(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Option<Item> {
    wb.read_with(vcx, |wb, _| wb.backstage.page)
}

fn show(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, item: Item) {
    wb.update_in(vcx, |wb, window, cx| wb.backstage_press(item, window, cx));
    vcx.run_until_parked();
}

#[gpui::test]
fn file_opens_the_view_on_home_and_escape_returns(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    assert_eq!(page(&wb, vcx), None);
    assert!(try_find(Role::List, "File").is_none());
    wb.update_in(vcx, |wb, window, cx| wb.toggle_backstage(window, cx));
    vcx.run_until_parked();
    assert_eq!(page(&wb, vcx), Some(Item::Home));
    // The grid's commands wait while the view covers it.
    assert!(wb.read_with(vcx, |wb, _| wb.is_modal()));
    // The navigation reads as a list, the page shown its selected item,
    // with the keyboard on it.
    assert_eq!(find(Role::List, "File").role, Role::List);
    let home = find(Role::ListItem, "Home");
    assert_eq!(home.selected, Some(true));
    assert!(home.current);
    assert_eq!(home.access_key.as_deref(), Some("Alt, F, H"));
    assert_eq!(home.place, Some((1, Item::NAV.len())));
    assert_eq!(find(Role::ListItem, "Print").selected, Some(false));
    assert_eq!(find(Role::Button, "Back").shortcut.as_deref(), Some("Esc"));
    // The greeting, whatever the hour.
    assert!(
        seen::last_frame()
            .iter()
            .any(|a| a.role == Role::Heading && a.label.starts_with("Good "))
    );
    assert_eq!(find(Role::Button, "Blank workbook").role, Role::Button);

    vcx.simulate_keystrokes("escape");
    assert_eq!(page(&wb, vcx), None);
    assert!(!wb.read_with(vcx, |wb, _| wb.is_modal()));
    assert!(wb.update_in(vcx, |wb, window, _| wb.focus.is_focused(window)));
    assert!(try_find(Role::List, "File").is_none());
    // File again closes it, as the tab does in Excel.
    wb.update_in(vcx, |wb, window, cx| wb.toggle_backstage(window, cx));
    wb.update_in(vcx, |wb, window, cx| wb.toggle_backstage(window, cx));
    vcx.run_until_parked();
    assert_eq!(page(&wb, vcx), None);
}

#[gpui::test]
fn the_arrows_walk_the_navigation_and_enter_shows_a_page(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    show(&wb, vcx, Item::Home);
    // The ring moves without the page changing.
    vcx.simulate_keystrokes("down down");
    assert!(find(Role::ListItem, "Open").current);
    assert_eq!(page(&wb, vcx), Some(Item::Home));
    vcx.simulate_keystrokes("enter");
    assert_eq!(page(&wb, vcx), Some(Item::Open));
    let open_item = find(Role::ListItem, "Open");
    assert_eq!(open_item.selected, Some(true));
    assert_eq!(find(Role::Heading, "Open").role, Role::Heading);
    assert_eq!(find(Role::Button, "Browse").role, Role::Button);
    // Up goes back, to the arrow at the top in the end.
    vcx.simulate_keystrokes("up up up");
    assert!(find(Role::Button, "Back").current);
    vcx.simulate_keystrokes("enter");
    assert_eq!(page(&wb, vcx), None);
}

#[gpui::test]
fn each_page_is_shown_with_its_title(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    for (item, title) in [
        (Item::New, "New"),
        (Item::Open, "Open"),
        (Item::Info, "Info"),
        (Item::SaveAs, "Save As"),
        (Item::Print, "Print"),
        (Item::Export, "Export"),
    ] {
        show(&wb, vcx, item);
        assert_eq!(page(&wb, vcx), Some(item));
        assert_eq!(find(Role::Heading, title).role, Role::Heading);
        assert_eq!(find(Role::ListItem, item.label()).selected, Some(true));
        assert!(find(Role::ListItem, item.label()).current);
    }
    // A workbook never saved has nowhere to be saved in place.
    show(&wb, vcx, Item::Save);
    assert_eq!(page(&wb, vcx), Some(Item::SaveAs));
    // Options leaves the view for its dialog.
    show(&wb, vcx, Item::Options);
    assert_eq!(page(&wb, vcx), None);
    assert!(wb.read_with(vcx, |wb, _| wb.options.dialog.is_some()));
}

#[gpui::test]
fn the_view_waits_for_a_dialog(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    wb.update_in(vcx, |wb, window, cx| wb.open_options(window, cx));
    vcx.run_until_parked();
    show(&wb, vcx, Item::Home);
    assert_eq!(page(&wb, vcx), None);
}

#[gpui::test]
fn save_as_names_the_file_and_offers_the_types(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    show(&wb, vcx, Item::SaveAs);
    let name = find(Role::TextInput, "File name");
    assert_eq!(name.value.as_deref(), Some("Untitled"));
    let kind = find(Role::ComboBox, "Save as type");
    assert_eq!(kind.value.as_deref(), Some(SaveFormat::Xlsx.label()));
    assert_eq!(find(Role::Button, "Save").role, Role::Button);
    assert_eq!(find(Role::Button, "Browse").role, Role::Button);
    // Typing goes to the name, and an empty name is refused where it is.
    vcx.simulate_keystrokes("tab");
    wb.update_in(vcx, |wb, _, cx| {
        wb.edit_text_of(
            crate::workbook::text_input::TextTarget::Backstage,
            cx,
            |b| {
                *b = zcel_core::TextBuffer::new("");
            },
        );
    });
    wb.update_in(vcx, |wb, window, cx| wb.save_from_backstage(window, cx));
    vcx.run_until_parked();
    assert_eq!(page(&wb, vcx), Some(Item::SaveAs));
    let error = wb.read_with(vcx, |wb, _| wb.backstage.save.error.clone().unwrap());
    // The message is there for a screen reader, not only on the screen.
    assert_eq!(find(Role::Alert, &error).role, Role::Alert);
}

#[gpui::test]
fn a_template_goes_to_the_templates_folder_and_new_lists_it(cx: &mut TestAppContext) {
    let templates = crate::workbook::templates::folder().unwrap();
    let (wb, vcx) = open(cx);
    show(&wb, vcx, Item::New);
    assert!(try_find(Role::Button, "Listed form").is_none());
    assert_eq!(
        find(Role::Button, "From a Template File\u{2026}").role,
        Role::Button
    );
    show(&wb, vcx, Item::SaveAs);
    let before = wb.read_with(vcx, |wb, _| wb.backstage.save.folder().to_path_buf());
    wb.update_in(vcx, |wb, _, _| {
        let save = &mut wb.backstage.save;
        save.choose_format(SaveFormat::Xltx, Some(templates.clone()));
        assert_eq!(save.folder(), templates);
        // Another type goes back to where the form was.
        save.choose_format(SaveFormat::Xlsx, Some(templates.clone()));
        assert_eq!(save.folder(), before);
        save.choose_format(SaveFormat::Xltx, Some(templates.clone()));
        save.name = zcel_core::TextBuffer::new("Listed form");
    });
    wb.update_in(vcx, |wb, window, cx| wb.save_from_backstage(window, cx));
    vcx.run_until_parked();
    assert!(templates.join("Listed form.xltx").exists());
    show(&wb, vcx, Item::New);
    assert_eq!(find(Role::Button, "Listed form").role, Role::Button);
    let _ = std::fs::remove_dir_all(&templates);
}

#[gpui::test]
fn the_print_page_has_the_settings_and_the_pages(cx: &mut TestAppContext) {
    use zcel_core::print::Orientation;
    let (wb, vcx) = open(cx);
    wb.update_in(vcx, |wb, _, cx| {
        wb.apply(cx, |s| {
            s.type_text("x");
            s.commit();
        });
    });
    // Ctrl+P (Cmd+P on macOS) is the page.
    vcx.simulate_keystrokes(crate::workbook::primary("p"));
    assert_eq!(page(&wb, vcx), Some(Item::Print));
    assert_eq!(find(Role::Group, "Print settings").role, Role::Group);
    assert_eq!(find(Role::Group, "Print Preview").role, Role::Group);
    assert_eq!(find(Role::Button, "Print").role, Role::Button);
    assert_eq!(
        find(Role::ComboBox, "Orientation").value.as_deref(),
        Some("Portrait Orientation")
    );
    assert_eq!(
        find(Role::ComboBox, "Margins").value.as_deref(),
        Some("Normal Margins")
    );
    assert_eq!(
        find(Role::ComboBox, "Scaling").value.as_deref(),
        Some("No Scaling")
    );
    assert_eq!(find(Role::Label, "Page 1 of 1").role, Role::Label);
    assert!(find(Role::Button, "Next Page").disabled);
    // What zcel leaves to the system's dialog is shown and not offered.
    assert!(find(Role::SpinButton, "Copies").disabled);
    assert!(find(Role::ComboBox, "Printer").disabled);
    // A setting of the page is the sheet's page setup, changed once.
    let before = wb.read_with(vcx, |wb, _| wb.state.revision());
    wb.update_in(vcx, |wb, _, cx| {
        wb.set_print_setup(cx, |s| s.orientation = Orientation::Landscape);
    });
    vcx.run_until_parked();
    assert_eq!(
        wb.read_with(vcx, |wb, _| wb.state.page_setup().orientation),
        Orientation::Landscape
    );
    assert_eq!(wb.read_with(vcx, |wb, _| wb.state.revision()), before + 1);
    assert_eq!(
        find(Role::ComboBox, "Orientation").value.as_deref(),
        Some("Landscape Orientation")
    );
    // Page Setup opens over the page and returns to it.
    wb.update_in(vcx, |wb, window, cx| wb.open_page_setup(window, cx));
    vcx.run_until_parked();
    vcx.simulate_keystrokes("escape");
    assert_eq!(page(&wb, vcx), Some(Item::Print));
    assert!(wb.update_in(vcx, |wb, window, _| wb.backstage.focus.is_focused(window)));
    vcx.simulate_keystrokes("escape");
    assert_eq!(page(&wb, vcx), None);
    assert!(wb.read_with(vcx, |wb, _| wb.print_ui.preview.is_none()));
}

#[gpui::test]
fn an_empty_sheet_has_nothing_to_print(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    show(&wb, vcx, Item::Print);
    assert!(find(Role::Button, "Print").disabled);
    assert!(try_find(Role::Group, "Print Preview").is_none());
}

#[gpui::test]
fn info_says_whether_the_sheet_is_protected(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    show(&wb, vcx, Item::Info);
    assert_eq!(find(Role::Button, "Protect Sheet…").role, Role::Button);
    assert_eq!(find(Role::Button, "Protect Workbook…").role, Role::Button);
    // The button leaves the view for the dialog it opens.
    wb.update_in(vcx, |wb, window, cx| {
        wb.close_backstage(window, cx);
        wb.apply(cx, |s| {
            s.protect_sheet(Default::default(), "");
        });
    });
    show(&wb, vcx, Item::Info);
    assert_eq!(find(Role::Button, "Unprotect Sheet…").role, Role::Button);
}

#[test]
fn save_asks_before_it_leaves_macros_behind_or_replaces_a_file() {
    use Question::{DropMacros, Replace};
    assert_eq!(questions(false, SaveFormat::Xlsx, false), []);
    assert_eq!(questions(false, SaveFormat::Xlsx, true), [Replace]);
    // A workbook with macros keeps them only as a macro-enabled one.
    for format in [
        SaveFormat::Xlsx,
        SaveFormat::CsvUtf8,
        SaveFormat::Csv,
        SaveFormat::Tsv,
    ] {
        assert_eq!(questions(true, format, false), [DropMacros]);
        assert_eq!(questions(true, format, true), [DropMacros, Replace]);
    }
    assert_eq!(questions(true, SaveFormat::Xlsm, true), [Replace]);
    assert_eq!(questions(true, SaveFormat::Xltm, false), []);
    assert_eq!(questions(true, SaveFormat::Xltx, false), [DropMacros]);
    // A PDF is the pages; the workbook keeps its macros.
    assert_eq!(questions(true, SaveFormat::Pdf, false), []);
}

#[gpui::test]
fn a_recent_file_open_in_another_window_is_not_opened_again(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("zcel-recent-open-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Open.xlsx");
    std::fs::write(&file, b"x").unwrap();
    let (wb, vcx) = open(cx);
    // Another window has the file.
    let other = vcx.update(|_, cx| {
        cx.open_window(Default::default(), |_, cx| {
            cx.new(|cx| Workbook::new(Book::new(), Some(file.clone()), None, cx))
        })
        .unwrap()
    });
    vcx.run_until_parked();
    let windows = vcx.update(|_, cx| cx.windows().len());
    let canonical = std::fs::canonicalize(&file).unwrap();
    wb.update_in(vcx, |wb, window, cx| wb.open_recent(canonical, window, cx));
    vcx.run_until_parked();
    assert_eq!(vcx.update(|_, cx| cx.windows().len()), windows);
    // This window did not start reading it either.
    assert!(wb.read_with(vcx, |wb, _| wb.loading.is_none() && wb.path.is_none()));
    let _ = other;
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn the_view_keeps_the_keyboard_from_the_grid_behind_it(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    show(&wb, vcx, Item::SaveAs);
    // A button of the title bar gives the grid the focus before its
    // command runs.
    wb.update_in(vcx, |wb, window, cx| {
        let focus = wb.focus.clone();
        window.focus(&focus, cx);
        cx.notify();
    });
    vcx.run_until_parked();
    assert!(wb.update_in(vcx, |wb, window, _| wb.backstage.focus.is_focused(window)));
    // Escape is the view's again.
    vcx.simulate_keystrokes("escape");
    assert_eq!(page(&wb, vcx), None);
}

#[gpui::test]
fn the_view_stays_under_a_dialog_it_opened(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    wb.update_in(vcx, |wb, _, cx| {
        wb.apply(cx, |s| {
            s.type_text("x");
            s.commit();
        });
    });
    show(&wb, vcx, Item::Print);
    wb.update_in(vcx, |wb, window, cx| wb.open_page_setup(window, cx));
    vcx.run_until_parked();
    // A screen reader can press Back under the dialog; the dialog is
    // answered first and keeps the keyboard.
    wb.update_in(vcx, |wb, window, cx| wb.close_backstage(window, cx));
    vcx.run_until_parked();
    assert_eq!(page(&wb, vcx), Some(Item::Print));
    assert!(wb.update_in(vcx, |wb, window, _| wb.print_ui.focus.is_focused(window)));
    vcx.simulate_keystrokes("escape");
    assert_eq!(page(&wb, vcx), Some(Item::Print));
    vcx.simulate_keystrokes("escape");
    assert_eq!(page(&wb, vcx), None);
}

#[gpui::test]
fn f12_is_save_as(cx: &mut TestAppContext) {
    let (_, vcx) = open(cx);
    let keys: Vec<String> = vcx.update(|window, _| {
        window
            .bindings_for_action(&crate::workbook::SaveAs)
            .iter()
            .flat_map(|b| b.keystrokes().iter().map(|k| k.key().to_owned()))
            .collect()
    });
    assert!(keys.iter().any(|k| k == "f12"), "{keys:?}");
}

#[gpui::test]
fn info_edits_the_properties_when_a_field_is_left(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    let press = |vcx: &mut gpui::VisualTestContext, item| {
        wb.update_in(vcx, |wb, window, cx| wb.backstage_press(item, window, cx));
        vcx.run_until_parked();
    };
    let enter = |vcx: &mut gpui::VisualTestContext, name: &str| {
        let id = wb
            .read_with(vcx, |wb, _| wb.stop_ids())
            .into_iter()
            .find(|id| format!("{id:?}").contains(name))
            .unwrap_or_else(|| panic!("no field {name}"));
        wb.update_in(vcx, |wb, window, cx| wb.focus_stop_by_id(&id, window, cx));
        vcx.run_until_parked();
    };
    let title = |vcx: &mut gpui::VisualTestContext| {
        wb.read_with(vcx, |wb, _| wb.state.book.properties().title.clone())
    };
    press(vcx, Item::Info);
    enter(vcx, "Title");
    vcx.simulate_input("Budget");
    vcx.run_until_parked();
    assert_eq!(title(vcx), "");
    // Another field takes it, and Enter takes that field's.
    enter(vcx, "Tags");
    assert_eq!(title(vcx), "Budget");
    vcx.simulate_input("a; b");
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    wb.read_with(vcx, |wb, _| {
        assert_eq!(wb.state.book.properties().tags, "a; b");
        assert!(wb.is_dirty());
    });
    // Escape drops what is being typed, then closes the view.
    enter(vcx, "Title");
    vcx.simulate_input("Other");
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert!(wb.read_with(vcx, |wb, _| wb.backstage.is_open()));
    assert_eq!(title(vcx), "Budget");
    vcx.simulate_input("Plan");
    press(vcx, Item::Home);
    assert_eq!(title(vcx), "Plan");
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert!(!wb.read_with(vcx, |wb, _| wb.backstage.is_open()));
    wb.update(vcx, |wb, _| wb.state.undo());
    assert_eq!(title(vcx), "Budget");
}
