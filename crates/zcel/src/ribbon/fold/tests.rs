use std::collections::BTreeSet;

use super::measured;
use super::*;
use crate::ribbon::content::{self, TABS};

/// Text measured as Excel's ribbon sets it: Segoe UI at 12 px (9 points),
/// from the font's advance widths in 2048ths of an em for the characters
/// from the space to the tilde. No kerning, which Excel applies ("Ta",
/// "Wo"): one reason the regression below needs its tolerance.
struct Segoe;

#[rustfmt::skip]
const ADVANCES: [u16; 95] = [
    561, 582, 803, 1210, 1104, 1676, 1639, 471, 618, 618, 854, 1401,
    444, 819, 444, 798, 1104, 1104, 1104, 1104, 1104, 1104, 1104, 1104,
    1104, 1104, 444, 444, 1401, 1401, 1401, 918, 1956, 1321, 1174, 1268,
    1436, 1036, 1000, 1405, 1454, 545, 731, 1188, 964, 1839, 1532, 1544,
    1147, 1544, 1225, 1088, 1073, 1407, 1272, 1913, 1208, 1132, 1168, 618,
    776, 618, 1401, 850, 549, 1042, 1204, 946, 1206, 1071, 641, 1206,
    1159, 496, 496, 1018, 496, 1764, 1159, 1200, 1204, 1206, 712, 869,
    694, 1159, 981, 1480, 940, 991, 926, 618, 490, 618, 1401,
];

impl Measure for Segoe {
    fn text(&self, text: &str) -> f32 {
        let units: u32 = text
            .chars()
            .map(|c| {
                let at = (c as usize).wrapping_sub(32);
                u32::from(ADVANCES.get(at).copied().unwrap_or(1100))
            })
            .sum();
        units as f32 / 2048. * 12.
    }
}

fn layout(tab: &Tab, available: f32) -> Layout {
    fit(tab, available, &Metrics::default(), &Segoe)
}

/// The widths to try a tab at: every pixel from wider than any tab to
/// narrower than any folded one.
fn widths() -> impl Iterator<Item = f32> {
    (0..=2200).rev().map(|w| w as f32)
}

#[test]
fn a_wide_band_shows_every_group_at_its_first_template() {
    for tab in TABS {
        let wide = layout(tab, 4000.);
        assert_eq!(wide.overflow, 0.);
        assert_eq!(wide.groups.len(), tab.groups.len());
        let mut x = 0.;
        for group in &wide.groups {
            assert_eq!(group.stage, Stage::Template(0), "{}", tab.id);
            assert_eq!(group.x, x, "groups stand side by side");
            x += group.width;
        }
        assert_eq!(wide.width, x);
    }
}

#[test]
fn the_tab_never_grows_as_the_band_narrows_and_no_group_unfolds() {
    for tab in TABS {
        let mut last = layout(tab, 4000.);
        for available in widths() {
            let now = layout(tab, available);
            assert!(
                now.width <= last.width + 0.01,
                "{} grows from {} to {} at {available}",
                tab.id,
                last.width,
                now.width
            );
            for (was, is) in last.groups.iter().zip(&now.groups) {
                assert!(is.stage >= was.stage, "{} at {available}", tab.id);
            }
            last = now;
        }
    }
}

#[test]
fn a_tab_fits_at_every_width_down_to_its_folded_width() {
    for tab in TABS {
        let floor = layout(tab, 0.).width;
        for available in widths().filter(|w| *w >= floor) {
            let now = layout(tab, available);
            assert!(
                now.width <= available && now.overflow == 0.,
                "{} is {} wide in {available}",
                tab.id,
                now.width
            );
        }
        let short = layout(tab, floor - 10.);
        assert!((short.overflow - 10.).abs() < 0.01, "{}", tab.id);
    }
}

#[test]
fn every_control_can_be_reached_at_every_width() {
    let metrics = Metrics::default();
    for tab in TABS {
        let mut seen = BTreeSet::new();
        for available in widths() {
            for (group, placed) in tab.groups.iter().zip(layout(tab, available).groups) {
                if !seen.insert((group.id, placed.stage)) {
                    continue;
                }
                // A folded group's popup is the group at its first template.
                let shown = match placed.stage {
                    Stage::Folded => {
                        assert!(placed.controls.is_empty());
                        layout_group(group, Stage::Template(0), &metrics, &Segoe)
                    }
                    Stage::Template(_) => placed.clone(),
                };
                let mut controls: Vec<usize> = shown.controls.iter().map(|p| p.control).collect();
                controls.sort_unstable();
                let all: Vec<usize> = (0..group.controls.len()).collect();
                assert_eq!(controls, all, "{} at {:?}", group.id, placed.stage);
                assert_eq!(shown.launcher.is_some(), group.launcher.is_some());
            }
        }
    }
}

#[test]
fn fields_over_each_other_end_at_one_edge() {
    let group = TABS
        .iter()
        .flat_map(|t| t.groups)
        .find(|g| g.id == "page_layout.scale_to_fit")
        .unwrap();
    let laid = layout_group(group, Stage::Template(0), &Metrics::default(), &Segoe);
    let ends: Vec<f32> = laid.controls.iter().map(|c| c.rect.x + c.rect.w).collect();
    assert_eq!(ends.len(), 3);
    assert!(ends.iter().all(|e| *e == ends[0]), "{ends:?}");
}

#[test]
fn controls_stand_inside_their_group_and_do_not_overlap() {
    let metrics = Metrics::default();
    for tab in TABS {
        for group in tab.groups {
            for n in 0..group.templates.len() {
                let laid = layout_group(group, Stage::Template(n as u8), &metrics, &Segoe);
                let of = format!("{} template {n}", group.id);
                let rects: Vec<Rect> = laid
                    .controls
                    .iter()
                    .map(|p| p.rect)
                    .chain(laid.texts.iter().map(|t| t.1))
                    .collect();
                for r in &rects {
                    assert!(r.w > 0. && r.h > 0., "{of}");
                    assert!(r.x >= metrics.group_pad - 0.01, "{of}");
                    assert!(r.x + r.w <= laid.width - metrics.group_pad + 0.01, "{of}");
                    assert!(r.y >= 0. && r.y + r.h <= metrics.group_h, "{of}");
                }
                for (i, a) in rects.iter().enumerate() {
                    for b in &rects[i + 1..] {
                        let apart = a.x + a.w <= b.x + 0.01
                            || b.x + b.w <= a.x + 0.01
                            || a.y + a.h <= b.y + 0.01
                            || b.y + b.h <= a.y + 0.01;
                        assert!(apart, "{of}: {a:?} and {b:?} overlap");
                    }
                }
                for x in &laid.separators {
                    assert!(*x > 0. && *x < laid.width, "{of}");
                }
            }
        }
    }
}

#[test]
fn a_template_draws_each_control_in_a_form_its_kind_has() {
    let metrics = Metrics::default();
    let home = content::tab("home").unwrap();
    let font = &home.groups[1];
    let wide = layout_group(font, Stage::Template(0), &metrics, &Segoe);
    let form = |laid: &GroupLayout, name: &str| {
        let (index, _) = font.control(name).unwrap();
        laid.controls
            .iter()
            .find(|p| p.control == index)
            .unwrap()
            .form
    };
    assert_eq!(form(&wide, "font"), Form::Narrow(0));
    assert_eq!(form(&wide, "bold"), Form::Icon);
    let narrow = layout_group(font, Stage::Template(1), &metrics, &Segoe);
    assert_eq!(form(&narrow, "font"), Form::Narrow(1));
    assert!(narrow.width < wide.width);

    let styles = &home.groups[4];
    let forms = |n: u8| -> Vec<Form> {
        layout_group(styles, Stage::Template(n), &metrics, &Segoe)
            .controls
            .iter()
            .map(|p| p.form)
            .collect()
    };
    assert_eq!(forms(0), [Form::Large, Form::Large, Form::Narrow(0)]);
    assert_eq!(forms(3), [Form::Large, Form::Large, Form::Narrow(3)]);
    assert_eq!(forms(4), [Form::Large, Form::Large, Form::Collapsed]);
    assert_eq!(forms(5), [Form::Labeled; 3]);
}

#[test]
fn a_large_label_with_a_space_takes_two_lines_at_its_narrowest_split() {
    let m = Metrics::default();
    assert_eq!(label_lines("Paste", true, &m, &Segoe), ("Paste", None));
    assert_eq!(
        label_lines("Conditional Formatting", true, &m, &Segoe),
        ("Conditional", Some("Formatting"))
    );
    // The arrow ends the second line, so "Table" alone leaves room for it.
    assert_eq!(
        label_lines("Format as Table", true, &m, &Segoe),
        ("Format as", Some("Table"))
    );
    assert_eq!(
        label_lines("Zoom to Selection", false, &m, &Segoe),
        ("Zoom to", Some("Selection"))
    );
    assert_eq!(
        label_lines("Win/Loss", false, &m, &Segoe),
        ("Win/", Some("Loss"))
    );
}

/// The changes of stage of `tab`'s groups as the band narrows a pixel at
/// a time, in order: the group's id and the template it goes to.
fn changes(tab: &Tab) -> Vec<(&'static str, u8)> {
    let mut out = Vec::new();
    let mut last = layout(tab, 4000.);
    for available in widths() {
        let now = layout(tab, available);
        for ((group, was), is) in tab.groups.iter().zip(&last.groups).zip(&now.groups) {
            if was.stage != is.stage {
                let to = match is.stage {
                    Stage::Template(n) => n,
                    Stage::Folded => FOLDED,
                };
                out.push((group.id, to));
            }
        }
        last = now;
    }
    out
}

#[test]
fn the_groups_fold_in_the_measured_order() {
    for tab in TABS {
        let measured: Vec<(&str, u8)> = tab
            .steps
            .iter()
            .flat_map(|s| s.0)
            .filter(|(id, _)| tab.groups.iter().any(|g| g.id == *id))
            .copied()
            .collect();
        let changes = changes(tab);
        // Every measured step is taken, in order, unless it gains
        // nothing; then the groups left go on from the right.
        let mut steps = measured.iter();
        let mut taken = 0;
        for change in &changes {
            if steps.any(|s| s == change) {
                taken += 1;
            } else {
                break;
            }
        }
        for (id, to) in &changes[taken..] {
            assert!(
                !measured.contains(&(*id, *to)),
                "{id} to {to} out of the measured order in {}",
                tab.id
            );
        }
    }
    // Home's whole sequence, as Excel's.
    let home = changes(content::tab("home").unwrap());
    let ids: Vec<String> = home
        .iter()
        .map(|(id, to)| {
            let name = id.trim_start_matches("home.");
            if *to == FOLDED {
                format!("{name} folds")
            } else {
                format!("{name} {to}")
            }
        })
        .collect();
    assert_eq!(
        ids,
        [
            "styles 1",
            "styles 2",
            "styles 3",
            "styles 4",
            "clipboard 1",
            "editing 1",
            "cells 1",
            "alignment 1",
            "styles 5",
            "number 1",
            "editing 2",
            "alignment 2",
            "font 1",
            "editing folds",
            "cells folds",
            "number folds",
            "alignment folds",
            "font folds",
            "clipboard folds",
            // Excel never folds Styles: narrower than this, its band
            // scrolls (the sweep went on to 307 px of window).
        ]
    );
}

/// The groups that hold every control Excel's have, so that their widths
/// can be compared with Excel's. The others have controls left out and
/// are narrower. (The Arrange groups of Slicer and Timeline are whole too,
/// but share the templates of the others' and go through two of the three.)
const WHOLE: &[&str] = &[
    "home.clipboard",
    "home.font",
    "home.alignment",
    "home.number",
    "home.styles",
    "home.cells",
    "home.editing",
    "insert.controls",
    "insert.sparklines",
    "insert.links",
    "insert.comments",
    "insert.text",
    "page_layout.themes",
    "page_layout.page_setup",
    "page_layout.scale_to_fit",
    "page_layout.sheet_options",
    "page_layout.arrange",
    "formulas.function_library",
    "formulas.defined_names",
    "formulas.formula_auditing",
    "formulas.calculation",
    "data.queries_connections",
    "data.sort_filter",
    "data.forecast",
    "data.outline",
    "review.comments",
    "review.notes",
    "view.workbook_views",
    "view.zoom",
    "view.window",
    "table_design.properties",
    "table_design.tools",
    "table_design.table_style_options",
    "table_design.table_styles",
    "pivot_analyze.pivottable",
    "pivot_analyze.active_field",
    "pivot_analyze.group",
    "pivot_analyze.filter",
    "pivot_analyze.data",
    "pivot_analyze.actions",
    "pivot_analyze.show",
    "pivot_chart_analyze.pivotchart",
    "pivot_chart_analyze.filter",
    "pivot_chart_analyze.data",
    "pivot_chart_analyze.actions",
    "pivot_chart_analyze.show_hide",
    "pivot_design.layout",
    "pivot_design.pivottable_style_options",
    "pivot_design.pivottable_styles",
    "chart_design.chart_layouts",
    "chart_design.chart_styles",
    "chart_design.data",
    "chart_design.type",
    "chart_design.location",
    "chart_format.arrange",
    "picture_format.arrange",
    "shape_format.arrange",
    "sparkline.sparkline",
    "sparkline.type",
    "sparkline.show",
    "sparkline.style",
    "sparkline.group",
    "smartart_design.create_graphic",
    "smartart_design.layouts",
    "smartart_design.smartart_styles",
    "smartart_design.reset",
    "slicer.slicer",
    "slicer.slicer_styles",
    "slicer.buttons",
    "timeline.timeline",
    "timeline.timeline_styles",
    "timeline.show",
];

/// zcel's group with this id, when it holds all of Excel's controls.
fn whole(id: &str) -> Option<&'static Group> {
    WHOLE.contains(&id).then(|| {
        TABS.iter()
            .flat_map(|t| t.groups)
            .find(|g| g.id == id)
            .unwrap_or_else(|| panic!("no group {id}"))
    })
}

/// Controls zcel always shows that the Excel measured did not, each with
/// its group: Sheet Right-to-Left, which Excel shows only when a
/// right-to-left editing language is installed. Each is the first part
/// of its group, with a line after it.
const OURS: &[(&str, &str)] = &[(
    "page_layout.sheet_options",
    "page_layout.sheet_options.right_to_left",
)];

/// The width of `group` at each of its templates, then folded, as it
/// would be without the controls Excel did not show when it was
/// measured: what stands before the first of the group's other parts.
fn widths_as_measured(group: &Group, metrics: &Metrics) -> Vec<f32> {
    let mut widths = group_widths(group, metrics, &Segoe);
    let Some((_, extra)) = OURS.iter().find(|(id, _)| *id == group.id) else {
        return widths;
    };
    for (n, width) in widths.iter_mut().enumerate().take(group.templates.len()) {
        let layout = layout_group(group, Stage::Template(n as u8), metrics, &Segoe);
        let ours = layout
            .controls
            .iter()
            .find(|p| group.controls[p.control].id == *extra)
            .unwrap_or_else(|| panic!("no {extra}"));
        let next = layout
            .controls
            .iter()
            .filter(|p| group.controls[p.control].id != *extra)
            .map(|p| p.rect.x)
            .chain(layout.texts.iter().map(|t| t.1.x))
            .fold(f32::INFINITY, f32::min);
        *width -= next - ours.rect.x;
    }
    widths
}

/// How far a width worked out here may be from Excel's, in pixels.
const TOLERANCE: f32 = 30.;
/// The step of the sweep: Excel took a step between the width recorded
/// and this much above it.
const SWEEP: f32 = 40. / 3.;

/// Groups whose width Excel's layout was not matched within 6 px, and
/// how far off they may be. Sparkline Color, a split button, is 15 px
/// narrower with its label in Excel than its other labelled split
/// buttons are for the same text; why was not found.
const NOT_MATCHED: &[(&str, f32)] = &[("sparkline.style", 16.)];

/// The widths of the groups zcel holds whole, against Excel's: within a
/// few pixels each, the differences being kerning and the rounding of
/// Excel's own layout at 175%.
#[test]
fn whole_groups_are_as_wide_as_excels() {
    let metrics = Metrics::default();
    let mut off = Vec::new();
    let mut worst = 0f32;
    for tab in measured::TABS {
        for (id, templates, folded) in tab.groups {
            let Some(group) = whole(id) else {
                continue;
            };
            assert_eq!(group.templates.len(), templates.len(), "{id}");
            let ours = widths_as_measured(group, &metrics);
            let theirs = templates.iter().copied().map(Some).chain([*folded]);
            for (n, (ours, theirs)) in ours.iter().zip(theirs).enumerate() {
                let Some(theirs) = theirs else {
                    continue;
                };
                let by = ours - theirs;
                worst = worst.max(by.abs());
                let allowed = NOT_MATCHED
                    .iter()
                    .find(|(group, _)| group == id)
                    .map_or(6., |(_, by)| *by);
                if by.abs() > allowed {
                    off.push(format!("{id} stage {n}: {ours:.1} for {theirs:.1}"));
                }
            }
        }
    }
    assert!(off.is_empty(), "worst {worst:.1}\n{}", off.join("\n"));
}

/// The regression of the measurements: every tab with every group Excel
/// has (those zcel holds whole at the widths worked out here, the others
/// at Excel's measured widths), folded by `stages` along the measured
/// steps, takes each step at the window width Excel took it, within the
/// tolerance.
#[test]
fn each_step_is_taken_at_the_window_width_excel_took_it() {
    let metrics = Metrics::default();
    let mut off = Vec::new();
    for tab in measured::TABS {
        let steps = content::tab(tab.id).unwrap().steps;
        assert_eq!(steps.len(), tab.steps.len(), "{}", tab.id);
        let ids: Vec<&str> = tab.groups.iter().map(|g| g.0).collect();
        let widths: Vec<Vec<f32>> = tab
            .groups
            .iter()
            .map(|(id, templates, folded)| match whole(id) {
                Some(group) => widths_as_measured(group, &metrics),
                // A group the sweep never saw folded has no step that
                // folds it; any width does for the last place.
                None => templates
                    .iter()
                    .copied()
                    .chain([folded.unwrap_or(0.)])
                    .collect(),
            })
            .collect();
        // The stage each group has once each step is taken.
        let mut target = vec![0usize; ids.len()];
        let mut found = vec![None; steps.len()];
        let mut reached = Vec::new();
        for step in steps {
            for (id, to) in step.0 {
                let g = ids.iter().position(|i| i == id).unwrap();
                target[g] = if *to == FOLDED {
                    widths[g].len() - 1
                } else {
                    usize::from(*to)
                };
            }
            reached.push(target.clone());
        }
        // The widest window at which each step is taken.
        for halves in (600..=4400).rev() {
            let window = halves as f32 / 2.;
            let stage = stages(&ids, &widths, steps, window - EXCEL_FRAME);
            for (k, reached) in reached.iter().enumerate() {
                if found[k].is_none() && stage.iter().zip(reached).all(|(s, r)| s >= r) {
                    found[k] = Some(window);
                }
            }
        }
        for (k, (ours, theirs)) in found.iter().zip(tab.steps).enumerate() {
            let names: Vec<&str> = steps[k].0.iter().map(|s| s.0).collect();
            match ours {
                Some(ours)
                    if *ours >= theirs - TOLERANCE && *ours <= theirs + SWEEP + TOLERANCE => {}
                Some(ours) => off.push(format!(
                    "{names:?}: at {ours:.0} px, Excel between {theirs:.0} and {:.0}",
                    theirs + SWEEP
                )),
                None => off.push(format!("{names:?}: never taken, Excel at {theirs:.0}")),
            }
        }
    }
    assert!(off.is_empty(), "{}", off.join("\n"));
}

/// Prints every group at every template the way
/// `tools/excel_ribbon/layouts.py` prints Excel's sweep, in the sweep's
/// physical pixels at 175%, so the two can be read side by side:
/// `cargo test -p zcel dump_the_layouts -- --ignored --nocapture`.
#[test]
#[ignore = "a tool: prints zcel's layouts for comparing with Excel's"]
fn dump_the_layouts() {
    let metrics = Metrics::default();
    let px = |v: f32| (v * 1.75).round() as i32;
    for tab in TABS {
        println!("== {}", tab.id);
        for group in tab.groups {
            for n in 0..=group.templates.len() {
                let stage = if n < group.templates.len() {
                    Stage::Template(n as u8)
                } else {
                    Stage::Folded
                };
                let laid = layout_group(group, stage, &metrics, &Segoe);
                println!("-- {} t{n} w={:.1}", group.label, laid.width);
                let mut rows: Vec<(i32, i32, String)> = laid
                    .controls
                    .iter()
                    .map(|p| {
                        let c = &group.controls[p.control];
                        let r = p.rect;
                        let line = if p.form == Form::Large || p.form == Form::Collapsed {
                            format!("L[{}]{}@{}", c.label, px(r.w), px(r.x))
                        } else {
                            format!("{}@{},{}:{}", c.label, px(r.x), px(r.y), px(r.w))
                        };
                        (px(r.x), px(r.y), line)
                    })
                    .collect();
                rows.sort();
                for (_, _, line) in rows {
                    println!("     {line}");
                }
            }
        }
    }
}
