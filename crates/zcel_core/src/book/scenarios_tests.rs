//! Scenarios against what Excel 365 did with the same ones
//! (`tools/oracle/windows/make-scenarios.ps1`).

use super::*;
use crate::{Book, NumberFormat, SheetProtection};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn cells(s: &str) -> CellRange {
    let (a, b) = s.split_once(':').unwrap();
    CellRange::new(at(a), at(b))
}

fn scenario(name: &str, cells: &[(&str, &str)], comment: &str) -> Scenario {
    Scenario {
        name: name.to_owned(),
        cells: cells
            .iter()
            .map(|(c, v)| (at(c), (*v).to_owned()))
            .collect(),
        comment: comment.to_owned(),
        locked: true,
        ..Scenario::default()
    }
}

/// The model Excel was given: a price, a quantity and a rate, with their
/// total named.
fn model() -> (Book, SheetId) {
    let mut book = Book::new();
    let s = book.first_sheet();
    book.rename_sheet(s, "Model").unwrap();
    for (cell, input) in [
        ("B1", "10"),
        ("B2", "5"),
        ("B3", "10.00%"),
        ("B5", "=B1*B2*(1+B3)"),
        ("B6", "=B5/2"),
    ] {
        book.set_input(s, at(cell), input).unwrap();
    }
    book.set_format(
        s,
        CellRange::single(at("B5")),
        NumberFormat::new("#,##0.00"),
    );
    book.define_name("Price", None, "Model!$B$1").unwrap();
    book.define_name("loc", Some(s), "Model!$B$2").unwrap();
    book.define_name("Total", None, "Model!$B$5").unwrap();
    let mut all = Scenarios::default();
    for s in [
        scenario(
            "Best",
            &[("B1", "12"), ("B2", "8"), ("B3", "0.05")],
            "best case",
        ),
        scenario("Worst", &[("B1", "8"), ("B2", "3")], "worst case"),
        scenario("Text", &[("B2", "abc")], "line1"),
        scenario("Dates", &[("B2", "1/2/2024"), ("B3", "12%")], "x"),
        scenario("Kinds", &[("B3", "#N/A"), ("B1", ""), ("B2", "TRUE")], "y"),
        scenario("Typed", &[("B1", "$5.50"), ("B2", "1E3")], "z"),
    ] {
        all.put(None, s).unwrap();
    }
    book.set_scenarios(s, Some(all));
    (book, s)
}

/// The lines of `kind` in what Excel did.
fn excel(kind: &str) -> Vec<&'static str> {
    include_str!("../../tests/fixtures/scenarios.txt")
        .lines()
        .filter_map(|line| line.strip_prefix(kind)?.strip_prefix('\t'))
        .collect()
}

/// A cell's value and number format, as the fixture writes them.
fn held(book: &Book, sheet: SheetId, at: CellRef) -> String {
    let value = match book.get(sheet, at) {
        Some(CellValue::Number(n)) => crate::format_general(*n),
        Some(CellValue::Text(t)) => format!("\"{t}\""),
        Some(value) => value_as_input(value),
        None => String::new(),
    };
    let format = book.format_at(sheet, at).map_or("General", |f| f.code());
    format!("{value}\t{format}")
}

fn show(book: &mut Book, sheet: SheetId, index: usize) -> crate::BatchUndo {
    let edits = book.show_scenario_edits(sheet, index).unwrap();
    book.apply_batch(sheet, edits).unwrap()
}

#[test]
fn names_differ_by_more_than_case_and_cells_are_1_to_32() {
    let mut all = Scenarios::default();
    let one = |name: &str| scenario(name, &[("A1", "1")], "");
    all.put(None, one("Best")).unwrap();
    assert_eq!(all.put(None, one("BEST")), Err(ScenarioError::NameTaken));
    assert_eq!(all.put(None, one(" ")), Err(ScenarioError::NoName));
    let spaced = all.check_name(None, " best ");
    assert_eq!(spaced, Err(ScenarioError::NameTaken));
    all.put(Some(0), one("best")).unwrap();
    let none = scenario("None", &[], "");
    assert_eq!(all.put(None, none), Err(ScenarioError::NoCells));
    let formula = scenario("F", &[("A1", "=B1")], "");
    assert_eq!(all.put(None, formula), Err(ScenarioError::Formula));
    let many = |n: u32| Scenario {
        name: "Many".into(),
        cells: (0..n)
            .map(|row| (CellRef::new(row, 0), String::new()))
            .collect(),
        ..Scenario::default()
    };
    assert_eq!(all.put(None, many(33)), Err(ScenarioError::TooManyCells));
    all.put(None, many(32)).unwrap();
    assert_eq!(all.list.len(), 2);
    assert_eq!(all.current, Some(1));
    all.shown = Some(1);
    all.remove(0);
    assert_eq!((all.current, all.shown), (Some(0), Some(0)));
    all.remove(0);
    assert_eq!((all.current, all.shown), (None, None));
}

#[test]
fn showing_types_the_values_as_one_step() {
    let (mut book, s) = model();
    let undo = show(&mut book, s, 3);
    assert_eq!(book.display(s, at("B2")).as_deref(), Some("1/2/2024"));
    assert_eq!(book.get(s, at("B3")), Some(&CellValue::Number(0.12)));
    assert_eq!(book.scenarios(s).unwrap().shown, Some(3));
    book.undo_batch(undo);
    assert_eq!(book.input(s, at("B2")).as_deref(), Some("5"));
    assert_eq!(book.display(s, at("B2")).as_deref(), Some("5"));
    assert_eq!(book.scenarios(s).unwrap().shown, None);

    // Over a formula.
    let mut all = Scenarios::default();
    all.put(None, scenario("Over", &[("B5", "7")], "")).unwrap();
    book.set_scenarios(s, Some(all));
    show(&mut book, s, 0);
    assert_eq!(book.input(s, at("B5")).as_deref(), Some("7"));
}

#[test]
fn shown_cells_are_excels() {
    let (book, s) = model();
    let mut ours = Vec::new();
    for (i, scenario) in book.scenarios(s).unwrap().list.iter().enumerate() {
        let mut book = book.clone();
        show(&mut book, s, i);
        for cell in ["B1", "B2", "B3"] {
            let held = held(&book, s, at(cell));
            ours.push(format!("{}\t{cell}\t{held}", scenario.name));
        }
    }
    assert_eq!(ours, excel("show"));
}

/// Cells that cannot be typed into keep what they hold, and a scenario
/// of no other cells is refused, as Excel does with both.
#[test]
fn showing_leaves_cells_that_cannot_be_typed_into() {
    let mut book = Book::new();
    let s = book.first_sheet();
    for (cell, input) in [
        ("A1", "1"),
        ("D1", "=SEQUENCE(3)"),
        ("F1", "h"),
        ("F2", "1"),
    ] {
        book.set_input(s, at(cell), input).unwrap();
    }
    book.merge(s, cells("A1:B1")).unwrap();
    let (table, _) = book.plan_table(s, cells("F1:F2"), true).unwrap();
    book.add_table(table).unwrap();
    let set = |book: &mut Book, cells: &[(&str, &str)]| {
        let mut all = Scenarios::default();
        all.put(None, scenario("S", cells, "")).unwrap();
        book.set_scenarios(s, Some(all));
    };
    let refused = |book: &Book| match book.show_scenario_edits(s, 0) {
        Err(ScenarioError::NotShown(why)) => why,
        other => panic!("{other:?}"),
    };
    for merged in ["A1", "B1"] {
        set(&mut book, &[(merged, "5")]);
        assert_eq!(refused(&book), "We can't do that to a merged cell.");
    }
    for array in [&[("D2", "5")][..], &[("D1", "4"), ("D2", "5")]] {
        set(&mut book, array);
        assert_eq!(refused(&book), "You can't change part of an array.");
    }
    set(&mut book, &[("F1", "new")]);
    assert!(refused(&book).contains("header or total row"));

    let some = [
        ("H1", "5"),
        ("B1", "6"),
        ("D2", "7"),
        ("F1", "8"),
        ("F2", "9"),
    ];
    set(&mut book, &some);
    show(&mut book, s, 0);
    let held = ["H1", "A1", "B1", "D1", "D2", "F1", "F2"];
    let held = held.map(|c| book.display(s, at(c)).unwrap_or_default());
    assert_eq!(held, ["5", "1", "", "1", "2", "h", "9"]);
    // The report says what the scenario gives them all the same.
    let report = book.scenario_summary(s, &[cells("D3:D3")]).unwrap();
    let column = ["E6", "E7", "E8", "E9", "E10", "E12"];
    let column = column.map(|c| book.display(report, at(c)).unwrap_or_default());
    assert_eq!(column, ["5", "6", "7", "8", "9", "3"]);

    // An array's first cell alone takes a value.
    set(&mut book, &[("D1", "4")]);
    show(&mut book, s, 0);
    assert_eq!(book.display(s, at("D1")).as_deref(), Some("4"));
}

#[test]
fn a_report_has_the_first_251_scenarios() {
    let mut book = Book::new();
    let s = book.first_sheet();
    let list = (1..=260).map(|n| scenario(&format!("S{n}"), &[("A1", "1")], ""));
    let all = Scenarios {
        list: list.collect(),
        ..Scenarios::default()
    };
    book.set_scenarios(s, Some(all));
    let report = book.scenario_summary(s, &[]).unwrap();
    assert_eq!(book.input(report, at("IU3")).as_deref(), Some("S251"));
    assert_eq!(book.input(report, at("IV3")), None);
}

#[test]
fn a_formula_typed_as_a_value_keeps_its_result() {
    let (book, s) = model();
    assert_eq!(book.typed_scenario_value(s, "=B1*3").as_deref(), Some("30"));
    assert_eq!(book.typed_scenario_value(s, "12%").as_deref(), Some("12%"));
    assert_eq!(book.typed_scenario_value(s, "=(").as_deref(), None);
    assert_eq!(book.scenario_value(s, at("B5")), "55");
    assert_eq!(book.scenario_value(s, at("Z9")), "");
}

#[test]
fn protection_keeps_locked_cells_and_hidden_scenarios() {
    let (mut book, s) = model();
    book.set_style(
        s,
        CellRange::single(at("B2")),
        StylePatch {
            unlocked: Some(true),
            ..StylePatch::default()
        },
    );
    let mut all = book.scenarios(s).unwrap().clone();
    all.list[1].hidden = true;
    book.set_scenarios(s, Some(all));
    assert!(!book.scenarios_protected(s));
    book.set_sheet_protection(s, Some(SheetProtection::default()));
    assert!(book.scenarios_protected(s));
    show(&mut book, s, 0);
    assert_eq!(book.input(s, at("B1")).as_deref(), Some("10"));
    assert_eq!(book.input(s, at("B2")).as_deref(), Some("8"));
    // The report works the locked cells too, and leaves the hidden out.
    let report = book.scenario_summary(s, &[]).unwrap();
    let names = ["D3", "E3", "F3", "G3", "J3"].map(|c| book.input(report, at(c)));
    let names = names.map(|n| n.map(|n| n.into_owned()).unwrap_or_default());
    assert_eq!(names, ["Current Values:", "Best", "Text", "Dates", ""]);
    assert_eq!(book.input(report, at("E6")).as_deref(), Some("12"));
}

#[test]
fn cells_follow_lines_and_leave_with_them() {
    let (mut book, s) = model();
    let cells = |book: &Book| -> Vec<String> {
        let list = &book.scenarios(s).unwrap().list;
        list.iter()
            .map(|s| {
                let cells = s.cells.iter().map(|(at, v)| format!("{at}={v}"));
                cells.collect::<Vec<_>>().join(" ")
            })
            .collect()
    };
    let before = cells(&book);
    book.edit_lines(s, LineEdit::insert(Axis::Rows, 1, 1))
        .unwrap();
    assert_eq!(cells(&book)[1], "B1=8 B3=3");
    let undo = book
        .edit_lines(s, LineEdit::delete(Axis::Rows, 2, 1))
        .unwrap();
    // A scenario whose cells all went stays, with none.
    assert_eq!(
        cells(&book)[..4],
        ["B1=12 B3=0.05", "B1=8", "", "B3=12%"][..]
    );
    book.undo_lines(undo);
    book.edit_lines(s, LineEdit::delete(Axis::Rows, 1, 1))
        .unwrap();
    assert_eq!(cells(&book), before);
}

#[test]
fn merged_names_that_are_taken_get_the_day() {
    let mut to = Scenarios::default();
    let from = [
        scenario("Best", &[("A1", "1")], ""),
        scenario("New", &[("A2", "2")], ""),
    ];
    for _ in 0..3 {
        to.merge(&from[..], "12/23/2026");
    }
    let names: Vec<&str> = to.list.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Best",
            "New",
            "Best 12/23/2026",
            "New 12/23/2026",
            "Best 12/23/2026 1",
            "New 12/23/2026 1"
        ]
    );
}

/// Excel's report, cell for cell: what it holds and its number format.
#[test]
fn the_summary_has_excels_cells() {
    let (mut book, s) = model();
    let before = book.inputs_in(s, cells("A1:Z99")).len();
    let report = book.scenario_summary(s, &[cells("B5:B6")]).unwrap();
    assert_eq!(book.sheet_name(report), "Scenario Summary");
    assert_eq!(book.sheet_ids(), [report, s]);
    assert!(!book.show_gridlines(report));
    let ours: Vec<String> = (1..14)
        .flat_map(|row| (1..10).map(move |col| CellRef::new(row, col)))
        .filter_map(|at| {
            let style = book.style_at(report, at);
            let fill = match style.fill {
                Some(HEADING_FILL) => "800080",
                Some(_) => "C0C0C0",
                None => "",
            };
            let below = match style.borders.bottom.map(|b| b.style) {
                Some(BorderStyle::Thin) => "thin",
                Some(_) => "medium",
                None => "",
            };
            let value = held(&book, report, at);
            let looks = format!("{fill}\t{below}");
            (value != "\tGeneral" || looks != "\t").then(|| format!("{at}\t{value}\t{looks}"))
        })
        .collect();
    assert_eq!(ours, excel("cell"));
    let style = |c: &str| book.style_at(report, at(c));
    assert_eq!(style("H3").h_align, HAlign::Right);
    assert!(style("C6").bold && !style("D6").bold);
    assert_eq!(style("B5").font_color, Some(NAVY));
    // Its groups: the comments (hidden) and each block's rows.
    let levels: Vec<u8> = (0..14)
        .map(|r| book.outline_level(report, Axis::Rows, r))
        .collect();
    assert_eq!(levels, [0, 0, 0, 1, 0, 1, 1, 1, 0, 1, 1, 0, 0, 0]);
    assert!(book.is_row_hidden(report, 3));
    assert_eq!(book.outline_level(report, Axis::Cols, 3), 1);
    assert_eq!(book.outline_level(report, Axis::Cols, 10), 0);
    // The model is as it was; a second report has a number.
    assert_eq!(book.inputs_in(s, cells("A1:Z99")).len(), before);
    assert_eq!(book.input(s, at("B1")).as_deref(), Some("10"));
    let second = book.scenario_summary(s, &[]).unwrap();
    assert_eq!(book.sheet_name(second), "Scenario Summary 2");
    assert_eq!(book.sheet_ids(), [report, second, s]);
    // Without result cells the heading stays, and the notes follow it.
    assert_eq!(
        book.input(second, at("B9")).as_deref(),
        Some("Result Cells:")
    );
    assert_eq!(book.input(second, at("B10")).as_deref(), Some(NOTES[0]));
}

#[test]
fn a_report_has_at_most_32_result_cells_and_needs_a_scenario() {
    let (mut book, s) = model();
    let wide = [cells("A1:A33")];
    let refused = book.scenario_summary(s, &wide);
    assert_eq!(refused, Err(ScenarioError::TooManyResults));
    book.set_scenarios(s, None);
    let refused = book.scenario_summary(s, &[]);
    assert_eq!(refused, Err(ScenarioError::NoScenarios));
    assert_eq!(book.sheet_ids().len(), 1);
}
