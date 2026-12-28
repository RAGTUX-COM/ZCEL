//! What the Print page does with printers that print nothing.

use gpui::accesskit::Role;
use gpui::{Entity, TestAppContext, VisualTestContext};
use zcel_core::{Book, CellRef};

use super::*;
use crate::workbook::a11y_shell::{Access as Seen, seen};
use crate::workbook::printers::System;
use crate::workbook::printers::made::{Given, Recorder};

/// Three pages of one column in a window whose printers are `printers`,
/// the Print page shown.
fn open(
    printers: Recorder,
    cx: &mut TestAppContext,
) -> (Entity<Workbook>, Arc<Recorder>, &mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(crate::workbook::key_bindings()));
    let printers = Arc::new(printers);
    cx.set_global(System(printers.clone()));
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for row in [0, 40, 80] {
        book.set_input(sheet, CellRef::new(row, 0), "MMMM").unwrap();
    }
    let mut setup = book.page_setup(sheet).clone();
    setup.row_breaks = [40, 80].into();
    book.set_page_setup(sheet, setup);
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
    vcx.simulate_resize(gpui::size(gpui::px(1300.0), gpui::px(900.0)));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    vcx.run_until_parked();
    vcx.simulate_keystrokes(crate::workbook::primary("p"));
    vcx.run_until_parked();
    (wb, printers, vcx)
}

fn find(role: Role, name: &str) -> Seen {
    let frame = seen::last_frame();
    let found = frame.iter().find(|a| a.role == role && a.label == name);
    found
        .cloned()
        .unwrap_or_else(|| panic!("no {role:?} {name}"))
}

fn value(role: Role, name: &str) -> String {
    find(role, name).value.map(String::from).unwrap_or_default()
}

fn press(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) {
    wb.update_in(vcx, |wb, window, cx| wb.print_pressed(window, cx));
}

fn put(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, field: Field, text: &str) {
    wb.update_in(vcx, |wb, _, cx| {
        wb.print_ui.printing.typing = Some(field);
        wb.edit_text_of(TextTarget::Backstage, cx, |b| *b = TextBuffer::new(text));
    });
    vcx.run_until_parked();
}

fn said(wb: &Entity<Workbook>, vcx: &VisualTestContext) -> String {
    wb.read_with(vcx, |wb, _| wb.notice.as_ref().unwrap().text.to_string())
}

fn given(printers: &Recorder) -> Vec<Given> {
    printers.given.lock().unwrap().clone()
}

fn pages(given: &[Given]) -> usize {
    given.iter().filter(|g| matches!(g, Given::Page(_))).count()
}

#[gpui::test]
fn the_default_printer_is_chosen_and_each_says_how_it_is(cx: &mut TestAppContext) {
    let (wb, _, vcx) = open(Recorder::office(), cx);
    assert_eq!(value(Role::ComboBox, "Printer"), "Office Laser");
    find(Role::Label, "Ready");
    assert_eq!(value(Role::ComboBox, "Sides"), "Print One Sided");
    assert_eq!(value(Role::ComboBox, "Collated"), "Collated (1,2,3 1,2,3)");
    assert!(!find(Role::SpinButton, "Copies").disabled);
    wb.update_in(vcx, |wb, _, cx| {
        wb.print_ui.printing.sides = Some(Sides::LongEdge);
        wb.choose_printer("Attic Inkjet".into(), cx);
    });
    vcx.run_until_parked();
    find(Role::Label, "Offline: pages wait until it is back");
    // One that prints on one side only does not offer two.
    assert_eq!(value(Role::ComboBox, "Sides"), "Print One Sided");
    // The sheet's paper is said when the printer has not got it.
    wb.update_in(vcx, |wb, _, cx| wb.set_print_setup(cx, |s| s.paper = 5));
    vcx.run_until_parked();
    find(
        Role::Label,
        "The printer does not list Legal paper. Pages larger than its own are made to fit.",
    );
    // The printer is still the chosen one when the page is shown again.
    vcx.simulate_keystrokes("escape");
    vcx.simulate_keystrokes(crate::workbook::primary("p"));
    vcx.run_until_parked();
    assert_eq!(value(Role::ComboBox, "Printer"), "Attic Inkjet");
}

#[gpui::test]
fn the_settings_make_the_job(cx: &mut TestAppContext) {
    let (wb, printers, vcx) = open(Recorder::office(), cx);
    put(&wb, vcx, Field::Copies, "2");
    put(&wb, vcx, Field::From, "2");
    put(&wb, vcx, Field::To, "3");
    assert_eq!(value(Role::SpinButton, "Pages from"), "2");
    wb.update_in(vcx, |wb, _, _| {
        wb.print_ui.printing.sides = Some(Sides::ShortEdge);
        wb.print_ui.printing.uncollated = true;
    });
    press(&wb, vcx);
    vcx.run_until_parked();
    let given = given(&printers);
    assert_eq!(pages(&given), 2);
    let Some(Given::Page(asked)) = given.iter().find(|g| matches!(g, Given::Page(_))) else {
        panic!("no page");
    };
    assert_eq!((asked.copies, asked.collated), (2, false));
    assert_eq!(asked.sides, Some(Sides::ShortEdge));
    assert_eq!(given.last(), Some(&Given::End));
    let name = Given::Start("Office Laser".into(), "Untitled - Sheet1".into());
    assert_eq!(given[0], name);
    assert_eq!(
        said(&wb, vcx),
        "Sent 2 copies of 2 pages to \u{201c}Office Laser\u{201d}."
    );
    assert!(wb.read_with(vcx, |wb, _| wb.print_ui.preview.is_none()));
    // The next time it is one copy of all pages again.
    vcx.simulate_keystrokes(crate::workbook::primary("p"));
    vcx.run_until_parked();
    assert_eq!(value(Role::SpinButton, "Copies"), "1");
    assert_eq!(value(Role::SpinButton, "Pages to"), "");
}

#[gpui::test]
fn wrong_numbers_are_said_on_the_page(cx: &mut TestAppContext) {
    let (wb, printers, vcx) = open(Recorder::office(), cx);
    for (copies, from, to, error) in [
        ("0", "", "", "Copies must be a number from 1 to 32767."),
        ("32768", "", "", "Copies must be a number from 1 to 32767."),
        ("1", "x", "", "Pages are numbers from 1 on."),
        ("1", "3", "2", "The first page is after the last."),
        ("1", "4", "", "There are only 3 pages."),
    ] {
        put(&wb, vcx, Field::Copies, copies);
        put(&wb, vcx, Field::From, from);
        put(&wb, vcx, Field::To, to);
        press(&wb, vcx);
        vcx.run_until_parked();
        assert_eq!(find(Role::Alert, error).role, Role::Alert);
        assert!(given(&printers).is_empty());
    }
    // A last page past the end is the end.
    put(&wb, vcx, Field::From, "3");
    put(&wb, vcx, Field::To, "99");
    press(&wb, vcx);
    vcx.run_until_parked();
    assert_eq!(pages(&given(&printers)), 1);
}

#[gpui::test]
fn the_arrows_count_the_copies(cx: &mut TestAppContext) {
    let (wb, _, vcx) = open(Recorder::office(), cx);
    wb.update_in(vcx, |wb, _, _| {
        let settings = &mut wb.print_ui.printing;
        settings.step(Field::Copies, false, 3);
        assert_eq!(settings.text(Field::Copies), "1");
        settings.step(Field::Copies, true, 3);
        assert_eq!(settings.text(Field::Copies), "2");
        settings.step(Field::To, true, 3);
        assert_eq!(settings.text(Field::To), "3");
        settings.step(Field::To, true, 3);
        assert_eq!(settings.text(Field::To), "3");
        settings.step(Field::From, true, 3);
        assert_eq!(settings.text(Field::From), "1");
    });
}

#[gpui::test]
fn a_change_after_the_button_is_not_in_the_job(cx: &mut TestAppContext) {
    let ink = |given: &[Given]| -> usize {
        let of = given.iter().map(|g| match g {
            Given::Ink(n) => *n,
            _ => 0,
        });
        of.sum()
    };
    let (wb, printers, vcx) = open(Recorder::office(), cx);
    press(&wb, vcx);
    vcx.run_until_parked();
    let before = given(&printers);
    printers.given.lock().unwrap().clear();
    vcx.simulate_keystrokes(crate::workbook::primary("p"));
    vcx.run_until_parked();
    // The job is begun, and has not run when the sheet is emptied.
    press(&wb, vcx);
    wb.update_in(vcx, |wb, _, cx| {
        wb.apply(cx, |s| {
            s.type_text(&"M".repeat(40));
            s.commit();
        });
    });
    assert!(given(&printers).is_empty());
    vcx.run_until_parked();
    assert_eq!(given(&printers), before);
    // The next one has it.
    printers.given.lock().unwrap().clear();
    vcx.simulate_keystrokes(crate::workbook::primary("p"));
    vcx.run_until_parked();
    press(&wb, vcx);
    vcx.run_until_parked();
    assert!(ink(&given(&printers)) > ink(&before));
}

#[gpui::test]
fn a_job_is_cancelled_and_the_window_waits_for_it(cx: &mut TestAppContext) {
    let (wb, printers, vcx) = open(Recorder::office(), cx);
    press(&wb, vcx);
    // The window stays while pages are on their way, and says so.
    wb.update_in(vcx, |wb, window, cx| {
        assert!(wb.waits_for_printing(window, cx));
        assert!(wb.print_ui.is_exporting());
        wb.stop_export(window, cx);
        assert!(!wb.waits_for_printing(window, cx));
    });
    vcx.run_until_parked();
    assert!(given(&printers).is_empty());
    assert_eq!(
        said(&wb, vcx),
        "Printing was cancelled. Nothing was printed."
    );
    assert!(!wb.read_with(vcx, |wb, _| wb.print_ui.is_exporting()));
}

/// A driver may never come back from a call. The window is free as soon as
/// Cancel is pressed, and no second job starts beside the first.
#[gpui::test]
fn a_cancelled_job_does_not_hold_the_window(cx: &mut TestAppContext) {
    let (wb, printers, vcx) = open(Recorder::office(), cx);
    press(&wb, vcx);
    wb.update_in(vcx, |wb, window, cx| {
        wb.waits_for_printing(window, cx);
        assert!(wb.print_ui.is_modal());
        wb.stop_export(window, cx);
        assert!(!wb.print_ui.is_modal());
        assert!(wb.focus.is_focused(window), "the grid has the keyboard");
        wb.enter_print_page();
        wb.print_pressed(window, cx);
        // The first has not heard of it yet.
        let said = wb.notice.as_ref().unwrap().text.to_string();
        assert_eq!(said, "Something is being printed or exported still");
    });
    vcx.run_until_parked();
    assert!(given(&printers).is_empty());
}

#[gpui::test]
fn pressed_twice_there_is_one_job(cx: &mut TestAppContext) {
    let (wb, printers, vcx) = open(Recorder::office(), cx);
    press(&wb, vcx);
    wb.update_in(vcx, |wb, _, _| wb.enter_print_page());
    press(&wb, vcx);
    vcx.run_until_parked();
    let starts = given(&printers);
    let starts = starts.iter().filter(|g| matches!(g, Given::Start(..)));
    assert_eq!(starts.count(), 1);
}

/// Ctrl+P and Print at once, before the printer has said that it prints on
/// both sides.
#[gpui::test]
fn sides_nobody_chose_are_left_to_the_printer(cx: &mut TestAppContext) {
    let mut office = Recorder::office();
    office.abilities[0].1.sides = Sides::LongEdge;
    let (wb, printers, vcx) = open(office, cx);
    wb.update_in(vcx, |wb, window, cx| {
        wb.print_ui.printing.abilities = None;
        wb.print_pressed(window, cx);
    });
    vcx.run_until_parked();
    let given = given(&printers);
    let sides = given.iter().find_map(|g| match g {
        Given::Page(asked) => Some(asked.sides),
        _ => None,
    });
    assert_eq!(sides, Some(Some(Sides::LongEdge)));
}

#[gpui::test]
fn a_printer_that_is_gone_or_fails_is_said(cx: &mut TestAppContext) {
    let mut printers = Recorder::office();
    // Sold between the list and the button.
    printers
        .abilities
        .retain(|(name, _)| name != "Office Laser");
    let (wb, printers, vcx) = open(printers, cx);
    press(&wb, vcx);
    vcx.run_until_parked();
    let text = said(&wb, vcx);
    assert!(text.contains("no longer one of this computer's"), "{text}");
    assert!(given(&printers).is_empty());
}

#[gpui::test]
fn without_a_printer_the_pages_are_opened(cx: &mut TestAppContext) {
    let (wb, _, vcx) = open(Recorder::default(), cx);
    assert!(find(Role::ComboBox, "Printer").disabled);
    assert!(find(Role::SpinButton, "Copies").disabled);
    find(
        Role::Label,
        "There is no printer to print on. Print opens the pages as a PDF.",
    );
    press(&wb, vcx);
    vcx.run_until_parked();
    assert_eq!(
        said(&wb, vcx),
        "There is no printer to print on. The pages are open as a PDF."
    );
}

#[gpui::test]
fn a_list_that_cannot_be_had_says_why(cx: &mut TestAppContext) {
    let printers = Recorder {
        no_list: Some(Failure::NoSpooler),
        ..Recorder::default()
    };
    let (wb, _, vcx) = open(printers, cx);
    press(&wb, vcx);
    vcx.run_until_parked();
    assert_eq!(
        said(&wb, vcx),
        "Couldn't print: Windows' Print Spooler service is not running. \
         The pages are open as a PDF."
    );
}

#[gpui::test]
fn print_active_sheets_is_the_group(cx: &mut TestAppContext) {
    let (wb, _, vcx) = open(Recorder::office(), cx);
    vcx.simulate_keystrokes("escape");
    let (first, second) = wb.update_in(vcx, |wb, _, _| {
        let first = wb.state.sheet();
        assert_eq!(wb.active_sheets(), PrintWhat::Sheet);
        wb.state.add_sheet();
        let second = wb.state.sheet();
        wb.state.type_text("x");
        wb.state.commit();
        (first, second)
    });
    wb.update_in(vcx, |wb, _, _| {
        wb.state.group_all_sheets();
        let PrintWhat::Sheets(sheets) = wb.active_sheets() else {
            panic!("not the group");
        };
        assert!(sheets.contains(&first) && sheets.contains(&second));
    });
    vcx.simulate_keystrokes(crate::workbook::primary("p"));
    vcx.run_until_parked();
    find(Role::Label, "Page 1 of 4");
    assert_eq!(value(Role::ComboBox, "Print What"), "Print Active Sheets");
}

#[test]
fn a_job_of_too_many_pages_is_refused_unless_some_are_asked_for() {
    let mut settings = Settings {
        texts: ["1", "", ""].map(TextBuffer::new),
        ..Settings::default()
    };
    assert_eq!(
        settings.numbers(0).unwrap_err(),
        "There is nothing to print."
    );
    let error = settings.numbers(40_000_000).unwrap_err();
    assert!(error.contains("40,000,000 pages"), "{error}");
    settings.texts[Field::To as usize] = TextBuffer::new("9");
    assert_eq!(settings.numbers(40_000_000), Ok((1, (0, 9))));
}
