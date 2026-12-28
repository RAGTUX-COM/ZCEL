//! Which entries were typed after an apostrophe, through the commands that
//! write cells again: as Excel 365 has it, the mark goes with what a cell
//! holds to where it is copied, filled or moved, and typing without one
//! takes it away.

use zcel_core::{Book, CellInput, CellRange, CellRef, SortKey};

use super::group::FillAcross;
use super::{GridState, MergeKind};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn pick(s: &mut GridState, cells: &str) {
    let (first, last) = cells.split_once(':').unwrap_or((cells, cells));
    s.select(at(first), false);
    s.select(at(last), true);
}

/// A1 holds `007` as text nobody typed an apostrophe before, as many files
/// have it; A2 the same typed after one, and A3 a word typed after one.
fn state() -> GridState {
    let mut s = GridState::new(Book::new());
    let sheet = s.sheet;
    s.book
        .apply_inputs(&[(sheet, at("A1"), CellInput::text("007"))]);
    s.set_cell(at("A2"), "'007").unwrap();
    s.set_cell(at("A3"), "'word").unwrap();
    s
}

/// What the formula bar shows of the cells.
fn shown(s: &GridState, cells: &[&str]) -> Vec<String> {
    let text = |a: &&str| s.input(at(a)).unwrap_or_default().into_owned();
    cells.iter().map(text).collect()
}

#[test]
fn copies_fills_and_moves_keep_the_mark_or_its_absence() {
    let want = ["007", "'007", "'word"];
    let mut s = state();
    assert_eq!(shown(&s, &["A1", "A2", "A3"]), want);
    for cut in [false, true] {
        let mut s = state();
        pick(&mut s, "A1:A3");
        s.copy(cut);
        pick(&mut s, "C1");
        s.paste(None);
        assert_eq!(shown(&s, &["C1", "C2", "C3"]), want, "cut {cut}");
    }
    pick(&mut s, "A1:D3");
    s.fill_right();
    assert_eq!(shown(&s, &["D1", "D2", "D3"]), want);
    s.undo();
    assert_eq!(
        shown(&s, &["A1", "A2", "A3", "D1"]),
        ["007", "'007", "'word", ""]
    );
    let (sheet, rows) = (s.sheet, CellRange::new(at("A1"), at("A3")));
    s.book.sort(sheet, rows, &[SortKey::descending(0)]).unwrap();
    assert_eq!(shown(&s, &["A1", "A2", "A3"]), ["'word", "007", "'007"]);
}

#[test]
fn a_series_goes_on_with_the_mark_of_its_first_cell() {
    let mut s = GridState::new(Book::new());
    s.set_cell(at("A1"), "'Item 1").unwrap();
    s.set_cell(at("B1"), "Item 1").unwrap();
    pick(&mut s, "A1:B1");
    s.fill_to(CellRange::new(at("A1"), at("B3")));
    assert_eq!(shown(&s, &["A3", "B3"]), ["'Item 3", "Item 3"]);
}

#[test]
fn merging_and_filling_other_sheets_keep_what_a_cell_is() {
    let mut s = state();
    pick(&mut s, "A1");
    s.copy(true);
    pick(&mut s, "F1");
    s.paste(None);
    pick(&mut s, "E1:F1");
    s.merge_cells(MergeKind::Center).unwrap();
    assert_eq!(shown(&s, &["E1"]), ["007"]);

    let mut s = state();
    let first = s.sheet;
    s.add_sheet();
    let second = s.book.sheet_ids()[1];
    s.switch_sheet(first);
    s.ctrl_click_sheet(second);
    pick(&mut s, "A1:A3");
    assert!(s.fill_across_sheets(FillAcross::All));
    s.ungroup_sheets();
    s.switch_sheet(second);
    assert_eq!(shown(&s, &["A1", "A2", "A3"]), ["007", "'007", "'word"]);
}

#[test]
fn entering_a_cell_again_is_typing_what_it_shows() {
    // As in Excel: `007` nobody typed an apostrophe before is a number once
    // it is entered again, and with its apostrophe it stays as it is.
    let mut s = state();
    pick(&mut s, "A1");
    s.begin_edit();
    assert!(s.commit());
    assert_eq!(shown(&s, &["A1"]), ["7"]);
    s.undo();
    assert_eq!(shown(&s, &["A1"]), ["007"]);
    let undo = s.undo.len();
    pick(&mut s, "A2");
    s.begin_edit();
    assert!(s.commit());
    assert_eq!(s.undo.len(), undo, "nothing changed");
    // An apostrophe typed before a word that has none is a change.
    s.set_cell(at("B1"), "word").unwrap();
    pick(&mut s, "B1");
    s.type_text("'word");
    assert!(s.commit());
    assert_eq!(shown(&s, &["B1"]), ["'word"]);
}

/// A cell formatted as Text needs no apostrophe, and gets a mark only for
/// one that was typed; given another format, what it shows is read again.
#[test]
fn text_cells_are_marked_only_by_an_apostrophe_typed() {
    let mut s = GridState::new(Book::new());
    let (sheet, cells) = (s.sheet, CellRange::new(at("A1"), at("C3")));
    let text = zcel_core::NumberFormat::new("@");
    s.book.set_format(sheet, cells, text);
    for (cell, typed) in [("A1", "007"), ("A2", "'007"), ("A3", "=1+1")] {
        pick(&mut s, cell);
        s.type_text(typed);
        assert!(s.commit());
        assert_eq!(shown(&s, &[cell]), [typed]);
        assert_eq!(s.book.is_quoted(sheet, at(cell)), typed.starts_with('\''));
        // Entered again as it is, nothing changes.
        let undo = s.undo.len();
        s.begin_edit();
        assert!(s.commit());
        assert_eq!(s.undo.len(), undo, "{typed}");
    }
    pick(&mut s, "B1:B2");
    s.type_text("1-2");
    s.confirm_all();
    assert_eq!(shown(&s, &["B1", "B2"]), ["1-2", "1-2"]);
    assert!(!s.book.is_quoted(sheet, at("B2")));
    let undo = s.undo.len();
    s.type_text("1-2");
    s.confirm_all();
    assert_eq!(s.undo.len(), undo, "the cells hold it");
    s.type_text("'1-2");
    s.confirm_all();
    assert!(s.book.is_quoted(sheet, at("B2")));

    let general = zcel_core::NumberFormat::new("General");
    s.book.set_format(sheet, cells, general);
    for (cell, now) in [("A1", "7"), ("A2", "'007")] {
        pick(&mut s, cell);
        s.begin_edit();
        assert!(s.commit());
        assert_eq!(shown(&s, &[cell]), [now]);
    }
}
