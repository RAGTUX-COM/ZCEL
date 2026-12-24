//! Sorting by a custom list, a font or fill colour, a conditional
//! format's icon, and from left to right, against Excel:
//! `zcel_core/tests/oracle/sort-keys.txt` holds where `Sort.Apply` put
//! the cells in each case (see `tools/oracle/windows/sort-keys.ps1`), and
//! the same sort in zcel must put them there.

use zcel_core::conditional::{IconSet, IconStyle, Rule};
use zcel_core::{Book, CellRange, CellRef, Color, ConditionalRule, IconLook, SortKey, StylePatch};

use super::GridState;

/// The key a case names (`list=a,b desc`, `font=FF0000 top`, …) on the
/// column or row `line`.
fn key(text: &str, line: u32) -> SortKey {
    let (what, order) = text.split_once(' ').unwrap();
    let key = match order {
        "asc" | "top" => SortKey::ascending(line),
        "desc" | "bottom" => SortKey::descending(line),
        other => panic!("order {other}"),
    };
    let (kind, value) = what.split_once('=').unwrap_or((what, ""));
    let color = || Color::from_hex(value).unwrap();
    match kind {
        "values" => key,
        "list" => {
            let list: Vec<String> = value.split(',').map(str::to_owned).collect();
            key.by_list(&list)
        }
        "fill" => key.by_color(color()),
        "font" => key.by_font_color(color()),
        "icon" => key.by_icon(IconLook {
            style: IconStyle::Arrows3,
            index: value.parse::<usize>().unwrap() - 1,
        }),
        other => panic!("key {other}"),
    }
}

#[test]
fn sorts_by_lists_colours_icons_and_across_put_cells_where_excel_does() {
    let text = include_str!("../../../zcel_core/tests/oracle/sort-keys.txt");
    let mut wrong = Vec::new();
    let mut cases = 0;
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        cases += 1;
        let (case, expected) = line.split_once(" => ").unwrap();
        let parts: Vec<&str> = case.split(" | ").collect();
        let (across, keys, values, marks) = (parts[0] == "cols", parts[1], parts[2], parts[3]);
        let values: Vec<&str> = values.split(' ').collect();
        let n = values.len() as u32;
        // The values down column A (or along row 1), their places beside.
        let cell = |i: u32, second: u32| match across {
            true => CellRef::new(second, i),
            false => CellRef::new(i, second),
        };
        let mut s = GridState::new(Book::new());
        let sheet = s.sheet();
        for (i, value) in values.iter().enumerate() {
            let i = i as u32;
            if *value != "_" {
                s.set_cell(cell(i, 0), value).unwrap();
            }
            s.set_cell(cell(i, 1), &(i + 1).to_string()).unwrap();
        }
        for mark in marks.split(' ').filter(|m| *m != "-") {
            let (at, hex) = mark.split_once(':').unwrap();
            let color = Color::from_hex(hex);
            let patch = if keys.contains("fill=") {
                StylePatch {
                    fill: Some(color),
                    ..StylePatch::default()
                }
            } else {
                StylePatch {
                    font_color: Some(color),
                    ..StylePatch::default()
                }
            };
            let at = cell(at.parse::<u32>().unwrap() - 1, 0);
            s.book.set_style(sheet, CellRange::single(at), patch);
        }
        let key_line = CellRange::new(cell(0, 0), cell(n - 1, 0));
        if keys.contains("icon=") {
            let set = Rule::IconSet(IconSet::new(IconStyle::Arrows3));
            s.book
                .add_conditional_rule(
                    sheet,
                    ConditionalRule::new(vec![key_line], set, StylePatch::default()),
                )
                .unwrap();
        }
        let keys: Vec<SortKey> = keys.split(" ; ").map(|k| key(k, 0)).collect();
        let range = CellRange::new(cell(0, 0), cell(n - 1, 1));
        let places = |s: &GridState| -> String {
            let place = |i| s.display(cell(i, 1)).unwrap_or_default();
            (0..n).map(place).collect::<Vec<_>>().join(" ")
        };
        let before = places(&s);
        if across {
            s.sort_left_to_right(range, keys).unwrap();
        } else {
            s.sort_with_keys(range, false, keys).unwrap();
        }
        let got = places(&s);
        if got != expected {
            wrong.push(format!("{case}\n   {got}\n   for {expected}"));
        }
        // One step either way.
        s.undo();
        assert_eq!(places(&s), before, "{case}, undone");
        s.redo();
        assert_eq!(places(&s), got, "{case}, redone");
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(cases, 24);
}

/// A sort from left to right takes each column as a copy and paste
/// would, as Excel does: `=A1` in every column of row 3 reads the cell
/// that far to the left of where it lands, and a fill goes with its
/// column. Asked of Excel with the same cells (3 1 b 2 _ a in row 1).
#[test]
fn a_sort_from_left_to_right_moves_formats_and_rewrites_formulas_as_a_copy() {
    let mut s = GridState::new(Book::new());
    let sheet = s.sheet();
    for (col, value) in ["3", "1", "b", "2", "", "a"].into_iter().enumerate() {
        let col = col as u32;
        if !value.is_empty() {
            s.set_cell(CellRef::new(0, col), value).unwrap();
        }
        s.set_cell(CellRef::new(1, col), &format!("c{}", col + 1))
            .unwrap();
        s.set_cell(CellRef::new(2, col), "=A1").unwrap();
    }
    let red = StylePatch {
        fill: Some(Color::from_hex("FF0000")),
        ..StylePatch::default()
    };
    let b2 = CellRange::single(CellRef::new(1, 1));
    s.book.set_style(sheet, b2, red);
    s.select(CellRef::new(0, 2), false);
    let range = CellRange::new(CellRef::new(0, 0), CellRef::new(2, 5));
    s.sort_left_to_right(range, vec![SortKey::ascending(0)])
        .unwrap();
    let row = |s: &GridState, row: u32| -> Vec<String> {
        let input = |col| {
            s.input(CellRef::new(row, col))
                .unwrap_or_default()
                .into_owned()
        };
        (0..6).map(input).collect()
    };
    assert_eq!(row(&s, 0), ["1", "2", "3", "a", "b", ""]);
    assert_eq!(row(&s, 1), ["c2", "c4", "c1", "c6", "c3", "c5"]);
    assert_eq!(
        row(&s, 2),
        ["=#REF!", "=#REF!", "=C1", "=#REF!", "=C1", "=B1"]
    );
    let filled = |s: &GridState, col| s.book.style_at(sheet, CellRef::new(1, col)).fill.is_some();
    assert!(filled(&s, 0) && !filled(&s, 1));
    // The selection stays, and one undo puts everything back.
    assert_eq!(s.active(), CellRef::new(0, 2));
    s.undo();
    assert_eq!(row(&s, 0), ["3", "1", "b", "2", "", "a"]);
    assert_eq!(row(&s, 2), ["=A1"; 6]);
    assert!(filled(&s, 1) && !filled(&s, 0));
}

/// What cannot be sorted from left to right says so and changes nothing.
#[test]
fn a_sort_from_left_to_right_refuses_tables_and_merged_cells() {
    let mut s = GridState::new(Book::new());
    for (col, value) in ["b", "a"].into_iter().enumerate() {
        s.set_cell(CellRef::new(0, col as u32), value).unwrap();
        s.set_cell(CellRef::new(1, col as u32), "1").unwrap();
    }
    let range = CellRange::new(CellRef::new(0, 0), CellRef::new(1, 1));
    s.select(CellRef::new(1, 0), false);
    s.select(CellRef::new(1, 1), true);
    s.merge_cells(super::MergeKind::Merge).unwrap();
    let keys = || vec![SortKey::ascending(0)];
    assert!(s.sort_left_to_right(range, keys()).is_err());
    assert_eq!(s.input(CellRef::new(0, 0)).as_deref(), Some("b"));
    // A key that names a row outside the range.
    s.undo();
    assert!(
        s.sort_left_to_right(range, vec![SortKey::ascending(5)])
            .is_err()
    );
    assert!(s.sort_left_to_right(range, keys()).is_ok());
    assert_eq!(s.input(CellRef::new(0, 0)).as_deref(), Some("a"));
}

/// As Excel sorted the same cells: a table beside them does not grow,
/// validation and sparklines stay with their places, Shift+F8's mode does
/// not matter, and an array over several columns is not taken apart.
#[test]
fn a_sort_from_left_to_right_leaves_what_excel_leaves() {
    use zcel_core::{DataValidation, SparklineKind, ValidationKind};
    let at = |s: &str| s.parse::<CellRef>().unwrap();
    let filled = || {
        let mut s = GridState::new(Book::new());
        for (col, value) in ["4", "3", "2", "1"].into_iter().enumerate() {
            s.set_cell(CellRef::new(0, col as u32), value).unwrap();
        }
        s
    };
    let row = |s: &GridState| -> Vec<String> {
        let shown = |col| s.display(CellRef::new(0, col)).unwrap_or_default();
        (0..4).map(shown).collect()
    };
    let range = |end: &str| CellRange::new(at("A1"), at(end));
    let keys = || vec![SortKey::ascending(0)];

    let mut s = filled();
    let sheet = s.sheet();
    for (cell, value) in [("E1", "H"), ("E2", "1"), ("E3", "1")] {
        s.set_cell(at(cell), value).unwrap();
    }
    s.insert_table(CellRange::new(at("E1"), at("E3")), true)
        .unwrap();
    s.select(at("B2"), false);
    s.set_validation(DataValidation {
        formula1: "1".into(),
        formula2: "5".into(),
        ..DataValidation::new(ValidationKind::WholeNumber)
    })
    .unwrap();
    s.select(at("A1"), false);
    s.select(at("A2"), true);
    s.insert_sparklines(SparklineKind::Line).unwrap();
    s.select(at("A1"), false);
    s.toggle_adding();
    s.sort_left_to_right(range("D3"), keys()).unwrap();
    assert_eq!(row(&s), ["1", "2", "3", "4"]);
    let table = s.book.tables()[0].range;
    assert_eq!(table, CellRange::new(at("E1"), at("E3")));
    assert!(s.book.validation_at(sheet, at("B2")).is_some());
    assert!(s.book.validation_at(sheet, at("C2")).is_none());
    assert!(s.book.sparkline_group_at(sheet, at("A3")).is_some());
    assert!(s.book.sparkline_group_at(sheet, at("D3")).is_none());
    s.undo();
    assert_eq!(row(&s), ["4", "3", "2", "1"], "one step");

    let mut s = filled();
    s.select(at("A2"), false);
    s.select(at("B2"), true);
    s.type_text("=A1:B1*2");
    s.confirm_array();
    assert!(s.sort_left_to_right(range("D2"), keys()).is_err());
    assert_eq!(row(&s), ["4", "3", "2", "1"]);

    // Nor does F8's mode, here or where a table is given headings.
    let mut s = filled();
    s.toggle_extending();
    s.sort_left_to_right(range("D1"), keys()).unwrap();
    assert_eq!(row(&s), ["1", "2", "3", "4"]);
    assert!(s.extending_selection());
    let mut s = filled();
    s.select(at("F9"), false);
    s.toggle_extending();
    s.insert_table(range("D1"), false).unwrap();
    let moved = s.display(at("A2"));
    assert_eq!(moved.as_deref(), Some("4"));
    assert_eq!(s.book.tables()[0].range, range("D2"));

    // More columns than there are undo steps are one step too.
    let mut s = GridState::new(Book::new());
    for col in 0..150 {
        s.set_cell(CellRef::new(0, col), &(150 - col).to_string())
            .unwrap();
    }
    let all = CellRange::new(at("A1"), CellRef::new(0, 149));
    s.sort_left_to_right(all, keys()).unwrap();
    assert_eq!(row(&s), ["1", "2", "3", "4"]);
    s.undo();
    assert_eq!(row(&s), ["150", "149", "148", "147"]);
    assert_eq!(s.display(CellRef::new(0, 149)).as_deref(), Some("1"));
}
