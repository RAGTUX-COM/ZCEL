//! Inserting and deleting cells in some lanes and moving the cells past
//! them, as Excel's Insert Cells and Delete Cells do (Shift Down, Right,
//! Up and Left) and as a table does when it gains a header, totals or data
//! row: what follows the cells besides the cells themselves.
//!
//! The cells move as they are, by a cut and paste that leaves references
//! alone, which carries their inputs, styles, notes and sparklines.
//! [`Book::plan_shift_cells`] works out the rest, from the book before the
//! move: every formula and defined name reading the moving or deleted
//! cells, conditional formats, validation, editable ranges, merged cells
//! and tables. Hyperlinks and the ranges charts read follow the cells by
//! the plan's [`ShiftCells::edit`] and [`ShiftCells::lanes`] (see
//! [`Book::shift_links_in_lanes`] and [`Book::shift_cells_in_charts`]);
//! [`ShiftCells::moved_cell`], [`ShiftCells::moved_area`] and
//! [`ShiftCells::moved_formula`] serve anything else that follows them.

use super::table_edit::BookInputs;
use super::tables::fresh_column_name;
use super::validation::{ValidationRule, subtract};
use super::{Addr, Book};
use crate::conditional::anchor_of;
use crate::formula;
use crate::{
    Axis, CellRange, CellRef, ConditionalRule, LineEdit, ProtectedRange, SheetId, Table,
    TableColumn, TableError,
};

/// Why cells cannot be inserted or deleted there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShiftError {
    NoSuchSheet,
    /// The cells would move part of a table, or delete part of its header
    /// or totals row.
    Table,
    /// A merged cell lies across the moving cells' edge. Excel offers to
    /// unmerge it.
    Merged,
    /// Cells would be pushed off the sheet.
    NoRoom,
}

impl ShiftError {
    pub fn message(self) -> &'static str {
        match self {
            Self::NoSuchSheet => "That sheet doesn't exist",
            Self::Table => "That would move or delete part of a table",
            Self::Merged => "That would move part of a merged cell; unmerge it first",
            Self::NoRoom => "There's no room to move the cells past the sheet's edge",
        }
    }
}

impl std::fmt::Display for ShiftError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl From<ShiftError> for TableError {
    fn from(e: ShiftError) -> Self {
        match e {
            ShiftError::NoSuchSheet => Self::NoSuchSheet,
            ShiftError::Table => Self::Overlaps,
            ShiftError::Merged => Self::Merged,
            ShiftError::NoRoom => Self::NoRoom,
        }
    }
}

/// How rules over the inserted cells' place take them in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inserted {
    /// As Insert Cells does: a range reaching across the place grows over
    /// the new cells.
    Grow,
    /// As a table's new row does for conditional formats and validation: a
    /// range across the place is split around the new cells.
    Split,
}

/// What inserting or deleting cells changes, from [`Book::plan_shift_cells`].
/// Inputs are given where their cells are once the cells have moved.
#[derive(Debug, Clone)]
pub struct ShiftCells {
    pub sheet: SheetId,
    /// The cells inserted or deleted; Excel widens a deletion inside a
    /// table to the table's columns (or rows).
    pub band: CellRange,
    pub axis: Axis,
    pub insert: bool,
    /// How rules take in inserted cells.
    pub inserted: Inserted,
    /// The cells to move, and where their first cell goes: those past the
    /// band in its lanes, up to the last with anything in it. `None` when
    /// nothing is there.
    pub block: Option<(CellRange, CellRef)>,
    /// Formulas whose text changes, where they are after the move, and
    /// the header cells of columns a table gains.
    pub inputs: BookInputs,
    /// Names whose definitions change: name, scope, definition.
    pub names: Vec<(String, Option<SheetId>, String)>,
    /// The sheet's conditional formats, when any changed.
    pub conditional: Option<Vec<ConditionalRule>>,
    /// The sheet's validation rules, when any changed.
    pub validations: Option<Vec<ValidationRule>>,
    /// The sheet's editable ranges, when any changed.
    pub protected: Option<Vec<ProtectedRange>>,
    /// The sheet's merged cells, when any changed.
    pub merges: Option<Vec<CellRange>>,
    /// Every table, when one on the sheet changed.
    pub tables: Option<Vec<Table>>,
}

/// The geometry of a shift, along its axis (rows for Shift Down and Up)
/// and across it.
#[derive(Debug, Clone, Copy)]
struct Shift {
    axis: Axis,
    insert: bool,
    /// The band's first line along the axis, and how many it has.
    at: u32,
    n: u32,
    /// The band's lines across the axis.
    lanes: (u32, u32),
    inserted: Inserted,
    /// Whole rows or columns, rather than cells in some lanes.
    whole: bool,
}

impl Shift {
    /// Inserting or deleting whole lines.
    fn of_lines(edit: &LineEdit) -> Self {
        Self {
            axis: edit.axis,
            insert: edit.insert,
            at: edit.start,
            n: edit.count,
            lanes: (0, edit.axis.other().size() - 1),
            inserted: Inserted::Grow,
            whole: true,
        }
    }

    fn along(&self, r: CellRange) -> (u32, u32) {
        (self.axis.of(r.start), self.axis.of(r.end))
    }

    fn across(&self, r: CellRange) -> (u32, u32) {
        let a = self.axis.other();
        (a.of(r.start), a.of(r.end))
    }

    fn last(&self) -> u32 {
        self.axis.size() - 1
    }

    /// The range over lines `along` and lanes `across`.
    fn rect(&self, along: (u32, u32), across: (u32, u32)) -> CellRange {
        let at = |a: u32, c: u32| {
            self.axis
                .with(self.axis.other().with(CellRef::new(0, 0), c), a)
        };
        CellRange::new(at(along.0, across.0), at(along.1, across.1))
    }

    fn edit(&self) -> LineEdit {
        if self.insert {
            LineEdit::insert(self.axis, self.at, self.n)
        } else {
            LineEdit::delete(self.axis, self.at, self.n)
        }
    }

    /// The cells that move or go: the lanes from the band on.
    fn moving(&self) -> CellRange {
        self.rect((self.at, self.last()), self.lanes)
    }

    /// Lines `lo..=hi` of a block in the lanes after the shift, each part
    /// with how far it moved along the axis. Inserting before the block
    /// moves it; inside it grows it (as one part that stays and takes the
    /// new cells and one that moves) or splits it around the new cells.
    /// Deleting shrinks it; a block reaching the sheet's last line keeps
    /// reaching it.
    fn lines(&self, lo: u32, hi: u32) -> Vec<((u32, u32), i64)> {
        let (at, n, last) = (self.at, self.n, self.last());
        let mut out = Vec::new();
        if hi < at && !self.grows(hi) {
            out.push(((lo, hi), 0));
        } else if self.insert {
            let n64 = i64::from(n);
            if lo < at {
                let stay = match self.inserted {
                    Inserted::Grow => (at + n - 1).min(last),
                    Inserted::Split => at - 1,
                };
                out.push(((lo, stay), 0));
            }
            let from = lo.max(at) + n;
            if from <= last && hi >= at {
                out.push(((from, (hi + n).min(last)), n64));
            }
        } else {
            let end = at + n;
            if lo < at {
                out.push(((lo, at - 1), 0));
            }
            if hi >= end {
                let from = lo.max(end) - n;
                let to = if hi == last { last } else { hi - n };
                out.push(((from, to), -i64::from(n)));
            }
        }
        out
    }

    /// Whether a block ending at line `hi`, just before the band, takes in
    /// the lines inserted: whole new lines are formatted as the one before
    /// them, its rules too.
    fn grows(&self, hi: u32) -> bool {
        self.whole && self.insert && hi + 1 == self.at
    }

    /// The parts of `r` after the shift, each with how far its cells moved
    /// along the axis. Outside the lanes a range stays; one across their
    /// edge is split there, except that when deleting all of its cells in
    /// the lanes leaves two parts, `keep_crossing` keeps it as it was (as
    /// Excel keeps conditional formats and validation), the cells moving in
    /// taking its place.
    fn area(&self, r: CellRange, keep_crossing: bool) -> Vec<(CellRange, i64)> {
        let (a0, a1) = self.along(r);
        let (c0, c1) = self.across(r);
        let (l0, l1) = self.lanes;
        if c1 < l0 || c0 > l1 || (a1 < self.at && !self.grows(a1)) {
            return vec![(r, 0)];
        }
        let inner = (c0.max(l0), c1.min(l1));
        let inside: Vec<(CellRange, i64)> = self
            .lines(a0, a1)
            .into_iter()
            .map(|(along, d)| (self.rect(along, inner), d))
            .collect();
        if l0 <= c0 && c1 <= l1 {
            return inside;
        }
        let mut out = Vec::new();
        if c0 < l0 {
            out.push((self.rect((a0, a1), (c0, l0 - 1)), 0));
        }
        if c1 > l1 {
            out.push((self.rect((a0, a1), (l1 + 1, c1)), 0));
        }
        if keep_crossing && self.kept_whole(r) {
            return vec![(r, 0)];
        }
        out.extend(inside);
        out
    }

    /// Whether deleting leaves `r` as it was for a rule: it lies across
    /// the lanes on both sides, and all of its cells in them go.
    fn kept_whole(&self, r: CellRange) -> bool {
        let (a0, a1) = self.along(r);
        let (c0, c1) = self.across(r);
        !self.insert
            && c0 < self.lanes.0
            && c1 > self.lanes.1
            && self.at <= a0
            && a1 < self.at + self.n
    }

    /// Where a cell ends up, or `None` if it is deleted or pushed off.
    fn cell(&self, at: CellRef) -> Option<CellRef> {
        let across = self.axis.other().of(at);
        if across < self.lanes.0 || across > self.lanes.1 {
            return Some(at);
        }
        self.edit().map_cell(at)
    }

    /// `src` with its references to the sheet (as `on_sheet` tells them)
    /// following the cells.
    fn formula(&self, src: &str, on_sheet: &dyn Fn(Option<&str>) -> bool) -> String {
        if self.whole {
            formula::adjust_references(src, &self.edit(), on_sheet)
        } else {
            formula::shift_cells_references(src, &self.edit(), on_sheet, self.lanes)
        }
    }

    /// A rule's cells and formulas (written for `anchor`) after the shift,
    /// as Excel moves conditional formats and validation: each cell keeps
    /// the formulas it had, read from where it was, with references
    /// following the cells; cells whose formulas no longer agree become
    /// rules of their own. Each rule comes with its formulas written for
    /// the top-left corner of its ranges. `None` when nothing changes.
    fn rule(
        &self,
        ranges: &[CellRange],
        anchor: CellRef,
        formulas: &[String],
        on_sheet: &dyn Fn(Option<&str>) -> bool,
    ) -> Option<Vec<(Vec<CellRange>, Vec<String>)>> {
        let offsets: Vec<(Option<i64>, Option<i64>)> = formulas
            .iter()
            .flat_map(|f| formula::relative_offsets(f, anchor))
            .collect();
        // Lines, in a part's old place, where a relative reference crosses
        // an edge of the band or the lanes.
        let mut along_cuts = Vec::new();
        let mut across_cuts = Vec::new();
        for &(rows, cols) in &offsets {
            let (along, across) = match self.axis {
                Axis::Rows => (rows, cols),
                Axis::Cols => (cols, rows),
            };
            if let Some(d) = along {
                along_cuts.push(i64::from(self.at) - d);
                along_cuts.push(i64::from(self.at + self.n) - d);
            }
            if let Some(e) = across {
                across_cuts.push(i64::from(self.lanes.0) - e);
                across_cuts.push(i64::from(self.lanes.1) + 1 - e);
            }
        }
        // (where it is now, the cell its formulas are read from, and where
        // that cell is now)
        let mut parts: Vec<(CellRange, CellRef, CellRef)> = Vec::new();
        for r in ranges {
            if self.kept_whole(*r) {
                // The cells moving in take the rule as it reads.
                parts.push((*r, r.start, r.start));
                continue;
            }
            // Whole columns stay whole when rows go in at their top, the
            // new cells reading as the first ones did.
            if self.whole && self.insert && self.at == 0 && self.along(*r) == (0, self.last()) {
                let part = self.rect((0, self.n - 1), self.across(*r));
                parts.push((part, r.start, self.axis.with(r.start, self.n)));
            }
            for (piece, d) in self.area(*r, true) {
                let (a0, a1) = self.along(piece);
                let (c0, c1) = self.across(piece);
                // Inserted cells in a part that stays take the formulas of
                // the cells before them, so it is not cut among them.
                let new_cells = self.insert && d == 0 && a1 >= self.at;
                let cuts: Vec<i64> = along_cuts
                    .iter()
                    .copied()
                    .filter(|c| !new_cells || *c < i64::from(self.at))
                    .collect();
                let alongs = cut(a0, a1, &cuts, d);
                let acrosses = cut(c0, c1, &across_cuts, 0);
                for &al in &alongs {
                    for &ac in &acrosses {
                        let part = self.rect(al, ac);
                        let was = (i64::from(al.0) - d) as u32;
                        parts.push((part, self.axis.with(part.start, was), part.start));
                    }
                }
            }
        }
        // Groups of parts whose formulas agree: ranges, and formulas
        // written for the first part's corner.
        let mut groups: Vec<(Vec<CellRange>, CellRef, Vec<String>)> = Vec::new();
        for (part, was, now) in parts {
            let here: Vec<String> = formulas
                .iter()
                .map(|f| self.formula(&shifted(f, anchor, was), on_sheet))
                .map(|f| shifted(&f, now, part.start))
                .collect();
            let same = groups.iter_mut().find(|(_, corner, fs)| {
                fs.iter()
                    .zip(&here)
                    .all(|(f, h)| shifted(f, *corner, part.start) == *h)
            });
            match same {
                Some((ranges, _, _)) => ranges.push(part),
                None => groups.push((vec![part], part.start, here)),
            }
        }
        let out: Vec<(Vec<CellRange>, Vec<String>)> = groups
            .into_iter()
            .map(|(ranges, corner, fs)| {
                let ranges = coalesce(ranges);
                let top = anchor_of(&ranges);
                let fs = fs.iter().map(|f| shifted(f, corner, top)).collect();
                (ranges, fs)
            })
            .collect();
        let unchanged = match out.as_slice() {
            [(r, fs)] => {
                r.as_slice() == ranges
                    && fs
                        .iter()
                        .zip(formulas)
                        .all(|(f, old)| *f == shifted(old, anchor, anchor_of(ranges)))
            }
            _ => false,
        };
        (!unchanged).then_some(out)
    }
}

/// Lines `lo..=hi` (moved `d` from where they were) cut where any of
/// `cuts` (lines in their old place) falls inside them.
fn cut(lo: u32, hi: u32, cuts: &[i64], d: i64) -> Vec<(u32, u32)> {
    let mut at: Vec<u32> = cuts
        .iter()
        .map(|c| c + d)
        .filter(|c| *c > i64::from(lo) && *c <= i64::from(hi))
        .map(|c| c as u32)
        .collect();
    at.sort_unstable();
    at.dedup();
    let mut out = Vec::with_capacity(at.len() + 1);
    let mut from = lo;
    for c in at {
        out.push((from, c - 1));
        from = c;
    }
    out.push((from, hi));
    out
}

/// `ranges` with neighbours that make a rectangle together joined.
pub(super) fn coalesce(mut ranges: Vec<CellRange>) -> Vec<CellRange> {
    loop {
        let mut joined = None;
        'find: for i in 0..ranges.len() {
            for j in 0..ranges.len() {
                let (a, b) = (ranges[i], ranges[j]);
                if i == j {
                    continue;
                }
                let rows = a.start.row == b.start.row && a.end.row == b.end.row;
                let cols = a.start.col == b.start.col && a.end.col == b.end.col;
                if (rows && a.end.col + 1 == b.start.col) || (cols && a.end.row + 1 == b.start.row)
                {
                    joined = Some((i, j, CellRange::new(a.start, b.end)));
                    break 'find;
                }
            }
        }
        let Some((i, j, r)) = joined else {
            return ranges;
        };
        ranges[i] = r;
        ranges.remove(j);
    }
}

impl ShiftCells {
    fn shift(&self) -> Shift {
        let along = |a: CellRef| self.axis.of(a);
        let across = |a: CellRef| self.axis.other().of(a);
        Shift {
            axis: self.axis,
            insert: self.insert,
            at: along(self.band.start),
            n: along(self.band.end) - along(self.band.start) + 1,
            lanes: (across(self.band.start), across(self.band.end)),
            inserted: self.inserted,
            whole: false,
        }
    }

    /// The rows (or columns) inserted or deleted, as if across the sheet.
    pub fn edit(&self) -> LineEdit {
        self.shift().edit()
    }

    /// The lines across the axis the cells move in (columns, for rows).
    pub fn lanes(&self) -> (u32, u32) {
        self.shift().lanes
    }

    /// Where a cell of the sheet ends up, or `None` if it is deleted or
    /// pushed off.
    pub fn moved_cell(&self, at: CellRef) -> Option<CellRef> {
        self.shift().cell(at)
    }

    /// Where an area of the sheet's cells ends up, as editable ranges and
    /// other areas without formulas move: split at the lanes' edges,
    /// grown or split by inserted cells, less deleted ones.
    pub fn moved_area(&self, range: CellRange) -> Vec<CellRange> {
        coalesce(
            self.shift()
                .area(range, false)
                .into_iter()
                .map(|(r, _)| r)
                .collect(),
        )
    }

    /// Formula text (without its `=`) with its references to the sheet
    /// following the cells; `on_sheet` says whether a sheet prefix (`None`:
    /// unqualified) names the edited sheet.
    pub fn moved_formula(&self, src: &str, on_sheet: &dyn Fn(Option<&str>) -> bool) -> String {
        self.shift().formula(src, on_sheet)
    }
}

/// `rule` after whole lines of its sheet are inserted or deleted: the
/// rules it becomes, none when its cells are all gone. As Excel has it, new
/// lines take the rules of the line before them, and cells whose formulas
/// no longer read alike become rules of their own.
pub(super) fn conditional_after_lines(
    rule: ConditionalRule,
    edit: &LineEdit,
    on_sheet: &dyn Fn(Option<&str>) -> bool,
) -> Vec<ConditionalRule> {
    conditional_after(&Shift::of_lines(edit), &rule, on_sheet).unwrap_or_else(|| vec![rule])
}

/// The rules `rule` becomes, or `None` when it stays as it is.
fn conditional_after(
    s: &Shift,
    rule: &ConditionalRule,
    on_sheet: &dyn Fn(Option<&str>) -> bool,
) -> Option<Vec<ConditionalRule>> {
    // A pivot table's rule for an item that is hidden has no cells now.
    if rule.ranges.is_empty() {
        return None;
    }
    let formulas: Vec<String> = rule.rule.formulas().into_iter().cloned().collect();
    let parts = s.rule(&rule.ranges, rule.anchor(), &formulas, on_sheet)?;
    let parts = parts.into_iter().map(|(ranges, fs)| {
        let mut part = rule.clone();
        part.ranges = ranges;
        for (f, new) in part.rule.formulas_mut().into_iter().zip(fs) {
            *f = new;
        }
        part
    });
    Some(parts.collect())
}

impl Book {
    /// Inserting cells in `band`, moving those below it in its columns
    /// down by its height, as a table's new row does (see
    /// [`Book::plan_shift_cells`]).
    pub fn plan_insert_cells(
        &self,
        sheet: SheetId,
        band: CellRange,
    ) -> Result<ShiftCells, TableError> {
        Ok(self.plan_shift_cells(sheet, band, Axis::Rows, true, Inserted::Split)?)
    }

    /// What inserting (or deleting) the cells of `band` on `sheet` changes,
    /// the cells past it in its lanes moving along `axis` (down, or right,
    /// for rows) by its size, as Excel's Insert Cells and Delete Cells do.
    ///
    /// Refused as Excel refuses it: when a table lies across the moving
    /// cells' edge, the band would take part of a table's header or totals
    /// row, or cross a table's end, or cells would be pushed off the sheet.
    /// Excel offers to unmerge a merged cell across the edge; zcel refuses.
    /// A deletion inside a table takes in the table's columns (rows, for
    /// Shift Left), as Excel's does. A table in the lanes moves, grows by
    /// cells inserted in it (by columns named as Excel names them, for
    /// Shift Right), shrinks by cells deleted from it, or goes with them.
    pub fn plan_shift_cells(
        &self,
        sheet: SheetId,
        band: CellRange,
        axis: Axis,
        insert: bool,
        inserted: Inserted,
    ) -> Result<ShiftCells, ShiftError> {
        if !self.contains_sheet(sheet) {
            return Err(ShiftError::NoSuchSheet);
        }
        let mut plan = ShiftCells {
            sheet,
            band,
            axis,
            insert,
            inserted,
            block: None,
            inputs: Vec::new(),
            names: Vec::new(),
            conditional: None,
            validations: None,
            protected: None,
            merges: None,
            tables: None,
        };
        if !insert {
            plan.band = self.widened(sheet, band, axis);
        }
        let s = plan.shift();
        if s.insert && s.n > s.last() - s.at {
            return Err(ShiftError::NoRoom);
        }
        let moving = s.moving();
        if s.insert {
            let end = s.rect((s.last() + 1 - s.n, s.last()), s.lanes);
            if !self.inputs_in(sheet, end).is_empty() {
                return Err(ShiftError::NoRoom);
            }
        }
        plan.merges = self.shifted_merges(sheet, &s)?;
        plan.tables = self.shifted_tables(sheet, &s, &mut plan.inputs)?;

        // The cells to move: from the band (inserting) or past it
        // (deleting) to the last line with a cell or note in the lanes.
        let from = if s.insert { s.at } else { s.at + s.n };
        if from <= s.last() {
            let rest = s.rect((from, s.last()), s.lanes);
            let last = self
                .inputs_in(sheet, rest)
                .iter()
                .map(|(at, _)| axis.of(*at))
                .chain(
                    self.notes_in(sheet, rest)
                        .iter()
                        .map(|(at, _)| axis.of(*at)),
                )
                .max();
            plan.block = last.map(|last| {
                let block = s.rect((from, last), s.lanes);
                let to = if s.insert { from + s.n } else { s.at };
                (block, axis.with(block.start, to))
            });
        }

        let on_sheet_of = |own: Option<SheetId>| {
            move |name: Option<&str>| match name {
                None => own == Some(sheet),
                Some(name) => self.sheet_by_name(name) == Some(sheet),
            }
        };
        for addr in self.formulas_reading(sheet) {
            let Some(cell) = self.cell(addr) else {
                continue;
            };
            let input = cell.input();
            let src = input.strip_prefix('=').unwrap_or(&input);
            let text = s.formula(src, &on_sheet_of(Some(addr.sheet)));
            if text == src {
                continue;
            }
            let Addr { sheet: on, at } = addr;
            let at = if on == sheet { s.cell(at) } else { Some(at) };
            if let Some(at) = at {
                plan.inputs.push((on, at, format!("={text}")));
            }
        }
        // Kept formulas too, as text for `Book::rewritten_input` to keep.
        for (addr, text) in self.kept_after_shift_cells(sheet, |src, on| s.formula(src, on)) {
            let Addr { sheet: on, at } = addr;
            let at = if on == sheet { s.cell(at) } else { Some(at) };
            if let Some(at) = at {
                plan.inputs.push((on, at, format!("={text}")));
            }
        }
        plan.names = self
            .names
            .iter()
            .filter(|n| !n.is_opaque())
            .filter_map(|n| {
                let text = s.formula(n.formula(), &on_sheet_of(n.scope()));
                (text != n.formula()).then(|| (n.name().to_owned(), n.scope(), text))
            })
            .collect();

        let on_sheet = on_sheet_of(Some(sheet));
        let mut changed = false;
        let mut conditional = Vec::new();
        for rule in self.conditional_rules(sheet) {
            match conditional_after(&s, rule, &on_sheet) {
                Some(parts) => {
                    changed = true;
                    conditional.extend(parts);
                }
                None => conditional.push(rule.clone()),
            }
        }
        plan.conditional = changed.then_some(conditional);

        let mut changed = false;
        let mut validations: Vec<ValidationRule> = Vec::new();
        for rule in self.validations(sheet) {
            let formulas: Vec<String> = rule
                .validation()
                .formulas()
                .map(ToOwned::to_owned)
                .collect();
            let Some(parts) = s.rule(rule.ranges(), rule.anchor(), &formulas, &on_sheet) else {
                validations.push(rule.clone());
                continue;
            };
            changed = true;
            for (ranges, fs) in parts {
                let mut part = rule.clone();
                part.anchor = anchor_of(&ranges);
                part.ranges = ranges;
                for (f, new) in part.validation.formulas_mut().into_iter().zip(fs) {
                    *f = new;
                }
                // Parts that are alike are one rule, as Excel keeps them.
                match validations
                    .iter_mut()
                    .find(|v| v.validation == part.validation_for(v.anchor))
                {
                    Some(same) => {
                        let mut ranges = same.ranges.clone();
                        ranges.extend(part.ranges);
                        let ranges = coalesce(ranges);
                        *same = same.anchored_at(anchor_of(&ranges));
                        same.ranges = ranges;
                    }
                    None => validations.push(part),
                }
            }
        }
        // A rule kept over deleted cells gives way to the rules of the cells
        // moving in, as Excel's file has the later rule win there.
        let kept: Vec<CellRange> = self
            .validations(sheet)
            .iter()
            .flat_map(|v| v.ranges().iter().copied())
            .filter(|r| s.kept_whole(*r))
            .collect();
        if !kept.is_empty() {
            for i in 0..validations.len() {
                let others: Vec<CellRange> = validations
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != i)
                    .flat_map(|(_, v)| v.ranges.iter().copied())
                    .collect();
                let rule = &mut validations[i];
                rule.ranges = std::mem::take(&mut rule.ranges)
                    .into_iter()
                    .flat_map(|r| {
                        if !kept.contains(&r) {
                            return vec![r];
                        }
                        others.iter().fold(vec![r], |left, o| {
                            left.into_iter().flat_map(|l| subtract(l, o)).collect()
                        })
                    })
                    .collect();
            }
            validations.retain(|v| !v.ranges.is_empty());
        }
        plan.validations = changed.then_some(validations);

        let ranges = self.protected_ranges(sheet);
        if ranges
            .iter()
            .any(|p| p.ranges.iter().any(|r| r.intersection(&moving).is_some()))
        {
            plan.protected = Some(
                ranges
                    .iter()
                    .filter_map(|p| {
                        let mut p = p.clone();
                        p.ranges = coalesce(
                            p.ranges
                                .iter()
                                .flat_map(|r| s.area(*r, false))
                                .map(|(r, _)| r)
                                .collect(),
                        );
                        (!p.ranges.is_empty()).then_some(p)
                    })
                    .collect(),
            );
        }
        Ok(plan)
    }

    /// A band to delete inside a table, taking in the table's columns (for
    /// Shift Up) or rows (Shift Left), as Excel does.
    fn widened(&self, sheet: SheetId, band: CellRange, axis: Axis) -> CellRange {
        let across = axis.other();
        let mut band = band;
        loop {
            let (a0, a1) = (axis.of(band.start), axis.of(band.end));
            let (c0, c1) = (across.of(band.start), across.of(band.end));
            let grow = self.tables_on(sheet).find_map(|t| {
                let (t0, t1) = (axis.of(t.range.start), axis.of(t.range.end));
                let (u0, u1) = (across.of(t.range.start), across.of(t.range.end));
                let inside = t0 <= a0 && a1 <= t1 && c0 <= u1 && u0 <= c1;
                (inside && (u0 < c0 || u1 > c1)).then_some((u0.min(c0), u1.max(c1)))
            });
            let Some((c0, c1)) = grow else {
                return band;
            };
            band = CellRange::new(across.with(band.start, c0), across.with(band.end, c1));
        }
    }

    /// The sheet's merged cells after the shift, `None` if none changes.
    fn shifted_merges(
        &self,
        sheet: SheetId,
        s: &Shift,
    ) -> Result<Option<Vec<CellRange>>, ShiftError> {
        let moving = s.moving();
        let (l0, l1) = s.lanes;
        if self.merges_in(sheet, moving).next().is_none() {
            return Ok(None);
        }
        let mut out = Vec::new();
        for &m in self.merges(sheet) {
            if m.intersection(&moving).is_none() {
                out.push(m);
                continue;
            }
            let (c0, c1) = s.across(m);
            if c0 < l0 || c1 > l1 {
                return Err(ShiftError::Merged);
            }
            let (a0, a1) = s.along(m);
            if let Some((lo, hi)) = s.edit().map_span(a0, a1) {
                let m = s.rect((lo, hi), (c0, c1));
                if !m.is_single() {
                    out.push(m);
                }
            }
        }
        Ok(Some(out))
    }

    /// Every table after the shift, `None` if none on the sheet changes.
    /// The header cells of columns a table gains go into `inputs`.
    fn shifted_tables(
        &self,
        sheet: SheetId,
        s: &Shift,
        inputs: &mut BookInputs,
    ) -> Result<Option<Vec<Table>>, ShiftError> {
        let moving = s.moving();
        let (l0, l1) = s.lanes;
        let (at, n) = (s.at, s.n);
        let mut changed = false;
        let mut out = Vec::with_capacity(self.tables.len());
        for t in &self.tables {
            let own = t.sheet;
            let data = t.data_range();
            let follow = |formula: &str| {
                s.formula(formula, &|name| match name {
                    None => own == sheet,
                    Some(name) => self.sheet_by_name(name) == Some(sheet),
                })
            };
            if t.sheet != sheet || t.range.intersection(&moving).is_none() {
                let mut t = t.clone();
                t.follow_formulas(data, Some, follow);
                out.push(t);
                continue;
            }
            let (c0, c1) = s.across(t.range);
            if c0 < l0 || c1 > l1 {
                return Err(ShiftError::Table);
            }
            let (t0, t1) = s.along(t.range);
            changed = true;
            let mut t = t.clone();
            let along = |t: &mut Table, lo: u32, hi: u32| {
                t.range = s.rect((lo, hi), (c0, c1));
            };
            if s.insert {
                if t1 + n > s.last() {
                    return Err(ShiftError::NoRoom);
                }
                if t0 >= at {
                    along(&mut t, t0 + n, t1 + n);
                } else {
                    along(&mut t, t0, t1 + n);
                    if s.axis == Axis::Cols {
                        // New columns, named as Excel names them.
                        let i = (at - t0) as usize;
                        let mut taken: Vec<String> =
                            t.columns.iter().map(|c| c.name.clone()).collect();
                        for k in 0..n as usize {
                            let name = fresh_column_name(&taken, 1);
                            taken.push(name.clone());
                            if t.header_rows > 0 {
                                let line = at + k as u32;
                                inputs.push((
                                    sheet,
                                    s.rect((line, line), (c0, c0)).start,
                                    name.clone(),
                                ));
                            }
                            t.columns.insert(
                                i + k,
                                TableColumn {
                                    name,
                                    ..TableColumn::default()
                                },
                            );
                        }
                    }
                }
            } else {
                let end = at + n;
                // A header or totals row, which only rows have.
                let (first, past) = match s.axis {
                    Axis::Rows => (t0 + t.header_rows, t1 + 1 - t.totals_rows),
                    Axis::Cols => (t0, t1 + 1),
                };
                if t0 >= end {
                    along(&mut t, t0 - n, t1 - n);
                } else if at <= t0 && t1 < end {
                    // Deleted with its cells.
                    continue;
                } else if first <= at && end <= past && past - first > n {
                    along(&mut t, t0, t1 - n);
                    if s.axis == Axis::Cols {
                        let i = (at - t0) as usize;
                        t.columns.drain(i..i + n as usize);
                    }
                } else {
                    return Err(ShiftError::Table);
                }
            }
            if let Some(f) = &mut t.filter {
                f.columns = std::mem::take(&mut f.columns)
                    .into_iter()
                    .filter_map(|(col, c)| {
                        if s.axis == Axis::Rows {
                            return Some((col, c));
                        }
                        Some((s.edit().map_line(col)?, c))
                    })
                    .collect();
            }
            t.sync_filter();
            let row_to = |row| match s.axis {
                Axis::Rows => s.edit().map_line(row),
                Axis::Cols => Some(row),
            };
            t.follow_formulas(data, row_to, follow);
            out.push(t);
        }
        let changed = changed || out != self.tables;
        Ok(changed.then_some(out))
    }
}

/// Formula text written for `from`, rewritten for `to`.
fn shifted(text: &str, from: CellRef, to: CellRef) -> String {
    let dr = i64::from(to.row) - i64::from(from.row);
    let dc = i64::from(to.col) - i64::from(from.col);
    if (dr, dc) == (0, 0) {
        text.to_owned()
    } else {
        formula::shift_references_wrapping(text, dr, dc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MAX_ROWS, Rule, StylePatch};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(a: &str, b: &str) -> CellRange {
        CellRange::new(at(a), at(b))
    }

    fn shift(band: CellRange, axis: Axis, insert: bool, inserted: Inserted) -> Shift {
        let plan = ShiftCells {
            sheet: Book::new().first_sheet(),
            band,
            axis,
            insert,
            inserted,
            block: None,
            inputs: Vec::new(),
            names: Vec::new(),
            conditional: None,
            validations: None,
            protected: None,
            merges: None,
            tables: None,
        };
        plan.shift()
    }

    fn areas(s: &Shift, r: CellRange, keep: bool) -> Vec<CellRange> {
        coalesce(s.area(r, keep).into_iter().map(|(r, _)| r).collect())
    }

    #[test]
    fn rules_across_inserted_cells_grow_for_insert_cells_and_split_for_a_table_row() {
        let band = range("B6", "C6");
        // Excel's Insert Cells grows B3:C8 to B3:C9; a table's totals row
        // there splits it around the new cells.
        let grow = shift(band, Axis::Rows, true, Inserted::Grow);
        assert_eq!(areas(&grow, range("B3", "C8"), true), [range("B3", "C9")]);
        let split = shift(band, Axis::Rows, true, Inserted::Split);
        assert_eq!(
            areas(&split, range("B3", "C8"), true),
            [range("B3", "C5"), range("B7", "C9")]
        );
        // Across the lanes' edge, either way: A7:D7 is A7, D7 and B8:C8.
        assert_eq!(
            areas(&grow, range("A7", "D7"), true),
            [range("A7", "A7"), range("D7", "D7"), range("B8", "C8")]
        );
        assert_eq!(areas(&grow, range("B2", "C5"), true), [range("B2", "C5")]);
    }

    /// As Excel's Delete Cells, Shift Up on B6:C7 left them.
    #[test]
    fn rules_across_deleted_cells_shrink_or_keep_their_place_as_in_excel() {
        let s = shift(range("B6", "C7"), Axis::Rows, false, Inserted::Grow);
        assert_eq!(areas(&s, range("C3", "C10"), true), [range("C3", "C8")]);
        // All of A7:B7 in the lanes goes; A7 is left.
        assert_eq!(areas(&s, range("A7", "B7"), true), [range("A7", "A7")]);
        // Two parts would be left: a rule keeps A6:E6, the cells moving in
        // taking its place, where an editable range is split.
        assert_eq!(areas(&s, range("A6", "E6"), true), [range("A6", "E6")]);
        assert_eq!(
            areas(&s, range("A6", "E6"), false),
            [range("A6", "A6"), range("D6", "E6")]
        );
        assert!(areas(&s, range("B6", "C6"), true).is_empty());
    }

    #[test]
    fn rules_whose_cells_read_deleted_and_kept_cells_split_as_in_excel() {
        let s = shift(range("B6", "C7"), Axis::Rows, false, Inserted::Grow);
        let on_sheet = |name: Option<&str>| name.is_none();
        // B8:C9 reads the row above: row 8 read row 7, deleted; row 9 read
        // row 8, which moves to 6.
        let parts = s
            .rule(&[range("B8", "C9")], at("B8"), &["B8>B7".into()], &on_sheet)
            .unwrap();
        assert_eq!(
            parts,
            [
                (vec![range("B6", "C6")], vec!["B6>#REF!".to_owned()]),
                (vec![range("B7", "C7")], vec!["B7>B6".to_owned()]),
            ]
        );
        // A rule reading moved cells from outside the lanes stays put.
        let parts = s
            .rule(&[range("D6", "E7")], at("D6"), &["$B8>0".into()], &on_sheet)
            .unwrap();
        assert_eq!(parts, [(vec![range("D6", "E7")], vec!["$B6>0".to_owned()])]);
        assert!(
            s.rule(&[range("F2", "G3")], at("F2"), &["F2>0".into()], &on_sheet)
                .is_none()
        );
    }

    /// Ranges, names, rules and tables after inserting cells at B6:C6, as
    /// Excel 365 for Windows rewrote them when a table over B2:C5 showed its
    /// totals row.
    #[test]
    fn what_reads_the_moving_cells_follows_them_as_in_excel() {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (cell, input) in [
            ("F1", "=SUM(C3:C10)"),
            ("F2", "=SUM(B6:B6)"),
            ("F3", "=SUM(A3:D10)"),
            ("F4", "=SUM(B2:C5)"),
            ("B7", "=B6"),
        ] {
            book.set_input(s, at(cell), input).unwrap();
        }
        book.define_name("Span", None, "Sheet1!$C$3:$C$10").unwrap();
        book.define_name("Wide", None, "Sheet1!$A$6:$D$6").unwrap();
        book.define_name("Moved", None, "Sheet1!$B$6").unwrap();
        book.add_conditional_rule(
            s,
            ConditionalRule::new(
                vec![range("B6", "C6")],
                Rule::Expression("B6>0".into()),
                StylePatch::default(),
            ),
        )
        .unwrap();
        let plan = book.plan_insert_cells(s, range("B6", "C6")).unwrap();
        assert_eq!(plan.block, Some((range("B6", "C7"), at("B7"))));
        // Inputs where their cells land.
        let mut inputs = plan.inputs.clone();
        inputs.sort_by_key(|(_, at, _)| (at.row, at.col));
        assert_eq!(
            inputs,
            [
                (s, at("F1"), "=SUM(C3:C11)".to_owned()),
                (s, at("F2"), "=SUM(B7:B7)".to_owned()),
                (s, at("B8"), "=B7".to_owned()),
            ]
        );
        let mut names = plan.names.clone();
        names.sort();
        assert_eq!(
            names,
            [
                ("Moved".to_owned(), None, "Sheet1!$B$7".to_owned()),
                ("Span".to_owned(), None, "Sheet1!$C$3:$C$11".to_owned()),
            ]
        );
        let rules = plan.conditional.unwrap();
        assert_eq!(rules[0].ranges, [range("B7", "C7")]);
        assert_eq!(rules[0].rule, Rule::Expression("B7>0".into()));
        assert!(plan.tables.is_none());
    }

    #[test]
    fn tables_and_merges_across_the_lanes_refuse_it() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let (t, _) = book.plan_table(s, range("A9", "B11"), true).unwrap();
        book.add_table(t).unwrap();
        let plan = |book: &Book, band, axis, insert| {
            book.plan_shift_cells(s, band, axis, insert, Inserted::Grow)
        };
        assert_eq!(
            plan(&book, range("B6", "C6"), Axis::Rows, true).unwrap_err(),
            ShiftError::Table
        );
        // A table within the columns moves down, or up.
        let down = plan(&book, range("A6", "B6"), Axis::Rows, true).unwrap();
        assert_eq!(down.tables.unwrap()[0].range, range("A10", "B12"));
        let up = plan(&book, range("A6", "B6"), Axis::Rows, false).unwrap();
        assert_eq!(up.tables.unwrap()[0].range, range("A8", "B10"));
        // Its header row can't go on its own; deleting a data row inside it
        // takes in the table's columns and shrinks it, but not its last.
        assert_eq!(
            plan(&book, range("A9", "B9"), Axis::Rows, false).unwrap_err(),
            ShiftError::Table
        );
        let inside = plan(&book, range("A10", "A10"), Axis::Rows, false).unwrap();
        assert_eq!(inside.band, range("A10", "B10"));
        assert_eq!(inside.tables.unwrap()[0].range, range("A9", "B10"));
        assert_eq!(
            plan(&book, range("A10", "B11"), Axis::Rows, false).unwrap_err(),
            ShiftError::Table
        );
        // A merge across them refuses it, one within moves or grows.
        book.merge(s, range("C9", "D9")).unwrap();
        assert_eq!(
            plan(&book, range("C6", "C6"), Axis::Rows, true).unwrap_err(),
            ShiftError::Merged
        );
        let within = plan(&book, range("C6", "D6"), Axis::Rows, true).unwrap();
        assert_eq!(within.merges.unwrap(), [range("C10", "D10")]);
        // Nothing may go off the sheet's end.
        book.set_input(s, CellRef::new(MAX_ROWS - 1, 5), "x")
            .unwrap();
        assert_eq!(
            plan(&book, range("F6", "F6"), Axis::Rows, true).unwrap_err(),
            ShiftError::NoRoom
        );
    }

    #[test]
    fn kept_formulas_reaching_into_inserted_cells_grow_and_stay_kept() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let kept = crate::KeptFormula {
            formula: "SUM(A1:A8:B8)".to_owned(),
            value: crate::CellValue::Number(4.),
            array: None,
            dynamic: false,
        };
        book.apply_inputs(&[(s, at("D1"), crate::CellInput::Kept(kept.clone()))]);
        let plan = book.plan_insert_cells(s, range("A6", "B6")).unwrap();
        let (_, _, text) = plan
            .inputs
            .iter()
            .find(|(_, cell, _)| *cell == at("D1"))
            .expect("rewritten")
            .clone();
        assert_eq!(text, "=SUM(A1:A9:B9)");
        // The caller writes it back as a kept formula with its value.
        assert_eq!(
            book.rewritten_input(s, at("D1"), text),
            crate::CellInput::Kept(crate::KeptFormula {
                formula: "SUM(A1:A9:B9)".to_owned(),
                ..kept
            })
        );
    }

    /// A formula entered over a block with Ctrl+Shift+Enter stays one when
    /// the cells it reads move.
    #[test]
    fn array_formulas_stay_entered_when_what_they_read_moves() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let entered = crate::CellInput::Array {
            formula: "=A1:A3*2".to_owned(),
            rows: 3,
            cols: 1,
        };
        book.apply_inputs(&[(s, at("D1"), entered)]);
        let plan = book.plan_insert_cells(s, range("A1", "A1")).unwrap();
        let (_, _, text) = plan
            .inputs
            .iter()
            .find(|(_, cell, _)| *cell == at("D1"))
            .expect("rewritten")
            .clone();
        let input = book.rewritten_input(s, at("D1"), text);
        book.apply_inputs(&[(s, at("D1"), input)]);
        assert_eq!(book.fixed_array(s, at("D2")), Some(range("D1", "D3")));
        assert_eq!(book.input(s, at("D1")).as_deref(), Some("=A2:A4*2"));
    }
}
