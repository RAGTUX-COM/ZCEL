use std::collections::{BTreeMap, BTreeSet};

use gpui::{Action, AssetSource, Menu};

use super::*;
use crate::icons::{self, Set};
use crate::ribbon::model::{Cell, FOLDED, Part};

/// Facts with everything a state-dependent action or menu reads turned
/// the other way from the default.
fn other_facts() -> Facts {
    Facts {
        sheet_protected: true,
        workbook_protected: true,
        split: true,
        frozen: true,
        ..filtered_facts()
    }
}

/// Facts with a filter to clear and apply again, without which those two
/// commands are off though zcel has them.
fn filtered_facts() -> Facts {
    Facts {
        can_clear_filter: true,
        can_reapply_filter: true,
        // Two windows side by side, and another hidden.
        windows: ra::WindowFacts {
            can_place: true,
            shown: vec![("One".into(), 1, true), ("Two".into(), 2, false)],
            hidden: true,
            paired: true,
            scrolls: true,
        },
        ..Facts::default()
    }
}

/// Facts with something of every kind selected, so that only a command
/// zcel lacks is disabled.
fn full_facts() -> Facts {
    Facts {
        contexts: vec![
            Context::Table,
            Context::PivotTable,
            Context::PivotChart,
            Context::Chart,
            Context::Picture,
            Context::Shape,
            Context::Diagram,
            Context::Slicer,
            Context::Timeline,
            Context::Sparkline,
            Context::HeaderFooter,
            Context::Equation,
        ],
        header_footer: Some(Default::default()),
        equation: Some(crate::ribbon::facts::EquationFacts {
            normal: false,
            selected: true,
        }),
        drawing: true,
        has_book_links: true,
        can_group: true,
        shape_text: true,
        pivot_value: true,
        pivot_collapses: true,
        chart_levels: true,
        chart: Some(crate::ribbon::facts::ChartFacts {
            fills: true,
            outlines: true,
            resets: true,
            styled: true,
            layouts: vec!["Legend".into()],
            ..Default::default()
        }),
        diagram: Some(crate::ribbon::facts::DiagramFacts {
            on_shape: true,
            edits: NodeEdit::ALL.into(),
            ..Default::default()
        }),
        pivot_filters: true,
        table: Some(Default::default()),
        slicer: Some(crate::ribbon::facts::SlicerFacts {
            of_pivot: true,
            ..Default::default()
        }),
        timeline: Some(Default::default()),
        sparkline: Some(crate::ribbon::facts::SparklineFacts {
            kind: zcel_core::SparklineKind::Line,
            high: false,
            low: false,
            negative: false,
            first: false,
            last: false,
            markers: false,
        }),
        ..filtered_facts()
    }
}

/// Whether zcel lacks the command of `control`.
fn lacking(control: &Control) -> bool {
    matches!(control.run, Run::Missing) && !control.state_in(&full_facts()).enabled
}

fn groups() -> impl Iterator<Item = (&'static Tab, &'static Group)> {
    TABS.iter()
        .flat_map(|t| t.groups.iter().map(move |g| (t, g)))
}

/// Every control with its group, launchers included.
fn controls() -> impl Iterator<Item = (&'static Group, &'static Control)> {
    groups().flat_map(|(_, g)| g.controls.iter().chain(&g.launcher).map(move |c| (g, c)))
}

#[test]
fn ids_nest_and_are_unique() {
    let mut seen = BTreeSet::new();
    for tab in TABS {
        assert!(seen.insert(tab.id), "{} twice", tab.id);
        assert!(!tab.groups.is_empty(), "{} is empty", tab.id);
    }
    for (tab, group) in groups() {
        assert!(seen.insert(group.id), "{} twice", group.id);
        assert_eq!(group.id.rsplit_once('.').unwrap().0, tab.id, "{}", group.id);
        assert!(!group.templates.is_empty(), "{}", group.id);
    }
    for (group, control) in controls() {
        assert!(seen.insert(control.id), "{} twice", control.id);
        assert_eq!(
            control.id.rsplit_once('.').unwrap().0,
            group.id,
            "{}",
            control.id
        );
        assert!(!control.label.is_empty(), "{}", control.id);
    }
    assert_eq!(control("home.font.bold").unwrap().label, "Bold");
    assert_eq!(tab("view").unwrap().label, "View");
}

#[test]
fn tabs_shown_together_have_keytips_of_their_own() {
    for a in TABS {
        for b in TABS {
            if a.id == b.id || a.keytip != b.keytip {
                continue;
            }
            // Excel gives Table Design and PivotTable Analyze the same
            // KeyTip: a cell is never in a table and a PivotTable.
            assert!(
                a.context.is_some() && b.context.is_some() && a.context != b.context,
                "{} and {} share {}",
                a.id,
                b.id,
                a.keytip
            );
        }
    }
    let shown: Vec<_> = tabs_for(&Facts::default()).map(|t| t.id).collect();
    assert_eq!(
        shown,
        [
            "home",
            "insert",
            "page_layout",
            "formulas",
            "data",
            "review",
            "view"
        ]
    );
    let chart = Facts {
        contexts: vec![Context::Chart],
        ..Facts::default()
    };
    let shown: Vec<_> = tabs_for(&chart).map(|t| t.id).skip(7).collect();
    assert_eq!(shown, ["chart_design", "chart_format"]);
}

#[test]
fn keytips_within_a_tab_do_not_clash() {
    for tab in TABS {
        let mut tips: BTreeMap<&str, &str> = BTreeMap::new();
        for group in tab.groups {
            if !group.keytip.is_empty() {
                assert!(
                    group.keytip.starts_with('Z') && group.keytip.len() == 2,
                    "{}",
                    group.id
                );
                assert!(
                    tips.insert(group.keytip, group.id).is_none(),
                    "{} twice in {}",
                    group.keytip,
                    tab.id
                );
            }
            for control in group.controls.iter().chain(&group.launcher) {
                let tip = control.keytip;
                assert!(
                    (1..=2).contains(&tip.len())
                        && tip
                            .chars()
                            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()),
                    "{} has the KeyTip {tip:?}",
                    control.id
                );
                if let Some(other) = tips.insert(tip, control.id) {
                    // Excel gives the launchers of Page Setup and of
                    // Scale to Fit the same KeyTip; the first takes it.
                    assert_eq!(
                        (other, control.id),
                        (
                            "page_layout.page_setup.launcher",
                            "page_layout.scale_to_fit.launcher"
                        ),
                        "{tip} twice in {}",
                        tab.id
                    );
                }
            }
        }
        for tip in tips.keys().filter(|t| t.len() == 2) {
            assert!(
                !tips.contains_key(&tip[..1]),
                "{tip} in {} begins with a one-letter KeyTip",
                tab.id
            );
        }
    }
}

/// The items that are on or off by whether sheets are grouped.
/// Then those that need several objects selected.
const OFF_ITEMS: [&str; 26] = [
    // While no name is defined.
    "Apply Names\u{2026}",
    // In a group, where no drawing can be selected.
    "Select Objects",
    // Without a report filter.
    "Show Report Filter Pages\u{2026}",
    "Across Worksheets\u{2026}",
    "Justify",
    "Align Left",
    "Align Center",
    "Align Right",
    "Align Top",
    "Align Middle",
    "Align Bottom",
    "Distribute Horizontally",
    "Distribute Vertically",
    "Group",
    "Regroup",
    // With no cells copied.
    "Picture",
    "Linked Picture",
    "Ungroup",
    // On a protected sheet and in a group.
    "Snap to Grid",
    "Snap to Shape",
    // These two for a shape that can hold text, which a line cannot.
    "Text Colors\u{2026}",
    "Outline Colors\u{2026}",
    // With no shape of a diagram selected.
    "Add Shape After",
    "Add Shape Before",
    "Add Shape Above",
    "Add Shape Below",
];

/// Checks that `items` are zcel's commands, submenus included.
fn check_items(items: &[MenuItem], of: &str) {
    for item in items {
        match item {
            MenuItem::Action {
                name,
                action,
                disabled,
                ..
            } => {
                assert!(!name.is_empty(), "{of}");
                // An item zcel lacks runs nothing; one that is off for
                // now (Across Worksheets without a group, Justify in
                // one) keeps its command.
                if *disabled && !OFF_ITEMS.contains(&name.as_ref()) {
                    assert_eq!(action.name(), gpui::NoAction.name(), "{of}: {name}");
                } else {
                    assert!(action.name().starts_with("zcel::"), "{of}: {name}");
                }
            }
            MenuItem::Submenu(Menu { items, .. }) => check_items(items, of),
            _ => {}
        }
    }
}

#[test]
fn every_control_runs_one_of_zcels_actions_or_opens_a_menu_of_them() {
    for facts in [filtered_facts(), other_facts()] {
        for (_, control) in controls() {
            let menu = match control.kind {
                Kind::Split { menu } | Kind::Dropdown { menu } | Kind::Combo { menu, .. } => {
                    Some(menu(&facts))
                }
                _ => None,
            };
            let opens = matches!(control.kind, Kind::Dropdown { .. } | Kind::Combo { .. });
            match control.run {
                Run::Action(build) => {
                    assert!(!opens, "{} runs and opens", control.id);
                    let name = build(&facts).name();
                    assert!(name.starts_with("zcel::"), "{}: {name}", control.id);
                }
                Run::Menu => assert!(opens, "{} has no menu to open", control.id),
                Run::Missing => {}
            }
            if let Some(items) = menu {
                check_items(&items, control.id);
                assert_eq!(
                    items.is_empty(),
                    lacking(control),
                    "{}: a menu for a command zcel has, none for one it lacks",
                    control.id
                );
            }
        }
    }
}

#[test]
fn protect_sheet_and_split_run_the_way_back_when_on() {
    let run = |id: &str, facts: &Facts| match control(id).unwrap().run {
        Run::Action(build) => build(facts).name(),
        _ => panic!("{id} runs nothing"),
    };
    let off = Facts::default();
    let on = other_facts();
    assert_eq!(
        run("review.protect.protect_sheet", &off),
        ra::ProtectSheet.name()
    );
    assert_eq!(
        run("review.protect.protect_sheet", &on),
        ra::UnprotectSheet.name()
    );
    assert_eq!(run("view.window.split", &off), ra::SplitPanes.name());
    assert_eq!(run("view.window.split", &on), ra::RemoveSplit.name());
}

#[test]
fn a_running_control_has_a_tooltip_and_a_missing_one_is_disabled() {
    for (_, control) in controls() {
        if lacking(control) {
            assert!(control.tip.is_empty(), "{}", control.id);
            assert!(!control.state_in(&full_facts()).enabled);
        } else {
            // The list tools are for cells outside a table only.
            let outside = Facts {
                table: None,
                ..full_facts()
            };
            // Go to Header is for a footer.
            let footer = Facts {
                header_footer: Some(crate::ribbon::facts::HeaderFacts {
                    in_footer: true,
                    pictured: true,
                    ..Default::default()
                }),
                ..full_facts()
            };
            // The ruler is Page Layout view's.
            let layout = Facts {
                view_mode: zcel_core::SheetViewMode::PageLayout,
                ..full_facts()
            };
            let on = [full_facts(), outside, footer, layout]
                .iter()
                .any(|facts| control.state_in(facts).enabled);
            assert!(on, "{}", control.id);
            assert!(control.tip.ends_with('.'), "{} has no tip", control.id);
        }
    }
}

#[test]
fn every_icon_is_served() {
    let served = |icon: Icon, of: &str| match icon {
        Icon::Fluent(name) => {
            for size in [16, 32] {
                let path = icons::file(Set::Fluent, name, size, false);
                assert!(path.is_some(), "{of}: no Fluent icon {name}");
                assert!(icons::Assets.load(path.unwrap()).unwrap().is_some());
            }
        }
        Icon::Accent { base, accent } => {
            assert!(icons::file(Set::Fluent, base, 16, false).is_some(), "{of}");
            assert!(
                icons::file(Set::Fluent, accent, 16, false).is_some(),
                "{of}"
            );
        }
        Icon::Zcel(name) => {
            assert!(
                icons::file(Set::Zcel, name, 16, false).is_some(),
                "{of}: no zcel icon {name}"
            );
        }
        Icon::None => {}
    };
    for (_, group) in groups() {
        assert_ne!(group.icon, Icon::None, "{} folds into a button", group.id);
        served(group.icon, group.id);
    }
    for (_, control) in controls() {
        served(control.icon, control.id);
        // What zcel runs has a picture, unless it is a box or a check.
        let boxed = matches!(
            control.kind,
            Kind::Combo { .. }
                | Kind::CheckBox
                | Kind::Spin { .. }
                | Kind::TextField { .. }
                | Kind::Gallery { .. }
        );
        if !matches!(control.run, Run::Missing) && !boxed {
            assert_ne!(control.icon, Icon::None, "{}", control.id);
        }
    }
}

#[test]
fn every_template_places_every_control_once() {
    for (_, group) in groups() {
        for (n, template) in group.templates.iter().enumerate() {
            let of = format!("{} template {n}", group.id);
            let mut placed = Vec::new();
            let mut place = |name: &'static str| {
                let (index, control) = group
                    .control(name)
                    .unwrap_or_else(|| panic!("{of}: no control {name}"));
                placed.push(index);
                control
            };
            for part in template.0 {
                match part {
                    Part::Large(name) => {
                        place(name);
                    }
                    Part::Gallery(name, nth) => match place(name).kind {
                        Kind::Gallery { columns, .. } => {
                            assert!(usize::from(*nth) < columns.len(), "{of}: {name}")
                        }
                        _ => panic!("{of}: {name} is no gallery"),
                    },
                    Part::Stack(rows, cells) => {
                        assert!(matches!(rows, 2 | 3), "{of}");
                        check_cells(cells, &mut place, &of);
                    }
                    Part::Rows(rows) => {
                        assert!(matches!(rows.len(), 2 | 3), "{of}");
                        for cells in *rows {
                            check_cells(cells, &mut place, &of);
                        }
                    }
                    Part::Separator => {}
                }
            }
            placed.sort_unstable();
            let all: Vec<usize> = (0..group.controls.len()).collect();
            assert_eq!(placed, all, "{of}");
        }
    }
}

fn check_cells(cells: &[Cell], place: &mut impl FnMut(&'static str) -> &'static Control, of: &str) {
    for cell in cells {
        match cell {
            Cell::Labeled(name) | Cell::Icon(name) => {
                place(name);
            }
            Cell::Field(name, nth) => match place(name).kind {
                Kind::Combo { widths, .. } => {
                    assert!(usize::from(*nth) < widths.len(), "{of}: {name}")
                }
                Kind::Spin { .. } | Kind::TextField { .. } => assert_eq!(*nth, 0, "{of}"),
                _ => panic!("{of}: {name} is no field"),
            },
            Cell::Text(text) => assert!(!text.is_empty(), "{of}"),
            Cell::Gap => {}
        }
    }
}

#[test]
fn the_steps_of_a_tab_walk_each_group_through_its_templates_in_order() {
    for tab in TABS {
        let mut stage: BTreeMap<&str, u8> = BTreeMap::new();
        for step in tab.steps {
            for (id, to) in step.0 {
                assert!(id.starts_with(tab.id), "{id} in the steps of {}", tab.id);
                let Some(group) = tab.groups.iter().find(|g| g.id == *id) else {
                    continue;
                };
                let was = stage.insert(id, *to).unwrap_or(0);
                assert!(*to > was, "{id} goes from {was} to {to}");
                assert!(
                    *to == FOLDED || usize::from(*to) < group.templates.len(),
                    "{id} has no template {to}"
                );
            }
        }
        // A group is walked through every template it has: Excel's
        // stages, one for one.
        for group in tab.groups {
            let reached = stage.get(group.id).copied().unwrap_or(0);
            let last = group.templates.len() - 1;
            assert!(
                reached == FOLDED || usize::from(reached) == last,
                "{} stops at template {reached} of {last}",
                group.id
            );
        }
    }
}

/// A control of the mapping table: its group, name, kind and KeyTip,
/// and whether zcel runs it ("yes") or shows it disabled.
#[derive(Debug, PartialEq)]
struct Row {
    group: String,
    label: String,
    kind: &'static str,
    keytip: String,
    runs: bool,
}

/// The mapping table of `docs/design-ribbon.md`, and what stands before
/// its first tab.
fn mapping_table() -> (&'static str, &'static str) {
    let doc = include_str!("../../../../../docs/design-ribbon.md");
    let table = doc.split_once("\n## The mapping table").unwrap().1;
    let table = table.split_once("\n## ").unwrap().0;
    let intro = table.split_once("\n### ").unwrap().0;
    (table, intro)
}

/// The cells of a row of the mapping table, when `line` is one.
fn mapping_cells(line: &str) -> Option<Vec<&str>> {
    let cells: Vec<&str> = line.split('|').map(str::trim).collect();
    (cells.len() == 11 && cells[1].parse::<u32>().is_ok()).then_some(cells)
}

/// The rows of `docs/design-ribbon.md`'s mapping table that zcel shows
/// (marked "yes" or "disabled"), by tab id, in order.
fn mapping() -> BTreeMap<&'static str, Vec<Row>> {
    let (table, _) = mapping_table();
    let ids = [
        ("Home", "home"),
        ("Insert", "insert"),
        ("Page Layout", "page_layout"),
        ("Formulas", "formulas"),
        ("Data", "data"),
        ("Review", "review"),
        ("View", "view"),
        ("Table Design (contextual)", "table_design"),
        ("PivotTable Analyze (contextual)", "pivot_analyze"),
        ("PivotTable Design (contextual)", "pivot_design"),
        ("PivotChart Analyze (contextual)", "pivot_chart_analyze"),
        ("Chart Design (contextual)", "chart_design"),
        ("Chart Format (contextual)", "chart_format"),
        ("Picture Format (contextual)", "picture_format"),
        ("Shape Format (contextual)", "shape_format"),
        ("SmartArt Design (contextual)", "smartart_design"),
        ("Slicer (contextual)", "slicer"),
        ("Timeline (contextual)", "timeline"),
        ("Sparkline (contextual)", "sparkline"),
        ("Header & Footer (contextual)", "header_footer"),
        ("Equation (contextual)", "equation"),
    ];
    let mut rows: BTreeMap<&str, Vec<Row>> = BTreeMap::new();
    let mut tab = "";
    let mut group = String::new();
    for line in table.lines() {
        if let Some(heading) = line.strip_prefix("### ") {
            tab = ids
                .iter()
                .find(|(h, _)| *h == heading)
                .unwrap_or_else(|| panic!("a tab the test does not know: {heading}"))
                .1;
            continue;
        }
        let Some(cells) = mapping_cells(line) else {
            continue;
        };
        if !cells[2].is_empty() {
            group = cells[2].to_owned();
        }
        if !matches!(cells[8], "yes" | "disabled") {
            assert_eq!(cells[8], "left out", "{line}");
            continue;
        }
        let kind = match cells[4].trim_end_matches(" (on)") {
            "button" => "button",
            "toggle" => "toggle",
            "split" => "split",
            "dropdown" => "dropdown",
            "combo" => "combo",
            "checkbox" => "checkbox",
            "spin" => "spin",
            "textbox" => "textbox",
            "gallery" => "gallery",
            "launcher" => "launcher",
            other => panic!("a kind the test does not know: {other}"),
        };
        let keytip = cells[6].rsplit(", ").next().unwrap().replace(' ', "");
        rows.entry(tab).or_default().push(Row {
            group: group.clone(),
            label: cells[3].to_owned(),
            kind,
            keytip,
            runs: cells[8] == "yes",
        });
    }
    rows
}

/// The sentence of counts over the mapping table is what the table and
/// the content give: a row marked "yes" is a control that runs, one
/// marked "disabled" a control zcel lacks (the test below holds each row
/// to the content), and one left out is missing or out of scope by its
/// zcel column. So a command that lands, and has its row changed, cannot
/// leave the counts behind.
#[test]
fn the_counts_over_the_mapping_table_are_derived_from_it() {
    let (table, intro) = mapping_table();
    let (mut runs, mut disabled, mut left_out, mut out_of_scope) = (0, 0, 0, 0);
    for cells in table.lines().filter_map(mapping_cells) {
        let (zcel, shown) = (cells[7], cells[8]);
        match shown {
            "yes" => {
                assert!(!zcel.starts_with("missing"), "{cells:?}");
                runs += 1;
            }
            "disabled" => {
                assert!(zcel.starts_with("missing"), "{cells:?}");
                disabled += 1;
            }
            _ if zcel.starts_with("out of scope") => out_of_scope += 1,
            _ => {
                assert!(zcel.starts_with("missing"), "{cells:?}");
                left_out += 1;
            }
        }
    }
    // The content agrees with the first two.
    let lacking_now = controls().filter(|(_, c)| lacking(c)).count();
    assert_eq!(controls().count(), runs + disabled);
    assert_eq!(lacking_now, disabled);
    let total = runs + disabled + left_out + out_of_scope;
    let sentence = format!(
        "Counts over the {total} controls: {runs} run a zcel command, {} are missing \
         ({disabled} shown disabled, {left_out} left out with their groups), and \
         {out_of_scope} are out of scope.",
        disabled + left_out
    );
    let flat = intro.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains(&sentence),
        "the document should say: {sentence}"
    );
}

#[test]
fn the_content_is_the_mapping_table_in_order() {
    let mapping = mapping();
    assert_eq!(mapping.len(), TABS.len());
    let mut off = Vec::new();
    for tab in TABS {
        let mut ours = Vec::new();
        for group in tab.groups {
            let row = |c: &Control, kind| Row {
                group: group.label.to_owned(),
                label: c.label.to_owned(),
                kind,
                keytip: c.keytip.to_owned(),
                runs: !lacking(c),
            };
            for c in group.controls {
                let kind = match c.kind {
                    Kind::Button => "button",
                    Kind::Toggle => "toggle",
                    Kind::Split { .. } => "split",
                    Kind::Dropdown { .. } => "dropdown",
                    Kind::Combo { .. } => "combo",
                    Kind::CheckBox => "checkbox",
                    Kind::Spin { .. } => "spin",
                    Kind::TextField { .. } => "textbox",
                    Kind::Gallery { .. } => "gallery",
                };
                ours.push(row(c, kind));
            }
            // Excel lists a group's launcher after its controls.
            if let Some(c) = &group.launcher {
                ours.push(row(c, "launcher"));
            }
        }
        let theirs = &mapping[tab.id];
        for (ours, theirs) in ours.iter().zip(theirs) {
            if ours != theirs {
                off.push(format!("in {}: {ours:?}\n  the table: {theirs:?}", tab.id));
            }
        }
        assert_eq!(ours.len(), theirs.len(), "in {}", tab.id);
    }
    assert!(off.is_empty(), "{}", off.join("\n"));
}

#[test]
fn a_caption_drops_the_dots_of_a_label() {
    assert_eq!(control("data.sort_filter.sort").unwrap().caption(), "Sort");
    assert_eq!(
        control("page_layout.sheet_options.gridlines_view")
            .unwrap()
            .caption(),
        "View"
    );
    assert_eq!(control("home.font.bold").unwrap().name(), "bold");
}

/// The names of a menu's items that can be chosen.
fn choosable(items: &[MenuItem]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| match item {
            MenuItem::Action { name, disabled, .. } if !disabled => Some(name.to_string()),
            MenuItem::Submenu(menu) if !menu.disabled => Some(menu.name.to_string()),
            _ => None,
        })
        .collect()
}

/// Read from Excel 365 with text typed in the formula bar: of the
/// commands zcel has, the clipboard's, the font's, Find & Select (Find
/// and Replace), Format (Format Cells, on its Font page), Clear (only
/// Clear All, which zcel leaves out) and Switch Windows stay enabled.
#[test]
fn during_an_entry_the_commands_excel_keeps_are_enabled() {
    let entry = Facts {
        editing: true,
        editing_text: true,
        ..Facts::default()
    };
    let enabled = |id: &str| control(id).unwrap().state_in(&entry).enabled;
    for id in [
        "home.clipboard.paste",
        "home.font.bold",
        "home.font.font_color",
        "home.editing.clear",
        "home.editing.find_select",
        "home.cells.format",
        "insert.symbols.symbol",
        "view.window.switch_windows",
    ] {
        assert!(enabled(id), "{id} is enabled during an entry");
    }
    for id in [
        "home.font.fill_color",
        "home.alignment.wrap_text",
        "home.number.number_format",
        "home.editing.sort_filter",
        "home.cells.insert",
        "view.window.new_window",
    ] {
        assert!(!enabled(id), "{id} is disabled during an entry");
    }
    let menu = |id: &str| match control(id).unwrap().kind {
        Kind::Dropdown { menu } => menu(&entry),
        _ => unreachable!(),
    };
    assert!(choosable(&menu("home.editing.clear")).is_empty());
    assert_eq!(
        choosable(&menu("home.editing.find_select")),
        ["Find\u{2026}", "Replace\u{2026}"]
    );
    let format = menu("home.cells.format");
    assert_eq!(choosable(&format), ["Format Cells\u{2026}"]);
    let opens = format.iter().find_map(|item| match item {
        MenuItem::Action {
            action, disabled, ..
        } if !disabled => Some(action.boxed_clone()),
        _ => None,
    });
    assert!(opens.unwrap().partial_eq(&ra::FormatCellsOn {
        page: ra::FormatCellsPage::Font
    }));
    // Not during an entry: the whole menus.
    let idle = Facts::default();
    let Kind::Dropdown { menu } = control("home.cells.format").unwrap().kind else {
        unreachable!()
    };
    assert!(choosable(&menu(&idle)).len() > 5);
}

/// Field Settings opens Value Field Settings on a value cell, as Excel's
/// does; the Insert tab's Recommended Charts and its Charts launcher, and
/// Chart Design's Change Chart Type, open the Insert Chart dialog.
#[test]
fn field_settings_and_the_chart_dialogs_open_what_excels_do() {
    let action = |id: &str, f: &Facts| match control(id).unwrap().run {
        Run::Action(action) => action(f),
        _ => panic!("{id} runs nothing"),
    };
    let value = Facts {
        pivot_value: true,
        ..Facts::default()
    };
    let field = "pivot_analyze.active_field.field_settings";
    assert!(action(field, &value).partial_eq(&ra::PivotValueSettings));
    assert!(action(field, &Facts::default()).partial_eq(&ra::PivotFieldSettings));
    for id in [
        "insert.charts.recommended_charts",
        "insert.charts.launcher",
        "chart_design.type.change_chart_type",
    ] {
        assert!(
            action(id, &Facts::default()).partial_eq(&ra::InsertChartDialog),
            "{id}"
        );
    }
}
