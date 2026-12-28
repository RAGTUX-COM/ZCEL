//! Entries as they are made in the window, by keys: each way in (typing,
//! F2, the formula bar, Ctrl+Enter, paste, a drop-down list), since the
//! tests of [`GridState`] alone do not show what the window does with a
//! key before the state hears of it. What each case expects is what Excel
//! 365 did when the same keys were posted to its window on 2026-12-27,
//! unless it says otherwise.

use gpui::{ClipboardItem, Entity, EntityInputHandler as _, TestAppContext, VisualTestContext};
use zcel_core::{
    Book, CellRange, CellRef, CellValue, DataValidation, NumberFormat, SheetProtection, StylePatch,
    ValidationKind,
};

use super::*;
use crate::state::EditKind;

type Window<'a> = (Entity<Workbook>, &'a mut VisualTestContext);

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn range(s: &str) -> CellRange {
    let (from, to) = s.split_once(':').unwrap_or((s, s));
    CellRange::new(at(from), at(to))
}

/// An empty book in a headless window, its grid with the keyboard.
fn open(cx: &mut TestAppContext) -> Window<'_> {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    vcx.run_until_parked();
    (wb, vcx)
}

/// Fills cells and gives some a format, as a file would have them.
fn fill(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, cells: &[(&str, &str)]) {
    wb.update(vcx, |wb, cx| {
        for (cell, input) in cells {
            wb.state.set_cell(at(cell), input).unwrap();
        }
        cx.notify();
    });
}

fn format(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, cells: &str, code: &str) {
    wb.update(vcx, |wb, cx| {
        let sheet = wb.state.sheet();
        let format = NumberFormat::new(code);
        wb.state.book.set_format(sheet, range(cells), format);
        cx.notify();
    });
}

fn go(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, cells: &str) {
    wb.update(vcx, |wb, cx| {
        let r = range(cells);
        wb.state.select(r.start, false);
        wb.state.select(r.end, true);
        cx.notify();
    });
    vcx.run_until_parked();
}

/// The text of the entry in progress.
fn entry(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Option<String> {
    wb.read_with(vcx, |wb, _| {
        wb.state.editor().map(|e| e.buffer.text().to_owned())
    })
}

/// What a cell holds, told apart as text, number and so on.
fn value(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, cell: &str) -> Option<CellValue> {
    wb.read_with(vcx, |wb, _| wb.state.value(at(cell)).cloned())
}

fn text(s: &str) -> Option<CellValue> {
    Some(CellValue::Text(s.into()))
}

fn number(n: f64) -> Option<CellValue> {
    Some(CellValue::Number(n))
}

/// What the formula bar shows of a cell.
fn bar(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, cell: &str) -> String {
    wb.read_with(vcx, |wb, _| {
        wb.state.input(at(cell)).unwrap_or_default().into_owned()
    })
}

fn steps(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> usize {
    wb.read_with(vcx, |wb, _| wb.state.undo_len())
}

/// The entries that read as something else in a cell not formatted as Text.
const CODES: [&str; 9] = [
    "007",
    "1-2",
    "1/2",
    "TRUE",
    "=1+1",
    "1234567890123456789",
    "5%",
    "+A1",
    "#N/A",
];

#[gpui::test]
fn a_text_cell_keeps_what_is_typed(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    format(&wb, vcx, "B1:B9", "@");
    for (i, code) in CODES.into_iter().enumerate() {
        let cell = format!("B{}", i + 1);
        go(&wb, vcx, &cell);
        // Every other one after F2.
        if i % 2 == 1 {
            vcx.simulate_keystrokes("f2");
        }
        vcx.simulate_input(code);
        assert_eq!(entry(&wb, vcx).as_deref(), Some(code));
        let before = steps(&wb, vcx);
        vcx.simulate_keystrokes("enter");
        assert_eq!(value(&wb, vcx, &cell), text(code));
        // Nothing in the formula bar says it was kept text.
        assert_eq!(bar(&wb, vcx, &cell), code);
        assert_eq!(steps(&wb, vcx), before + 1);
        // Looked at again, it is as it was, and no step.
        go(&wb, vcx, &cell);
        vcx.simulate_keystrokes("f2 enter");
        assert_eq!(value(&wb, vcx, &cell), text(code));
        assert_eq!(steps(&wb, vcx), before + 1);
    }
    vcx.simulate_keystrokes(primary("z"));
    assert_eq!(value(&wb, vcx, "B9"), None);
    vcx.simulate_keystrokes(primary("y"));
    assert_eq!(value(&wb, vcx, "B9"), text("#N/A"));
    // The keys of the date and of the cell above type too.
    fill(&wb, vcx, &[("B11", "7")]);
    format(&wb, vcx, "B12", "@");
    go(&wb, vcx, "B12");
    vcx.simulate_keystrokes(primary(";"));
    let date = entry(&wb, vcx).unwrap();
    vcx.simulate_keystrokes("enter");
    assert_eq!(value(&wb, vcx, "B12"), text(&date));
}

#[gpui::test]
fn a_cell_made_text_afterwards_is_text_once_entered_again(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    fill(
        &wb,
        vcx,
        &[("A1", "7"), ("A2", "=3+1"), ("A3", "TRUE"), ("A4", "word")],
    );
    format(&wb, vcx, "A1:A4", "@");
    assert_eq!(value(&wb, vcx, "A1"), number(7.));
    // Enter alone leaves it, F2 and Enter does not.
    go(&wb, vcx, "A1");
    vcx.simulate_keystrokes("enter");
    assert_eq!(value(&wb, vcx, "A1"), number(7.));
    for (cell, kept) in [("A1", "7"), ("A2", "=3+1"), ("A3", "TRUE"), ("A4", "word")] {
        go(&wb, vcx, cell);
        vcx.simulate_keystrokes("f2 enter");
        assert_eq!(value(&wb, vcx, cell), text(kept));
    }
    // Three were changed, each in a step that undo takes back.
    assert_eq!(steps(&wb, vcx), 3);
    for _ in 0..3 {
        vcx.simulate_keystrokes(primary("z"));
    }
    assert_eq!(value(&wb, vcx, "A1"), number(7.));
    assert_eq!(value(&wb, vcx, "A2"), number(4.));
}

#[gpui::test]
fn a_formula_that_reads_a_text_cell_is_text_the_next_time(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    format(&wb, vcx, "A1", "@");
    fill(&wb, vcx, &[("A1", "x")]);
    go(&wb, vcx, "B1");
    vcx.simulate_input("=A1");
    vcx.simulate_keystrokes("enter");
    assert_eq!(value(&wb, vcx, "B1"), text("x"));
    go(&wb, vcx, "B1");
    vcx.simulate_keystrokes("f2 enter");
    assert_eq!(value(&wb, vcx, "B1"), text("=A1"));
}

#[gpui::test]
fn one_entry_over_a_selection_is_read_by_the_active_cell(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    format(&wb, vcx, "A1:A2", "@");
    format(&wb, vcx, "D1:D2", "@");
    go(&wb, vcx, "A1:B2");
    vcx.simulate_input("007");
    vcx.simulate_keystrokes(primary("enter"));
    assert_eq!(steps(&wb, vcx), 1);
    for cell in ["A1", "A2", "B1", "B2"] {
        assert_eq!(value(&wb, vcx, cell), text("007"), "{cell}");
    }
    go(&wb, vcx, "C1:D2");
    vcx.simulate_input("007");
    vcx.simulate_keystrokes(primary("enter"));
    for cell in ["C1", "C2", "D1", "D2"] {
        assert_eq!(value(&wb, vcx, cell), number(7.), "{cell}");
    }
}

/// Not posted to Excel, whose clipboard is the user's: text pasted takes
/// the format of the cells, as Microsoft documents it.
#[gpui::test]
fn text_pasted_into_text_cells_stays_text(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    format(&wb, vcx, "B1:B9", "@");
    let column = CODES.join("\r\n") + "\r\n";
    vcx.write_to_clipboard(ClipboardItem::new_string(column));
    go(&wb, vcx, "B1");
    vcx.simulate_keystrokes(primary("v"));
    vcx.run_until_parked();
    for (i, code) in CODES.into_iter().enumerate() {
        assert_eq!(value(&wb, vcx, &format!("B{}", i + 1)), text(code));
    }
    assert_eq!(steps(&wb, vcx), 1);
    // Beside them the same text is read.
    go(&wb, vcx, "C1");
    vcx.simulate_keystrokes(primary("v"));
    vcx.run_until_parked();
    assert_eq!(value(&wb, vcx, "C1"), number(7.));
    assert_eq!(value(&wb, vcx, "C4"), Some(CellValue::Bool(true)));
    // A number copied in the book and pasted as a value stays one.
    fill(&wb, vcx, &[("E1", "7")]);
    format(&wb, vcx, "F1", "@");
    go(&wb, vcx, "E1");
    vcx.simulate_keystrokes(primary("c"));
    go(&wb, vcx, "F1");
    vcx.dispatch_action(clipboard::PasteValues);
    vcx.run_until_parked();
    assert_eq!(value(&wb, vcx, "F1"), number(7.));
}

#[gpui::test]
fn a_list_and_its_choices_in_text_cells(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    format(&wb, vcx, "A1:B5", "@");
    let rule = |kind, formula: &str| DataValidation {
        formula1: formula.into(),
        ..DataValidation::new(kind)
    };
    go(&wb, vcx, "A1:A5");
    wb.update(vcx, |wb, _| {
        wb.state
            .set_validation(rule(ValidationKind::List, "\"1,2,03,=1+1,TRUE\""))
            .unwrap();
    });
    for (i, item) in ["1", "2", "03", "=1+1", "TRUE"].into_iter().enumerate() {
        let cell = format!("A{}", i + 1);
        go(&wb, vcx, &cell);
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.pick_choice(item)));
        assert_eq!(value(&wb, vcx, &cell), text(item));
    }
    // Typed, an item passes too, and a whole number is none in text.
    go(&wb, vcx, "A1");
    vcx.simulate_input("03");
    vcx.simulate_keystrokes("enter");
    assert_eq!(value(&wb, vcx, "A1"), text("03"));
    go(&wb, vcx, "B1");
    wb.update(vcx, |wb, _| {
        let whole = DataValidation {
            formula2: "10".into(),
            ..rule(ValidationKind::WholeNumber, "1")
        };
        wb.state.set_validation(whole).unwrap();
    });
    vcx.simulate_input("5");
    vcx.simulate_keystrokes("enter");
    assert!(wb.read_with(vcx, |wb, _| wb.state.validation_alert().is_some()));
}

#[gpui::test]
fn filling_replacing_and_flash_fill_in_text_cells(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    format(&wb, vcx, "A1:B5", "@");
    fill(&wb, vcx, &[("A1", "'007"), ("C1", "x07"), ("C2", "x1-2")]);
    wb.update(vcx, |wb, _| {
        wb.state.select(at("A1"), false);
        wb.state.fill_to(range("A1:A3"));
    });
    assert_eq!(value(&wb, vcx, "A2"), text("008"));
    assert_eq!(value(&wb, vcx, "A3"), text("009"));
    // Replace enters what it makes as Excel does, which reads it even in a
    // text cell.
    format(&wb, vcx, "C1:C2", "@");
    wb.update(vcx, |wb, _| {
        let search = zcel_core::Search::new("x", zcel_core::SearchOptions::default()).unwrap();
        let sheet = wb.state.sheet();
        let done = wb
            .state
            .replace_all(&search, zcel_core::Within::Sheet(sheet), "");
        assert_eq!(done.cells, 2);
    });
    assert_eq!(value(&wb, vcx, "C1"), number(7.));
    wb.read_with(vcx, |wb, _| {
        let code = |cell| wb.state.format_at(at(cell)).map(|f| f.code().to_owned());
        assert_eq!(code("C1").as_deref(), Some("@"));
        assert_eq!(code("C2").as_deref(), Some("d-mmm"));
    });
    fill(
        &wb,
        vcx,
        &[
            ("E1", "a-007"),
            ("E2", "b-012"),
            ("E3", "c-0450"),
            ("F1", "'007"),
        ],
    );
    format(&wb, vcx, "F1:F3", "@");
    go(&wb, vcx, "F2");
    vcx.simulate_keystrokes(primary("e"));
    assert_eq!(value(&wb, vcx, "F2"), text("012"));
    assert_eq!(value(&wb, vcx, "F3"), text("0450"));
}

#[gpui::test]
fn a_list_of_text_cells_hands_its_format_on(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    format(&wb, vcx, "A1:A6", "@");
    for i in 1..=6 {
        fill(
            &wb,
            vcx,
            &[(format!("A{i}").as_str(), format!("'00{i}").as_str())],
        );
    }
    for (cell, typed) in [("A7", "007"), ("A8", "abc")] {
        go(&wb, vcx, cell);
        vcx.simulate_input(typed);
        vcx.simulate_keystrokes("enter");
        assert_eq!(value(&wb, vcx, cell), text(typed));
        let code = wb.read_with(vcx, |wb, _| {
            wb.state.format_at(at(cell)).map(|f| f.code().to_owned())
        });
        assert_eq!(code.as_deref(), Some("@"), "{cell}");
    }
    go(&wb, vcx, "A9");
    vcx.simulate_input("1-2");
    vcx.simulate_keystrokes("enter");
    assert!(matches!(value(&wb, vcx, "A9"), Some(CellValue::Number(_))));
}

#[gpui::test]
fn an_unlocked_text_cell_of_a_protected_sheet_keeps_text(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    format(&wb, vcx, "A1:A2", "@");
    wb.update(vcx, |wb, _| {
        let sheet = wb.state.sheet();
        let unlocked = StylePatch {
            unlocked: Some(true),
            ..StylePatch::default()
        };
        wb.state
            .book
            .set_style(sheet, CellRange::single(at("A1")), unlocked);
        wb.state.protect_sheet(SheetProtection::default(), "");
    });
    go(&wb, vcx, "A1");
    vcx.simulate_input("007");
    vcx.simulate_keystrokes("enter");
    assert_eq!(value(&wb, vcx, "A1"), text("007"));
    go(&wb, vcx, "A2");
    vcx.simulate_input("007");
    assert_eq!(entry(&wb, vcx), None);
}

/// An entry is begun by a click into the formula bar as by F2.
#[gpui::test]
fn the_formula_bar_takes_an_entry_for_a_text_cell(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    format(&wb, vcx, "A1", "@");
    fill(&wb, vcx, &[("A1", "'00")]);
    go(&wb, vcx, "A1");
    let top = wb.read_with(vcx, |wb, _| wb.formula_bar_top());
    vcx.simulate_click(
        gpui::point(px(600.), px(top + 18.)),
        gpui::Modifiers::none(),
    );
    let kind = wb.read_with(vcx, |wb, _| wb.state.editor().map(|e| e.kind));
    assert_eq!(kind, Some(EditKind::Edit));
    vcx.simulate_input("7");
    vcx.simulate_keystrokes("enter");
    assert_eq!(value(&wb, vcx, "A1"), text("007"));
}

/// `<` is Backspace, `D` Delete and `F` F2; the rest is typed.
fn press(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, keys: &str) -> Vec<String> {
    keys.chars()
        .map(|key| {
            match key {
                '<' => vcx.simulate_keystrokes("backspace"),
                'D' => vcx.simulate_keystrokes("delete"),
                'F' => vcx.simulate_keystrokes("f2"),
                c => vcx.simulate_input(&c.to_string()),
            }
            entry(wb, vcx).unwrap_or_default()
        })
        .collect()
}

#[gpui::test]
fn a_percentage_gets_its_sign_in_the_window(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    format(&wb, vcx, "B2", "0%");
    for (keys, shown, held) in [
        ("5%", vec!["5%", "5%"], number(0.05)),
        ("12", vec!["1%", "12%"], number(0.12)),
        ("-3", vec!["-", "-3%"], number(-0.03)),
        ("5<6", vec!["5%", "%", "6%"], number(0.06)),
        ("F7", vec!["", "7"], number(7.)),
        ("5 a", vec!["5%", "5 %", "5 a%"], text("5 a%")),
    ] {
        go(&wb, vcx, "B2");
        vcx.simulate_keystrokes("delete");
        assert_eq!(press(&wb, vcx, keys), shown, "{keys}");
        vcx.simulate_keystrokes("enter");
        assert_eq!(value(&wb, vcx, "B2"), held, "{keys}");
    }
}

#[gpui::test]
fn a_suggestion_follows_every_letter_typed(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    fill(&wb, vcx, &[("A1", "apple"), ("A2", "banana")]);
    go(&wb, vcx, "A3");
    assert_eq!(
        press(&wb, vcx, "apx<p"),
        ["apple", "apple", "apx", "ap", "app"].map(|s| if s == "app" { "apple" } else { s })
    );
    let selected = wb.read_with(vcx, |wb, _| wb.state.editor().unwrap().buffer.selection());
    assert_eq!(selected, Some(3..5));
    // Backspace takes the suggestion away and offers none.
    assert_eq!(press(&wb, vcx, "<"), ["app"]);
    assert_eq!(press(&wb, vcx, "l"), ["apple"]);
    vcx.simulate_keystrokes("enter");
    assert_eq!(value(&wb, vcx, "A3"), text("apple"));
    // Words are put right in the middle of an entry too.
    go(&wb, vcx, "C1");
    vcx.simulate_input("see teh cat");
    assert_eq!(entry(&wb, vcx).as_deref(), Some("see the cat"));
}

/// An input method composes text in steps and then hands it over, by the
/// calls the system makes.
#[gpui::test]
fn an_input_method_is_completed_when_it_is_done(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    fill(&wb, vcx, &[("A1", "かなえ")]);
    go(&wb, vcx, "A2");
    let compose = |vcx: &mut VisualTestContext, s: &str| {
        let end = s.encode_utf16().count();
        wb.update_in(vcx, |wb, window, cx| {
            wb.replace_and_mark_text_in_range(None, s, Some(end..end), window, cx);
        });
        entry(&wb, vcx).unwrap_or_default()
    };
    // Nothing is offered while it composes, from the first letter on.
    assert_eq!(compose(vcx, "k"), "k");
    assert_eq!(compose(vcx, "か"), "か");
    assert_eq!(compose(vcx, "かな"), "かな");
    wb.update_in(vcx, |wb, window, cx| {
        assert!(wb.marked_text_range(window, cx).is_some());
        wb.replace_text_in_range(None, "かな", window, cx);
        assert!(wb.marked_text_range(window, cx).is_none());
    });
    assert_eq!(entry(&wb, vcx).as_deref(), Some("かなえ"));
    vcx.simulate_keystrokes("enter");
    assert_eq!(value(&wb, vcx, "A2"), text("かなえ"));
    // A composition given up leaves what was there.
    go(&wb, vcx, "B1");
    vcx.simulate_input("ab");
    assert_eq!(compose(vcx, "か"), "abか");
    wb.update_in(vcx, |wb, window, cx| {
        wb.replace_text_in_range(None, "", window, cx);
    });
    assert_eq!(entry(&wb, vcx).as_deref(), Some("ab"));
    // An accent picked for a letter goes in its place.
    wb.update_in(vcx, |wb, window, cx| {
        wb.replace_text_in_range(Some(1..2), "ß", window, cx);
    });
    assert_eq!(entry(&wb, vcx).as_deref(), Some("aß"));
}

/// What an entry begun with a sign becomes. Excel refuses the last two
/// with a message, and makes the telephone number 4930123; zcel keeps
/// them as text.
#[gpui::test]
fn an_entry_begun_with_a_sign_is_a_formula(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    for (keys, shown, held) in [
        ("+A5", "=+A5", number(4.)),
        ("-A5", "=-A5", number(-4.)),
        ("+A5*2", "=+A5*2", number(8.)),
        ("@SUM(A5)", "=SUM(A5)", number(4.)),
        ("+49 30 123", "+49 30 123", text("+49 30 123")),
        ("-5", "-5", number(-5.)),
        ("+", "+", text("+")),
        ("-", "-", text("-")),
        ("@ann", "@ann", text("@ann")),
        ("+49 (0) 30 123", "+49 (0) 30 123", text("+49 (0) 30 123")),
    ] {
        fill(&wb, vcx, &[("A5", "4"), ("C3", "")]);
        for begin in ["", "f2"] {
            go(&wb, vcx, "C3");
            vcx.simulate_keystrokes("delete");
            if !begin.is_empty() {
                vcx.simulate_keystrokes(begin);
            }
            vcx.simulate_input(keys);
            let before = steps(&wb, vcx);
            vcx.simulate_keystrokes("enter");
            assert_eq!(value(&wb, vcx, "C3"), held, "{keys}");
            assert_eq!(bar(&wb, vcx, "C3"), shown, "{keys}");
            assert_eq!(steps(&wb, vcx), before + 1);
        }
    }
    for keys in ["-abc", "- milk"] {
        go(&wb, vcx, "C3");
        vcx.simulate_input(keys);
        vcx.simulate_keystrokes("enter");
        assert_eq!(bar(&wb, vcx, "C3"), format!("={keys}"));
        assert_eq!(
            value(&wb, vcx, "C3"),
            Some(CellValue::Error(zcel_core::CellError::Name))
        );
    }
    // Over a selection each cell reads its own neighbour.
    fill(&wb, vcx, &[("A1", "1"), ("A2", "2")]);
    go(&wb, vcx, "B1:B2");
    vcx.simulate_input("+A1*2");
    vcx.simulate_keystrokes(primary("enter"));
    assert_eq!(value(&wb, vcx, "B2"), number(4.));
    // Text pasted from elsewhere is not typed: it stays text.
    vcx.write_to_clipboard(ClipboardItem::new_string("+A1".into()));
    go(&wb, vcx, "D1");
    vcx.simulate_keystrokes(primary("v"));
    vcx.run_until_parked();
    assert_eq!(value(&wb, vcx, "D1"), text("+A1"));
}

#[gpui::test]
fn a_rule_and_a_language_read_an_entry_begun_with_a_sign(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    fill(&wb, vcx, &[("A5", "4")]);
    go(&wb, vcx, "C1");
    wb.update(vcx, |wb, _| {
        let whole = DataValidation {
            formula1: "1".into(),
            formula2: "10".into(),
            ..DataValidation::new(ValidationKind::WholeNumber)
        };
        wb.state.set_validation(whole).unwrap();
    });
    vcx.simulate_input("+A5");
    vcx.simulate_keystrokes("enter");
    assert_eq!(value(&wb, vcx, "C1"), number(4.));
    go(&wb, vcx, "C1");
    vcx.simulate_input("+A5*9");
    vcx.simulate_keystrokes("enter");
    assert!(wb.read_with(vcx, |wb, _| wb.state.validation_alert().is_some()));
    let german = zcel_core::formula::FormulaLocale::from_tag("de").unwrap();
    wb.update(vcx, |wb, _| {
        wb.state.resolve_alert(crate::state::AlertChoice::Cancel);
        wb.state.set_formula_locale(german);
    });
    go(&wb, vcx, "E1");
    vcx.simulate_input("@SUMME(A5;1,5)");
    vcx.simulate_keystrokes("enter");
    assert_eq!(value(&wb, vcx, "E1"), number(5.5));
}

#[gpui::test]
fn the_arrows_point_after_a_sign(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    fill(&wb, vcx, &[("C2", "3")]);
    for (keys, shown, held) in [
        ("+", "+C2", "=+C2"),
        ("-", "-C2", "=-C2"),
        // Pointed at in Excel too, which then refuses the entry: only a
        // function makes a formula after an `@`.
        ("@", "@C2", "@C2"),
        ("@SUM(", "@SUM(C2", "=SUM(C2)"),
    ] {
        go(&wb, vcx, "C3");
        vcx.simulate_input(keys);
        vcx.simulate_keystrokes("up");
        assert_eq!(entry(&wb, vcx).as_deref(), Some(shown));
        if keys.ends_with('(') {
            vcx.simulate_input(")");
        }
        vcx.simulate_keystrokes("enter");
        assert_eq!(bar(&wb, vcx, "C3"), held);
    }
    go(&wb, vcx, "C3");
    vcx.simulate_input("-C2");
    vcx.simulate_keystrokes("f4");
    assert_eq!(entry(&wb, vcx).as_deref(), Some("-$C$2"));
}

/// Runs Excel's own cases (`entry-keys.ps1 -Only undo`): what the entry
/// shows after each key. `^z` and `^y` are Undo and Redo, `{..}` a key.
fn shows(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, held: &str, keys: &[(&str, &str)]) {
    fill(wb, vcx, &[("C3", held)]);
    go(wb, vcx, "C3");
    let before = steps(wb, vcx);
    for (ix, (key, shown)) in keys.iter().enumerate() {
        match *key {
            "^z" => vcx.simulate_keystrokes(primary("z")),
            "^y" => vcx.simulate_keystrokes(primary("y")),
            k if k.starts_with('{') => {
                vcx.simulate_keystrokes(k.trim_matches(['{', '}']));
            }
            k => vcx.simulate_input(k),
        }
        assert_eq!(entry(wb, vcx).as_deref(), Some(*shown), "key {ix} {key}");
    }
    assert_eq!(steps(wb, vcx), before, "the sheet's steps are left alone");
}

#[gpui::test]
fn undo_and_redo_work_inside_an_entry(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    shows(
        &wb,
        vcx,
        "",
        &[
            ("abc def", "abc def"),
            ("^z", ""),
            ("^z", ""),
            ("^y", "abc def"),
            ("^y", "abc def"),
            ("q", "abc defq"),
        ],
    );
    vcx.simulate_keystrokes("enter");
    assert_eq!(value(&wb, vcx, "C3"), text("abc defq"));
    // Typed over, what the cell held comes back, and entered again it is
    // no step.
    let before = steps(&wb, vcx);
    shows(
        &wb,
        vcx,
        "keep",
        &[("x", "x"), ("^z", "keep"), ("^z", "keep")],
    );
    vcx.simulate_keystrokes("enter");
    assert_eq!(value(&wb, vcx, "C3"), text("keep"));
    assert_eq!(steps(&wb, vcx), before);
    // Outside the entry they are the sheet's again.
    vcx.simulate_keystrokes(primary("z"));
    assert_eq!(steps(&wb, vcx), before - 1);
    shows(
        &wb,
        vcx,
        "one two",
        &[
            ("{f2}", "one two"),
            (" four", "one two four"),
            ("{backspace}", "one two fou"),
            ("{backspace}", "one two fo"),
            ("XY", "one two foXY"),
            ("{home}", "one two foXY"),
            ("m", "mone two foXY"),
            ("^z", "one two foXY"),
            ("^z", "one two"),
            ("^z", "one two"),
            ("^y", "one two foXY"),
            ("^y", "mone two foXY"),
        ],
    );
    vcx.simulate_keystrokes("escape");
    shows(
        &wb,
        vcx,
        "one two",
        &[
            ("{f2}", "one two"),
            ("{home}", "one two"),
            ("{delete}", "ne two"),
            ("{delete}", "e two"),
            ("^z", "ne two"),
            ("^z", "one two"),
        ],
    );
    vcx.simulate_keystrokes("escape");
    shows(
        &wb,
        vcx,
        "one",
        &[
            ("{f2}", "one"),
            ("QQ", "oneQQ"),
            ("{shift-left}", "oneQQ"),
            ("{shift-left}", "oneQQ"),
            ("w", "onew"),
            ("^z", "oneQQ"),
            ("^z", "one"),
        ],
    );
    vcx.simulate_keystrokes("escape");
    shows(
        &wb,
        vcx,
        "",
        &[("one", "one"), ("^z", ""), ("two", "two"), ("^y", "two")],
    );
}

#[gpui::test]
fn undo_takes_back_references_corrections_and_suggestions(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    shows(
        &wb,
        vcx,
        "=A1+B2",
        &[("{f2}", "=A1+B2"), ("{f4}", "=A1+$B$2"), ("^z", "=A1+B2")],
    );
    vcx.simulate_keystrokes("escape");
    shows(
        &wb,
        vcx,
        "",
        &[
            ("=1+", "=1+"),
            ("{up}", "=1+C2"),
            ("{up}", "=1+C1"),
            ("+", "=1+C1+"),
            ("{up}", "=1+C1+C2"),
            ("^z", "=1+C1+"),
            ("^z", "=1+C2"),
            ("^z", "=1+"),
            ("^z", ""),
        ],
    );
    vcx.simulate_keystrokes("escape");
    shows(
        &wb,
        vcx,
        "",
        &[("teh ", "the "), ("^z", "teh "), ("^z", "")],
    );
    vcx.simulate_keystrokes("escape");
    fill(&wb, vcx, &[("C2", "apple")]);
    shows(
        &wb,
        vcx,
        "",
        &[
            ("a", "apple"),
            ("p", "apple"),
            ("x", "apx"),
            ("^z", "apple"),
            ("^z", "ap"),
        ],
    );
    vcx.simulate_keystrokes("escape");
    // Text pasted is a step, apart from what is typed round it.
    vcx.write_to_clipboard(ClipboardItem::new_string("pasted".into()));
    shows(&wb, vcx, "", &[("q", "q")]);
    vcx.simulate_keystrokes(primary("v"));
    vcx.run_until_parked();
    vcx.simulate_input("r");
    assert_eq!(entry(&wb, vcx).as_deref(), Some("qpastedr"));
    for left in ["qpasted", "q", ""] {
        vcx.simulate_keystrokes(primary("z"));
        assert_eq!(entry(&wb, vcx).as_deref(), Some(left));
    }
}

/// In Excel's Go To: typing and Backspace are steps apart in a dialog.
#[gpui::test]
fn undo_works_in_a_dialogs_field(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    fill(&wb, vcx, &[("A1", "7")]);
    vcx.dispatch_action(GoTo);
    vcx.run_until_parked();
    let field = |vcx: &mut VisualTestContext| {
        wb.read_with(vcx, |wb, _| {
            let b = wb.text_of(text_input::TextTarget::GoTo);
            b.unwrap().text().to_owned()
        })
    };
    vcx.simulate_input("abc");
    vcx.simulate_keystrokes("backspace");
    vcx.simulate_input("de");
    assert_eq!(field(vcx), "abde");
    for left in ["ab", "abc", "", ""] {
        vcx.simulate_keystrokes(primary("z"));
        assert_eq!(field(vcx), left);
    }
    vcx.simulate_keystrokes(primary("y"));
    assert_eq!(field(vcx), "abc");
    assert_eq!(value(&wb, vcx, "A1"), number(7.), "the sheet is left alone");
}

/// A composition is one step, however many the input method took.
#[gpui::test]
fn undo_takes_back_a_composition_whole(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    vcx.simulate_input("a");
    vcx.simulate_keystrokes("f2 home end");
    for s in ["k", "か", "かn", "かな"] {
        let end = s.encode_utf16().count();
        wb.update_in(vcx, |wb, window, cx| {
            wb.replace_and_mark_text_in_range(None, s, Some(end..end), window, cx);
        });
    }
    wb.update_in(vcx, |wb, window, cx| {
        wb.replace_text_in_range(None, "仮名", window, cx);
    });
    assert_eq!(entry(&wb, vcx).as_deref(), Some("a仮名"));
    vcx.simulate_keystrokes(primary("z"));
    assert_eq!(entry(&wb, vcx).as_deref(), Some("a"));
}

#[gpui::test]
fn a_formula_left_open_is_closed_and_a_slip_is_asked_about(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    fill(&wb, vcx, &[("A1", "1"), ("A2", "2")]);
    for (keys, held) in [("=SUM(A1:A2", "=SUM(A1:A2)"), ("+SUM(A1", "=+SUM(A1)")] {
        go(&wb, vcx, "C1");
        vcx.simulate_input(keys);
        vcx.simulate_keystrokes("enter");
        assert_eq!(bar(&wb, vcx, "C1"), held);
        assert!(!vcx.has_pending_prompt());
    }
    let before = steps(&wb, vcx);
    // No goes back to the entry, as it was typed.
    go(&wb, vcx, "C2");
    vcx.simulate_input("==A1+1");
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    let (_, detail) = vcx.pending_prompt().expect("a question");
    assert_eq!(detail, "=A1+1");
    vcx.simulate_prompt_answer("No");
    vcx.run_until_parked();
    assert_eq!(entry(&wb, vcx).as_deref(), Some("==A1+1"));
    // Yes enters it and goes on as Enter does.
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    vcx.simulate_prompt_answer("Yes");
    vcx.run_until_parked();
    assert_eq!(bar(&wb, vcx, "C2"), "=A1+1");
    assert_eq!(steps(&wb, vcx), before + 1);
    assert_eq!(wb.read_with(vcx, |wb, _| wb.state.active()), at("C3"));
    // Over a selection the answer is for all of it.
    go(&wb, vcx, "D1:D2");
    vcx.simulate_input("=A1*2)");
    vcx.simulate_keystrokes(primary("enter"));
    vcx.run_until_parked();
    vcx.simulate_prompt_answer("Yes");
    vcx.run_until_parked();
    assert_eq!(value(&wb, vcx, "D2"), number(4.));
    // What cannot be put right says why, and the entry stays.
    go(&wb, vcx, "C3");
    vcx.simulate_input("=SUM(");
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert!(!vcx.has_pending_prompt());
    assert_eq!(entry(&wb, vcx).as_deref(), Some("=SUM("));
}

/// What Excel refuses to make a formula of stays text, most of all where
/// it would silently be another cell's value (`@bob5`).
#[gpui::test]
fn words_after_a_sign_stay_as_they_are_typed(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    for keys in [
        "@bob5",
        "@A5:A6",
        "@ann smith",
        "@ann+1",
        "@ann(1)",
        "- milk and eggs",
        "-(a b) c",
    ] {
        go(&wb, vcx, "C3");
        vcx.simulate_input(keys);
        vcx.simulate_keystrokes("enter");
        assert_eq!(value(&wb, vcx, "C3"), text(keys));
        assert!(!vcx.has_pending_prompt());
    }
    // Nor is a text above suggested after a sign, and a formula of it made.
    fill(&wb, vcx, &[("E1", "'- milk")]);
    go(&wb, vcx, "E2");
    vcx.simulate_input("- m");
    assert_eq!(entry(&wb, vcx).as_deref(), Some("- m"));
    vcx.simulate_keystrokes("escape");
    // In a formula words are put right, and names in brackets are not signs.
    for (keys, shown) in [
        ("=(e)*2 ", "=(e)*2 "),
        ("=1*(c) ", "=1*(c) "),
        ("-teh ", "-the "),
        ("@teh ", "@teh "),
        ("see (c) ", "see \u{a9} "),
    ] {
        go(&wb, vcx, "G1");
        vcx.simulate_input(keys);
        assert_eq!(entry(&wb, vcx).as_deref(), Some(shown));
        vcx.simulate_keystrokes("escape");
    }
}

/// A plus before a cell of text shows the text, which `+A1` would else
/// turn into an error, and a lone `=` is text.
#[gpui::test]
fn a_plus_changes_nothing_and_an_equals_sign_is_text(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    fill(&wb, vcx, &[("A1", "name"), ("A2", "TRUE")]);
    for (keys, held) in [
        ("+A1", text("name")),
        ("+A2", Some(CellValue::Bool(true))),
        ("+A9", number(0.)),
        ("=", text("=")),
    ] {
        for end in ["enter", primary("enter")] {
            go(&wb, vcx, "C1");
            vcx.simulate_input(keys);
            vcx.simulate_keystrokes(end);
            assert_eq!(value(&wb, vcx, "C1"), held, "{keys} {end}");
        }
    }
    assert_eq!(bar(&wb, vcx, "C1"), "=");
    let before = steps(&wb, vcx);
    go(&wb, vcx, "C1");
    vcx.simulate_keystrokes("f2 enter");
    assert_eq!(value(&wb, vcx, "C1"), text("="));
    assert_eq!(steps(&wb, vcx), before);
}

/// Text left open that took in a bracket used to be entered without a
/// word, as `COUNTIF(A1:A3,">1)")`, which counts nothing.
#[gpui::test]
fn text_that_may_have_been_meant_shorter_is_asked_about(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    for (keys, offered) in [
        ("=COUNTIF(A1:A3,\">1)", "=COUNTIF(A1:A3,\">1\")"),
        ("=IFERROR(1/0,\"none)", "=IFERROR(1/0,\"none\")"),
        ("=$5+1", "=5+1"),
    ] {
        go(&wb, vcx, "C1");
        vcx.simulate_input(keys);
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let (_, detail) = vcx.pending_prompt().expect("a question");
        assert_eq!(detail, offered);
        vcx.simulate_prompt_answer("Yes");
        vcx.run_until_parked();
        assert_eq!(bar(&wb, vcx, "C1"), offered);
    }
}

/// An entry that a rule asks about fills all of the selection once it is
/// kept, whichever key entered it.
#[gpui::test]
fn an_entry_kept_after_ctrl_enter_fills_the_selection(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    go(&wb, vcx, "B1:B3");
    wb.update(vcx, |wb, _| {
        let whole = DataValidation {
            formula1: "1".into(),
            formula2: "10".into(),
            error_style: zcel_core::ErrorStyle::Warning,
            ..DataValidation::new(ValidationKind::WholeNumber)
        };
        wb.state.set_validation(whole).unwrap();
    });
    let before = steps(&wb, vcx);
    // The formula lacks its bracket, too.
    for (keys, held) in [("50", 50.), ("=SUM(40,2", 42.)] {
        go(&wb, vcx, "B1:B3");
        vcx.simulate_input(keys);
        vcx.simulate_keystrokes(primary("enter"));
        vcx.run_until_parked();
        assert!(vcx.has_pending_prompt());
        vcx.simulate_prompt_answer("Yes");
        vcx.run_until_parked();
        for cell in ["B1", "B2", "B3"] {
            assert_eq!(value(&wb, vcx, cell), number(held), "{cell}");
        }
        assert_eq!(entry(&wb, vcx), None);
    }
    assert_eq!(steps(&wb, vcx), before + 2);
    // No goes back to the entry, and nothing is filled.
    go(&wb, vcx, "B1:B3");
    vcx.simulate_input("60");
    vcx.simulate_keystrokes(primary("enter"));
    vcx.run_until_parked();
    vcx.simulate_prompt_answer("No");
    vcx.run_until_parked();
    assert_eq!(entry(&wb, vcx).as_deref(), Some("60"));
    assert_eq!(value(&wb, vcx, "B2"), number(42.));
}

/// Each sheet of a group reads the entry by its own cell's format.
#[gpui::test]
fn sheets_grouped_read_an_entry_by_their_own_formats(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    let (first, second) = wb.update(vcx, |wb, _| {
        let first = wb.state.sheet();
        wb.state.add_sheet();
        let second = wb.state.sheet();
        let book = &mut wb.state.book;
        book.set_format(second, range("B2"), NumberFormat::new("@"));
        book.set_format(first, range("B3"), NumberFormat::new("@"));
        wb.state.switch_sheet(first);
        wb.state.ctrl_click_sheet(second);
        (first, second)
    });
    let held = |vcx: &mut VisualTestContext, sheet, cell| {
        wb.read_with(vcx, |wb, _| wb.state.book.get(sheet, at(cell)).cloned())
    };
    let before = steps(&wb, vcx);
    go(&wb, vcx, "B2");
    vcx.simulate_input("007");
    vcx.simulate_keystrokes("enter");
    assert_eq!(held(vcx, first, "B2"), number(7.));
    assert_eq!(held(vcx, second, "B2"), text("007"));
    go(&wb, vcx, "B3");
    vcx.simulate_input("007");
    vcx.simulate_keystrokes("enter");
    assert_eq!(held(vcx, first, "B3"), text("007"));
    assert_eq!(held(vcx, second, "B3"), number(7.));
    // With Ctrl+Enter the active cell of each sheet decides for the rest.
    go(&wb, vcx, "B2:C2");
    vcx.simulate_input("008");
    vcx.simulate_keystrokes(primary("enter"));
    assert_eq!(held(vcx, first, "C2"), number(8.));
    assert_eq!(held(vcx, second, "C2"), text("008"));
    // Held here already, it still goes to the other sheet.
    wb.update(vcx, |wb, _| {
        wb.state.book.apply(&[(second, at("B2"), String::new())]);
    });
    vcx.simulate_input("008");
    vcx.simulate_keystrokes(primary("enter"));
    assert_eq!(held(vcx, second, "B2"), text("008"));
    assert_eq!(steps(&wb, vcx), before + 4);
}

/// What Undo brings back is selected where Excel has it so: a letter
/// Delete took and what was typed over, not what Backspace took.
#[gpui::test]
fn undo_puts_the_caret_and_the_selection_where_they_were(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    for (held, keys, shown) in [
        ("one two", "{f2} {home} a ^z q", "qone two"),
        ("one two", "{f2} {home} a ^z ^y q", "aqone two"),
        ("one two", "{f2} {home} {delete} ^z q", "qne two"),
        ("one", "{f2} {home} {delete} {delete} ^z ^z q", "qne"),
        ("one", "{f2} {home} {delete} ^z ^y q", "qne"),
        ("one", "{f2} {shift-left} {shift-left} w ^z q", "oq"),
        ("one", "{f2} {shift-left} {shift-left} {delete} ^z q", "oq"),
        (
            "one",
            "{f2} {shift-left} {shift-left} {backspace} ^z q",
            "oq",
        ),
        ("one", "{f2} {backspace} ^z q", "oneq"),
        ("one", "{f2} {backspace} {backspace} ^z q", "oneq"),
        ("keep", "x ^z q", "q"),
        ("keep", "x ^z ^y q", "xq"),
    ] {
        fill(&wb, vcx, &[("C3", held)]);
        go(&wb, vcx, "C3");
        for key in keys.split(' ') {
            match key {
                "^z" => vcx.simulate_keystrokes(primary("z")),
                "^y" => vcx.simulate_keystrokes(primary("y")),
                k if k.starts_with('{') => {
                    vcx.simulate_keystrokes(k.trim_matches(['{', '}']));
                }
                k => vcx.simulate_input(k),
            }
        }
        assert_eq!(entry(&wb, vcx).as_deref(), Some(shown), "{held}: {keys}");
        vcx.simulate_keystrokes("escape");
    }
}

/// Undo while an input method composes takes away the text it marked: the
/// next it sends goes to the caret, not to where that text was.
#[gpui::test]
fn undo_amid_a_composition_leaves_no_mark(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    fill(&wb, vcx, &[("A1", "\u{e9}\u{e9}")]);
    go(&wb, vcx, "A1");
    vcx.simulate_keystrokes("f2 home");
    let compose = |vcx: &mut VisualTestContext, s: &str| {
        wb.update_in(vcx, |wb, window, cx| {
            wb.replace_and_mark_text_in_range(None, s, Some(1..1), window, cx);
        });
    };
    compose(vcx, "k");
    vcx.simulate_keystrokes(primary("z"));
    assert_eq!(entry(&wb, vcx).as_deref(), Some("\u{e9}\u{e9}"));
    compose(vcx, "g");
    assert_eq!(entry(&wb, vcx).as_deref(), Some("g\u{e9}\u{e9}"));
}

/// F2 and Enter change nothing in what a cell holds, corrections included,
/// whatever its format is and whether it was entered in that format.
#[gpui::test]
fn entered_again_a_text_is_left_as_it_is(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    fill(
        &wb,
        vcx,
        &[
            ("A1", "'=teh"),
            ("A2", "teh"),
            ("A3", "'007"),
            ("A4", "'- x"),
        ],
    );
    for code in ["General", "@"] {
        format(&wb, vcx, "A1:A4", code);
        let before = steps(&wb, vcx);
        for (cell, held) in [("A1", "=teh"), ("A2", "teh"), ("A3", "007"), ("A4", "- x")] {
            go(&wb, vcx, cell);
            vcx.simulate_keystrokes("f2 enter");
            assert_eq!(value(&wb, vcx, cell), text(held), "{code}");
        }
        assert_eq!(steps(&wb, vcx), before);
    }
}

/// Brackets are closed and mistakes shown in the language formulas are
/// typed in, and a text left open keeps its own separators.
#[gpui::test]
fn a_formula_in_another_language_is_mended_in_it(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    wb.update(vcx, |wb, _| {
        let german = zcel_core::formula::FormulaLocale::from_tag("de").unwrap();
        wb.state.set_formula_locale(german);
    });
    for (keys, asked, input) in [
        ("=SUMME(1,5;2", None, "=SUM(1.5,2)"),
        (
            "=\"x\"&\"a;b 1,5",
            Some("=\"x\"&\"a;b 1,5\""),
            "=\"x\"&\"a;b 1,5\"",
        ),
        ("=SUMME(1,5;2))", Some("=SUMME(1,5;2)"), "=SUM(1.5,2)"),
        ("-SUMME(1,5;2", None, "=-SUM(1.5,2)"),
        ("-5,5", None, "-5,5"),
    ] {
        go(&wb, vcx, "C1");
        vcx.simulate_input(keys);
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let prompt = vcx.pending_prompt().map(|(_, detail)| detail);
        assert_eq!(prompt.as_deref(), asked, "{keys}");
        if asked.is_some() {
            vcx.simulate_prompt_answer("Yes");
            vcx.run_until_parked();
        }
        assert_eq!(bar(&wb, vcx, "C1"), input);
    }
}
