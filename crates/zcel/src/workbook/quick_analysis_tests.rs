use gpui::{Entity, Modifiers, Point, TestAppContext, VisualTestContext, point};
use zcel_core::{Book, CellRef};

use super::super::a11y_shell::seen;
use super::super::{Copy, Paste, Undo, key_bindings};
use super::*;

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

const BLOCK: &[(&str, &str)] = &[
    ("A1", "Name"),
    ("B1", "Jan"),
    ("C1", "Feb"),
    ("A2", "a"),
    ("B2", "3"),
    ("C2", "8"),
    ("A3", "b"),
    ("B3", "1"),
    ("C3", "4"),
];

fn open<'a>(
    cells: &[(&str, &str)],
    cx: &'a mut TestAppContext,
) -> (Entity<Workbook>, &'a mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (cell, input) in cells {
        book.set_input(sheet, at(cell), input).unwrap();
    }
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    vcx.run_until_parked();
    (wb, vcx)
}

fn select(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, range: &str) {
    let (a, b) = range.split_once(':').unwrap();
    wb.update(vcx, |wb, cx| {
        wb.update(cx, |s| {
            s.select(at(a), false);
            s.select(at(b), true);
        });
    });
    vcx.run_until_parked();
}

fn keys(vcx: &mut VisualTestContext, keys: &str) {
    vcx.simulate_keystrokes(keys);
    vcx.run_until_parked();
}

/// Ctrl+Q, or what it does on macOS, where no key is bound to it.
fn open_callout(vcx: &mut VisualTestContext) {
    if cfg!(target_os = "macos") {
        vcx.dispatch_action(super::QuickAnalysis);
        vcx.run_until_parked();
    } else {
        keys(vcx, "ctrl-q");
    }
}

/// Whether the button shows, and if so whether its callout is open.
fn button() -> Option<bool> {
    seen::last_frame()
        .iter()
        .find(|n| n.role == Role::Button && n.label.as_ref() == "Quick Analysis")
        .map(|n| n.expanded == Some(true))
}

/// The choices of the page, those that cannot be picked in brackets.
fn choices() -> Vec<String> {
    let frame = seen::last_frame();
    let choices = frame.iter().filter(|n| n.role == Role::ListBoxOption);
    // After them come those of the ribbon's Cell Styles.
    choices
        .take_while(|n| n.label.as_ref() != "Normal")
        .map(|n| match n.disabled {
            true => format!("[{}]", n.label),
            false => n.label.to_string(),
        })
        .collect()
}

fn page(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Option<Page> {
    wb.read_with(vcx, |wb, _| wb.quick.open.as_ref().map(|o| o.page))
}

fn input(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, cell: &str) -> String {
    wb.read_with(vcx, |wb, _| {
        wb.state.input(at(cell)).unwrap_or_default().into_owned()
    })
}

fn kept(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> (u64, bool) {
    wb.read_with(vcx, |wb, _| {
        (wb.state.kept_revision(), wb.state.is_previewing())
    })
}

/// The middle of choice `n` in sight.
fn choice(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, n: usize) -> Point<gpui::Pixels> {
    wb.read_with(vcx, |wb, _| {
        let open = wb.quick.open.as_ref().unwrap();
        let (left, top) = open.place.unwrap();
        let arrow = if open.items().len() > ACROSS {
            ARROW_W
        } else {
            0.
        };
        let x = left + 8. + arrow + (n as f32 + 0.5) * (CELL.0 + GAP);
        point(px(x), px(top + 8. + 24. + 8. + CELL.1 / 2.))
    })
}

#[gpui::test]
fn the_button_shows_at_cells_with_data(cx: &mut TestAppContext) {
    let (wb, vcx) = open(BLOCK, cx);
    assert_eq!(button(), None);
    select(&wb, vcx, "A1:C3");
    assert_eq!(button(), Some(false));
    select(&wb, vcx, "E5:F9");
    assert_eq!(button(), None);
    select(&wb, vcx, "A1:C3");
    wb.update(vcx, |wb, cx| {
        wb.quick.button = false;
        cx.notify();
    });
    vcx.run_until_parked();
    assert_eq!(button(), None);
    // Ctrl+Q opens it all the same.
    open_callout(vcx);
    assert_eq!(page(&wb, vcx), Some(Page::Formatting));
}

/// One button stands at the corner: Paste Options, while it is there.
#[gpui::test]
fn it_leaves_the_corner_to_paste_options(cx: &mut TestAppContext) {
    let (wb, vcx) = open(BLOCK, cx);
    select(&wb, vcx, "A1:C3");
    vcx.dispatch_action(Copy);
    select(&wb, vcx, "E1:E1");
    vcx.dispatch_action(Paste);
    vcx.run_until_parked();
    let paste = || {
        let frame = seen::last_frame();
        frame.iter().any(|n| n.label.as_ref() == "Paste Options")
    };
    assert!(paste());
    assert_eq!(button(), None);
    // It stays where it is until the next change or Esc.
    select(&wb, vcx, "A1:C3");
    assert!(paste());
    assert_eq!(button(), None);
    keys(vcx, "escape escape");
    assert!(!paste());
    assert_eq!(button(), Some(false));
}

#[gpui::test]
fn ctrl_q_takes_the_region_and_its_pages_turn_by_key(cx: &mut TestAppContext) {
    let (wb, vcx) = open(BLOCK, cx);
    select(&wb, vcx, "B2:B2");
    open_callout(vcx);
    let range = wb.read_with(vcx, |wb, _| wb.state.selection());
    assert_eq!(range.to_string(), "A1:C3");
    assert_eq!(
        choices(),
        [
            "Data Bars",
            "Color Scale",
            "Icon Set",
            "Greater Than",
            "Top 10%",
            "Clear Format"
        ]
    );
    // The arrows turn the pages and go round; so do letters.
    keys(vcx, "right");
    assert_eq!(page(&wb, vcx), Some(Page::Charts));
    keys(vcx, "left left");
    assert_eq!(page(&wb, vcx), Some(Page::Sparklines));
    assert_eq!(choices(), ["Line", "Column", "Win/Loss"]);
    keys(vcx, "o");
    assert_eq!(page(&wb, vcx), Some(Page::Totals));
    assert_eq!(choices().len(), 10);
    assert_eq!(choices()[5], "Sum to the right");
    keys(vcx, "t");
    assert_eq!(choices(), ["Table", "Blank PivotTable"]);
    keys(vcx, "escape");
    assert_eq!(page(&wb, vcx), None);
    assert_eq!(button(), Some(false));
    assert!(vcx.update(|window, cx| wb.read(cx).focus.is_focused(window)));
}

/// What the keys are on shows on the sheet, and is no change until Enter
/// picks it, which is one step.
#[gpui::test]
fn a_choice_shows_on_the_sheet_before_it_is_picked(cx: &mut TestAppContext) {
    let (wb, vcx) = open(BLOCK, cx);
    select(&wb, vcx, "A1:C3");
    let (before, _) = kept(&wb, vcx);
    open_callout(vcx);
    keys(vcx, "o tab");
    assert_eq!(input(&wb, vcx, "B4"), "=SUM(B2:B3)");
    assert_eq!(kept(&wb, vcx), (before, true));
    keys(vcx, "right");
    assert_eq!(input(&wb, vcx, "B4"), "=AVERAGE(B2:B3)");
    keys(vcx, "escape");
    assert_eq!(input(&wb, vcx, "B4"), "");
    assert_eq!(kept(&wb, vcx), (before, false));
    open_callout(vcx);
    keys(vcx, "o tab right enter");
    assert_eq!(input(&wb, vcx, "B4"), "=AVERAGE(B2:B3)");
    assert_eq!(page(&wb, vcx), None);
    assert!(!kept(&wb, vcx).1);
    vcx.dispatch_action(Undo);
    vcx.run_until_parked();
    assert_eq!(input(&wb, vcx, "B4"), "");
    assert_eq!(input(&wb, vcx, "B3"), "1");
}

/// The keys bring the choices in sight that do not fit.
#[gpui::test]
fn the_row_of_choices_follows_the_keys(cx: &mut TestAppContext) {
    let (wb, vcx) = open(BLOCK, cx);
    select(&wb, vcx, "A1:C3");
    open_callout(vcx);
    keys(vcx, "o tab right right right right right");
    let first = |vcx: &mut VisualTestContext| {
        wb.read_with(vcx, |wb, _| wb.quick.open.as_ref().unwrap().first)
    };
    assert_eq!(first(vcx), 0);
    assert_eq!(input(&wb, vcx, "D2"), "=SUM(B2:C2)");
    keys(vcx, "right");
    assert_eq!(first(vcx), 1);
    keys(vcx, "enter");
    assert_eq!(input(&wb, vcx, "D2"), "=AVERAGE(B2:C2)");
}

#[gpui::test]
fn the_pointer_shows_and_picks_a_choice(cx: &mut TestAppContext) {
    let (wb, vcx) = open(BLOCK, cx);
    select(&wb, vcx, "A1:C3");
    open_callout(vcx);
    keys(vcx, "o");
    let (before, _) = kept(&wb, vcx);
    let to = choice(&wb, vcx, 1);
    vcx.simulate_mouse_move(to, None, Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(input(&wb, vcx, "C4"), "=AVERAGE(C2:C3)");
    assert_eq!(kept(&wb, vcx), (before, true));
    vcx.simulate_mouse_move(point(px(2.), px(2.)), None, Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(kept(&wb, vcx), (before, false));
    let to = choice(&wb, vcx, 0);
    vcx.simulate_click(to, Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(input(&wb, vcx, "C4"), "=SUM(C2:C3)");
    // A click beside the callout closes it and changes nothing.
    open_callout(vcx);
    vcx.simulate_click(point(px(2.), px(2.)), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(page(&wb, vcx), None);
}

/// Greater Than asks for its value where the rules are made, over the
/// cells under the headings.
#[gpui::test]
fn greater_than_asks_for_a_value(cx: &mut TestAppContext) {
    let (wb, vcx) = open(BLOCK, cx);
    select(&wb, vcx, "A1:C3");
    open_callout(vcx);
    keys(vcx, "tab right right right enter");
    let range = wb.read_with(vcx, |wb, _| wb.state.selection());
    assert_eq!(range.to_string(), "B2:C3");
    assert!(wb.read_with(vcx, |wb, _| wb.rule_bar_asks()));
}

#[gpui::test]
fn texts_have_no_sparklines_and_charts_of_their_own(cx: &mut TestAppContext) {
    let (wb, vcx) = open(&[("A1", "x"), ("A2", "y")], cx);
    select(&wb, vcx, "A1:A2");
    open_callout(vcx);
    keys(vcx, "s");
    assert_eq!(choices(), ["[Line]", "[Column]", "[Win/Loss]"]);
    keys(vcx, "o");
    assert_eq!(choices(), ["Count below", "Count to the right"]);
    keys(vcx, "c tab enter");
    assert!(wb.read_with(vcx, |wb, _| wb.insert_chart_ui.dialog.is_some()));
}
