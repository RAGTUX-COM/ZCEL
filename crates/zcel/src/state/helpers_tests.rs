use zcel_core::fill::FillKind;
use zcel_core::{Book, RowHeight};

use super::*;
use crate::state::FontToggle;

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn state(cells: &[(&str, &str)]) -> GridState {
    let mut s = GridState::new(Book::new());
    for (cell, input) in cells {
        s.set_cell(at(cell), input).unwrap();
    }
    s
}

fn select(s: &mut GridState, range: &str) {
    let (a, b) = range.split_once(':').unwrap_or((range, range));
    s.select(at(a), false);
    s.select(at(b), true);
}

fn range(text: &str) -> CellRange {
    let (a, b) = text.split_once(':').unwrap();
    CellRange::new(at(a), at(b))
}

fn shown(s: &GridState, cells: &[&str]) -> Vec<String> {
    let shown = |c: &&str| s.display(at(c)).unwrap_or_default();
    cells.iter().map(shown).collect()
}

fn fill(s: &mut GridState, target: &str) {
    let how = FillChoice::As(FillHow::AUTO);
    s.fill_offering(range(target), how).unwrap();
}

fn fill_kind(kind: FillKind) -> Choice {
    Choice::Fill(FillChoice::As(FillHow::of(kind)))
}

#[test]
fn a_fill_is_done_another_way_as_the_one_step_it_was() {
    let mut s = state(&[("A1", "2026-01-30")]);
    select(&mut s, "A1");
    let undo = s.undo_len();
    fill(&mut s, "A1:A3");
    assert_eq!(s.offer().unwrap().chosen, Some(fill_kind(FillKind::Series)));
    assert_eq!(s.offer().unwrap().range, range("A1:A3"));
    let cells = ["A2", "A3"];
    assert_eq!(shown(&s, &cells), ["1/31/2026", "2/1/2026"]);
    // The selection may have moved on; the cells are the ones filled.
    select(&mut s, "C5");
    for (choice, wanted) in [
        (fill_kind(FillKind::Weekdays), ["2/2/2026", "2/3/2026"]),
        (fill_kind(FillKind::Months), ["2/28/2026", "3/30/2026"]),
        (fill_kind(FillKind::Years), ["1/30/2027", "1/30/2028"]),
        (fill_kind(FillKind::Copy), ["1/30/2026", "1/30/2026"]),
        (
            Choice::Fill(FillChoice::As(FillHow::CONTENTS)),
            ["46053", "46054"],
        ),
        (Choice::Fill(FillChoice::As(FillHow::FORMATS)), ["", ""]),
    ] {
        s.choose_instead(choice).unwrap();
        assert_eq!(shown(&s, &cells), wanted, "{choice:?}");
        assert_eq!(s.undo_len(), undo + 1);
        assert_eq!(s.offer().unwrap().chosen, Some(choice));
        assert_eq!(s.selection(), range("A1:A3"));
    }
    // The formats alone make a date of a number typed there.
    s.set_cell(at("A2"), "46053").unwrap();
    assert_eq!(shown(&s, &["A2"]), ["1/31/2026"]);
    s.set_cell(at("A2"), "").unwrap();
    s.undo();
    assert_eq!(shown(&s, &["A1", "A2"]), ["1/30/2026", ""]);
    assert!(s.offer().is_none());
    assert_eq!(s.selection(), range("A1:A1"));
}

#[test]
fn an_offer_is_past_once_the_book_changes() {
    let mut s = state(&[("A1", "1"), ("C1", "x")]);
    select(&mut s, "A1");
    fill(&mut s, "A1:A3");
    assert_eq!(s.offer().unwrap().chosen, Some(fill_kind(FillKind::Copy)));
    select(&mut s, "C2");
    s.type_text("y");
    assert!(s.commit() && s.offer().is_none());
    s.undo();
    assert!(s.offer().is_none());
    // An entry hides it, and given up leaves it.
    select(&mut s, "A1");
    fill(&mut s, "A1:A4");
    s.type_text("7");
    assert!(s.offer().is_none());
    s.cancel();
    assert!(s.offer().is_some());
    s.escape();
    assert!(s.offer().is_none());
    // Shortening a block fills nothing.
    select(&mut s, "A1:A4");
    fill(&mut s, "A1:A2");
    assert!(s.offer().is_none());
}

#[test]
fn a_choice_that_cannot_be_leaves_what_was_done() {
    let mut s = state(&[("A1", "word")]);
    select(&mut s, "A1");
    fill(&mut s, "A1:A3");
    let undo = s.undo_len();
    assert!(s.choose_instead(Choice::Fill(FillChoice::Flash)).is_err());
    assert_eq!(shown(&s, &["A2", "A3"]), ["word", "word"]);
    assert_eq!(s.undo_len(), undo);
    assert_eq!(s.selection(), range("A1:A3"));
    assert!(s.offer().is_some());
    s.undo();
    assert_eq!(shown(&s, &["A1", "A2"]), ["word", ""]);
}

#[test]
fn flash_fill_takes_the_place_of_copies() {
    let mut s = state(&[
        ("A1", "Ann Lee"),
        ("A2", "Bob Ray"),
        ("A3", "Cy Fox"),
        ("B1", "Lee"),
    ]);
    select(&mut s, "B1");
    fill(&mut s, "B1:B3");
    assert_eq!(shown(&s, &["B2", "B3"]), ["Lee", "Lee"]);
    s.choose_instead(Choice::Fill(FillChoice::Flash)).unwrap();
    assert_eq!(shown(&s, &["B2", "B3"]), ["Ray", "Fox"]);
}

#[test]
fn ctrl_turns_the_fill_round() {
    let mut s = state(&[("A1", "1"), ("B1", "Mon"), ("C1", "word")]);
    for (cell, kind) in [
        ("A1", FillKind::Series),
        ("B1", FillKind::Copy),
        ("C1", FillKind::Copy),
    ] {
        select(&mut s, cell);
        let target = CellRange::new(at(cell), at(cell).offset(2, 0));
        assert_eq!(s.fill_with_ctrl(target), FillHow::of(kind), "{cell}");
    }
}

fn paste(s: &mut GridState, special: PasteSpecial) {
    let clip = s.clip().cloned();
    s.paste_offering(clip, None, &special).unwrap();
}

#[test]
fn a_paste_is_done_another_way_and_the_copy_stays() {
    let mut s = state(&[("A1", "1"), ("A2", "=A1+1"), ("B1", "9")]);
    select(&mut s, "A1:A2");
    s.toggle_font(FontToggle::Bold);
    s.copy(false).unwrap();
    select(&mut s, "D1");
    let undo = s.undo_len();
    paste(&mut s, PasteSpecial::default());
    assert_eq!(
        s.offer().unwrap().chosen,
        Some(Choice::Paste(PasteChoice::All))
    );
    let bold = |s: &GridState, cell: &str| s.style_at(at(cell)).bold;
    let input = |s: &GridState, cell: &str| s.input(at(cell)).unwrap_or_default().into_owned();
    assert_eq!((input(&s, "D2"), bold(&s, "D2")), ("=D1+1".into(), true));
    for (choice, d2, is_bold) in [
        (PasteChoice::Values, "2", false),
        (PasteChoice::ValuesAndSource, "2", true),
        (PasteChoice::Formulas, "=D1+1", false),
        (PasteChoice::Link, "=A2", false),
        (PasteChoice::Formatting, "", true),
        (PasteChoice::ColumnWidths, "=D1+1", true),
        (PasteChoice::All, "=D1+1", true),
    ] {
        s.choose_instead(Choice::Paste(choice)).unwrap();
        assert_eq!(input(&s, "D2"), d2, "{choice:?}");
        assert_eq!(bold(&s, "D2"), is_bold, "{choice:?}");
        assert_eq!(s.undo_len(), undo + 1, "{choice:?}");
        assert!(s.clip().is_some(), "{choice:?}");
    }
    s.choose_instead(Choice::Paste(PasteChoice::Transpose))
        .unwrap();
    assert_eq!(
        (input(&s, "D2"), input(&s, "E1")),
        (String::new(), "=D1+1".into())
    );
    assert_eq!(s.offer().unwrap().range, range("D1:E1"));
    s.undo();
    assert_eq!((input(&s, "D1"), input(&s, "E1")), Default::default());
    // Cut cells and text from elsewhere have one way only.
    select(&mut s, "B1");
    s.copy(true).unwrap();
    select(&mut s, "G1");
    paste(&mut s, PasteSpecial::default());
    assert!(s.offer().is_none());
    s.paste_offering(None, Some("text"), &PasteSpecial::default())
        .unwrap();
    assert!(s.offer().is_none());
}

#[test]
fn f4_repeats_the_way_chosen() {
    let mut s = state(&[("A1", "=1+1")]);
    select(&mut s, "A1");
    s.copy(false).unwrap();
    select(&mut s, "C1");
    paste(&mut s, PasteSpecial::default());
    s.can_be_repeated(Again::Paste(PasteSpecial::default(), 5));
    s.choose_instead(Choice::Paste(PasteChoice::Values))
        .unwrap();
    assert!(matches!(
        s.to_repeat(),
        [Again::Paste(special, 5)] if *special == PasteSpecial::values()
    ));
    s.choose_instead(Choice::Paste(PasteChoice::Link)).unwrap();
    assert!(s.to_repeat().is_empty());
}

#[test]
fn inserted_rows_take_the_look_of_either_side() {
    let mut s = state(&[("A1", "1"), ("A2", "2")]);
    let sheet = s.sheet();
    select(&mut s, "A2");
    s.toggle_font(FontToggle::Italic);
    s.book
        .set_row_height(sheet, 1, Some(RowHeight::custom(40.)));
    select(&mut s, "A1");
    s.toggle_font(FontToggle::Bold);
    select(&mut s, "C2");
    let undo = s.undo_len();
    let _ = s.insert_offering(Axis::Rows, true, |s| s.insert_lines(Axis::Rows));
    let look = |s: &GridState| {
        let style = s.style_at(at("A2"));
        let high = s.book.row_height(s.sheet(), 1).is_some();
        (style.bold, style.italic, high)
    };
    assert_eq!(look(&s), (true, false, false));
    assert_eq!(s.offer().unwrap().range, CellRange::rows_span(1, 1));
    s.choose_instead(Choice::Insert(InsertLook::After)).unwrap();
    assert_eq!(look(&s), (false, true, true));
    assert_eq!(shown(&s, &["A1", "A2", "A3"]), ["1", "", "2"]);
    s.choose_instead(Choice::Insert(InsertLook::Plain)).unwrap();
    assert_eq!(look(&s), (false, false, false));
    assert_eq!(s.undo_len(), undo + 1);
    // F4 inserts another as the last was made.
    select(&mut s, "A2");
    s.repeat_on_grid();
    assert_eq!(look(&s), (false, false, false));
    assert_eq!(shown(&s, &["A4"]), ["2"]);
    s.undo();
    s.choose_instead(Choice::Insert(InsertLook::Before))
        .unwrap();
    s.undo();
    assert_eq!(shown(&s, &["A1", "A2"]), ["1", "2"]);
}

#[test]
fn inserted_cells_offer_a_look_only_beside_formatted_ones() {
    let mut s = state(&[("B1", "1"), ("B2", "2")]);
    select(&mut s, "B2");
    let insert = |s: &mut GridState| {
        s.insert_offering(Axis::Rows, false, |s| s.shift_cells(true, Axis::Rows))
    };
    insert(&mut s).unwrap();
    assert!(s.offer().is_none());
    select(&mut s, "B3");
    s.toggle_font(FontToggle::Bold);
    insert(&mut s).unwrap();
    assert_eq!(s.offer().unwrap().range, range("B3:B3"));
    s.choose_instead(Choice::Insert(InsertLook::After)).unwrap();
    assert!(s.style_at(at("B3")).bold);
    assert_eq!(shown(&s, &["B4"]), ["2"]);
}
