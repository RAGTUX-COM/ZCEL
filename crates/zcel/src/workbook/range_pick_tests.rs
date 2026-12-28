//! Every box of a dialog that takes a reference, tried the same way: cells
//! are picked for it with the mouse and the arrows, on its sheet and on
//! another, in A1 and in R1C1, its `$` signs go round, and the dialog folds
//! away to it and comes back.

use gpui::accesskit::Role;
use gpui::{Entity, TestAppContext, VisualTestContext, px};
use zcel_core::{Book, DataValidation, RefStyle, Rule, StylePatch, ValidationKind};

use super::range_pick::pick;
use super::{Workbook, key_bindings};
use crate::state::GridState;
use crate::workbook::a11y_shell::seen;

/// A step towards a dialog: an action, keys, a change to the sheet, or
/// something only the window does.
enum Open {
    Act(Box<dyn gpui::Action>),
    Press(&'static str),
    Grid(fn(&mut GridState)),
    Window(fn(&mut Workbook, &mut gpui::Window, &mut gpui::Context<Workbook>)),
}
use Open::{Act, Grid, Press, Window};

/// A dialog, the way to it, and its boxes in order, each with what the
/// cells C4 to C5 of the sheet are written as in it.
struct Case {
    name: &'static str,
    open: Vec<Open>,
    boxes: &'static [(&'static str, &'static str)],
}

fn act(action: impl gpui::Action) -> Open {
    Act(Box::new(action))
}

fn select(s: &mut GridState, from: &str, to: &str) {
    s.select(from.parse().unwrap(), false);
    s.select(to.parse().unwrap(), true);
}

fn rule(s: &mut GridState, rule: Rule) {
    select(s, "B2", "B6");
    s.add_conditional_rule(rule, StylePatch::default(), false)
        .unwrap();
}

fn validation(s: &mut GridState, kind: ValidationKind) {
    let mut v = DataValidation::new(kind);
    v.formula1 = "1".into();
    v.formula2 = "5".into();
    s.set_validation(v).unwrap();
}

/// A pivot table of the list, on its own sheet, which is then the one
/// shown.
fn pivot(s: &mut GridState) {
    s.create_pivot_table("Sheet1!$A$1:$C$6", Some("Sheet1!$H$10"))
        .unwrap();
    let index = s.active_pivot().unwrap();
    s.arrange_pivot(index, |p| {
        p.rows = vec![0];
        p.data = vec![zcel_core::DataField {
            field: 2,
            name: "Sum of Cost".to_owned(),
            ..Default::default()
        }];
    })
    .unwrap();
}

/// Every dialog with such a box. One made later belongs here too.
fn cases() -> Vec<Case> {
    use crate::workbook::*;
    const CELLS: &str = "$C$4:$C$5";
    const NAMED: &str = "Sheet1!$C$4:$C$5";
    const FORMULA: &str = "=$C$4:$C$5";
    const NAMED_FORMULA: &str = "=Sheet1!$C$4:$C$5";
    vec![
        Case {
            name: "Data Validation, a list",
            open: vec![
                Grid(|s| validation(s, ValidationKind::List)),
                act(validation::ValidateData),
            ],
            boxes: &[("Source", FORMULA)],
        },
        Case {
            name: "Data Validation, numbers",
            open: vec![
                Grid(|s| validation(s, ValidationKind::WholeNumber)),
                act(validation::ValidateData),
            ],
            boxes: &[("Minimum", "=C4:C5"), ("Maximum", "=C4:C5")],
        },
        Case {
            name: "Edit Formatting Rule, a formula",
            open: vec![
                Grid(|s| rule(s, Rule::Expression("$B2>3".into()))),
                act(conditional::ManageRules),
                Press("alt-e"),
            ],
            boxes: &[("Format values where this formula is true", FORMULA)],
        },
        Case {
            name: "Edit Formatting Rule, a value",
            open: vec![
                Grid(|s| {
                    rule(
                        s,
                        Rule::CellIs {
                            op: zcel_core::Comparison::Between,
                            value: "1".into(),
                            second: Some("5".into()),
                        },
                    );
                }),
                act(conditional::ManageRules),
                Press("alt-e"),
            ],
            boxes: &[("Value", FORMULA), ("Second value", FORMULA)],
        },
        Case {
            name: "Rules Manager",
            open: vec![
                Grid(|s| rule(s, Rule::Duplicates { unique: false })),
                act(conditional::ManageRules),
            ],
            boxes: &[("Applies to", FORMULA)],
        },
        Case {
            name: "New Formatting Rule, icons",
            open: vec![act(conditional::MoreIconSetRules)],
            boxes: &[("Value 1", FORMULA), ("Value 2", FORMULA)],
        },
        Case {
            name: "New Name",
            open: vec![act(names::NameManager), Press("alt-n")],
            boxes: &[("Refers to", NAMED_FORMULA)],
        },
        Case {
            name: "Page Setup",
            open: vec![act(print::PageSetupOn {
                page: print::Tab::Sheet,
            })],
            boxes: &[
                ("Print area", CELLS),
                ("Rows to repeat at top", "$4:$5"),
                ("Columns to repeat at left", "$C:$C"),
            ],
        },
        Case {
            name: "PivotTable from table or range",
            open: vec![act(pivots::InsertPivotTable), Press("alt-e")],
            boxes: &[("Table/Range", NAMED), ("Location", NAMED)],
        },
        Case {
            name: "Move PivotTable",
            open: vec![Grid(pivot), act(pivot_manage::MovePivot)],
            boxes: &[("Location", NAMED)],
        },
        Case {
            name: "Change PivotTable Data Source",
            open: vec![Grid(pivot), act(pivot_manage::ChangePivotSource)],
            boxes: &[("Table/Range", NAMED)],
        },
        Case {
            name: "Goal Seek",
            open: vec![act(what_if::GoalSeek)],
            boxes: &[("Set cell", CELLS), ("By changing cell", CELLS)],
        },
        Case {
            name: "Data Table",
            open: vec![act(what_if::DataTable)],
            boxes: &[("Row input cell", CELLS), ("Column input cell", CELLS)],
        },
        Case {
            name: "Add Scenario",
            open: vec![act(scenarios::ScenarioManager), Press("alt-a")],
            boxes: &[("Changing cells", CELLS)],
        },
        Case {
            name: "Scenario Summary",
            open: vec![
                act(scenarios::ScenarioManager),
                Press("alt-a a enter 1 enter alt-u"),
            ],
            boxes: &[("Result cells", CELLS)],
        },
        Case {
            name: "Solver Parameters",
            open: vec![act(solver::OpenSolver)],
            boxes: &[
                ("Set Objective", CELLS),
                ("By Changing Variable Cells", CELLS),
            ],
        },
        Case {
            name: "Add Constraint",
            open: vec![act(solver::OpenSolver), Press("alt-a")],
            boxes: &[("Cell Reference", CELLS), ("Constraint", CELLS)],
        },
        Case {
            name: "Load/Save Model",
            open: vec![act(solver::OpenSolver), Press("alt-l")],
            boxes: &[("Model cells", CELLS)],
        },
        Case {
            name: "Advanced Filter",
            open: vec![act(advanced_filter::AdvancedFilterDialog), Press("alt-o")],
            boxes: &[
                ("List range", CELLS),
                ("Criteria range", NAMED),
                ("Copy to", NAMED),
            ],
        },
        Case {
            name: "Consolidate",
            open: vec![act(consolidate::ConsolidateDialog)],
            boxes: &[("Reference", CELLS)],
        },
        Case {
            name: "Convert Text to Columns",
            open: vec![
                Grid(|s| select(s, "A2", "A6")),
                act(text_to_columns::TextToColumnsWizard),
                Press("alt-n alt-n"),
            ],
            boxes: &[("Destination", FORMULA)],
        },
        Case {
            name: "Create Forecast Worksheet",
            open: vec![
                Grid(|s| select(s, "B1", "C6")),
                act(forecast_sheet::ForecastSheetDialog),
            ],
            boxes: &[("Timeline Range", CELLS), ("Values Range", CELLS)],
        },
        Case {
            name: "Custom Lists",
            open: vec![act(custom_lists::EditCustomLists)],
            boxes: &[("Import list from cells", CELLS)],
        },
        Case {
            name: "Anova: Single Factor",
            open: vec![act(toolpak::DataAnalysis), Press("enter")],
            boxes: &[("Input Range", CELLS), ("Output Range", CELLS)],
        },
        Case {
            name: "Create Table",
            open: vec![act(tables::InsertTable)],
            boxes: &[("Where is the data for your table?", CELLS)],
        },
        Case {
            name: "Sparkline Options",
            open: vec![
                Grid(|s| {
                    select(s, "B2", "C3");
                    s.insert_sparklines(zcel_core::SparklineKind::Line).unwrap();
                    s.select("D2".parse().unwrap(), false);
                }),
                act(sparkline_dialog::SparklineOptions),
            ],
            boxes: &[("Date range", CELLS)],
        },
        Case {
            name: "Edit Sparklines",
            open: vec![
                Grid(|s| {
                    select(s, "B2", "C3");
                    s.insert_sparklines(zcel_core::SparklineKind::Line).unwrap();
                    s.select("D2".parse().unwrap(), false);
                }),
                act(sparkline_edit::EditSparklineData),
            ],
            boxes: &[("Data Range", "C4:C5"), ("Location Range", CELLS)],
        },
        Case {
            name: "Add Watch",
            open: vec![Window(|wb, window, cx| wb.open_add_watch(window, cx))],
            boxes: &[(
                "Select the cells that you would like to watch the value of",
                NAMED_FORMULA,
            )],
        },
        Case {
            name: "New Range",
            open: vec![act(edit_ranges::AllowEditRanges), Press("alt-n")],
            boxes: &[("Refers to cells", FORMULA)],
        },
        Case {
            name: "Function Arguments",
            open: vec![act(function_dialogs::InsertNamedFunction { name: "SUM" })],
            boxes: &[("Number1", "C4:C5"), ("Number2", "C4:C5")],
        },
        Case {
            name: "Edit Chart",
            open: vec![
                Grid(|s| {
                    select(s, "B1", "B6");
                    s.insert_chart(zcel_core::chart::ChartType::Column).unwrap();
                }),
                act(charts::EditChart),
            ],
            boxes: &[
                ("Series 1 name", NAMED_FORMULA),
                ("Series 1 categories", NAMED_FORMULA),
                ("Series 1 values", NAMED_FORMULA),
            ],
        },
    ]
}

fn open(
    cx: &mut TestAppContext,
    style: RefStyle,
    steps: Vec<Open>,
) -> (Entity<Workbook>, &mut VisualTestContext) {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let other = book.add_sheet(Some("Other"), None).unwrap();
    for (col, texts) in [
        ["Item", "x", "y", "x", "y", "x"],
        ["Size", "1", "2", "3", "4", "5"],
        ["Cost", "5", "3", "8", "2", "9"],
    ]
    .iter()
    .enumerate()
    {
        for (row, text) in texts.iter().enumerate() {
            let at = zcel_core::CellRef::new(row as u32, col as u32);
            book.set_input(sheet, at, text).unwrap();
            book.set_input(other, at, text).unwrap();
        }
    }
    book.set_reference_style(style);
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
    vcx.simulate_resize(gpui::size(px(1400.), px(1000.)));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    for step in steps {
        match step {
            Act(action) => vcx.update(|window, cx| window.dispatch_action(action, cx)),
            Press(keys) => vcx.simulate_keystrokes(keys),
            Grid(change) => wb.update(vcx, |wb, cx| wb.update(cx, change)),
            Window(run) => wb.update_in(vcx, run),
        }
        vcx.run_until_parked();
    }
    (wb, vcx)
}

const FOLD: &str = "Collapse Dialog: ";
const UNFOLD: &str = "Expand Dialog: ";

/// The boxes of the last frame that take cells, by name.
fn boxes() -> Vec<String> {
    let frame = seen::last_frame();
    let folds = frame.iter().filter(|n| n.role == Role::Button);
    folds
        .filter_map(|n| n.label.strip_prefix(FOLD).map(str::to_owned))
        .collect()
}

/// What the `nth` field with the name `label` holds.
fn value(label: &str, nth: usize) -> String {
    let frame = seen::last_frame();
    let mut fields = frame
        .iter()
        .filter(|n| n.role == Role::TextInput && n.label == label);
    let field = fields.nth(nth).and_then(|n| n.value.clone());
    field.map_or_else(String::new, |v| v.to_string())
}

/// Presses the `nth` button with the name `label`.
fn button(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, label: &str, nth: usize) {
    let presses = seen::presses().into_iter().filter(|(l, _)| l == label);
    let press = presses.map(|(_, press)| press).nth(nth).expect(label);
    wb.update_in(vcx, |wb, window, cx| press(wb, window, cx));
    vcx.run_until_parked();
}

fn keys(vcx: &mut VisualTestContext, keys: &str) {
    vcx.simulate_keystrokes(keys);
    vcx.run_until_parked();
}

fn dialogs() -> Vec<String> {
    let frame = seen::last_frame();
    let dialogs = frame.iter().filter(|n| n.role == Role::Dialog);
    dialogs.map(|n| n.label.to_string()).collect()
}

/// Whether a box takes the cells pressed now.
fn try_takes(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Result<(), String> {
    match wb.read_with(vcx, |wb, _| wb.range_pick.takes_cells()) {
        true => Ok(()),
        false => Err(format!("it takes no cells, with {:?} open", dialogs())),
    }
}

fn try_pick(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, range: &str) -> Result<(), String> {
    try_takes(wb, vcx)?;
    pick(wb, vcx, range);
    Ok(())
}

/// Tries the `nth` box named `label` of the dialog open, which writes the
/// cells C4 to C5 as `picked`; what goes wrong is said.
fn try_box(
    wb: &Entity<Workbook>,
    vcx: &mut VisualTestContext,
    label: &str,
    nth: usize,
    a1: &str,
) -> Result<(), String> {
    let picked = &*wb.read_with(vcx, |wb, _| wb.state.shown_reference(a1));
    // Whole rows and columns come back to the same text sooner, and an
    // arrow along them changes nothing.
    let lines = ["$4:$5", "$C:$C"].contains(&a1);
    let same = |what: &str, want: &str| match value(label, nth) {
        is if is == want => Ok(()),
        is => Err(format!("{what} gives {is:?}, not {want:?}")),
    };
    let open = dialogs();
    // Entered as a screen reader does it, and emptied.
    let empty = |vcx: &mut VisualTestContext| {
        let mut sets = seen::sets()
            .into_iter()
            .filter(|(_, n, _)| n.label == label);
        let (.., set) = sets.nth(nth).ok_or("it takes no text")?;
        wb.update_in(vcx, |wb, window, cx| set(wb, "", window, cx));
        vcx.run_until_parked();
        Ok::<(), String>(())
    };
    empty(vcx)?;
    try_pick(wb, vcx, "C4:C5")?;
    same("a drag", picked)?;
    keys(vcx, "f4");
    let turned = value(label, nth);
    if turned == picked {
        return Err("F4 changes nothing".into());
    }
    keys(vcx, "f4 f4 f4");
    if !lines {
        same("F4 four times", picked)?;
    }

    // The arrows go on from there, until F2 gives them to the caret.
    try_pick(wb, vcx, "C4")?;
    let one = value(label, nth);
    keys(vcx, "down");
    let down = value(label, nth);
    try_pick(wb, vcx, "C5")?;
    same("Down", &value(label, nth))?;
    if !lines && (down == one || down != value(label, nth)) {
        return Err(format!("Down from {one:?} gives {down:?}"));
    }
    try_pick(wb, vcx, "C4")?;
    keys(vcx, "shift-down");
    same("Shift and Down", picked)?;
    keys(vcx, "f2 left left");
    same("the caret moved", picked)?;
    keys(vcx, "f2");

    // Another sheet's cells come with its name, and the dialog comes back
    // to its own sheet.
    let home = wb.read_with(vcx, |wb, _| wb.state.sheet());
    try_takes(wb, vcx)?;
    wb.update_in(vcx, |wb, window, cx| {
        let other = wb.state.book.sheet_by_name("Other").unwrap();
        assert!(wb.pick_sheet(other, window, cx));
    });
    vcx.run_until_parked();
    try_pick(wb, vcx, "B2")?;
    keys(vcx, "enter");
    let there = value(label, nth);
    if !there.contains("Other!") {
        return Err(format!("a cell of another sheet gives {there:?}"));
    }
    if wb.read_with(vcx, |wb, _| wb.state.sheet()) != home {
        return Err("the dialog's sheet is not shown again".into());
    }
    if dialogs() != open {
        return Err(format!("the dialogs open are {:?}", dialogs()));
    }

    // Folded away it is the box alone, under the dialog's title; Escape
    // brings the dialog back with the box as it was.
    let nth_fold = boxes().iter().take_while(|l| *l != label).count();
    let same_name = boxes().iter().filter(|l| *l == label).count();
    let at = if same_name > 1 { nth } else { 0 };
    assert!(nth_fold < boxes().len());
    button(wb, vcx, &format!("{FOLD}{label}"), at);
    let frame = seen::last_frame();
    let unfold = format!("{UNFOLD}{label}");
    if !frame.iter().any(|n| n.label == unfold.as_str()) || !boxes().is_empty() {
        return Err("it does not fold the dialog away".into());
    }
    if dialogs() != open[open.len() - 1..] && dialogs() != open[..1] {
        return Err(format!("folded, the dialog is {:?}", dialogs()));
    }
    try_pick(wb, vcx, "A1")?;
    if value(label, 0) == there {
        return Err("folded, it takes no cells".into());
    }
    keys(vcx, "escape");
    same("Escape", &there)?;
    empty(vcx)?;
    button(wb, vcx, &format!("{FOLD}{label}"), at);
    try_pick(wb, vcx, "C4:C5")?;
    button(wb, vcx, &unfold, 0);
    same("the button", picked)?;
    if dialogs() != open {
        return Err(format!("in the end the dialogs are {:?}", dialogs()));
    }
    Ok(())
}

#[gpui::test]
fn every_box_that_takes_a_reference_takes_cells_from_the_sheet(cx: &mut TestAppContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let mut faults = Vec::new();
    for style in [RefStyle::A1, RefStyle::R1C1] {
        for case in cases() {
            let name = format!("{} in {style:?}", case.name);
            let (wb, vcx) = open(cx, style, case.open);
            let found = boxes();
            let want: Vec<&str> = case.boxes.iter().map(|(label, _)| *label).collect();
            if found != want {
                faults.push(format!(
                    "{name}: its boxes are {found:?} in {:?}",
                    dialogs()
                ));
            }
            for (i, label) in found.iter().enumerate() {
                let Some((_, picked)) = case.boxes.get(i) else {
                    break;
                };
                let nth = found[..i].iter().filter(|l| *l == label).count();
                let start = value(label, nth);
                if style == RefStyle::R1C1 && start.contains('$') {
                    faults.push(format!("{name}, {label}: it starts as {start:?}"));
                }
                if let Err(fault) = try_box(&wb, vcx, label, nth, picked) {
                    faults.push(format!("{name}, {label}: {fault}"));
                }
            }
            vcx.update(|window, _| window.remove_window());
            vcx.run_until_parked();
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// Presses `cell` of the sheet with the mouse.
fn click(
    wb: &Entity<Workbook>,
    vcx: &mut VisualTestContext,
    cell: &str,
    modifiers: gpui::Modifiers,
) {
    let at = wb.read_with(vcx, |wb, _| {
        wb.cell_in_window(cell.parse().unwrap()) + gpui::point(px(5.), px(5.))
    });
    vcx.simulate_click(at, modifiers);
    vcx.run_until_parked();
}

/// The mouse reaches the sheet under the dialog and nothing else of the
/// window, and the sheet keeps its selection.
#[gpui::test]
fn the_mouse_picks_on_the_sheet_and_the_rest_of_the_window_waits(cx: &mut TestAppContext) {
    use gpui::Modifiers;
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let steps = vec![act(super::names::NameManager), Press("alt-n alt-r")];
    let (wb, vcx) = open(cx, RefStyle::A1, steps);
    click(&wb, vcx, "A20", Modifiers::none());
    assert_eq!(value("Refers to", 0), "=Sheet1!$A$20");
    click(&wb, vcx, "B22", Modifiers::shift());
    assert_eq!(value("Refers to", 0), "=Sheet1!$A$20:$B$22");
    let add = vcx.update(|_, cx| Modifiers::secondary_key(cx));
    click(&wb, vcx, "A25", add);
    let both = "=Sheet1!$A$20:$B$22,Sheet1!$A$25";
    assert_eq!(value("Refers to", 0), both);
    // The ribbon and the title bar are not the sheet.
    vcx.simulate_click(gpui::point(px(300.), px(90.)), Modifiers::none());
    vcx.simulate_click(gpui::point(px(300.), px(10.)), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(value("Refers to", 0), both);
    assert_eq!(dialogs(), ["New Name"]);
    wb.read_with(vcx, |wb, _| {
        assert_eq!(wb.state.selection().to_string(), "A1");
    });
}

/// What is picked is what OK takes, in A1 and in R1C1.
#[gpui::test]
fn what_was_picked_is_taken_by_ok(cx: &mut TestAppContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    type Kept = fn(&GridState) -> String;
    let kept: [(&str, &str, &str, Kept); 6] = [
        ("New Name", "R a t e alt-r", "Sheet1!$C$4:$C$5", |s| {
            let names = s.name_list();
            names[0].formula.clone()
        }),
        ("Data Validation, a list", "", "$C$4:$C$5", |s| {
            s.active_validation().unwrap().formula1
        }),
        ("Data Validation, numbers", "", "C4:C5", |s| {
            s.active_validation().unwrap().formula1
        }),
        (
            "Edit Formatting Rule, a formula",
            "alt-o ctrl-a",
            "$C$4:$C$5",
            |s| match &s.conditional_rules()[0].rule {
                Rule::Expression(f) => f.clone(),
                other => panic!("{other:?}"),
            },
        ),
        ("Page Setup", "", "C4:C5", |s| {
            s.book.page_setup(s.sheet()).print_area[0].to_string()
        }),
        ("New Range", "alt-r", "=$C$4:$C$5", |s| {
            s.edit_ranges()[0].refers_to.clone()
        }),
    ];
    for style in [RefStyle::A1, RefStyle::R1C1] {
        for (name, press, want, kept) in &kept {
            let case = cases().into_iter().find(|c| c.name == *name).unwrap();
            let (wb, vcx) = open(cx, style, case.open);
            if !press.is_empty() {
                keys(vcx, press);
            }
            try_pick(&wb, vcx, "C4:C5").unwrap();
            // The rule's formula is to give one value; a range is refused
            // for the numbers of a validation as well.
            if name.contains("numbers") || name.contains("Rule") {
                try_pick(&wb, vcx, "C4").unwrap();
            }
            keys(vcx, "enter");
            // The Rules Manager has it then, and Apply puts it in.
            if name.contains("Rule") {
                keys(vcx, "alt-a");
            }
            let want = match name.contains("numbers") || name.contains("Rule") {
                true => want.split(':').next().unwrap(),
                false => want,
            };
            let is = wb.read_with(vcx, |wb, _| kept(&wb.state));
            assert_eq!(is, want, "{name} in {style:?}");
            vcx.update(|window, _| window.remove_window());
            vcx.run_until_parked();
        }
    }
}

/// The bar of the quick rules takes cells too; its arrows and presses are
/// the box's while the caret is in it.
#[gpui::test]
fn the_quick_rules_bar_takes_cells(cx: &mut TestAppContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let steps = vec![
        Grid(|s| select(s, "B2", "B6")),
        act(super::conditional::HighlightGreaterThan),
    ];
    let (wb, vcx) = open(cx, RefStyle::A1, steps);
    click(&wb, vcx, "C4", gpui::Modifiers::none());
    keys(vcx, "down enter");
    wb.read_with(vcx, |wb, _| {
        assert_eq!(wb.state.selection().to_string(), "B2:B6");
        let rules = wb.state.conditional_rules();
        let Rule::CellIs { value, .. } = &rules[0].rule else {
            panic!("{rules:?}");
        };
        assert_eq!(value, "$C$5");
    });
}
