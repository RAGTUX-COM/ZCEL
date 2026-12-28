//! A rule given other cells, as the Rules Manager's "Applies to" does,
//! saved and read again. Excel read both files on 2026-12-28 with the
//! ranges and the formula asserted here.

use zcel_core::{Book, CellRange, CellRef, Color, ConditionalRule, Rule, StylePatch};

fn at(a1: &str) -> CellRef {
    a1.parse().unwrap()
}

#[test]
fn a_rules_new_cells_and_its_formula_are_saved() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (cell, input) in [("C2", "5"), ("D3", "5"), ("D4", "1"), ("F9", "7")] {
        book.set_input(sheet, at(cell), input).unwrap();
    }
    let format = StylePatch {
        fill: Some(Some(Color::rgb(0xFF0000))),
        ..StylePatch::default()
    };
    let formula = Rule::Expression("C2>3".into());
    let column = CellRange::new(at("C2"), at("C6"));
    let mut rule = ConditionalRule::new(vec![column], formula, format);
    rule.apply_to(vec![
        CellRange::new(at("D3"), at("D6")),
        CellRange::single(at("F9")),
    ]);
    assert_eq!(rule.rule, Rule::Expression("D3>3".into()));
    book.add_conditional_rule(sheet, rule.clone()).unwrap();

    let dir = tempfile::tempdir().unwrap();
    for name in ["ranges.xlsx", "ranges.xlsb"] {
        let path = dir.path().join(name);
        zcel_io::save(&book, sheet, &path).unwrap();
        let again = zcel_io::load(&path).unwrap().book;
        let read = again.conditional_rules(again.first_sheet());
        assert_eq!(read.len(), 1, "{name}");
        assert_eq!(read[0].ranges, rule.ranges, "{name}");
        assert_eq!(read[0].rule, rule.rule, "{name}");
    }
}
