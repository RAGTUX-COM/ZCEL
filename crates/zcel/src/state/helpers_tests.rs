use zcel_core::fill::FillKind;
use zcel_core::{Book, CellRef, RowHeight};

use super::*;
use crate::state::{DropAs, FontToggle};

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

/// The sides of `cell` that show a line, of its own or of the cell beside
/// it.
fn lines(s: &GridState, cell: &str) -> String {
    let at = at(cell);
    let own = s.style_at(at).borders;
    let beside = |down: i64, right: i64| {
        let up = i64::from(at.row) + down >= 0 && i64::from(at.col) + right >= 0;
        up.then(|| s.style_at(at.offset(down, right)).borders)
    };
    let sides = [
        (
            "L",
            own.left.is_some() || beside(0, -1).is_some_and(|b| b.right.is_some()),
        ),
        (
            "T",
            own.top.is_some() || beside(-1, 0).is_some_and(|b| b.bottom.is_some()),
        ),
        (
            "B",
            own.bottom.is_some() || beside(1, 0).is_some_and(|b| b.top.is_some()),
        ),
        (
            "R",
            own.right.is_some() || beside(0, 1).is_some_and(|b| b.left.is_some()),
        ),
    ];
    let shown = sides.into_iter().filter(|side| side.1);
    shown.map(|side| side.0).collect()
}

/// Read from Excel (`tools/oracle/windows/insert-looks.ps1`): a line both
/// neighbours have goes on through what is put between them.
#[test]
fn lines_inserted_into_a_grid_of_borders_have_them() {
    let thin = zcel_core::Border::thin();
    let grid = |s: &mut GridState, range: &str| {
        select(s, range);
        s.set_all_borders(Some(thin));
    };
    let mut wrong = Vec::new();
    let mut check = |s: &GridState, cell: &str, wanted: &str, what: &str| {
        let got = lines(s, cell);
        if got != wanted {
            wrong.push(format!("{what}: {cell} {got} for {wanted}"));
        }
    };
    for one_by_one in [false, true] {
        let make = || {
            let mut s = state(&[]);
            if one_by_one {
                for row in 1..=6 {
                    for col in ["A", "B", "C", "D"] {
                        grid(&mut s, &format!("{col}{row}"));
                    }
                }
            } else {
                grid(&mut s, "A1:D6");
            }
            s
        };
        for (at, wanted) in [("3", "LTBR"), ("7", "T"), ("1", "B")] {
            let mut s = make();
            select(&mut s, &format!("B{at}"));
            s.insert_lines(Axis::Rows).unwrap();
            check(&s, &format!("B{at}"), wanted, "row");
        }
        for (at, wanted) in [("C2", "LTBR"), ("E2", "L")] {
            let mut s = make();
            select(&mut s, at);
            s.insert_lines(Axis::Cols).unwrap();
            check(&s, at, wanted, "column");
        }
        let mut s = make();
        select(&mut s, "B3:C3");
        s.shift_cells(true, Axis::Rows).unwrap();
        check(&s, "B3", "LTBR", "cells");
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn inserted_lines_are_as_large_as_the_one_before_and_in_its_group() {
    let mut s = state(&[("A9", "x")]);
    let sheet = s.sheet();
    s.book
        .set_row_height(sheet, 1, Some(RowHeight::custom(40.)));
    select(&mut s, "A3");
    s.insert_lines(Axis::Rows).unwrap();
    assert_eq!(
        s.book.row_height(sheet, 2),
        Some(RowHeight::custom(40.)),
        "as the row above"
    );
    s.undo();
    assert_eq!(s.book.row_height(sheet, 2), None);
    s.redo();
    assert_eq!(s.book.row_height(sheet, 2), Some(RowHeight::custom(40.)));
}

/// Inserting rows is allowed on the sheet, formatting cells is not.
#[test]
fn a_protected_sheet_that_takes_rows_takes_them_beside_formatted_ones() {
    let mut s = state(&[("A1", "1"), ("A2", "2")]);
    select(&mut s, "A1");
    s.toggle_font(FontToggle::Bold);
    let allow = zcel_core::SheetProtection {
        insert_rows: true,
        ..zcel_core::SheetProtection::default()
    };
    s.protect_sheet(allow, "");
    select(&mut s, "A2");
    s.insert_lines(Axis::Rows).unwrap();
    assert_eq!(s.take_refusal(), None);
    assert_eq!(shown(&s, &["A1", "A2", "A3"]), ["1", "", "2"]);
    assert!(s.style_at(at("A2")).bold);
}

/// All there is to see of the first cells of the sheets: inputs, looks,
/// sizes and what lies over them.
fn picture(s: &GridState) -> Vec<String> {
    let mut out = Vec::new();
    for sheet in s.book.sheet_ids() {
        for row in 0..16 {
            for col in 0..10 {
                let at = CellRef::new(row, col);
                out.push(format!(
                    "{sheet:?} {at}: {:?} {:?} {:?} {:?} {:?}",
                    s.book.input(sheet, at),
                    s.book.get(sheet, at),
                    s.book.style_at(sheet, at),
                    s.book.format_at(sheet, at).filter(|f| !f.is_general()),
                    s.book.note_at(sheet, at).is_some(),
                ));
            }
            out.push(format!(
                "{sheet:?} row {row}: {:?} {}",
                s.book.row_height(sheet, row),
                s.book.is_row_hidden(sheet, row)
            ));
        }
        for col in 0..10 {
            out.push(format!("{:?}", s.book.col_width_setting(sheet, col)));
        }
        out.push(format!("{:?}", s.book.merges(sheet)));
        out.push(format!("{:?}", s.book.conditional_rules(sheet)));
        for table in s.book.tables_on(sheet) {
            out.push(format!("{:?} {:?}", table.name, table.range));
        }
    }
    out
}

fn differences(a: &[String], b: &[String]) -> Vec<String> {
    let pairs = a.iter().zip(b).filter(|(a, b)| a != b);
    let mut out: Vec<String> = pairs.map(|(a, b)| format!("{a} / {b}")).take(6).collect();
    if a.len() != b.len() {
        out.push(format!("{} and {} lines", a.len(), b.len()));
    }
    out
}

/// A sheet with a bit of everything, each kind of thing where the fills,
/// pastes and drags of the tests below come upon it.
fn full(what: &str) -> GridState {
    let mut s = state(&[
        ("A1", "1"),
        ("B1", "=A1*2"),
        ("A2", "3"),
        ("B2", "x"),
        ("C4", "under"),
        ("D5", "=SUM(A1:A2)"),
        ("F1", "h"),
        ("F2", "7"),
        ("F3", "8"),
    ]);
    select(&mut s, "A1");
    s.toggle_font(FontToggle::Bold);
    select(&mut s, "C5:D5");
    s.set_all_borders(Some(zcel_core::Border::thin()));
    match what {
        "table" => {
            s.insert_table(range("F1:F3"), true).unwrap();
        }
        "merged" => {
            select(&mut s, "C6:D7");
            s.merge_cells(crate::state::MergeKind::Merge).unwrap();
        }
        "spill" => s.set_cell(at("C7"), "=SEQUENCE(2,2)").unwrap(),
        "hidden" => {
            select(&mut s, "A5:A6");
            s.hide_lines(Axis::Rows).unwrap();
        }
        "group" => {
            let first = s.sheet();
            s.add_sheet();
            let second = s.sheet();
            s.set_cell(at("C4"), "other").unwrap();
            s.switch_sheet(first);
            s.group_all_sheets();
            assert_eq!(s.grouped_sheets(), [first, second]);
        }
        _ => {}
    }
    s
}

const KINDS: [&str; 6] = ["plain", "table", "merged", "spill", "hidden", "group"];

/// Undo, redo and undo again after another choice: the book is as it was
/// before anything was done, or as it was chosen to be.
#[test]
fn no_choice_loses_what_was_there() {
    let paste = |to: &'static str| {
        move |s: &mut GridState| {
            select(s, "A1:B2");
            s.copy_range(s.selection(), false);
            let clip = s.clip().cloned();
            select(s, to);
            let _ = s.paste_offering(clip, None, &PasteSpecial::default());
        }
    };
    let fill = |s: &mut GridState| {
        select(s, "A1:B2");
        let target = CellRange::new(at("A1"), at("B8"));
        let _ = s.fill_offering(target, FillChoice::As(FillHow::AUTO));
    };
    let insert = |lines: bool| {
        move |s: &mut GridState| {
            select(s, "C5:D5");
            s.insert_offering(Axis::Rows, lines, |s| {
                let _ = match lines {
                    true => s.insert_lines(Axis::Rows).is_ok(),
                    false => s.shift_cells(true, Axis::Rows).is_ok(),
                };
            });
        }
    };
    let pastes = [
        PasteChoice::Values,
        PasteChoice::Transpose,
        PasteChoice::ColumnWidths,
        PasteChoice::Link,
        PasteChoice::Formatting,
        PasteChoice::ValuesAndSource,
    ]
    .map(Choice::Paste);
    let fills = [
        FillHow::COPY,
        FillHow::FORMATS,
        FillHow::CONTENTS,
        FillHow::of(FillKind::Linear),
    ]
    .map(|how| Choice::Fill(FillChoice::As(how)));
    let looks = [InsertLook::After, InsertLook::Plain, InsertLook::Before].map(Choice::Insert);
    type Do = Box<dyn Fn(&mut GridState)>;
    let acts: Vec<(&str, Do, &[Choice])> = vec![
        ("paste on C4", Box::new(paste("C4")), &pastes),
        ("paste on F4", Box::new(paste("F4")), &pastes),
        ("paste on C6", Box::new(paste("C6")), &pastes),
        ("fill", Box::new(fill), &fills),
        ("rows", Box::new(insert(true)), &looks),
        ("cells", Box::new(insert(false)), &looks),
    ];
    let mut wrong = Vec::new();
    for kind in KINDS {
        for (name, act, choices) in &acts {
            let mut s = full(kind);
            let before = picture(&s);
            let steps = s.undo_len();
            act(&mut s);
            if s.undo_len() == steps {
                let left = differences(&picture(&s), &before);
                if !left.is_empty() {
                    wrong.push(format!("{kind}, {name} refused: {left:#?}"));
                }
                continue;
            }
            for choice in *choices {
                let what = format!("{kind}, {name}, {choice:?}");
                let _ = s.choose_instead(*choice);
                let chosen = picture(&s);
                if s.undo_len() != steps + 1 {
                    wrong.push(format!("{what}: {} steps", s.undo_len() - steps));
                }
                s.undo();
                let left = differences(&picture(&s), &before);
                if !left.is_empty() {
                    wrong.push(format!("{what} undone: {left:#?}"));
                }
                s.redo();
                let left = differences(&picture(&s), &chosen);
                if !left.is_empty() {
                    wrong.push(format!("{what} redone: {left:#?}"));
                }
                s.undo();
                let left = differences(&picture(&s), &before);
                if !left.is_empty() {
                    wrong.push(format!("{what} undone again: {left:#?}"));
                }
                act(&mut s);
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// Cells dragged between others go in whole or not at all, whatever lies
/// where they come from and go to.
#[test]
fn a_drag_between_cells_is_undone_whole() {
    let (mut wrong, mut gone, mut kept) = (Vec::new(), 0, 0);
    for kind in KINDS {
        for source in ["A1:B2", "C6:D7", "1:2", "C:D"] {
            for to in ["C7", "F2", "A9", "A1"] {
                for (axis, copy) in [(Axis::Rows, false), (Axis::Rows, true), (Axis::Cols, false)] {
                    let mut s = full(kind);
                    match source {
                        "1:2" => {
                            s.select_rows(0, false);
                            s.select_rows(1, true);
                        }
                        "C:D" => {
                            s.select_columns(2, false);
                            s.select_columns(3, true);
                        }
                        cells => select(&mut s, cells),
                    }
                    let mut to = at(to);
                    if source == "1:2" {
                        to.col = 0;
                    }
                    if source == "C:D" {
                        to.row = 0;
                    }
                    let (before, steps) = (picture(&s), s.undo_len());
                    let result = s.drop_as(to, DropAs::Insert { axis, copy });
                    let what = format!("{kind}: {source} to {to} {axis:?} {copy} {result:?}");
                    let after = picture(&s);
                    if s.undo_len() == steps {
                        let left = differences(&after, &before);
                        if !left.is_empty() {
                            wrong.push(format!("{what} refused: {left:#?}"));
                        }
                        kept += 1;
                        continue;
                    }
                    gone += 1;
                    if s.undo_len() != steps + 1 || result.is_err() {
                        wrong.push(format!("{what}: {} steps", s.undo_len() - steps));
                    }
                    for turn in ["undone", "redone", "undone again"] {
                        let wanted = if turn == "redone" {
                            s.redo();
                            &after
                        } else {
                            s.undo();
                            &before
                        };
                        let left = differences(&picture(&s), wanted);
                        if !left.is_empty() {
                            wrong.push(format!("{what} {turn}: {left:#?}"));
                        }
                    }
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{}:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(12)].join("\n")
    );
    assert!(gone > 100 && kept > 20, "{gone} {kept}");
}
