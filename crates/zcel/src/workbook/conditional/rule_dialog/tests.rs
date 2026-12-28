use crate::state::Writing;
use zcel_core::formula::FormulaLocale;
use zcel_core::{
    Color, Comparison, ConditionalRule, DataBar, IconSet, IconStyle, Rule, ScalePoint, StylePatch,
    TextBuffer, TextMatch, Threshold, ThresholdKind, TimePeriod,
};

use super::super::graded::Slot;
use super::{Contain, Field, RuleDialog, RuleType, Style};

const EN: Writing = Writing::a1(FormulaLocale::EnUs);

fn made(d: &RuleDialog) -> Rule {
    d.build(EN).unwrap().0
}

fn point(threshold: Threshold, rgb: u32) -> ScalePoint {
    ScalePoint {
        threshold,
        color: Color::rgb(rgb),
    }
}

/// The rule Excel's own dialog made on `col` of `new-rules.xlsx`, where
/// `make-new-rules.ps1` pressed OK on a rule type as the dialog opened.
fn excels_rule(col: &str) -> ConditionalRule {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../zcel_io/tests/fixtures/excel-oracle/new-rules.xlsx");
    let book = zcel_io::load(&path).unwrap().book;
    let ranges = format!("{col}1:{col}7");
    book.conditional_rules(book.first_sheet())
        .iter()
        .find(|r| r.ranges_text() == ranges)
        .unwrap()
        .clone()
}

/// OK on a rule type as the dialog opens makes the rule Excel's dialog
/// makes, with no format.
#[test]
fn each_type_starts_as_excels_dialog_starts_it() {
    for (col, kind) in [
        ("A", RuleType::Values),
        ("B", RuleType::Ranked),
        ("C", RuleType::Average),
        ("D", RuleType::Unique),
    ] {
        let d = RuleDialog::new(kind, Style::TwoColor);
        let (rule, format) = d.build(EN).unwrap();
        let excel = excels_rule(col);
        assert_eq!(rule, excel.rule, "{col}");
        assert_eq!(format, excel.format, "{col}");
        assert_eq!(d.stops(), excel.stop_if_true);
    }
}

#[test]
fn every_format_style_starts_as_excel_starts_it() {
    let d = RuleDialog::new(RuleType::Values, Style::ThreeColor);
    assert_eq!(
        made(&d),
        Rule::ColorScale(vec![
            point(Threshold::min(), 0xF8696B),
            point(Threshold::percentile(50.), 0xFFEB84),
            point(Threshold::max(), 0x63BE7B),
        ])
    );
    let d = RuleDialog::new(RuleType::Values, Style::DataBar);
    let Rule::DataBar(bar) = made(&d) else {
        panic!("a bar")
    };
    assert_eq!(
        (bar.min.kind, bar.max.kind),
        (ThresholdKind::AutoMin, ThresholdKind::AutoMax)
    );
    assert_eq!((bar.color, bar.gradient), (Color::rgb(0x638EC6), false));
    assert_eq!((bar.border_color, bar.negative_border_color), (None, None));
    assert_eq!(bar.negative_color, Some(Color::rgb(0xFF0000)));
    let d = RuleDialog::new(RuleType::Values, Style::IconSets);
    assert_eq!(
        made(&d),
        Rule::IconSet(IconSet::new(IconStyle::TrafficLights3))
    );
    for (style, _) in Style::ALL {
        let d = RuleDialog::new(RuleType::Values, style);
        assert_eq!(d.style(), style);
        assert!(!d.has_format());
    }
}

/// A Format Style chosen starts as Excel starts it, and shows the fields
/// of its thresholds that take a value.
#[test]
fn the_format_style_changes_the_rule() {
    let mut d = RuleDialog::new(RuleType::Values, Style::TwoColor);
    assert!(d.fields().is_empty());
    for (style, _) in Style::ALL.into_iter().rev() {
        d.set_style(style, EN);
        assert_eq!(made(&d), made(&RuleDialog::new(RuleType::Values, style)));
    }
    d.set_style(Style::ThreeColor, EN);
    assert_eq!(d.fields(), [Field::Value(1)]);
    assert_eq!(d.values[1].text(), "50");
    d.set_style(Style::IconSets, EN);
    // An icon set lists its highest threshold first.
    assert_eq!(d.fields(), [Field::Value(2), Field::Value(1)]);
    d.values[2] = TextBuffer::new("80");
    let Rule::IconSet(set) = made(&d) else {
        panic!("icons")
    };
    assert_eq!(set.thresholds[2].threshold, Threshold::percent(80.));
    d.set_style(Style::DataBar, EN);
    assert!(d.fields().is_empty());
    // A scale that was changed keeps its ends through a change of its
    // midpoint.
    d.set_style(Style::TwoColor, EN);
    d.graded.set_color(Slot::Point(0), Color::rgb(0x112233));
    d.set_style(Style::ThreeColor, EN);
    let Rule::ColorScale(points) = made(&d) else {
        panic!("a scale")
    };
    assert_eq!(points[0], point(Threshold::min(), 0x112233));
    assert_eq!(points[1], point(Threshold::percentile(50.), 0xFFEB84));
    assert_eq!(points[2], point(Threshold::max(), 0xFFEF9C));
}

/// A formula that would read as a value without its `=` keeps it: Excel
/// shows `=3/4/2024` for such a rule, and OK leaves the rule as it was.
#[test]
fn a_formula_that_looks_like_a_date_keeps_its_sign() {
    let rule = |value: &str| {
        let rule = Rule::CellIs {
            op: Comparison::Greater,
            value: value.into(),
            second: None,
        };
        ConditionalRule::new(vec![], rule, StylePatch::default())
    };
    for (value, shown) in [
        ("3/4/2024", "=3/4/2024"),
        ("1-2", "=1-2"),
        ("45000", "45000"),
        ("-1.5", "-1.5"),
        ("TRUE", "TRUE"),
        ("$A$1", "=$A$1"),
        ("\"a\"", "a"),
    ] {
        assert_eq!(super::shown(value, EN), shown, "{value}");
        let d = RuleDialog::of(&rule(value), 0, EN).unwrap();
        assert_eq!(made(&d), rule(value).rule, "{value}");
    }
}

#[test]
fn rules_that_format_cells_are_built_from_what_is_set() {
    let mut d = RuleDialog::new(RuleType::Contain, Style::TwoColor);
    assert!(d.has_format());
    assert_eq!(d.fields(), [Field::First, Field::Second]);
    // Nothing typed: Excel wants a value, and the caret goes there.
    assert_eq!(d.build(EN).unwrap_err().0, Some(Field::First));
    d.first = TextBuffer::new("5");
    assert_eq!(d.build(EN).unwrap_err().0, Some(Field::Second));
    d.second = TextBuffer::new("=A1*2");
    d.format.bold = Some(true);
    let (rule, format) = d.build(EN).unwrap();
    assert_eq!(
        rule,
        Rule::CellIs {
            op: Comparison::Between,
            value: "5".into(),
            second: Some("A1*2".into()),
        }
    );
    assert_eq!(format.bold, Some(true));
    d.comparison = Comparison::Greater;
    assert_eq!(d.fields(), [Field::First]);
    assert_eq!(
        made(&d),
        Rule::CellIs {
            op: Comparison::Greater,
            value: "5".into(),
            second: None,
        }
    );
    d.contain = Contain::Text;
    d.text_match = TextMatch::BeginsWith;
    d.first = TextBuffer::new("ab");
    assert_eq!(
        made(&d),
        Rule::Text {
            op: TextMatch::BeginsWith,
            text: "ab".into()
        }
    );
    d.contain = Contain::Dates;
    d.period = TimePeriod::NextMonth;
    assert!(d.fields().is_empty());
    assert_eq!(made(&d), Rule::TimePeriod(TimePeriod::NextMonth));
    for (contain, rule) in [
        (Contain::Blanks, Rule::Blanks { not: false }),
        (Contain::NoBlanks, Rule::Blanks { not: true }),
        (Contain::Errors, Rule::Errors { not: false }),
        (Contain::NoErrors, Rule::Errors { not: true }),
    ] {
        d.contain = contain;
        assert_eq!(made(&d), rule);
    }

    d.set_type(RuleType::Ranked);
    assert_eq!(d.field, Some(Field::Rank));
    (d.bottom, d.percent) = (true, true);
    d.rank = TextBuffer::new("25");
    assert_eq!(
        made(&d),
        Rule::Top {
            bottom: true,
            percent: true,
            rank: 25
        }
    );
    for (rank, percent, ok) in [
        ("0", false, false),
        ("1000", false, true),
        ("1001", false, false),
        ("100", true, true),
        ("101", true, false),
        ("x", false, false),
    ] {
        d.rank = TextBuffer::new(rank);
        d.percent = percent;
        assert_eq!(d.build(EN).is_ok(), ok, "{rank}");
    }

    d.set_type(RuleType::Average);
    d.average = 5;
    assert_eq!(
        made(&d),
        Rule::Average {
            below: true,
            or_equal: false,
            std_dev: 1
        }
    );
    d.average = 2;
    assert_eq!(
        made(&d),
        Rule::Average {
            below: false,
            or_equal: true,
            std_dev: 0
        }
    );
    d.set_type(RuleType::Unique);
    d.unique = true;
    assert_eq!(made(&d), Rule::Duplicates { unique: true });

    d.set_type(RuleType::Formula);
    assert_eq!(d.build(EN).unwrap_err().0, Some(Field::Formula));
    d.formula = TextBuffer::new("=");
    assert!(d.build(EN).is_err());
    d.formula = TextBuffer::new("=$B2>100");
    assert_eq!(made(&d), Rule::Expression("$B2>100".into()));
    // The format set for one type is the format of the next.
    assert_eq!(d.build(EN).unwrap().1.bold, Some(true));
}

/// Edit Rule shows a rule of any kind as the settings that make it.
#[test]
fn a_rule_edited_and_left_alone_is_the_same_rule() {
    let mut bar = DataBar::excel(Color::rgb(0x00B050));
    bar.min = Threshold::new(ThresholdKind::Number, "-3");
    bar.max = Threshold::percent(90.);
    bar.negative_color = Some(Color::rgb(0x7030A0));
    let mut icons = IconSet::new(IconStyle::Arrows5);
    icons.reverse = true;
    let rules = [
        Rule::ColorScale(vec![
            point(Threshold::new(ThresholdKind::Number, "1"), 0x112233),
            point(Threshold::new(ThresholdKind::Formula, "$A$1"), 0x445566),
            point(Threshold::percentile(90.), 0x778899),
        ]),
        Rule::DataBar(bar),
        Rule::IconSet(icons),
        Rule::CellIs {
            op: Comparison::NotBetween,
            value: "1.5".into(),
            second: Some("\"a,b\"".into()),
        },
        Rule::CellIs {
            op: Comparison::LessOrEqual,
            value: "SUM($A$1:$A$3)".into(),
            second: None,
        },
        Rule::Text {
            op: TextMatch::NotContains,
            text: "x y".into(),
        },
        Rule::TimePeriod(TimePeriod::Last7Days),
        Rule::Blanks { not: true },
        Rule::Errors { not: false },
        Rule::Top {
            bottom: true,
            percent: false,
            rank: 3,
        },
        Rule::Average {
            below: true,
            or_equal: true,
            std_dev: 0,
        },
        Rule::Average {
            below: false,
            or_equal: false,
            std_dev: 3,
        },
        Rule::Duplicates { unique: true },
        Rule::Expression("AND($B2>1.5,ISNUMBER(C1))".into()),
    ];
    for writing in [EN, Writing::a1(FormulaLocale::DeDe)] {
        for rule in &rules {
            let mut format = StylePatch::default();
            let graded = matches!(
                rule,
                Rule::ColorScale(_) | Rule::DataBar(_) | Rule::IconSet(_)
            );
            if !graded {
                format.italic = Some(true);
            }
            let mut of = ConditionalRule::new(Vec::new(), rule.clone(), format);
            of.stop_if_true = !graded;
            let d = RuleDialog::of(&of, 2, writing).unwrap();
            assert_eq!(d.editing, Some(2));
            assert_eq!(d.title(), "Edit Formatting Rule");
            assert_eq!(
                d.build(writing).unwrap(),
                (rule.clone(), format),
                "{rule:?}"
            );
            assert_eq!(d.stops(), of.stop_if_true);
        }
    }
    assert!(
        RuleDialog::of(
            &ConditionalRule::new(
                Vec::new(),
                Rule::ForeignX14("<x/>".into()),
                StylePatch::default()
            ),
            0,
            EN
        )
        .is_none()
    );
}

#[test]
fn formulas_are_shown_and_typed_in_the_formula_language() {
    let de = Writing::a1(FormulaLocale::DeDe);
    let mut d = RuleDialog::new(RuleType::Formula, Style::TwoColor);
    d.formula = TextBuffer::new("=UND($B2>1,5;ISTZAHL(C1))");
    assert_eq!(
        d.build(de).unwrap().0,
        Rule::Expression("AND($B2>1.5,ISNUMBER(C1))".into())
    );
    let rule = Rule::Expression("IF(A1>0.5,TRUE,FALSE)".into());
    let of = ConditionalRule::new(Vec::new(), rule, StylePatch::default());
    let d = RuleDialog::of(&of, 0, de).unwrap();
    assert_eq!(d.formula.text(), "=WENN(A1>0,5;WAHR;FALSCH)");
    let cell_is = Rule::CellIs {
        op: Comparison::Between,
        value: "MAX(1.5,A1)".into(),
        second: Some("\"a,b\"".into()),
    };
    let of = ConditionalRule::new(Vec::new(), cell_is, StylePatch::default());
    let d = RuleDialog::of(&of, 0, de).unwrap();
    assert_eq!((d.first.text(), d.second.text()), ("=MAX(1,5;A1)", "a,b"));
}

/// New Rule opens Excel's dialog on a 2-colour scale; OK makes the rule
/// as one step of Undo. The Rules Manager's New Rule, Edit Rule and
/// Duplicate Rule work over it.
#[gpui::test]
fn the_dialog_makes_and_edits_rules(cx: &mut gpui::TestAppContext) {
    use gpui::accesskit::Role;

    use crate::workbook::a11y_shell::{Access, seen};
    use crate::workbook::conditional::{ManageRules, MoreTopBottomRules, NewRule};
    use crate::workbook::{Workbook, key_bindings};

    cx.update(|cx| cx.bind_keys(key_bindings()));
    let (wb, vcx) =
        cx.add_window_view(|_, cx| Workbook::new(zcel_core::Book::new(), None, None, cx));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    let of = |role: Role, name: &str| -> Access {
        seen::last_frame()
            .into_iter()
            .find(|a| a.role == role && a.label == name)
            .unwrap_or_else(|| panic!("no {name}"))
    };
    let has = |role: Role, name: &str| {
        seen::last_frame()
            .iter()
            .any(|a| a.role == role && a.label == name)
    };
    vcx.dispatch_action(NewRule);
    vcx.run_until_parked();
    assert!(of(Role::Dialog, "New Formatting Rule").modal);
    of(Role::ListBox, "Select a Rule Type");
    for name in ["Format Style", "Minimum", "Maximum"] {
        of(Role::ComboBox, name);
    }
    for name in ["Minimum Color", "Maximum Color"] {
        assert!(has(Role::ComboBox, name), "{name}");
    }
    assert!(!has(Role::Button, "Format\u{2026}"));
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    let rules = |cx: &mut gpui::VisualTestContext| {
        wb.read_with(cx, |wb, _| wb.state.conditional_rules().to_vec())
    };
    assert_eq!(rules(vcx).len(), 1);
    assert_eq!(
        rules(vcx)[0].rule,
        made(&RuleDialog::new(RuleType::Values, Style::TwoColor))
    );
    assert!(!wb.read_with(vcx, |wb, _| wb.conditional.is_modal()));
    wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.undo()));
    assert!(rules(vcx).is_empty());

    // More Rules of Top/Bottom Rules opens it on the ranked values; what
    // is typed goes to the field, and what will not do is said.
    vcx.dispatch_action(MoreTopBottomRules);
    vcx.run_until_parked();
    of(Role::ComboBox, "Format values that rank in the");
    of(Role::CheckBox, "% of the selected range");
    assert_eq!(
        of(Role::Button, "Format\u{2026}").shortcut.as_deref(),
        Some("Alt+F")
    );
    // The dialog opens on its list: Tab, past the combo box, reaches
    // the field.
    vcx.simulate_keystrokes("tab tab");
    vcx.simulate_input("0");
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert!(rules(vcx).is_empty());
    assert!(wb.read_with(vcx, |wb, _| {
        wb.conditional.dialog.as_ref().unwrap().error.is_some()
    }));
    vcx.simulate_input("3");
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert_eq!(
        rules(vcx)[0].rule,
        Rule::Top {
            bottom: false,
            percent: false,
            rank: 3
        }
    );
    assert_eq!(rules(vcx)[0].format, StylePatch::default());

    // The manager: Edit Rule opens the dialog on the rule, under its
    // other name; Escape leaves the rule alone and the manager open.
    vcx.dispatch_action(ManageRules);
    vcx.run_until_parked();
    // What the manager has, which its OK puts into the workbook.
    let drafted = |vcx: &mut gpui::VisualTestContext| {
        wb.read_with(vcx, |wb, _| {
            let manager = wb.conditional.panel.as_ref().unwrap();
            manager.draft.rules(manager.sheet).to_vec()
        })
    };
    wb.update_in(vcx, |wb, window, cx| wb.edit_rule_dialog(0, window, cx));
    vcx.run_until_parked();
    assert!(has(Role::Dialog, "Edit Formatting Rule"));
    assert!(!has(Role::Dialog, "Conditional Formatting Rules Manager"));
    wb.update(vcx, |wb, _| {
        let d = wb.conditional.dialog.as_mut().unwrap();
        assert_eq!((d.kind, d.rank.text()), (RuleType::Ranked, "3"));
        d.bottom = true;
    });
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert!(has(Role::Dialog, "Conditional Formatting Rules Manager"));
    assert_eq!(drafted(vcx).len(), 1);
    assert!(matches!(
        drafted(vcx)[0].rule,
        Rule::Top { bottom: false, .. }
    ));
    // Edited and confirmed, the rule is changed in its place.
    wb.update_in(vcx, |wb, window, cx| {
        wb.edit_rule_dialog(0, window, cx);
        wb.conditional.dialog.as_mut().unwrap().bottom = true;
    });
    vcx.run_until_parked();
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert_eq!(drafted(vcx).len(), 1);
    assert!(matches!(
        drafted(vcx)[0].rule,
        Rule::Top { bottom: true, .. }
    ));
    // Duplicate Rule copies it.
    wb.update(vcx, |wb, cx| {
        wb.settled_rules(cx, |m, sheet| m.draft.duplicate(sheet, 0));
    });
    assert_eq!(drafted(vcx).len(), 2);
    assert_eq!(drafted(vcx)[0], drafted(vcx)[1]);
    wb.update(vcx, |wb, cx| {
        wb.settled_rules(cx, |m, sheet| m.draft.remove(sheet, 0));
    });
    assert_eq!(drafted(vcx).len(), 1);
    // New Rule from the manager: the rule made is the first, selected.
    wb.update_in(vcx, |wb, window, cx| {
        wb.new_rule_dialog(RuleType::Unique, Style::TwoColor, window, cx);
    });
    vcx.run_until_parked();
    of(Role::ComboBox, "Format all");
    // Format… opens Format Cells over the dialog, which has the keys
    // again when that closes.
    vcx.simulate_keystrokes("alt-f");
    vcx.run_until_parked();
    assert!(wb.read_with(vcx, |wb, _| wb.format_cells.dialog.is_some()));
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert!(wb.read_with(vcx, |wb, _| {
        wb.format_cells.dialog.is_none() && wb.conditional.dialog.is_some()
    }));
    assert_eq!(drafted(vcx).len(), 1);
    // The keyboard is on Format… again, where Enter would press it.
    assert!(of(Role::Button, "Format\u{2026}").current);
    wb.update(vcx, |wb, _| wb.dialog_keys.enter_field());
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert_eq!(drafted(vcx).len(), 2);
    assert_eq!(drafted(vcx)[0].rule, Rule::Duplicates { unique: false });
    let selected = wb.read_with(vcx, |wb, _| wb.conditional.panel.as_ref().unwrap().selected);
    assert_eq!(selected, Some(0));
    assert!(has(Role::Dialog, "Conditional Formatting Rules Manager"));
    // All of it waited for the manager's OK.
    assert_eq!(rules(vcx).len(), 1);
    wb.update(vcx, |wb, _| wb.dialog_keys.enter_field());
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert_eq!(rules(vcx).len(), 2);
}

/// Format, then OK with nothing changed, hands the rule its format back
/// whole: its lines too, which Format Cells counts as changes.
#[gpui::test]
fn format_cells_closed_with_ok_keeps_the_lines_of_a_rules_format(cx: &mut gpui::TestAppContext) {
    use crate::workbook::conditional::NewRule;
    use crate::workbook::{Workbook, key_bindings};

    cx.update(|cx| cx.bind_keys(key_bindings()));
    let (wb, vcx) =
        cx.add_window_view(|_, cx| Workbook::new(zcel_core::Book::new(), None, None, cx));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    vcx.dispatch_action(NewRule);
    vcx.run_until_parked();
    let format = StylePatch {
        bold: Some(true),
        fill: Some(Some(Color::rgb(0x445566))),
        ..StylePatch::default().with_border(
            &[zcel_core::Side::Top, zcel_core::Side::Left],
            Some(zcel_core::Border::thin()),
        )
    };
    wb.update_in(vcx, |wb, window, cx| {
        wb.conditional.dialog.as_mut().unwrap().format = format;
        wb.format_rule(window, cx);
    });
    vcx.run_until_parked();
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    wb.update_in(vcx, |wb, _, _| {
        let made = wb.conditional.dialog.as_ref().unwrap().format;
        assert_eq!(made.bold, Some(true));
        assert_eq!(made.fill, format.fill);
        assert_eq!((made.top, made.left), (format.top, format.left));
        assert_eq!((made.bottom, made.right), (None, None));
    });
}
