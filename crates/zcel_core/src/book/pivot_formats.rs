//! Formatting applied to parts of a pivot table (`formats`,
//! `conditionalFormats` and `chartFormats` in its definition), each part
//! named by a pivot area: items of fields, value fields, grand totals,
//! the corner, a field's button. Excel keeps them as the fields move and
//! drops one whose fields leave the table; a refresh puts each format on
//! the cells its area selects in the new layout, and each conditional
//! format's rule over them.
//!
//! What Excel 365 for Windows did, asked through COM (`PivotSelect` and a
//! format, `FormatConditions` with each `ScopeType`, then fields moved,
//! taken off, put back, hidden items, value fields added, moved and
//! taken off, and refreshes):
//! - an area names items by their place in the field's list and value
//!   fields by their place among the table's; moving fields between and
//!   along the rows, columns and filters, a new form, hidden items and a
//!   refresh leave every reference as it was;
//! - a field taken off the table takes with it every format with an area
//!   that references it, which putting it back does not bring back; a
//!   value field taken off takes those referencing it, and the others
//!   follow their value fields' new places, as they do when value fields
//!   change places;
//! - a button's area (`field` with `axis` and `fieldPosition`) follows its
//!   field to its new axis and place, and loses them when the field
//!   leaves the table;
//! - an area at an offset in a field's labels (a subtotal's label) is
//!   turned when its field goes from the rows to the columns, except as
//!   the first column field, and dropped there or in the filters.

use super::Book;
use super::pivots::{PivotDim, PivotLine, PivotTable, is_pivot_item};
use crate::{
    Border, BorderStyle, CellRange, CellRef, CellStyle, Color, ConditionalRule, SheetId, StylePatch,
};

/// Formatting Excel applied to part of a pivot table.
#[derive(Debug, Clone, PartialEq)]
pub struct PivotFormat {
    pub kind: PivotFormatKind,
    /// The parts of the table it applies to (a conditional format may
    /// have several; the others one).
    pub areas: Vec<PivotArea>,
    /// Its place among the file's elements of its kind, which keep what
    /// else the file says about it; `None` for one made here.
    pub place: Option<usize>,
}

/// What a pivot format does.
#[derive(Debug, Clone, PartialEq)]
pub enum PivotFormatKind {
    /// A look for the cells (`format`, its differential format).
    Cells(StylePatch),
    /// A conditional format (`conditionalFormat`): its rule on the sheet
    /// is the one whose [`ConditionalRule::pivot`] is this.
    Conditional(u32),
    /// How a PivotChart draws a series, or a point of one (`chartFormat`):
    /// the number the table knows the chart by, and the chart the look
    /// ([`crate::chart::PivotLink`]).
    Chart {
        chart: u32,
        format: u32,
        series: bool,
    },
}

/// Which kind of part of a table an area is (`pivotArea type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PivotAreaKind {
    None,
    #[default]
    Normal,
    Data,
    All,
    Origin,
    Button,
    TopEnd,
    TopRight,
}

impl PivotAreaKind {
    pub fn from_file(name: &str) -> Self {
        match name {
            "none" => Self::None,
            "data" => Self::Data,
            "all" => Self::All,
            "origin" => Self::Origin,
            "button" => Self::Button,
            "topEnd" => Self::TopEnd,
            "topRight" => Self::TopRight,
            _ => Self::Normal,
        }
    }
}

/// A part of a pivot table, as a pivot area names it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PivotArea {
    pub kind: PivotAreaKind,
    /// Only the values (`dataOnly`, which files leave on when they do not
    /// say), or only the labels (`labelOnly`).
    pub data_only: bool,
    pub label_only: bool,
    /// The grand total line at the bottom (`grandRow`) or column at the
    /// right (`grandCol`).
    pub grand_row: bool,
    pub grand_col: bool,
    /// The field whose button it is, or which it is on (`field`).
    pub field: Option<usize>,
    /// Where it is among its field's labels (`offset`, "A256").
    pub offset: Option<String>,
    pub references: Vec<PivotReference>,
}

/// Items of one level an area is limited to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PivotReference {
    pub dim: PivotDim,
    /// The items, as the field names them, or the value fields by their
    /// index; none for every item of the field.
    pub items: Vec<String>,
    /// The items' subtotals rather than the items (`defaultSubtotal`).
    pub subtotal: bool,
}

/// Which part of the table a field is in, and where along it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PivotAxis {
    Rows,
    Cols,
    Page,
}

impl PivotTable {
    /// Where field `field` is: on which axis, at which place along it (the
    /// values counting as a place among the rows' or columns' fields).
    pub fn axis_of(&self, field: usize) -> Option<(PivotAxis, usize)> {
        let dim = PivotDim::Field(field);
        if let Some(at) = self.row_dims().iter().position(|d| *d == dim) {
            return Some((PivotAxis::Rows, at));
        }
        if let Some(at) = self.col_dims().iter().position(|d| *d == dim) {
            return Some((PivotAxis::Cols, at));
        }
        self.filters
            .iter()
            .position(|(f, _)| *f == field)
            .map(|at| (PivotAxis::Page, at))
    }

    /// Keeps the formats as Excel does across a change from `before` to
    /// this layout: those referencing fields taken off go, value field
    /// references follow their fields, and offsets turn or go with their
    /// fields' axes (see the module's notes).
    pub(super) fn follow_formats(&mut self, before: &Self) {
        if self.formats.is_empty() {
            return;
        }
        // Each value field of before at its place now: the same one, else
        // one summing the same column (its function or name changed).
        let mut taken = vec![false; self.data.len()];
        let mut data_now: Vec<Option<usize>> = vec![None; before.data.len()];
        for exact in [true, false] {
            for (was, d) in before.data.iter().enumerate() {
                if data_now[was].is_some() {
                    continue;
                }
                let at = self.data.iter().enumerate().position(|(i, now)| {
                    !taken[i]
                        && if exact {
                            now == d
                        } else {
                            now.field == d.field
                        }
                });
                if let Some(at) = at {
                    taken[at] = true;
                    data_now[was] = Some(at);
                }
            }
        }
        // Each field of before at its index now: fields taken away move
        // the later ones down, and a format names a field by its index.
        let moved = self.field_places(before);
        let now_of = |f: usize| moved.get(f).copied().flatten();
        let placed = |p: &Self, f: usize| p.axis_of(f);
        let mut this = self.clone();
        this.formats.clear();
        self.formats.retain_mut(|format| {
            format.areas.iter_mut().all(|area| {
                if let Some(f) = area.field {
                    match now_of(f) {
                        Some(now) => area.field = Some(now),
                        None => return false,
                    }
                }
                for reference in &mut area.references {
                    match reference.dim {
                        PivotDim::Field(f) => {
                            if now_of(f).and_then(|now| placed(&this, now)).is_none() {
                                return false;
                            }
                        }
                        PivotDim::Values => {
                            let mapped: Option<Vec<String>> = reference
                                .items
                                .iter()
                                .map(|i| {
                                    let at = data_now.get(i.parse::<usize>().ok()?).copied()??;
                                    Some(at.to_string())
                                })
                                .collect();
                            match mapped {
                                Some(items) => reference.items = items,
                                None => return false,
                            }
                        }
                    }
                }
                if let Some(offset) = &area.offset {
                    for reference in &area.references {
                        let PivotDim::Field(f) = reference.dim else {
                            continue;
                        };
                        let (was, now) =
                            (placed(before, f), now_of(f).and_then(|n| placed(&this, n)));
                        let (Some((was, _)), Some((now, at))) = (was, now) else {
                            continue;
                        };
                        if was == now {
                            continue;
                        }
                        match (was, now) {
                            (PivotAxis::Rows, PivotAxis::Cols)
                            | (PivotAxis::Cols, PivotAxis::Rows)
                                if at > 0 =>
                            {
                                match turned(offset) {
                                    Some(t) => area.offset = Some(t),
                                    None => return false,
                                }
                                break;
                            }
                            _ => return false,
                        }
                    }
                }
                for reference in &mut area.references {
                    if let PivotDim::Field(f) = reference.dim
                        && let Some(now) = now_of(f)
                    {
                        reference.dim = PivotDim::Field(now);
                    }
                }
                true
            })
        });
    }

    /// Where each field of `before` is among this table's fields, by its
    /// name (the second of a name where the second was): `None` for one
    /// taken away.
    pub(super) fn field_places(&self, before: &Self) -> Vec<Option<usize>> {
        let mut taken = vec![false; self.fields.len()];
        before
            .fields
            .iter()
            .map(|f| {
                let at = (0..self.fields.len())
                    .find(|i| !taken[*i] && self.fields[*i].name == f.name)?;
                taken[at] = true;
                Some(at)
            })
            .collect()
    }

    /// The cells of the table an area selects, as laid out by zcel's last
    /// refresh (none for a table as read from a file, whose lines zcel
    /// knows only by kind, or for parts zcel does not place: filters,
    /// offsets, the corners past the labels).
    pub fn area_cells(&self, area: &PivotArea) -> Vec<CellRef> {
        let r = self.range;
        let body_top = r.start.row + self.header_rows;
        let body_left = r.start.col + self.label_cols;
        let keyed = self.line_keys.len() == self.lines.len()
            && self.column_keys.len() == self.columns.len()
            && !self.lines.is_empty();
        if !keyed {
            return Vec::new();
        }
        let mut out = Vec::new();
        match area.kind {
            PivotAreaKind::All => {
                return cells_of(r);
            }
            PivotAreaKind::Origin => {
                // Over the row labels' heads, under the table's top.
                if self.header_rows >= 2 {
                    for row in r.start.row..body_top - 1 {
                        for col in r.start.col..body_left {
                            out.push(CellRef::new(row, col));
                        }
                    }
                }
                return out;
            }
            PivotAreaKind::Button => {
                if !self.show_headers {
                    return out;
                }
                if let Some((axis, at)) = area.field.and_then(|f| self.axis_of(f)) {
                    match axis {
                        PivotAxis::Rows => {
                            if let Some((col, _)) = self.label_place(at) {
                                out.push(CellRef::new(body_top - 1, r.start.col + col));
                            }
                        }
                        PivotAxis::Cols => {
                            out.push(CellRef::new(r.start.row, body_left + at as u32));
                        }
                        PivotAxis::Page => {}
                    }
                }
                return out;
            }
            PivotAreaKind::Normal | PivotAreaKind::Data => {}
            _ => return out,
        }
        let row_dims = self.row_dims();
        let col_dims = self.col_dims();
        let refs_on = |dims: &[PivotDim]| -> Vec<(usize, &PivotReference)> {
            area.references
                .iter()
                .filter_map(|re| Some((dims.iter().position(|d| *d == re.dim)?, re)))
                .collect()
        };
        let row_refs = refs_on(&row_dims);
        let col_refs = refs_on(&col_dims);
        // References to fields on neither axis (filters) select nothing
        // zcel places; to the values with one value field, every value.
        let elsewhere = area.references.iter().any(|re| match re.dim {
            PivotDim::Field(_) => !row_dims.contains(&re.dim) && !col_dims.contains(&re.dim),
            PivotDim::Values => {
                !row_dims.contains(&re.dim)
                    && !col_dims.contains(&re.dim)
                    && !re.items.is_empty()
                    && !re.items.iter().any(|i| i == "0")
            }
        });
        if elsewhere {
            return out;
        }
        let rows = Axis {
            dims: &row_dims,
            kinds: &self.lines,
            keys: &self.line_keys,
            refs: &row_refs,
        };
        let cols = Axis {
            dims: &col_dims,
            kinds: &self.columns,
            keys: &self.column_keys,
            refs: &col_refs,
        };
        // A subtotal's label, at an offset among its item's.
        if area.offset.is_some() {
            if area.references.iter().any(|re| re.subtotal) {
                for (i, line) in self.lines.iter().enumerate() {
                    if let PivotLine::Subtotal { level, .. } = line
                        && rows.fits(i, false)
                        && rows.refs.iter().all(|(l, _)| *l <= usize::from(*level))
                        && let Some((col, _)) = self.label_place(usize::from(*level))
                    {
                        out.push(CellRef::new(body_top + i as u32, r.start.col + col));
                    }
                }
            }
            return out;
        }
        // With nothing across the top, the one column of values is the
        // grand total column (and so with nothing down the side).
        let grand_line =
            |i: usize| row_dims.is_empty() || matches!(self.lines[i], PivotLine::Grand);
        let grand_column =
            |j: usize| col_dims.is_empty() || matches!(self.columns[j], PivotLine::Grand);
        let wants_line = |i: usize| rows.data(i) && (!area.grand_row || grand_line(i));
        let wants_column = |j: usize| cols.data(j) && (!area.grand_col || grand_column(j));
        let named = !area.references.is_empty() || area.grand_row || area.grand_col;
        if !named {
            return out;
        }
        // The values.
        if !area.label_only {
            for i in (0..self.lines.len()).filter(|i| wants_line(*i)) {
                for j in (0..self.columns.len()).filter(|j| wants_column(*j)) {
                    out.push(CellRef::new(body_top + i as u32, body_left + j as u32));
                }
            }
        }
        // The labels: of the deepest level referenced on each axis, over
        // the lines (columns) of its items' groups, or the grand totals'.
        if !area.data_only || area.label_only {
            let deepest = |refs: &[(usize, &PivotReference)]| refs.iter().map(|(l, _)| *l).max();
            if area.grand_row && row_refs.is_empty() {
                for (i, _) in self
                    .lines
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| grand_line(*i))
                {
                    for col in r.start.col..body_left {
                        out.push(CellRef::new(body_top + i as u32, col));
                    }
                }
            }
            if area.grand_col && col_refs.is_empty() {
                let depth = col_dims.len().max(1) as u32;
                for (j, _) in self
                    .columns
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| grand_column(*j))
                {
                    for row in body_top.saturating_sub(depth)..body_top {
                        out.push(CellRef::new(row, body_left + j as u32));
                    }
                }
            }
            if let Some(level) = deepest(&row_refs)
                && col_refs.is_empty()
                && let Some((col, _)) = self.label_place(level)
            {
                for (i, line) in self.lines.iter().enumerate() {
                    if matches!(line, PivotLine::Item { .. }) && rows.fits(i, false) {
                        out.push(CellRef::new(body_top + i as u32, r.start.col + col));
                    }
                }
            }
            if let Some(level) = deepest(&col_refs)
                && row_refs.is_empty()
            {
                let depth = col_dims.len() as u32;
                let row = body_top - depth + level as u32;
                for (j, column) in self.columns.iter().enumerate() {
                    if matches!(column, PivotLine::Item { .. }) && cols.fits(j, false) {
                        out.push(CellRef::new(row, body_left + j as u32));
                    }
                }
            }
        }
        out.sort_unstable_by_key(|at| (at.row, at.col));
        out.dedup();
        out
    }

    /// The cells each of the formats' areas select, as ranges: runs along
    /// each row.
    pub fn format_ranges(&self, format: &PivotFormat) -> Vec<CellRange> {
        let mut cells: Vec<CellRef> = format
            .areas
            .iter()
            .flat_map(|a| self.area_cells(a))
            .collect();
        cells.sort_unstable_by_key(|at| (at.row, at.col));
        cells.dedup();
        runs(&cells)
    }
}

/// One axis of a laid-out table, for finding what an area selects on it:
/// its levels, what each of its lines (or columns) is and the items it
/// sums, and the area's references to its levels (by level).
struct Axis<'a> {
    dims: &'a [PivotDim],
    kinds: &'a [PivotLine],
    keys: &'a [Vec<String>],
    refs: &'a [(usize, &'a PivotReference)],
}

impl Axis<'_> {
    /// Which value field line `n` shows: the one its key names, or for a
    /// total shown for each value field, its place among them.
    fn value(&self, n: usize) -> Option<usize> {
        let at = self.dims.iter().position(|d| *d == PivotDim::Values)?;
        if let Some(text) = self.keys[n].get(at) {
            return text.parse().ok();
        }
        let mut place = 0;
        while place < n
            && self.kinds[n - place - 1] == self.kinds[n]
            && self.keys[n - place - 1] == self.keys[n]
        {
            place += 1;
        }
        Some(place)
    }

    /// Whether line `n` is one the references allow: on the items they
    /// name (any item of a field for one naming none), and for `values`
    /// (the cells, not the labels) at the level a reference to all of a
    /// field's items is at, and not a subtotal for one naming items.
    fn fits(&self, n: usize, values: bool) -> bool {
        let key = &self.keys[n];
        let item_line = matches!(self.kinds[n], PivotLine::Item { .. });
        self.refs.iter().all(|(level, re)| {
            if re.dim == PivotDim::Values {
                return self
                    .value(n)
                    .is_some_and(|v| re.items.is_empty() || re.items.contains(&v.to_string()));
            }
            let Some(item) = key.get(*level).filter(|i| is_pivot_item(i)) else {
                return false;
            };
            if re.items.is_empty() {
                // No field under it that the area leaves out.
                !values
                    || (level + 1..key.len()).all(|l| {
                        self.dims[l] == PivotDim::Values || self.refs.iter().any(|(at, _)| *at == l)
                    })
            } else {
                re.items.contains(item) && (!values || item_line)
            }
        })
    }

    /// Whether the cells of line `n` can be among an area's values: not
    /// a blank line, and a grand total only where no field of the axis
    /// is referenced.
    fn data(&self, n: usize) -> bool {
        match self.kinds[n] {
            PivotLine::Blank { .. } => false,
            PivotLine::Grand => {
                self.refs.iter().all(|(_, re)| re.dim == PivotDim::Values) && self.fits(n, true)
            }
            _ => self.fits(n, true),
        }
    }
}

/// Every cell of `range`.
fn cells_of(range: CellRange) -> Vec<CellRef> {
    (range.start.row..=range.end.row)
        .flat_map(|row| (range.start.col..=range.end.col).map(move |col| CellRef::new(row, col)))
        .collect()
}

/// Sorted cells as runs along each row, runs of the same columns on
/// consecutive rows joined.
fn runs(cells: &[CellRef]) -> Vec<CellRange> {
    let mut rows: Vec<CellRange> = Vec::new();
    for at in cells {
        match rows.last_mut() {
            Some(last) if last.end.row == at.row && last.end.col + 1 == at.col => last.end = *at,
            _ => rows.push(CellRange::single(*at)),
        }
    }
    let mut out: Vec<CellRange> = Vec::new();
    for run in rows {
        let joined = out.iter_mut().rev().find(|r| {
            r.end.row + 1 == run.start.row
                && r.start.col == run.start.col
                && r.end.col == run.end.col
        });
        match joined {
            Some(r) => r.end.row = run.end.row,
            None => out.push(run),
        }
    }
    out
}

/// An offset ("A256") with its rows and columns swapped ("IV1").
fn turned(offset: &str) -> Option<String> {
    let turn = |at: CellRef| CellRef::new(at.col, at.row);
    match offset.split_once(':') {
        Some((a, b)) => {
            let (a, b): (CellRef, CellRef) = (a.parse().ok()?, b.parse().ok()?);
            Some(format!("{}:{}", turn(a), turn(b)))
        }
        None => Some(turn(offset.parse().ok()?).to_string()),
    }
}

/// `patch` setting each attribute it sets back to a plain cell's.
fn cleared(patch: &StylePatch) -> StylePatch {
    let plain = StylePatch::from_style(CellStyle::default());
    let mut others = plain;
    others.hide(patch);
    let mut out = plain;
    out.hide(&others);
    out
}

/// What a refresh does to a pivot table's sheet for its formats, to
/// undo: the sheet's style layers and conditional rules as they were.
pub(super) type FormatUndo = (SheetId, Vec<(CellRange, StylePatch)>, Vec<ConditionalRule>);

impl Book {
    /// Puts the formats of pivot table `index` on the cells their areas
    /// select as it is now laid out, over `old` (the cells the table had):
    /// each look the formats give is cleared from the table's old and new
    /// cells, then laid on those its areas select, later formats over
    /// earlier ones as in Excel; and each conditional format's rule is
    /// put over the cells its areas select.
    pub(super) fn lay_pivot_formats(&mut self, index: usize, old: CellRange) {
        let pivot = &self.pivots[index];
        let sheet = pivot.sheet;
        let mut layers: Vec<(Vec<CellRange>, StylePatch)> = Vec::new();
        let mut rules: Vec<(u32, Vec<CellRange>)> = Vec::new();
        for format in &pivot.formats {
            match &format.kind {
                PivotFormatKind::Cells(patch) => {
                    layers.push((pivot.format_ranges(format), *patch));
                }
                PivotFormatKind::Conditional(id) => {
                    rules.push((*id, pivot.format_ranges(format)));
                }
                PivotFormatKind::Chart { .. } => {}
            }
        }
        let range = pivot.range;
        let placed = pivot.line_keys.len() == pivot.lines.len() && !pivot.lines.is_empty();
        // Formats zcel does not place (a filter's cells) are cleared with
        // the rest: the file keeps them, for Excel to lay on again.
        if placed {
            for (_, patch) in &layers {
                let clear = cleared(patch);
                self.set_style(sheet, old, clear);
                if range != old {
                    self.set_style(sheet, range, clear);
                }
            }
            for (ranges, patch) in layers {
                for r in ranges {
                    self.set_style(sheet, r, patch);
                }
            }
        }
        // A table zcel has not laid out (as read from a file) leaves its
        // rules where they are; one it has puts each over what its areas
        // select, perhaps nothing, as Excel does.
        if placed && !rules.is_empty() {
            let mut all = self.conditional_rules(sheet).to_vec();
            for rule in &mut all {
                if let Some(id) = rule.pivot
                    && let Some((_, ranges)) = rules.iter().find(|(i, _)| *i == id)
                {
                    rule.ranges.clone_from(ranges);
                }
            }
            self.set_conditional_rules(sheet, all);
        }
    }

    /// Draws the frame Excel puts around the room of a table with no
    /// fields: grey lines outside, and white ones inside that hide the
    /// gridlines. The lines are the cells' own borders, as in Excel.
    pub(super) fn frame_empty_pivot(&mut self, index: usize) {
        let pivot = &self.pivots[index];
        if !pivot.has_no_fields() {
            return;
        }
        let (sheet, CellRange { start, end }) = (pivot.sheet, pivot.range);
        let line = |rgb| {
            Some(Some(Border {
                style: BorderStyle::Thin,
                color: Some(Color::rgb(rgb)),
            }))
        };
        let (grey, white) = (line(0xABABAB), line(0xFFFFFF));
        let within = StylePatch {
            left: white,
            top: white,
            right: Some(None),
            bottom: Some(None),
            ..StylePatch::default()
        };
        if self.style_at(sheet, start).borders.left == grey.flatten() {
            // Framed already, by the file or the refresh before.
            return;
        }
        for (from, to, patch) in [
            (start, end, within),
            (
                start,
                CellRef::new(end.row, start.col),
                StylePatch {
                    left: grey,
                    ..StylePatch::default()
                },
            ),
            (
                start,
                CellRef::new(start.row, end.col),
                StylePatch {
                    top: grey,
                    ..StylePatch::default()
                },
            ),
            (
                CellRef::new(start.row, end.col),
                end,
                StylePatch {
                    right: grey,
                    ..StylePatch::default()
                },
            ),
            (
                CellRef::new(end.row, start.col),
                end,
                StylePatch {
                    bottom: grey,
                    ..StylePatch::default()
                },
            ),
        ] {
            self.set_style(sheet, CellRange::new(from, to), patch);
        }
    }

    /// Takes the frame of a table with no fields off `range`.
    pub(super) fn unframe(&mut self, sheet: SheetId, range: CellRange) {
        let none = StylePatch {
            left: Some(None),
            right: Some(None),
            top: Some(None),
            bottom: Some(None),
            ..StylePatch::default()
        };
        self.set_style(sheet, range, none);
    }

    /// Clears from `range` on `sheet` what the formats among `before` that
    /// are not among `after` (taken off with their fields) gave its cells.
    pub(super) fn clear_dropped_formats(
        &mut self,
        sheet: SheetId,
        range: CellRange,
        before: &[PivotFormat],
        after: &[PivotFormat],
    ) {
        for format in before {
            if let PivotFormatKind::Cells(patch) = &format.kind
                && !after
                    .iter()
                    .any(|f| f.place == format.place && f.kind == format.kind)
            {
                self.set_style(sheet, range, cleared(patch));
            }
        }
    }

    /// The style layers and conditional rules of each sheet with a pivot
    /// table, which a refresh changes for the table's formats and for the
    /// frame of one with no fields.
    pub(super) fn pivot_format_state(&self) -> Vec<FormatUndo> {
        let mut sheets: Vec<SheetId> = self.pivots.iter().map(|p| p.sheet).collect();
        sheets.sort_unstable();
        sheets.dedup();
        sheets
            .into_iter()
            .map(|s| {
                (
                    s,
                    self.style_layers(s).to_vec(),
                    self.conditional_rules(s).to_vec(),
                )
            })
            .collect()
    }

    /// Puts back what [`Book::pivot_format_state`] recorded.
    pub(super) fn restore_pivot_format_state(&mut self, state: Vec<FormatUndo>) {
        for (sheet, layers, rules) in state {
            self.set_style_layers(sheet, layers);
            self.set_conditional_rules(sheet, rules);
        }
        self.appearance_changed();
    }
}
