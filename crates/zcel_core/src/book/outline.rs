//! Row and column groups: the outline Excel draws beside the headers.
//!
//! Each row and column has a level, 0 for one in no group and up to 7 for
//! one in seven nested groups. A group is a run of neighbouring lines at
//! or above a level; the line just after it (below or to the right) is its
//! summary line, or the line just before it when the sheet puts summaries
//! above or to the left. Collapsing a group hides its lines and marks the
//! summary line collapsed, which is what a file records (`outlineLevel`
//! and `collapsed` on `<row>` and `<col>`, `<outlinePr>` for the side).
//!
//! The marks are kept as Excel keeps them, found by doing each command in
//! Excel and reading what it saves (`tools/oracle/windows/make-outline.ps1`):
//! a mark is a remembered state, not a count of hidden lines. Hiding an
//! outer group leaves the marks of the groups inside it alone, so showing
//! it again shows only what was showing before.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::RangeInclusive;

use super::{Book, Grid, LineSet};
use crate::lines::LinesMap;
use crate::{Axis, CellRange, LineEdit, SheetId};

/// The deepest level a row or column can have: seven groups, which with
/// the lines in no group makes the eight levels Excel's buttons show.
pub const MAX_OUTLINE_LEVEL: u8 = 7;

/// The groups along one axis.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct AxisOutline {
    /// The level of each line in a group; lines in none are left out.
    levels: BTreeMap<u32, u8>,
    /// The lines marked collapsed.
    collapsed: BTreeSet<u32>,
    /// Summary lines come before their groups (above, or to the left).
    summary_before: bool,
}

/// A sheet's groups of rows and of columns.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Outline {
    rows: AxisOutline,
    cols: AxisOutline,
    /// The outline bar is not shown (`showOutlineSymbols="0"`, Ctrl+8).
    symbols_hidden: bool,
}

impl Outline {
    fn axis(&self, axis: Axis) -> &AxisOutline {
        match axis {
            Axis::Rows => &self.rows,
            Axis::Cols => &self.cols,
        }
    }

    fn axis_mut(&mut self, axis: Axis) -> &mut AxisOutline {
        match axis {
            Axis::Rows => &mut self.rows,
            Axis::Cols => &mut self.cols,
        }
    }

    /// How many groups a row is in.
    pub(super) fn row_level(&self, row: u32) -> u8 {
        self.rows.level(row)
    }

    /// Whether any row is in a group among `rows`.
    pub(super) fn has_rows_in(&self, rows: RangeInclusive<u32>) -> bool {
        self.rows.levels.range(rows).next().is_some()
    }
}

/// Why a group command did nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutlineError {
    NoSuchSheet,
    /// Every line chosen is already in seven groups.
    TooDeep,
    /// None of the lines chosen is in a group, or summarises one.
    NotGrouped,
    /// Auto Outline found no formula that summarises rows or columns.
    NoOutline,
}

impl OutlineError {
    pub const fn message(&self) -> &'static str {
        match self {
            Self::NoSuchSheet => "That sheet no longer exists",
            Self::TooDeep => "Rows and columns can be in at most seven groups",
            Self::NotGrouped => "There is no group here",
            Self::NoOutline => "Cannot create an outline.",
        }
    }
}

impl fmt::Display for OutlineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for OutlineError {}

/// What [`Book::undo_outline`] needs to reverse a group command: the
/// sheet's groups and hidden lines as they were.
#[derive(Debug, Clone)]
pub struct OutlineUndo {
    sheet: SheetId,
    outline: Outline,
    hidden_rows: LineSet,
    hidden_cols: LineSet,
}

impl OutlineUndo {
    pub fn sheet(&self) -> SheetId {
        self.sheet
    }
}

/// One group, as the outline bar beside the headers draws it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutlineGroup {
    /// 1 for an outermost group, up to [`MAX_OUTLINE_LEVEL`].
    pub level: u8,
    /// Its first and last line.
    pub first: u32,
    pub last: u32,
    /// The line its button sits on, unless the group reaches the edge of
    /// the sheet on that side.
    pub summary: Option<u32>,
    /// Every line of it is hidden, so its button shows a plus.
    pub collapsed: bool,
}

/// What the outline bar draws beside one row or column on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutlineMark {
    pub line: u32,
    /// How many groups the line is in: a bracket passes it at each of
    /// those levels, and a dot stands at the next unless a button does.
    pub level: u8,
    /// Bit `d - 1` is set when the bracket of the line's group at depth
    /// `d` ends here, at the end away from the summary line: the first
    /// line of the group on screen, or the last when summaries come
    /// before.
    pub ends: u8,
    /// The line summarises a group, so a button stands at the level after
    /// its own: `Some(true)` a plus (the group is all hidden),
    /// `Some(false)` a minus.
    pub button: Option<bool>,
}

/// One axis of a sheet's outline with the lines hidden along it, which
/// the commands change together.
struct Lines<'a> {
    outline: &'a mut AxisOutline,
    hidden: &'a mut LineSet,
    size: u32,
}

fn lines(grid: &mut Grid, axis: Axis) -> Lines<'_> {
    let size = axis.size();
    match axis {
        Axis::Rows => Lines {
            outline: &mut grid.outline.rows,
            hidden: &mut grid.hidden_rows,
            size,
        },
        Axis::Cols => Lines {
            outline: &mut grid.outline.cols,
            hidden: &mut grid.hidden_cols,
            size,
        },
    }
}

impl AxisOutline {
    fn level(&self, line: u32) -> u8 {
        self.levels.get(&line).copied().unwrap_or(0)
    }

    /// The run of neighbouring lines at `depth` or deeper that holds
    /// `line`, which is itself that deep.
    fn run_at(&self, line: u32, depth: u8) -> (u32, u32) {
        let mut last = line;
        for (&l, &level) in self.levels.range(line + 1..) {
            if l != last + 1 || level < depth {
                break;
            }
            last = l;
        }
        let mut first = line;
        for (&l, &level) in self.levels.range(..line).rev() {
            if l + 1 != first || level < depth {
                break;
            }
            first = l;
        }
        (first, last)
    }

    /// The line a group's button sits on: the one after it, or before it.
    fn summary_of(&self, (first, last): (u32, u32), size: u32) -> Option<u32> {
        if self.summary_before {
            first.checked_sub(1)
        } else {
            Some(last + 1).filter(|l| *l < size)
        }
    }

    /// The group `line` is the summary of: the deeper lines beside it.
    fn own_group(&self, line: u32, size: u32) -> Option<(u32, u32)> {
        let level = self.level(line);
        let beside = if self.summary_before {
            Some(line + 1).filter(|l| *l < size)?
        } else {
            line.checked_sub(1)?
        };
        (self.level(beside) > level).then(|| self.run_at(beside, level + 1))
    }

    /// Every line that summarises a group, in order.
    fn summaries(&self, size: u32) -> Vec<u32> {
        let mut found: Vec<u32> = self
            .levels
            .iter()
            .filter_map(|(&line, &level)| {
                let beside = if self.summary_before {
                    line.checked_sub(1)?
                } else {
                    Some(line + 1).filter(|l| *l < size)?
                };
                (self.level(beside) < level).then_some(beside)
            })
            .collect();
        found.dedup();
        found
    }

    /// The group a Show Detail or Hide Detail on `line` means, with its
    /// summary line and its level: the one `line` summarises, or else the
    /// innermost one it is in.
    fn target(&self, line: u32, size: u32) -> Option<Target> {
        let level = self.level(line);
        if let Some(group) = self.own_group(line, size) {
            return Some(Target {
                group,
                summary: Some(line),
                level: level + 1,
            });
        }
        (level > 0).then(|| {
            let group = self.run_at(line, level);
            Target {
                group,
                summary: self.summary_of(group, size),
                level,
            }
        })
    }
}

/// A group a command acts on.
struct Target {
    group: (u32, u32),
    summary: Option<u32>,
    level: u8,
}

impl Lines<'_> {
    fn all_hidden(&self, (first, last): (u32, u32)) -> bool {
        self.hidden.contains_all(first..=last)
    }

    /// Takes the collapsed mark off every group the lines given are in:
    /// they show, so none of those groups is collapsed. The lines come in
    /// ascending order.
    fn showing(&mut self, shown: impl IntoIterator<Item = u32>) {
        // The run last found at each depth, which later lines are mostly in.
        let mut runs: [Option<(u32, u32)>; MAX_OUTLINE_LEVEL as usize + 1] = Default::default();
        for line in shown {
            for depth in 1..=self.outline.level(line).min(MAX_OUTLINE_LEVEL) {
                let known = &mut runs[usize::from(depth)];
                if known.is_some_and(|(first, last)| (first..=last).contains(&line)) {
                    continue;
                }
                let run = self.outline.run_at(line, depth);
                *known = Some(run);
                if let Some(summary) = self.outline.summary_of(run, self.size) {
                    self.outline.collapsed.remove(&summary);
                }
            }
        }
    }

    /// Marks `line` collapsed when the group it summarises is all hidden.
    fn settle(&mut self, line: u32) {
        if line < self.size
            && let Some(group) = self.outline.own_group(line, self.size)
            && self.all_hidden(group)
        {
            self.outline.collapsed.insert(line);
        }
    }

    fn group(&mut self, range: RangeInclusive<u32>) -> Result<(), OutlineError> {
        if range
            .clone()
            .all(|l| self.outline.level(l) >= MAX_OUTLINE_LEVEL)
        {
            return Err(OutlineError::TooDeep);
        }
        for line in range.clone() {
            let level = self.outline.levels.entry(line).or_insert(0);
            *level = (*level + 1).min(MAX_OUTLINE_LEVEL);
        }
        let shown: Vec<u32> = range.filter(|l| !self.hidden.contains(l)).collect();
        self.showing(shown);
        Ok(())
    }

    fn ungroup(&mut self, range: RangeInclusive<u32>) -> Result<(), OutlineError> {
        let grouped: Vec<u32> = self
            .outline
            .levels
            .range(range)
            .map(|(line, _)| *line)
            .collect();
        if grouped.is_empty() {
            return Err(OutlineError::NotGrouped);
        }
        for line in &grouped {
            match self.outline.levels.get_mut(line) {
                Some(level) if *level > 1 => *level -= 1,
                _ => {
                    self.outline.levels.remove(line);
                }
            }
        }
        // A line that left a hidden group may now be what summarises the
        // rest of it.
        for line in grouped {
            self.settle(line);
        }
        Ok(())
    }

    fn hide_detail(&mut self, line: u32) -> Result<(), OutlineError> {
        let target = self
            .outline
            .target(line, self.size)
            .ok_or(OutlineError::NotGrouped)?;
        self.hidden.insert_run(target.group.0, target.group.1);
        self.outline.collapsed.extend(target.summary);
        Ok(())
    }

    fn show_detail(&mut self, line: u32) -> Result<(), OutlineError> {
        let target = self
            .outline
            .target(line, self.size)
            .ok_or(OutlineError::NotGrouped)?;
        if let Some(summary) = target.summary {
            self.outline.collapsed.remove(&summary);
        }
        self.show_group(target.group, target.level, target.summary);
        // The group shows, so the groups around it are not collapsed.
        let shown: Vec<u32> = (target.group.0..=target.group.1)
            .filter(|l| !self.hidden.contains(l))
            .collect();
        self.showing(shown);
        Ok(())
    }

    /// Shows the lines of a group at `depth`, and of the groups inside it
    /// that are not marked collapsed. `opened` is the summary line whose
    /// mark was just taken off.
    fn show_group(&mut self, (first, last): (u32, u32), depth: u8, opened: Option<u32>) {
        let mut line = first;
        while line <= last {
            if self.outline.level(line) <= depth {
                self.hidden.remove(&line);
                line += 1;
                continue;
            }
            let mut end = line;
            while end < last && self.outline.level(end + 1) > depth {
                end += 1;
            }
            let summary = self.outline.summary_of((line, end), self.size);
            let shut =
                summary.is_some_and(|s| Some(s) != opened && self.outline.collapsed.contains(&s));
            if !shut {
                self.show_group((line, end), depth + 1, opened);
            }
            line = end + 1;
        }
    }

    /// The lines of `range` that show, with their levels (0 for a line in
    /// no group), in order. Only lines in a group, and the line beside
    /// each one that may summarise it, are listed.
    fn showing_in(&self, range: &RangeInclusive<u32>) -> Vec<(u32, u8)> {
        let mut found: Vec<(u32, u8)> = Vec::new();
        let push = |found: &mut Vec<(u32, u8)>, line: u32, level: u8| {
            if range.contains(&line)
                && !self.hidden.contains(&line)
                && found.last().is_none_or(|(l, _)| *l < line)
            {
                found.push((line, level));
            }
        };
        let first = range.start().saturating_sub(1);
        let last = range.end().saturating_add(1).min(self.size - 1);
        for (&line, &level) in self.outline.levels.range(first..=last) {
            // The line before a group shows up before the group does.
            if let Some(before) = line.checked_sub(1)
                && self.outline.level(before) == 0
            {
                push(&mut found, before, 0);
            }
            push(&mut found, line, level);
            if line < last && self.outline.level(line + 1) == 0 {
                push(&mut found, line + 1, 0);
            }
        }
        found
    }

    /// The ribbon's Hide Detail over a selection of lines, as Excel does
    /// it (found by running the command over selections of two outlines,
    /// see the tests): one line hides the group it summarises or else the
    /// innermost one it is in; of several, those at the deepest level
    /// among them do that, and so does a summary line whose group's last
    /// line is selected with it and summarises nothing itself.
    fn hide_detail_in(&mut self, range: RangeInclusive<u32>) -> Result<(), OutlineError> {
        let lines = self.showing_in(&range);
        let single = range.start() == range.end();
        let deepest = lines.iter().map(|(_, level)| *level).max().unwrap_or(0);
        let mut acting = Vec::new();
        for (i, &(line, level)) in lines.iter().enumerate() {
            let own = self.outline.own_group(line, self.size).is_some();
            if single || (deepest > 0 && level == deepest) {
                acting.push(line);
                continue;
            }
            // The line its group ends on, at the side away from this one.
            let beside = if self.outline.summary_before {
                lines.get(i + 1).filter(|(l, _)| *l == line + 1)
            } else {
                i.checked_sub(1)
                    .map(|k| &lines[k])
                    .filter(|(l, _)| *l + 1 == line)
            };
            if own
                && beside.is_some_and(|&(b, l)| {
                    l == level + 1 && self.outline.own_group(b, self.size).is_none()
                })
            {
                acting.push(line);
            }
        }
        let mut done = false;
        for line in acting {
            // A line an earlier one hid has nothing left to hide.
            if !self.hidden.contains(&line) {
                done |= self.hide_detail(line).is_ok();
            }
        }
        if done {
            Ok(())
        } else {
            Err(OutlineError::NotGrouped)
        }
    }

    /// The ribbon's Show Detail over a selection of lines: each summary
    /// line that shows opens its group, or when that is open already, the
    /// collapsed groups just inside it.
    fn show_detail_in(&mut self, range: RangeInclusive<u32>) -> Result<(), OutlineError> {
        let mut done = false;
        for (line, level) in self.showing_in(&range) {
            let Some(group) = self.outline.own_group(line, self.size) else {
                continue;
            };
            if self.all_hidden(group) {
                done |= self.show_detail(line).is_ok();
                continue;
            }
            let inside: Vec<u32> = (group.0..=group.1)
                .filter(|l| !self.hidden.contains(l) && self.outline.level(*l) == level + 1)
                .filter(|l| {
                    self.outline
                        .own_group(*l, self.size)
                        .is_some_and(|g| self.all_hidden(g))
                })
                .collect();
            for summary in inside {
                done |= self.show_detail(summary).is_ok();
            }
        }
        if done {
            Ok(())
        } else {
            Err(OutlineError::NotGrouped)
        }
    }

    /// Shows the lines above level `levels` and hides the rest, as the
    /// numbered buttons do: 1 shows only the lines in no group.
    fn show_levels(&mut self, levels: u8) {
        for (&line, &level) in &self.outline.levels {
            if level >= levels {
                self.hidden.insert(line);
            } else {
                self.hidden.remove(&line);
            }
        }
        for summary in self.outline.summaries(self.size) {
            if self.outline.level(summary) + 1 == levels {
                self.outline.collapsed.insert(summary);
            } else {
                self.outline.collapsed.remove(&summary);
            }
        }
    }

    fn clear(&mut self, range: RangeInclusive<u32>) {
        let grouped: Vec<u32> = self
            .outline
            .levels
            .range(range)
            .map(|(line, _)| *line)
            .collect();
        for line in &grouped {
            self.hidden.remove(line);
        }
        self.showing(grouped.iter().copied());
        for line in &grouped {
            self.outline.levels.remove(line);
        }
    }

    fn set_hidden(&mut self, range: RangeInclusive<u32>, hidden: bool) {
        let first = *range.start();
        if hidden {
            self.hidden.insert_run(first, *range.end());
            // Hiding the last showing lines of a group collapses it: Excel
            // looks at the groups the first line hidden is in.
            for depth in 1..=self.outline.level(first) {
                let run = self.outline.run_at(first, depth);
                if self.all_hidden(run)
                    && let Some(summary) = self.outline.summary_of(run, self.size)
                {
                    self.outline.collapsed.insert(summary);
                }
            }
        } else {
            self.hidden.remove_all(range.clone());
            let grouped: Vec<u32> = self
                .outline
                .levels
                .range(range)
                .map(|(line, _)| *line)
                .collect();
            self.showing(grouped);
        }
    }

    fn set_summary_before(&mut self, before: bool) {
        if self.outline.summary_before == before {
            return;
        }
        self.outline.summary_before = before;
        // Each showing line that now summarises a group is marked by
        // whether that group shows. A line that summarises none keeps the
        // mark it had, as Excel leaves it.
        for summary in self.outline.summaries(self.size) {
            if self.hidden.contains(&summary) {
                continue;
            }
            let Some(group) = self.outline.own_group(summary, self.size) else {
                continue;
            };
            if self.all_hidden(group) {
                self.outline.collapsed.insert(summary);
            } else {
                self.outline.collapsed.remove(&summary);
            }
        }
    }
}

impl Book {
    /// How many groups a row or column is in.
    pub fn outline_level(&self, sheet: SheetId, axis: Axis, line: u32) -> u8 {
        self.grid(sheet)
            .map_or(0, |g| g.outline.axis(axis).level(line))
    }

    /// Every row or column in a group, with its level, in order.
    pub fn outline_levels(
        &self,
        sheet: SheetId,
        axis: Axis,
    ) -> impl Iterator<Item = (u32, u8)> + '_ {
        self.grid(sheet)
            .into_iter()
            .flat_map(move |g| g.outline.axis(axis).levels.iter().map(|(l, n)| (*l, *n)))
    }

    /// The deepest level along an axis: 0 when it has no groups.
    pub fn outline_depth(&self, sheet: SheetId, axis: Axis) -> u8 {
        self.outline_levels(sheet, axis)
            .map(|(_, level)| level)
            .max()
            .unwrap_or(0)
    }

    /// Whether a line is marked collapsed, as files record it on the
    /// summary line of a collapsed group.
    pub fn is_outline_collapsed(&self, sheet: SheetId, axis: Axis, line: u32) -> bool {
        self.grid(sheet)
            .is_some_and(|g| g.outline.axis(axis).collapsed.contains(&line))
    }

    /// Every line marked collapsed, in order.
    pub fn outline_collapsed(&self, sheet: SheetId, axis: Axis) -> impl Iterator<Item = u32> + '_ {
        self.grid(sheet)
            .into_iter()
            .flat_map(move |g| g.outline.axis(axis).collapsed.iter().copied())
    }

    /// Whether summary rows are above their groups (for [`Axis::Rows`]) or
    /// summary columns to the left of theirs. Excel's default is below and
    /// to the right.
    pub fn outline_summary_before(&self, sheet: SheetId, axis: Axis) -> bool {
        self.grid(sheet)
            .is_some_and(|g| g.outline.axis(axis).summary_before)
    }

    /// The groups along an axis, outermost first and then in order, for
    /// the outline bar to draw.
    pub fn outline_groups(&self, sheet: SheetId, axis: Axis) -> Vec<OutlineGroup> {
        let Some(grid) = self.grid(sheet) else {
            return Vec::new();
        };
        let outline = grid.outline.axis(axis);
        let hidden = match axis {
            Axis::Rows => &grid.hidden_rows,
            Axis::Cols => &grid.hidden_cols,
        };
        let mut groups = Vec::new();
        for depth in 1..=MAX_OUTLINE_LEVEL {
            let mut open: Option<(u32, u32)> = None;
            let close = |run: (u32, u32), groups: &mut Vec<OutlineGroup>| {
                groups.push(OutlineGroup {
                    level: depth,
                    first: run.0,
                    last: run.1,
                    summary: outline.summary_of(run, axis.size()),
                    collapsed: hidden.contains_all(run.0..=run.1),
                });
            };
            for (&line, &level) in &outline.levels {
                if level < depth {
                    continue;
                }
                match open {
                    Some((first, last)) if last + 1 == line => open = Some((first, line)),
                    Some(run) => {
                        close(run, &mut groups);
                        open = Some((line, line));
                    }
                    None => open = Some((line, line)),
                }
            }
            match open {
                Some(run) => close(run, &mut groups),
                None => break,
            }
        }
        groups
    }

    /// What the outline bar draws beside each of `lines`, the rows or
    /// columns on screen (none of them hidden). The work is in proportion
    /// to the lines given and the hidden ones beside them, not to the
    /// sheet's groups.
    pub fn outline_marks(&self, sheet: SheetId, axis: Axis, lines: &[u32]) -> Vec<OutlineMark> {
        let Some(grid) = self.grid(sheet) else {
            return Vec::new();
        };
        let outline = grid.outline.axis(axis);
        let hidden = match axis {
            Axis::Rows => &grid.hidden_rows,
            Axis::Cols => &grid.hidden_cols,
        };
        let size = axis.size();
        // The shallowest level among the lines strictly between two lines.
        let between = |a: u32, b: u32| -> u8 {
            if b <= a + 1 {
                return MAX_OUTLINE_LEVEL;
            }
            let span = b - a - 1;
            let mut count = 0;
            let mut least = MAX_OUTLINE_LEVEL;
            for (_, &level) in outline.levels.range(a + 1..b) {
                count += 1;
                least = least.min(level);
            }
            if count < span { 0 } else { least }
        };
        // The nearest line that shows, at the end away from the summary:
        // on the sheet, not on screen, so a group scrolled half out of
        // view does not end at the edge.
        let outer_of = |line: u32| -> Option<u32> {
            let mut at = line;
            loop {
                at = if outline.summary_before {
                    Some(at + 1).filter(|l| *l < size)?
                } else {
                    at.checked_sub(1)?
                };
                if !hidden.contains(&at) {
                    return Some(at);
                }
            }
        };
        lines
            .iter()
            .map(|&line| {
                let level = outline.level(line);
                let outer = if level > 0 { outer_of(line) } else { None };
                let mut ends = 0;
                for depth in 1..=level {
                    let joined = outer.is_some_and(|o| {
                        outline.level(o) >= depth && between(o.min(line), o.max(line)) >= depth
                    });
                    if !joined {
                        ends |= 1 << (depth - 1);
                    }
                }
                let button = outline
                    .own_group(line, size)
                    .map(|(first, last)| hidden.contains_all(first..=last));
                OutlineMark {
                    line,
                    level,
                    ends,
                    button,
                }
            })
            .collect()
    }

    /// Whether the sheet shows its outline bar beside the headers when it
    /// has groups (`showOutlineSymbols`). Sheets do unless told not to.
    pub fn show_outline_symbols(&self, sheet: SheetId) -> bool {
        self.grid(sheet).is_none_or(|g| !g.outline.symbols_hidden)
    }

    pub fn set_show_outline_symbols(&mut self, sheet: SheetId, show: bool) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.outline.symbols_hidden = !show;
        }
    }

    /// Puts a file's groups on a sheet as the file has them, replacing any
    /// the axis had: each grouped line's level, the lines marked
    /// collapsed, and the side the summary lines are on. Nothing is
    /// hidden or shown; the file says that itself.
    pub fn load_outline(
        &mut self,
        sheet: SheetId,
        axis: Axis,
        levels: impl IntoIterator<Item = (u32, u8)>,
        collapsed: impl IntoIterator<Item = u32>,
        summary_before: bool,
    ) {
        let Some(grid) = self.grid_mut(sheet) else {
            return;
        };
        let size = axis.size();
        *grid.outline.axis_mut(axis) = AxisOutline {
            levels: levels
                .into_iter()
                .filter(|(line, level)| *line < size && *level > 0)
                .map(|(line, level)| (line, level.min(MAX_OUTLINE_LEVEL)))
                .collect(),
            collapsed: collapsed.into_iter().filter(|line| *line < size).collect(),
            summary_before,
        };
    }

    /// Runs a command on one axis of a sheet's outline, returning what
    /// undoes it.
    fn edit_outline(
        &mut self,
        sheet: SheetId,
        axis: Axis,
        edit: impl FnOnce(&mut Lines<'_>) -> Result<(), OutlineError>,
    ) -> Result<OutlineUndo, OutlineError> {
        let grid = self.grid_mut(sheet).ok_or(OutlineError::NoSuchSheet)?;
        let undo = OutlineUndo {
            sheet,
            outline: grid.outline.clone(),
            hidden_rows: grid.hidden_rows.clone(),
            hidden_cols: grid.hidden_cols.clone(),
        };
        edit(&mut lines(grid, axis))?;
        if grid.hidden_rows != undo.hidden_rows {
            self.hidden_rows_changed();
        }
        Ok(undo)
    }

    /// Group: puts the rows or columns `lines` one level deeper. Refused
    /// when all of them are already in seven groups; those that are stay
    /// as they are while the others go deeper.
    pub fn group_lines(
        &mut self,
        sheet: SheetId,
        axis: Axis,
        lines: RangeInclusive<u32>,
    ) -> Result<OutlineUndo, OutlineError> {
        let lines = *lines.start()..=(*lines.end()).min(axis.size() - 1);
        self.edit_outline(sheet, axis, |l| l.group(lines))
    }

    /// Ungroup: takes the rows or columns `lines` one level out. Lines
    /// that were hidden stay hidden. Refused when none of them is in a
    /// group.
    pub fn ungroup_lines(
        &mut self,
        sheet: SheetId,
        axis: Axis,
        lines: RangeInclusive<u32>,
    ) -> Result<OutlineUndo, OutlineError> {
        self.edit_outline(sheet, axis, |l| l.ungroup(lines))
    }

    /// Hide Detail, and the minus button: hides the group `line`
    /// summarises, or else the innermost group it is in, and marks its
    /// summary line collapsed. Refused when there is no such group.
    pub fn hide_detail(
        &mut self,
        sheet: SheetId,
        axis: Axis,
        line: u32,
    ) -> Result<OutlineUndo, OutlineError> {
        self.edit_outline(sheet, axis, |l| l.hide_detail(line))
    }

    /// Show Detail, and the plus button: shows the group `line`
    /// summarises, or else the innermost group it is in. Groups inside it
    /// that were collapsed stay collapsed. Refused when there is no such
    /// group.
    pub fn show_detail(
        &mut self,
        sheet: SheetId,
        axis: Axis,
        line: u32,
    ) -> Result<OutlineUndo, OutlineError> {
        self.edit_outline(sheet, axis, |l| l.show_detail(line))
    }

    /// Data > Hide Detail over the rows or columns `lines` of a
    /// selection: one line as [`Book::hide_detail`], several by Excel's
    /// rule for a range (the lines at the deepest level among them, and
    /// the summary lines selected with the end of their groups). Refused
    /// when nothing of them can be hidden.
    pub fn hide_detail_in(
        &mut self,
        sheet: SheetId,
        axis: Axis,
        lines: RangeInclusive<u32>,
    ) -> Result<OutlineUndo, OutlineError> {
        let lines = *lines.start()..=(*lines.end()).min(axis.size() - 1);
        self.edit_outline(sheet, axis, |l| l.hide_detail_in(lines))
    }

    /// Data > Show Detail over the rows or columns `lines` of a
    /// selection: every summary line among them that shows opens its
    /// group, or the collapsed groups just inside one that is open.
    /// Refused when there is nothing to open.
    pub fn show_detail_in(
        &mut self,
        sheet: SheetId,
        axis: Axis,
        lines: RangeInclusive<u32>,
    ) -> Result<OutlineUndo, OutlineError> {
        let lines = *lines.start()..=(*lines.end()).min(axis.size() - 1);
        self.edit_outline(sheet, axis, |l| l.show_detail_in(lines))
    }

    /// The numbered level buttons: shows the lines of an axis that are in
    /// fewer than `levels` groups and hides the others, so 1 leaves only
    /// the lines in no group and 8 shows everything. Lines in no group
    /// are left as they are.
    pub fn show_outline_levels(
        &mut self,
        sheet: SheetId,
        axis: Axis,
        levels: u8,
    ) -> Result<OutlineUndo, OutlineError> {
        self.edit_outline(sheet, axis, |l| {
            l.show_levels(levels.max(1));
            Ok(())
        })
    }

    /// Clear Outline: takes the rows and the columns of `range` out of
    /// every group and shows those that were in one, or does so for the
    /// whole sheet when given no range (Excel's command with one cell
    /// selected).
    pub fn clear_outline(
        &mut self,
        sheet: SheetId,
        range: Option<CellRange>,
    ) -> Result<OutlineUndo, OutlineError> {
        let rows = range.map_or(0..=Axis::Rows.size() - 1, |r| r.start.row..=r.end.row);
        let cols = range.map_or(0..=Axis::Cols.size() - 1, |r| r.start.col..=r.end.col);
        let undo = self.edit_outline(sheet, Axis::Rows, |l| {
            l.clear(rows);
            Ok(())
        })?;
        self.edit_outline(sheet, Axis::Cols, |l| {
            l.clear(cols);
            Ok(())
        })?;
        Ok(undo)
    }

    /// Auto Outline: groups the rows and the columns that the formulas
    /// of `range` summarise (of the whole sheet, given none), as Excel
    /// works them out (see `auto_outline.rs`). An axis the formulas give
    /// groups to loses the groups it had, there or on the whole sheet,
    /// and its summary lines go to the side the formulas put them; the
    /// other axis is left alone. Refused when no formula summarises
    /// anything.
    pub fn auto_outline(
        &mut self,
        sheet: SheetId,
        range: Option<CellRange>,
    ) -> Result<OutlineUndo, OutlineError> {
        let plans = self.plan_auto_outline(sheet, range);
        if plans.iter().all(Option::is_none) {
            return Err(OutlineError::NoOutline);
        }
        let mut undo = None;
        for (axis, plan) in [Axis::Rows, Axis::Cols].into_iter().zip(plans) {
            let Some(plan) = plan else { continue };
            let within = range.map_or(0..=axis.size() - 1, |r| axis.of(r.start)..=axis.of(r.end));
            let step = self.edit_outline(sheet, axis, |l| {
                l.clear(within);
                l.outline.summary_before = plan.summary_before;
                l.outline.levels.extend(plan.levels);
                Ok(())
            })?;
            undo.get_or_insert(step);
        }
        undo.ok_or(OutlineError::NoOutline)
    }

    /// Sets groups outright, for a tool that builds an outline: the
    /// lines of `clear` leave every group, each line of `levels` is put
    /// in that many groups (seven at most), and summary lines go before
    /// or after their groups when `summary_before` says.
    pub(super) fn set_outline(
        &mut self,
        sheet: SheetId,
        axis: Axis,
        clear: Option<RangeInclusive<u32>>,
        levels: &[(u32, u8)],
        summary_before: Option<bool>,
    ) -> Result<OutlineUndo, OutlineError> {
        self.edit_outline(sheet, axis, |l| {
            if let Some(range) = clear {
                l.clear(range);
            }
            for &(line, level) in levels {
                if level == 0 {
                    l.outline.levels.remove(&line);
                } else {
                    l.outline.levels.insert(line, level.min(MAX_OUTLINE_LEVEL));
                }
            }
            if let Some(before) = summary_before {
                l.outline.summary_before = before;
            }
            Ok(())
        })
    }

    /// Hides or shows rows or columns by hand, keeping the groups'
    /// collapsed marks in step as Excel does: hiding the whole of a group
    /// collapses it, and showing any line of a group opens every group it
    /// is in. [`Book::set_lines_hidden`] changes no marks.
    pub fn hide_lines(
        &mut self,
        sheet: SheetId,
        axis: Axis,
        lines: RangeInclusive<u32>,
        hidden: bool,
    ) -> Result<OutlineUndo, OutlineError> {
        let lines = *lines.start()..=(*lines.end()).min(axis.size() - 1);
        self.edit_outline(sheet, axis, |l| {
            l.set_hidden(lines, hidden);
            Ok(())
        })
    }

    /// Puts the summary lines of an axis before their groups (above, or to
    /// the left) or after them.
    pub fn set_outline_summary_before(
        &mut self,
        sheet: SheetId,
        axis: Axis,
        before: bool,
    ) -> Result<OutlineUndo, OutlineError> {
        self.edit_outline(sheet, axis, |l| {
            l.set_summary_before(before);
            Ok(())
        })
    }

    /// Reverses a group command. Returns what redoes it.
    pub fn undo_outline(&mut self, undo: OutlineUndo) -> OutlineUndo {
        let OutlineUndo {
            sheet,
            outline,
            hidden_rows,
            hidden_cols,
        } = undo;
        let Some(grid) = self.grid_mut(sheet) else {
            return OutlineUndo {
                sheet,
                outline,
                hidden_rows,
                hidden_cols,
            };
        };
        let rows_changed = grid.hidden_rows != hidden_rows;
        // Whether the bar shows is the view's, and no command's to undo.
        let symbols_hidden = grid.outline.symbols_hidden;
        let redo = OutlineUndo {
            sheet,
            outline: std::mem::replace(&mut grid.outline, outline),
            hidden_rows: std::mem::replace(&mut grid.hidden_rows, hidden_rows),
            hidden_cols: std::mem::replace(&mut grid.hidden_cols, hidden_cols),
        };
        grid.outline.symbols_hidden = symbols_hidden;
        if rows_changed {
            self.hidden_rows_changed();
        }
        redo
    }
}

/// Moves the groups along the edited axis for lines inserted or deleted.
/// Inserted lines join the groups of the line before them, showing, which
/// opens those groups; a line that comes to summarise a hidden group after
/// a deletion is marked collapsed. Called once the hidden lines have
/// moved.
pub(super) fn shift_lines(grid: &mut Grid, edit: &LineEdit) {
    let mut lines = lines(grid, edit.axis);
    let outline = &mut *lines.outline;
    outline.levels = std::mem::take(&mut outline.levels)
        .into_iter()
        .filter_map(|(line, level)| Some((edit.map_line(line)?, level)))
        .collect();
    outline.collapsed = std::mem::take(&mut outline.collapsed)
        .into_iter()
        .filter_map(|line| edit.map_line(line))
        .collect();
    let (start, end) = (edit.start, edit.start + edit.count);
    if edit.insert {
        let level = start.checked_sub(1).map_or(0, |l| outline.level(l));
        if level > 0 {
            outline.levels.extend((start..end).map(|l| (l, level)));
            lines.showing(start..end);
        }
        for line in start..end {
            lines.settle(line);
        }
    } else if lines.outline.summary_before {
        if let Some(before) = start.checked_sub(1) {
            lines.settle(before);
        }
    } else {
        lines.settle(start);
    }
}

/// The lines hidden and the groups after several edits made in one pass
/// (`moves`): what [`super::hidden::shift_lines`] and [`shift_lines`] make
/// of them one after another, without going through every group for each.
pub(super) fn shift_runs(grid: &mut Grid, edits: &[LineEdit], moves: &impl LinesMap) {
    // Of lines inserted one run after another at one place each run looks
    // at the last; nothing asks for so many of them.
    let apart = |w: &[LineEdit]| !w[0].insert || w[0].start + w[0].count < w[1].start;
    if !edits.windows(2).all(apart) {
        for edit in edits {
            super::hidden::shift_lines(grid, edit);
            shift_lines(grid, edit);
        }
        return;
    }
    let axis = moves.axis();
    let before = lines(grid, axis);
    let deletes = edits.first().is_some_and(|e| !e.insert);
    // Lines that come to summarise a hidden group once those between them
    // and it have gone. The lines further up go later, so the group is as
    // it was.
    let mut summaries = Vec::new();
    if deletes && !before.outline.summary_before {
        let mut after = None;
        for edit in edits {
            // The line after those deleted, with the ones that went before.
            let end = edit.start + edit.count;
            let next = match after {
                Some((start, next)) if start == end => next,
                _ => end,
            };
            after = Some((edit.start, next));
            let level = before.outline.level(next);
            if let Some(last) = edit.start.checked_sub(1)
                && before.outline.level(last) > level
                && before.all_hidden((before.outline.run_at(last, level + 1).0, last))
            {
                summaries.extend(moves.line(next));
            }
        }
    }
    let hidden = super::hidden::shifted_runs(before.hidden, edits, moves);
    *before.hidden = hidden;
    let outline = before.outline;
    outline.levels = std::mem::take(&mut outline.levels)
        .into_iter()
        .filter_map(|(line, level)| Some((moves.line(line)?, level)))
        .collect();
    outline.collapsed = std::mem::take(&mut outline.collapsed)
        .into_iter()
        .filter_map(|line| moves.line(line))
        .collect();
    let mut lines = lines(grid, axis);
    if deletes {
        lines.outline.collapsed.extend(summaries);
        if lines.outline.summary_before {
            for edit in edits {
                let line = edit.start.checked_sub(1).and_then(|l| moves.line(l));
                if let Some(line) = line {
                    lines.settle(line);
                }
            }
        }
        return;
    }
    let mut new = Vec::new();
    for edit in edits {
        let level = (edit.start.checked_sub(1)).map_or(0, |l| lines.outline.level(l));
        let added = edit.start..edit.start + edit.count;
        if level > 0 {
            new.extend(added.clone());
            lines.outline.levels.extend(added.map(|l| (l, level)));
        }
    }
    lines.showing(new);
    for edit in edits {
        for line in edit.start..edit.start + edit.count {
            lines.settle(line);
        }
    }
}

/// The order Excel sorts grouped rows in: each outermost group moves as
/// one with its summary row, placed by that row's cells, and the rows
/// inside it keep their order. `rows` are the rows being sorted, in order;
/// the result is the units, each a run of them.
pub(super) fn sort_units(grid: &Grid, rows: &[u32]) -> Vec<SortUnit> {
    let outline = &grid.outline.rows;
    let mut units: Vec<SortUnit> = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        let grouped = |k: usize| outline.level(rows[k]) > 0;
        // A summary row above takes the group that follows it.
        let leads = outline.summary_before
            && !grouped(i)
            && i + 1 < rows.len()
            && rows[i + 1] == rows[i] + 1
            && grouped(i + 1);
        if !grouped(i) && !leads {
            units.push(SortUnit {
                rows: i..i + 1,
                key: i,
            });
            i += 1;
            continue;
        }
        let first = i;
        let mut end = if leads { i + 1 } else { i };
        while end + 1 < rows.len() && rows[end + 1] == rows[end] + 1 && grouped(end + 1) {
            end += 1;
        }
        // A summary row below closes the group before it.
        let closes =
            !outline.summary_before && end + 1 < rows.len() && rows[end + 1] == rows[end] + 1;
        if closes {
            end += 1;
        }
        let key = if leads {
            first
        } else if closes {
            end
        } else {
            first
        };
        units.push(SortUnit {
            rows: first..end + 1,
            key,
        });
        i = end + 1;
    }
    units
}

/// Rows that sort as one: indexes into the rows being sorted, and the one
/// whose cells place the unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SortUnit {
    pub rows: std::ops::Range<usize>,
    pub key: usize,
}

/// Moves each sorted row's level, collapsed mark and hidden state with
/// it: `dest` says where each row that moved went.
pub(super) fn sort_rows(grid: &mut Grid, dest: &std::collections::HashMap<u32, u32>) {
    let outline = &mut grid.outline.rows;
    let levels: Vec<(u32, Option<u8>)> = dest
        .keys()
        .map(|from| (*from, outline.levels.remove(from)))
        .collect();
    for (from, level) in levels {
        if let Some(level) = level {
            outline.levels.insert(dest[&from], level);
        }
    }
    let collapsed: Vec<u32> = dest
        .keys()
        .filter(|from| outline.collapsed.remove(from))
        .copied()
        .collect();
    outline
        .collapsed
        .extend(collapsed.iter().map(|from| dest[from]));
    let hidden: Vec<u32> = dest
        .keys()
        .filter(|from| grid.hidden_rows.remove(from))
        .copied()
        .collect();
    grid.hidden_rows
        .extend(hidden.iter().map(|from| dest[from]));
}

/// A sheet's groups and hidden rows, kept to undo a sort that moved them.
#[derive(Debug, Clone)]
pub(super) struct SortedLines {
    outline: Outline,
    hidden_rows: LineSet,
}

impl SortedLines {
    pub(super) fn of(grid: &Grid) -> Self {
        Self {
            outline: grid.outline.clone(),
            hidden_rows: grid.hidden_rows.clone(),
        }
    }

    pub(super) fn restore(self, grid: &mut Grid) {
        let symbols_hidden = grid.outline.symbols_hidden;
        grid.outline = self.outline;
        grid.outline.symbols_hidden = symbols_hidden;
        grid.hidden_rows = self.hidden_rows;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CellRef;

    const S: SheetId = SheetId(0);

    /// Each grouped, hidden or marked row as `row:level` with `h` and `c`,
    /// rows counted from 1.
    fn rows(book: &Book) -> String {
        let mut lines: BTreeMap<u32, String> = book
            .outline_levels(S, Axis::Rows)
            .map(|(l, n)| (l, n.to_string()))
            .collect();
        for line in book.hidden_rows(S) {
            lines.entry(line).or_insert("0".into()).push('h');
        }
        for line in book.outline_collapsed(S, Axis::Rows) {
            lines.entry(line).or_insert("0".into()).push('c');
        }
        lines
            .iter()
            .map(|(l, s)| format!("{}:{s}", l + 1))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Rows 2:9 grouped with 3:5 inside them, as rows counted from 1.
    fn nested() -> Book {
        let mut book = Book::new();
        book.group_lines(S, Axis::Rows, 1..=8).unwrap();
        book.group_lines(S, Axis::Rows, 2..=4).unwrap();
        book
    }

    #[test]
    fn grouping_goes_a_level_deeper_up_to_seven() {
        let mut book = nested();
        assert_eq!(rows(&book), "2:1 3:2 4:2 5:2 6:1 7:1 8:1 9:1");
        assert_eq!(book.outline_depth(S, Axis::Rows), 2);
        assert_eq!(book.outline_depth(S, Axis::Cols), 0);
        for _ in 0..5 {
            book.group_lines(S, Axis::Rows, 2..=4).unwrap();
        }
        assert_eq!(book.outline_level(S, Axis::Rows, 3), MAX_OUTLINE_LEVEL);
        assert_eq!(
            book.group_lines(S, Axis::Rows, 2..=4).unwrap_err(),
            OutlineError::TooDeep
        );
        // Rows already as deep as they go stay; the others go deeper.
        book.group_lines(S, Axis::Rows, 1..=5).unwrap();
        assert_eq!(rows(&book), "2:2 3:7 4:7 5:7 6:2 7:1 8:1 9:1");
    }

    #[test]
    fn ungrouping_takes_a_level_off_and_leaves_hidden_rows_hidden() {
        let mut book = nested();
        book.hide_detail(S, Axis::Rows, 5).unwrap();
        assert_eq!(rows(&book), "2:1 3:2h 4:2h 5:2h 6:1c 7:1 8:1 9:1");
        // Row 4 leaves the collapsed group and summarises row 3.
        let undo = book.ungroup_lines(S, Axis::Rows, 3..=3).unwrap();
        assert_eq!(rows(&book), "2:1 3:2h 4:1hc 5:2h 6:1c 7:1 8:1 9:1");
        book.undo_outline(undo);
        assert_eq!(rows(&book), "2:1 3:2h 4:2h 5:2h 6:1c 7:1 8:1 9:1");
        assert_eq!(
            book.ungroup_lines(S, Axis::Rows, 20..=30).unwrap_err(),
            OutlineError::NotGrouped
        );
        book.ungroup_lines(S, Axis::Rows, 0..=99).unwrap();
        assert_eq!(rows(&book), "3:1h 4:1h 5:1h 6:0c");
    }

    #[test]
    fn an_outer_group_shown_again_keeps_the_inner_one_collapsed() {
        let mut book = nested();
        // By its summary row, and by a row inside it.
        book.hide_detail(S, Axis::Rows, 3).unwrap();
        assert_eq!(rows(&book), "2:1 3:2h 4:2h 5:2h 6:1c 7:1 8:1 9:1");
        book.hide_detail(S, Axis::Rows, 9).unwrap();
        assert_eq!(
            rows(&book),
            "2:1h 3:2h 4:2h 5:2h 6:1hc 7:1h 8:1h 9:1h 10:0c"
        );
        let undo = book.show_detail(S, Axis::Rows, 9).unwrap();
        assert_eq!(rows(&book), "2:1 3:2h 4:2h 5:2h 6:1c 7:1 8:1 9:1");
        book.show_detail(S, Axis::Rows, 5).unwrap();
        assert_eq!(rows(&book), "2:1 3:2 4:2 5:2 6:1 7:1 8:1 9:1");
        let redo = book.undo_outline(undo);
        assert_eq!(
            rows(&book),
            "2:1h 3:2h 4:2h 5:2h 6:1hc 7:1h 8:1h 9:1h 10:0c"
        );
        book.undo_outline(redo);
        assert_eq!(rows(&book), "2:1 3:2 4:2 5:2 6:1 7:1 8:1 9:1");
        assert_eq!(
            book.hide_detail(S, Axis::Rows, 30).unwrap_err(),
            OutlineError::NotGrouped
        );
    }

    #[test]
    fn the_level_buttons_show_the_levels_above_theirs() {
        let mut book = nested();
        book.set_row_hidden(S, 20, true);
        book.show_outline_levels(S, Axis::Rows, 1).unwrap();
        assert_eq!(
            rows(&book),
            "2:1h 3:2h 4:2h 5:2h 6:1h 7:1h 8:1h 9:1h 10:0c 21:0h"
        );
        book.show_outline_levels(S, Axis::Rows, 2).unwrap();
        assert_eq!(rows(&book), "2:1 3:2h 4:2h 5:2h 6:1c 7:1 8:1 9:1 21:0h");
        book.show_outline_levels(S, Axis::Rows, 8).unwrap();
        assert_eq!(rows(&book), "2:1 3:2 4:2 5:2 6:1 7:1 8:1 9:1 21:0h");
    }

    #[test]
    fn clearing_the_outline_shows_what_was_grouped() {
        let mut book = nested();
        book.group_lines(S, Axis::Cols, 1..=2).unwrap();
        book.hide_detail(S, Axis::Rows, 9).unwrap();
        book.set_row_hidden(S, 0, true);
        // The rows and the columns of the range: row 4 leaves its groups
        // and shows, which opens the group around it. The column group is
        // not in the range and stays.
        let range = CellRange::new(CellRef::new(3, 5), CellRef::new(3, 6));
        book.clear_outline(S, Some(range)).unwrap();
        assert_eq!(rows(&book), "1:0h 2:1h 3:2h 5:2h 6:1h 7:1h 8:1h 9:1h");
        assert_eq!(book.outline_depth(S, Axis::Cols), 1);
        let undo = book.clear_outline(S, None).unwrap();
        assert_eq!(rows(&book), "1:0h");
        assert_eq!(book.outline_depth(S, Axis::Cols), 0);
        book.undo_outline(undo);
        assert_eq!(rows(&book), "1:0h 2:1h 3:2h 5:2h 6:1h 7:1h 8:1h 9:1h");
        assert_eq!(book.outline_depth(S, Axis::Cols), 1);
    }

    #[test]
    fn groups_follow_inserted_and_deleted_rows() {
        let mut book = nested();
        book.hide_detail(S, Axis::Rows, 5).unwrap();
        // A row inserted in a collapsed group joins it, showing.
        let undo = book
            .edit_lines(S, LineEdit::insert(Axis::Rows, 3, 1))
            .unwrap();
        assert_eq!(rows(&book), "2:1 3:2h 4:2 5:2h 6:2h 7:1 8:1 9:1 10:1");
        book.undo_lines(undo);
        assert_eq!(rows(&book), "2:1 3:2h 4:2h 5:2h 6:1c 7:1 8:1 9:1");
        // Rows above take no level; the groups move down.
        book.edit_lines(S, LineEdit::insert(Axis::Rows, 1, 2))
            .unwrap();
        assert_eq!(rows(&book), "4:1 5:2h 6:2h 7:2h 8:1c 9:1 10:1 11:1");
        // A collapsed group's summary row deleted, the row that takes its
        // place summarises the group.
        book.hide_detail(S, Axis::Rows, 11).unwrap();
        assert_eq!(
            rows(&book),
            "4:1h 5:2h 6:2h 7:2h 8:1hc 9:1h 10:1h 11:1h 12:0c"
        );
        let undo = book
            .edit_lines(S, LineEdit::delete(Axis::Rows, 10, 2))
            .unwrap();
        assert_eq!(rows(&book), "4:1h 5:2h 6:2h 7:2h 8:1hc 9:1h 10:1h 11:0c");
        book.undo_lines(undo);
        assert_eq!(
            rows(&book),
            "4:1h 5:2h 6:2h 7:2h 8:1hc 9:1h 10:1h 11:1h 12:0c"
        );
    }

    #[test]
    fn hiding_a_whole_group_by_hand_collapses_it() {
        let mut book = nested();
        book.hide_lines(S, Axis::Rows, 2..=3, true).unwrap();
        assert_eq!(rows(&book), "2:1 3:2h 4:2h 5:2 6:1 7:1 8:1 9:1");
        book.hide_lines(S, Axis::Rows, 4..=4, true).unwrap();
        assert_eq!(rows(&book), "2:1 3:2h 4:2h 5:2h 6:1c 7:1 8:1 9:1");
        let undo = book.hide_lines(S, Axis::Rows, 3..=3, false).unwrap();
        assert_eq!(rows(&book), "2:1 3:2h 4:2 5:2h 6:1 7:1 8:1 9:1");
        book.undo_outline(undo);
        assert_eq!(rows(&book), "2:1 3:2h 4:2h 5:2h 6:1c 7:1 8:1 9:1");
    }

    #[test]
    fn summary_rows_above_take_the_group_below_them() {
        let mut book = nested();
        book.hide_detail(S, Axis::Rows, 5).unwrap();
        book.set_outline_summary_before(S, Axis::Rows, true)
            .unwrap();
        assert!(book.outline_summary_before(S, Axis::Rows));
        assert!(!book.outline_summary_before(S, Axis::Cols));
        // Row 6 summarises nothing now and keeps its mark, as in Excel.
        assert_eq!(rows(&book), "2:1c 3:2h 4:2h 5:2h 6:1c 7:1 8:1 9:1");
        book.show_detail(S, Axis::Rows, 1).unwrap();
        assert_eq!(rows(&book), "2:1 3:2 4:2 5:2 6:1c 7:1 8:1 9:1");
        book.hide_detail(S, Axis::Rows, 0).unwrap();
        assert_eq!(rows(&book), "1:0c 2:1h 3:2h 4:2h 5:2h 6:1hc 7:1h 8:1h 9:1h");
    }

    #[test]
    fn groups_are_listed_for_the_outline_bar() {
        let mut book = nested();
        book.group_lines(S, Axis::Rows, 11..=12).unwrap();
        book.hide_detail(S, Axis::Rows, 5).unwrap();
        let group = |level, first, last, summary, collapsed| OutlineGroup {
            level,
            first,
            last,
            summary,
            collapsed,
        };
        assert_eq!(
            book.outline_groups(S, Axis::Rows),
            [
                group(1, 1, 8, Some(9), false),
                group(1, 11, 12, Some(13), false),
                group(2, 2, 4, Some(5), true),
            ]
        );
        assert!(book.outline_groups(S, Axis::Cols).is_empty());
    }

    /// The rows hidden, counted from 1.
    fn hidden(book: &Book) -> Vec<u32> {
        book.hidden_rows(S).map(|r| r + 1).collect()
    }

    /// Rows `outer` grouped with `inner` inside them, counted from 1.
    fn two_levels(outer: RangeInclusive<u32>, inner: RangeInclusive<u32>) -> Book {
        let mut book = Book::new();
        let zero = |r: RangeInclusive<u32>| r.start() - 1..=r.end() - 1;
        book.group_lines(S, Axis::Rows, zero(outer)).unwrap();
        book.group_lines(S, Axis::Rows, zero(inner)).unwrap();
        book
    }

    #[test]
    fn hide_detail_over_a_selection_hides_what_excel_hides() {
        // What Excel 365 hid when Data > Hide Detail ran over each
        // selection of rows (`CommandBars.ExecuteMso("OutlineHideDetail")`,
        // 2026-12-14). Rows 2:9 with 3:5 inside: row 6 summarises the
        // inner group, 7:9 follow it, row 10 summarises the outer one.
        let inner: &[u32] = &[3, 4, 5];
        let outer: &[u32] = &[2, 3, 4, 5, 6, 7, 8, 9];
        let none: &[u32] = &[];
        let tail = [
            ((4, 4), inner),
            ((6, 6), inner),
            ((10, 10), outer),
            ((12, 12), none),
            ((7, 7), outer),
            ((2, 2), outer),
            ((4, 7), inner),
            ((3, 12), outer),
            ((1, 20), outer),
            ((6, 10), outer),
            ((2, 10), outer),
            ((7, 10), outer),
            ((5, 6), inner),
            ((3, 9), inner),
            ((9, 10), outer),
            ((8, 9), outer),
            ((2, 3), inner),
            ((10, 11), none),
            ((5, 8), inner),
            ((9, 12), outer),
            ((6, 9), outer),
            ((1, 9), inner),
        ];
        for ((first, last), expected) in tail {
            let mut book = two_levels(2..=9, 3..=5);
            let result = book.hide_detail_in(S, Axis::Rows, first - 1..=last - 1);
            assert_eq!(hidden(&book), expected, "rows {first}:{last}");
            assert_eq!(result.is_ok(), !expected.is_empty(), "rows {first}:{last}");
        }
        // Rows 2:5 with 3:4 inside: row 5 summarises the inner group and
        // row 6, right after it, the outer one.
        let inner: &[u32] = &[3, 4];
        let outer: &[u32] = &[2, 3, 4, 5];
        let close = [
            ((6, 6), outer),
            ((5, 5), inner),
            ((2, 2), outer),
            ((6, 7), none),
            ((1, 6), inner),
            ((6, 20), none),
            ((2, 5), inner),
            ((1, 20), inner),
            ((2, 6), inner),
            ((5, 6), inner),
            ((4, 5), inner),
            ((2, 3), inner),
            ((3, 5), inner),
        ];
        for ((first, last), expected) in close {
            let mut book = two_levels(2..=5, 3..=4);
            let _ = book.hide_detail_in(S, Axis::Rows, first - 1..=last - 1);
            assert_eq!(hidden(&book), expected, "rows {first}:{last}");
        }
        // Rows already hidden do not count: with the inner group shut,
        // rows 2:9 are all at one level and hide the outer group.
        let mut book = two_levels(2..=9, 3..=5);
        book.hide_detail(S, Axis::Rows, 5).unwrap();
        let undo = book.hide_detail_in(S, Axis::Rows, 1..=8).unwrap();
        assert_eq!(hidden(&book), [2, 3, 4, 5, 6, 7, 8, 9]);
        book.undo_outline(undo);
        assert_eq!(hidden(&book), [3, 4, 5]);
    }

    #[test]
    fn show_detail_over_a_selection_shows_what_excel_shows() {
        // As above, with `OutlineShowDetail`, after `ShowLevels(levels)`.
        let inner: &[u32] = &[3, 4, 5];
        let outer: &[u32] = &[2, 3, 4, 5, 6, 7, 8, 9];
        let none: &[u32] = &[];
        let cases = [
            (1, (10, 10), none),
            (1, (1, 20), none),
            (1, (10, 11), none),
            (1, (1, 1), outer),
            (1, (6, 10), none),
            (1, (1, 10), none),
            (2, (6, 6), none),
            (2, (1, 20), none),
            (2, (2, 6), none),
            (2, (7, 7), inner),
            (2, (2, 2), inner),
            (2, (6, 7), none),
            // The outer group is open: its summary row opens the one inside.
            (2, (10, 10), none),
            (2, (2, 9), none),
            (2, (5, 6), none),
        ];
        for (levels, (first, last), expected) in cases {
            let mut book = two_levels(2..=9, 3..=5);
            book.show_outline_levels(S, Axis::Rows, levels).unwrap();
            let _ = book.show_detail_in(S, Axis::Rows, first - 1..=last - 1);
            assert_eq!(
                hidden(&book),
                expected,
                "levels {levels}, rows {first}:{last}"
            );
        }
        // Both groups hidden one after the other: the outer one opened
        // again leaves the inner one shut.
        let mut book = two_levels(2..=9, 3..=5);
        book.hide_detail(S, Axis::Rows, 5).unwrap();
        book.hide_detail(S, Axis::Rows, 9).unwrap();
        book.show_detail_in(S, Axis::Rows, 1..=11).unwrap();
        assert_eq!(hidden(&book), inner);
        assert_eq!(
            book.show_detail_in(S, Axis::Rows, 6..=6).unwrap_err(),
            OutlineError::NotGrouped
        );
    }

    #[test]
    fn each_line_on_screen_gets_its_marks_for_the_outline_bar() {
        let mut book = nested();
        let marks = |book: &Book, lines: &[u32]| -> String {
            book.outline_marks(S, Axis::Rows, lines)
                .iter()
                .map(|m| {
                    let button = match m.button {
                        Some(true) => "+",
                        Some(false) => "-",
                        None => "",
                    };
                    format!("{}:{}e{}{button}", m.line + 1, m.level, m.ends)
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        let all: Vec<u32> = (0..11).collect();
        // Rows 2:9 with 3:5 inside: each bracket ends on its first row,
        // row 6 has the inner group's button and row 10 the outer one's.
        assert_eq!(
            marks(&book, &all),
            "1:0e0 2:1e1 3:2e2 4:2e0 5:2e0 6:1e0- 7:1e0 8:1e0 9:1e0 10:0e0- 11:0e0"
        );
        // Scrolled into a group, the first row on screen ends no bracket:
        // they run on past the edge.
        assert_eq!(marks(&book, &[3, 4, 5]), "4:2e0 5:2e0 6:1e0-");
        // Collapsed, the inner group leaves a plus; the rows around it
        // are still one group at level 1.
        book.hide_detail(S, Axis::Rows, 5).unwrap();
        assert_eq!(
            marks(&book, &[0, 1, 5, 6, 7, 8, 9]),
            "1:0e0 2:1e1 6:1e0+ 7:1e0 8:1e0 9:1e0 10:0e0-"
        );
        book.show_detail(S, Axis::Rows, 5).unwrap();
        // A row hidden by hand at the start of a group: the bracket ends
        // on the first row that shows.
        book.set_row_hidden(S, 1, true);
        assert_eq!(marks(&book, &[0, 2, 3]), "1:0e0 3:2e3 4:2e0");
        book.set_row_hidden(S, 1, false);
        // Summaries above: brackets end on their last rows.
        book.set_outline_summary_before(S, Axis::Rows, true)
            .unwrap();
        assert_eq!(
            marks(&book, &all),
            "1:0e0- 2:1e0- 3:2e0 4:2e0 5:2e2 6:1e0 7:1e0 8:1e0 9:1e1 10:0e0 11:0e0"
        );
        // Two groups side by side at one level are two brackets.
        let mut book = Book::new();
        book.group_lines(S, Axis::Rows, 0..=1).unwrap();
        book.group_lines(S, Axis::Rows, 3..=4).unwrap();
        book.set_row_hidden(S, 2, true);
        assert_eq!(marks(&book, &[0, 1, 3, 4]), "1:1e1 2:1e0 4:1e1 5:1e0");
        assert!(book.show_outline_symbols(S));
        book.set_show_outline_symbols(S, false);
        assert!(!book.show_outline_symbols(S));
    }

    #[test]
    fn a_sort_moves_each_outermost_group_with_its_summary_row() {
        let mut book = Book::new();
        // Detail rows over their totals: 1, 2 | 30; 5, 6 | 10; then 20.
        let values = ["1", "2", "30", "5", "6", "10", "20"];
        for (row, value) in values.iter().enumerate() {
            book.set_input(S, CellRef::new(row as u32, 0), value)
                .unwrap();
        }
        book.group_lines(S, Axis::Rows, 0..=1).unwrap();
        book.group_lines(S, Axis::Rows, 3..=4).unwrap();
        book.hide_detail(S, Axis::Rows, 5).unwrap();
        assert_eq!(rows(&book), "1:1 2:1 4:1h 5:1h 6:0c");
        let range = CellRange::new(CellRef::new(0, 0), CellRef::new(6, 0));
        let column = |book: &Book| -> Vec<String> {
            (0..7)
                .map(|row| book.display(S, CellRef::new(row, 0)).unwrap_or_default())
                .collect()
        };
        let undo = book
            .sort(S, range, &[crate::SortKey::ascending(0)])
            .unwrap();
        assert_eq!(column(&book), ["5", "6", "10", "20", "1", "2", "30"]);
        assert_eq!(rows(&book), "1:1h 2:1h 3:0c 5:1 6:1");
        book.undo_sort(undo);
        assert_eq!(column(&book), values);
        assert_eq!(rows(&book), "1:1 2:1 4:1h 5:1h 6:0c");
    }

    /// Groups, marks and hidden rows after many edits made in one pass are
    /// what the same edits made in turn leave.
    #[test]
    fn runs_move_groups_as_the_edits_do_in_turn() {
        // A small generator, the same numbers every run.
        let mut seed = 0x2545_f491_u32;
        let mut next = move |below: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % below
        };
        let end = Axis::Rows.size() - 1;
        for case in 0..4000 {
            let mut grid = Grid::default();
            for row in 0..40 {
                let level = [0, 1, 1, 2, 2, 3][next(6) as usize];
                if level > 0 && next(3) > 0 {
                    grid.outline.rows.levels.insert(row, level);
                }
                if next(5) == 0 {
                    grid.outline.rows.collapsed.insert(row);
                }
            }
            for _ in 0..4 {
                let first = next(40);
                grid.hidden_rows.insert_run(first, first + next(8));
            }
            // Down to the end of the sheet, or near it.
            match next(4) {
                0 => grid.hidden_rows.insert_run(20 + next(30), end),
                1 => grid.hidden_rows.insert_run(end - next(6), end),
                _ => {}
            }
            grid.outline.rows.summary_before = next(2) == 0;
            let insert = next(2) == 0;
            let mut edits = Vec::new();
            if insert {
                let mut at = next(4);
                for _ in 0..2 + next(4) {
                    let count = 1 + next(3);
                    edits.push(LineEdit::insert(Axis::Rows, at, count));
                    at += count + next(8);
                }
            } else {
                let mut at = 45;
                if next(4) == 0 {
                    edits.push(LineEdit::delete(Axis::Rows, end - 1, 2));
                }
                for _ in 0..2 + next(5) {
                    let count = 1 + next(3);
                    let Some(start) = (at - next(8).min(at)).checked_sub(count) else {
                        break;
                    };
                    edits.push(LineEdit::delete(Axis::Rows, start, count));
                    at = start;
                }
            }
            if edits.len() < 2 {
                continue;
            }
            let mut turns = grid.clone();
            for edit in &edits {
                crate::book::hidden::shift_lines(&mut turns, edit);
                shift_lines(&mut turns, edit);
            }
            let mut once = grid.clone();
            let moves = crate::lines::LineRuns::new(&edits).unwrap();
            shift_runs(&mut once, &edits, &moves);
            let was = (&grid.outline.rows, &grid.hidden_rows, &edits);
            assert_eq!(once.hidden_rows, turns.hidden_rows, "{case}: {was:?}");
            assert_eq!(once.outline, turns.outline, "{case}: {was:?}");
        }
    }
}
