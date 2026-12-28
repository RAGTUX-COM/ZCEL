//! How a tab's groups fit a width: the size of every control in every
//! template, a group's width from them, and `fit`, which walks the tab's
//! steps until its groups fit the band.
//!
//! Everything here is a pure function of the content, the metrics and a
//! text measure, so the same width always folds the same way and widening
//! the window undoes steps in the reverse order with nothing remembered.
//!
//! The scheme (templates per group, widest first, and an ordered list of
//! steps per tab) is how Excel for Windows folds its ribbon, and the
//! sizes and the steps are measured from it (`docs/design-ribbon.md`,
//! "Folding, as measured"). Two ideas are adapted from OpenSheet
//! (<https://github.com/0xtlt/opensheet>, MIT OR Apache-2.0, commit
//! 8afdbbf9c99edfa2e36f00119eafd11c64add656), whose ribbon folds on the
//! same principle: the order used where nothing was measured (from the
//! rightmost group leftwards, a stage at a time, then folding), and
//! splitting a large control's label over two lines. OpenSheet keeps the
//! width each group needed and compares; here the steps are taken from
//! the start each time, which needs no memory.

use super::model::{Cell, Control, FOLDED, Form, Group, Kind, Part, Step, Tab};

#[cfg(test)]
mod measured;
#[cfg(test)]
mod tests;

/// The width of text in the ribbon's font. The app measures with GPUI's
/// text system; the tests with a table of advance widths.
pub trait Measure {
    fn text(&self, text: &str) -> f32;
}

/// The sizes of the ribbon's parts, in logical pixels. The defaults are
/// measured from Excel at 175% and divided: a size written `n / 7` was
/// `n / 4` physical pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Metrics {
    /// A group's height: the band without its padding.
    pub group_h: f32,
    /// Blank space at a group's left and right edges.
    pub group_pad: f32,
    /// Between two parts of a group, two cells of a row, two columns.
    pub gap: f32,
    /// Between two cells of a row set apart (`Cell::Gap`).
    pub wide_gap: f32,
    /// What a separator takes between two parts, gaps included.
    pub separator: f32,
    /// A small control's height, and the top of each row of three and of
    /// two.
    pub row_h: f32,
    pub rows3_y: [f32; 3],
    pub rows2_y: [f32; 2],
    /// A large control: its top, height, least width, the blank space
    /// added to its label's width, and the arrow a dropdown's or a split
    /// button's last line ends with.
    pub large_y: f32,
    pub large_h: f32,
    pub large_min_w: f32,
    pub large_pad: f32,
    pub arrow: f32,
    /// A small control showing its icon alone: a button, a dropdown, a
    /// split button that is never labelled, and one that is somewhere.
    pub icon_w: f32,
    pub icon_dropdown_w: f32,
    pub icon_split_w: f32,
    pub icon_split_wide_w: f32,
    /// What a small labelled control adds to its label's width: the icon
    /// and the padding of a button, of a dropdown, of a split button, of
    /// a check box.
    pub labeled: f32,
    pub labeled_dropdown: f32,
    pub labeled_split: f32,
    pub check: f32,
    /// What the label before a field adds to its own text's width.
    pub field_lead: f32,
    /// A gallery's band: its top, height, and what its scroll and More
    /// buttons add to the previews' width.
    pub gallery_y: f32,
    pub gallery_h: f32,
    pub gallery_chrome: f32,
    /// A folded group's button: its least width and the blank space added
    /// to its label's width.
    pub folded_min_w: f32,
    pub folded_pad: f32,
    /// A launcher's side; it sits at the group's bottom right corner.
    pub launcher: f32,
    /// The size of a group's label over the controls' text. A group whose
    /// gallery has shrunk to a button is never narrower than its label;
    /// Excel does not keep to that in Queries & Connections.
    pub group_label: f32,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            group_h: 96.,
            group_pad: 8.,
            gap: 12. / 7.,
            wide_gap: 32. / 7.,
            separator: 88. / 7.,
            row_h: 24.,
            rows3_y: [12. / 7., 192. / 7., 372. / 7.],
            rows2_y: [68. / 7., 292. / 7.],
            large_y: 12. / 7.,
            large_h: 536. / 7.,
            large_min_w: 288. / 7.,
            large_pad: 34.4 / 7.,
            arrow: 80. / 7.,
            icon_w: 180. / 7.,
            icon_dropdown_w: 40.,
            icon_split_w: 284. / 7.,
            icon_split_wide_w: 348. / 7.,
            labeled: 234. / 7.,
            labeled_dropdown: 45.,
            labeled_split: 57.5,
            check: 174. / 7.,
            field_lead: 200. / 7.,
            gallery_y: 48. / 7.,
            gallery_h: 440. / 7.,
            gallery_chrome: 220. / 7.,
            folded_min_w: 384. / 7.,
            folded_pad: 132. / 7.,
            launcher: 16.,
            group_label: 11. / 12.,
        }
    }
}

/// What Excel keeps of its window's width beside the groups of a tab: a
/// margin at the left, the room of the Ribbon Display Options button at
/// the right, and a slack of 5 px (it takes a step as soon as the groups
/// come within that of the band's edge). Measured over every step of the
/// sweeps, which all agree on it.
#[cfg(test)]
pub const EXCEL_FRAME: f32 = 916. / 7.;

/// A step that does not make the tab narrower by this much is not taken.
const MIN_GAIN: f32 = 0.5;
/// Nor one that folds a group for less than this.
const MIN_FOLD_GAIN: f32 = 12.;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// How a group is shown: at one of its templates, or as one button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    Template(u8),
    Folded,
}

/// A control where a template puts it. `control` is its index in the
/// group's controls; the rectangle is relative to the group.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub control: usize,
    pub form: Form,
    pub rect: Rect,
}

/// A group laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupLayout {
    pub stage: Stage,
    /// Its left edge in the band.
    pub x: f32,
    pub width: f32,
    /// Its controls, in the order of the template. Empty when folded: the
    /// group is then one button over its whole rectangle, and its popup
    /// is the group at its first template.
    pub controls: Vec<Placed>,
    /// Captions that are not controls.
    pub texts: Vec<(&'static str, Rect)>,
    /// The x of each separator line.
    pub separators: Vec<f32>,
    pub launcher: Option<Rect>,
}

/// A tab laid out in a width.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub groups: Vec<GroupLayout>,
    /// The width of the groups together.
    pub width: f32,
    /// How much of it does not fit, everything folded that can be: the
    /// groups then scroll sideways. Zero when it fits.
    pub overflow: f32,
}

/// The lines a large control's label is drawn on: one, or two where it
/// has a space or a slash, split at the one that makes the control
/// narrowest (a dropdown's or a split button's arrow ends the last line;
/// a slash stays on the first). Measured against Excel, which splits
/// "Format as Table" after "as" and not at its middle, and "Win/Loss"
/// after its slash; OpenSheet, from which the two-line label is taken,
/// splits labels over 11 characters at the space nearest the middle.
pub fn label_lines(
    label: &'static str,
    arrow: bool,
    metrics: &Metrics,
    measure: &dyn Measure,
) -> (&'static str, Option<&'static str>) {
    let arrow = if arrow { metrics.arrow } else { 0. };
    label
        .match_indices([' ', '/'])
        .map(|(at, by)| (&label[..at + usize::from(by == "/")], &label[at + 1..]))
        .map(|(a, b)| (measure.text(a).max(measure.text(b) + arrow), a, b))
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .map_or((label, None), |(_, a, b)| (a, Some(b)))
}

/// The width of a large button with this label: a large control, or
/// with more padding the button a group folds into.
fn large_width(
    label: &'static str,
    arrow: bool,
    pad: f32,
    min: f32,
    metrics: &Metrics,
    measure: &dyn Measure,
) -> f32 {
    let text = match label_lines(label, arrow, metrics, measure) {
        // The arrow goes under a label of one line.
        (one, None) => measure.text(one),
        (a, Some(b)) => {
            let arrow = if arrow { metrics.arrow } else { 0. };
            measure.text(a).max(measure.text(b) + arrow)
        }
    };
    (text + pad).max(min)
}

/// The width of the button `group` folds into.
fn folded_width(group: &Group, metrics: &Metrics, measure: &dyn Measure) -> f32 {
    large_width(
        group.label,
        true,
        metrics.folded_pad,
        metrics.folded_min_w,
        metrics,
        measure,
    )
}

/// Whether a split button of `group` shows its label in some template:
/// Excel then draws it wider where it shows its icon alone.
fn labeled_somewhere(group: &Group, name: &str) -> bool {
    group.templates.iter().flat_map(|t| t.0).any(|part| {
        let labeled = |cell: &Cell| matches!(cell, Cell::Labeled(n) if *n == name);
        match part {
            Part::Large(n) => *n == name,
            Part::Stack(_, cells) => cells.iter().any(labeled),
            Part::Rows(rows) => rows.iter().any(|cells| cells.iter().any(labeled)),
            Part::Gallery(..) | Part::Separator => false,
        }
    })
}

/// The control a template names. The content's tests check that every
/// name is one of the group's.
fn named(group: &Group, name: &str) -> (usize, &'static Control) {
    group
        .control(name)
        .unwrap_or_else(|| panic!("{} has no control {name}", group.id))
}

/// A field's width: a combo box at its n-th, a spin box, a text field.
fn field_width(control: &Control, nth: u8) -> f32 {
    match control.kind {
        Kind::Combo { widths, .. } => widths
            .get(usize::from(nth))
            .or(widths.last())
            .copied()
            .unwrap_or(0.),
        Kind::Spin { width } | Kind::TextField { width } => width,
        _ => 0.,
    }
}

/// A cell's control, form and width; `None` for a gap. A caption has no
/// control.
fn cell(
    group: &Group,
    cell: &Cell,
    metrics: &Metrics,
    measure: &dyn Measure,
) -> Option<(Option<(usize, Form)>, f32)> {
    Some(match cell {
        Cell::Gap => return None,
        Cell::Text(text) => (None, measure.text(text)),
        Cell::Field(name, nth) => {
            let (index, control) = named(group, name);
            (
                Some((index, Form::Narrow(*nth))),
                field_width(control, *nth),
            )
        }
        Cell::Labeled(name) => {
            let (index, control) = named(group, name);
            let text = measure.text(control.caption());
            let width = match control.kind {
                Kind::Button | Kind::Toggle => text + metrics.labeled,
                Kind::Dropdown { .. } | Kind::Gallery { .. } => text + metrics.labeled_dropdown,
                Kind::Split { .. } => text + metrics.labeled_split,
                Kind::CheckBox => text + metrics.check,
                // The label, a colon, and the field after them.
                Kind::Combo { .. } | Kind::Spin { .. } | Kind::TextField { .. } => {
                    text + measure.text(":") + metrics.field_lead + field_width(control, 0)
                }
            };
            (Some((index, Form::Labeled)), width)
        }
        Cell::Icon(name) => {
            let (index, control) = named(group, name);
            let width = match control.kind {
                Kind::Split { .. } if labeled_somewhere(group, name) => metrics.icon_split_wide_w,
                Kind::Split { .. } => metrics.icon_split_w,
                Kind::Button | Kind::Toggle | Kind::CheckBox => metrics.icon_w,
                _ => metrics.icon_dropdown_w,
            };
            (Some((index, Form::Icon)), width)
        }
    })
}

/// `group` laid out at `stage`, its left edge at 0.
pub fn layout_group(
    group: &Group,
    stage: Stage,
    metrics: &Metrics,
    measure: &dyn Measure,
) -> GroupLayout {
    let mut out = GroupLayout {
        stage,
        x: 0.,
        width: 0.,
        controls: Vec::new(),
        texts: Vec::new(),
        separators: Vec::new(),
        launcher: None,
    };
    let template = match stage {
        Stage::Template(n) => group.templates.get(usize::from(n)),
        Stage::Folded => None,
    };
    let Some(template) = template else {
        out.stage = Stage::Folded;
        out.width = folded_width(group, metrics, measure);
        return out;
    };

    let mut x = metrics.group_pad;
    // No gap before the first part, nor on either side of a separator.
    let mut joined = true;
    for part in template.0 {
        if matches!(part, Part::Separator) {
            out.separators.push(x + metrics.separator / 2.);
            x += metrics.separator;
            joined = true;
            continue;
        }
        if !joined {
            x += metrics.gap;
        }
        joined = false;
        match part {
            Part::Separator => {}
            Part::Large(name) => {
                let (index, control) = named(group, name);
                let w = large_width(
                    control.caption(),
                    control.has_arrow(),
                    metrics.large_pad,
                    metrics.large_min_w,
                    metrics,
                    measure,
                );
                let form = match control.kind {
                    Kind::Gallery { .. } => Form::Collapsed,
                    _ => Form::Large,
                };
                out.controls.push(Placed {
                    control: index,
                    form,
                    rect: Rect {
                        x,
                        y: metrics.large_y,
                        w,
                        h: metrics.large_h,
                    },
                });
                x += w;
            }
            Part::Gallery(name, nth) => {
                let (index, control) = named(group, name);
                let w = match control.kind {
                    Kind::Gallery { columns, item, .. } => {
                        let shown = columns.get(usize::from(*nth)).or(columns.last());
                        f32::from(shown.copied().unwrap_or(1)) * item + metrics.gallery_chrome
                    }
                    _ => 0.,
                };
                out.controls.push(Placed {
                    control: index,
                    form: Form::Narrow(*nth),
                    rect: Rect {
                        x,
                        y: metrics.gallery_y,
                        w,
                        h: metrics.gallery_h,
                    },
                });
                x += w;
            }
            Part::Stack(rows, cells) => {
                let ys: &[f32] = if *rows == 2 {
                    &metrics.rows2_y
                } else {
                    &metrics.rows3_y
                };
                for (n, column) in cells.chunks(ys.len()).enumerate() {
                    if n > 0 {
                        x += metrics.gap;
                    }
                    let mut widest = 0f32;
                    for (c, y) in column.iter().zip(ys) {
                        let Some((control, w)) = cell(group, c, metrics, measure) else {
                            continue;
                        };
                        place(&mut out, c, control, x, *y, w, metrics);
                        widest = widest.max(w);
                    }
                    // Fields over each other end at one edge.
                    let fields = column.iter().all(|c| match c {
                        Cell::Labeled(name) => matches!(
                            named(group, name).1.kind,
                            Kind::Combo { .. } | Kind::Spin { .. }
                        ),
                        _ => false,
                    });
                    if fields {
                        let first = out.controls.len() - column.len();
                        for placed in &mut out.controls[first..] {
                            placed.rect.w = widest;
                        }
                    }
                    x += widest;
                }
            }
            Part::Rows(rows) => {
                let ys: &[f32] = if rows.len() == 2 {
                    &metrics.rows2_y
                } else {
                    &metrics.rows3_y
                };
                let mut end = x;
                for (cells, y) in rows.iter().zip(ys) {
                    let mut cx = x;
                    // The gap before the next cell: none before the first.
                    let mut gap = 0.;
                    for c in *cells {
                        let Some((control, w)) = cell(group, c, metrics, measure) else {
                            gap = metrics.wide_gap;
                            continue;
                        };
                        cx += gap;
                        place(&mut out, c, control, cx, *y, w, metrics);
                        cx += w;
                        gap = metrics.gap;
                    }
                    end = end.max(cx);
                }
                x = end;
            }
        }
    }
    out.width = x + metrics.group_pad;
    let label = measure.text(group.label) * metrics.group_label;
    let shrunk = out.controls.iter().any(|c| c.form == Form::Collapsed);
    if shrunk && label > out.width {
        let by = (label - out.width) / 2.;
        for control in &mut out.controls {
            control.rect.x += by;
        }
        out.width = label;
    }
    out.launcher = group.launcher.as_ref().map(|_| Rect {
        x: out.width - metrics.launcher,
        y: metrics.group_h - metrics.launcher,
        w: metrics.launcher,
        h: metrics.launcher,
    });
    out
}

/// Records a cell of a row at `x`, `y`.
fn place(
    out: &mut GroupLayout,
    cell: &Cell,
    control: Option<(usize, Form)>,
    x: f32,
    y: f32,
    w: f32,
    metrics: &Metrics,
) {
    let rect = Rect {
        x,
        y,
        w,
        h: metrics.row_h,
    };
    match (control, cell) {
        (Some((control, form)), _) => out.controls.push(Placed {
            control,
            form,
            rect,
        }),
        (None, Cell::Text(text)) => out.texts.push((text, rect)),
        (None, _) => {}
    }
}

/// The width of `group` at `stage`.
pub fn group_width(group: &Group, stage: Stage, metrics: &Metrics, measure: &dyn Measure) -> f32 {
    layout_group(group, stage, metrics, measure).width
}

/// The width of `group` at each of its templates, then folded.
pub fn group_widths(group: &Group, metrics: &Metrics, measure: &dyn Measure) -> Vec<f32> {
    (0..group.templates.len())
        .map(|n| Stage::Template(n as u8))
        .chain([Stage::Folded])
        .map(|stage| group_width(group, stage, metrics, measure))
        .collect()
}

/// The stage of each group at which they fit `available`: an index into
/// its `widths`, of which the last is its width folded. `ids` name the
/// groups for the `steps`, which are taken in order from none taken, as
/// far as needed and no further; a step naming a group that is not there
/// has nothing to act on. A tab with measured steps does nothing past
/// them: Excel leaves some groups open however narrow its window (Home's
/// Styles, Page Layout's Page Setup, Formulas' Calculation) and scrolls
/// the band instead. A tab with no steps, one nobody measured, goes from
/// the right: a template at a time across the tab, then folding.
pub fn stages(ids: &[&str], widths: &[Vec<f32>], steps: &[Step], available: f32) -> Vec<usize> {
    let mut stage = vec![0usize; widths.len()];
    let total = |stage: &[usize]| -> f32 { stage.iter().zip(widths).map(|(s, w)| w[*s]).sum() };
    let folded = |g: usize| widths[g].len() - 1;
    let mut width = total(&stage);

    for step in steps {
        if width <= available {
            return stage;
        }
        let before = stage.clone();
        let mut folds = false;
        for (id, to) in step.0 {
            let Some(g) = ids.iter().position(|i| i == id) else {
                continue;
            };
            let to = if *to == FOLDED {
                folded(g)
            } else if usize::from(*to) < folded(g) {
                usize::from(*to)
            } else {
                continue;
            };
            if to > stage[g] {
                stage[g] = to;
                folds |= to == folded(g);
            }
        }
        let after = total(&stage);
        let gain = if folds { MIN_FOLD_GAIN } else { MIN_GAIN };
        if after > width - gain {
            stage = before;
        } else {
            width = after;
        }
    }

    if !steps.is_empty() {
        return stage;
    }
    // Unmeasured: each group's next template, from the right, as long as
    // one gains something.
    let mut tried = vec![false; widths.len()];
    loop {
        let mut moved = false;
        for g in (0..widths.len()).rev() {
            if width <= available {
                return stage;
            }
            if tried[g] || stage[g] + 1 >= folded(g) {
                continue;
            }
            let gain = widths[g][stage[g]] - widths[g][stage[g] + 1];
            if gain < MIN_GAIN {
                tried[g] = true;
                continue;
            }
            stage[g] += 1;
            width -= gain;
            moved = true;
        }
        if !moved {
            break;
        }
    }
    // Then folding, from the right.
    for g in (0..widths.len()).rev() {
        if width <= available {
            break;
        }
        let gain = widths[g][stage[g]] - widths[g][folded(g)];
        if stage[g] < folded(g) && gain >= MIN_FOLD_GAIN {
            stage[g] = folded(g);
            width -= gain;
        }
    }
    stage
}

/// `tab` laid out in `available` pixels: its groups at the stages that
/// fit, left to right with nothing between them (a group's padding is
/// its own).
pub fn fit(tab: &Tab, available: f32, metrics: &Metrics, measure: &dyn Measure) -> Layout {
    let ids: Vec<&str> = tab.groups.iter().map(|g| g.id).collect();
    let widths: Vec<Vec<f32>> = tab
        .groups
        .iter()
        .map(|g| group_widths(g, metrics, measure))
        .collect();
    let stage = stages(&ids, &widths, tab.steps, available);
    let mut x = 0.;
    let groups = tab
        .groups
        .iter()
        .zip(stage)
        .map(|(group, stage)| {
            let stage = if stage < group.templates.len() {
                Stage::Template(stage as u8)
            } else {
                Stage::Folded
            };
            let mut layout = layout_group(group, stage, metrics, measure);
            layout.x = x;
            x += layout.width;
            layout
        })
        .collect();
    Layout {
        groups,
        width: x,
        overflow: (x - available).max(0.),
    }
}
