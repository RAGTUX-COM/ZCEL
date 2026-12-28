//! What Excel does with a pivot table as a whole: moving it to other
//! cells (Move PivotTable), clearing it (Clear All, Clear Filters),
//! selecting its parts (Select) and giving it other data (Change Data
//! Source). What Excel 365 did, asked through COM (`Location`,
//! `ClearTable`, `ClearAllFilters`, `PivotSelect`, `ChangePivotCache`):
//!
//! - a move puts the table's first cell under its filters where it is
//!   told, lower where the filters need the room, with its cells'
//!   formats and without the columns' widths, over cells the table itself
//!   had too, and works nothing out anew;
//! - a table cleared keeps its place, name, style, form and grand totals,
//!   and loses its fields' arrangement, names, order, groups and
//!   calculated fields and its captions; groups and calculated fields go
//!   from the other tables of its cache too;
//! - other data gives a table a cache of its own. Fields are found again
//!   by their names, those not found going from the table; one found keeps
//!   its settings and the order of the items the new data has, its hidden
//!   items (new ones hidden with them, as a refresh hides them) and its
//!   groups; a filter set to an item the data lacks lets all through;
//!   calculated fields stay, naming `#NAME?` where a field is gone.

use super::Book;
use super::merges::encloses;
use super::pivot_calc::without_fields;
use super::pivot_formats::PivotFormatKind;
use super::pivot_groups::{FieldGroup, GroupBy};
use super::pivots::{
    PivotError, PivotField, PivotSnapshot, PivotSource, PivotTable, item_text, page_area,
};
use crate::{
    CellInput, CellRange, CellRef, CellStyle, CellValue, NumberFormat, SheetId, StylePatch,
};

/// What Excel's Select menu picks of a pivot table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PivotPart {
    LabelsAndValues,
    Values,
    Labels,
    /// The whole table, its filters with it.
    Entire,
}

/// `at` moved by `rows` and `cols`, if that is a cell.
fn shifted(at: CellRef, rows: i64, cols: i64) -> Option<CellRef> {
    let to = at.offset(rows, cols);
    // At the sheet's edges an offset stops short.
    let whole = i64::from(to.row) == i64::from(at.row) + rows
        && i64::from(to.col) == i64::from(at.col) + cols;
    whole.then_some(to)
}

fn shifted_range(range: CellRange, rows: i64, cols: i64) -> Option<CellRange> {
    Some(CellRange::new(
        shifted(range.start, rows, cols)?,
        shifted(range.end, rows, cols)?,
    ))
}

/// The cells of `area`, down one column after another.
fn by_column(area: CellRange) -> impl Iterator<Item = CellRef> {
    (area.start.col..=area.end.col)
        .flat_map(move |col| (area.start.row..=area.end.row).map(move |row| CellRef::new(row, col)))
}

impl PivotTable {
    /// The cells its filters take above it, if it has any.
    pub fn filter_area(&self) -> Option<CellRange> {
        page_area(self.range, self.page_rows, self.page_cols)
    }

    /// The cells the table takes, its filters' first.
    pub fn areas(&self) -> Vec<CellRange> {
        self.filter_area().into_iter().chain([self.range]).collect()
    }

    /// The cells `part` of the table takes, as Excel selects them.
    pub fn part_areas(&self, part: PivotPart) -> Vec<CellRange> {
        let CellRange { start, end } = self.range;
        // The first row and column of the values.
        let (row, col) = (start.row + self.header_rows, start.col + self.label_cols);
        let block = |top: u32, left: u32, bottom: u32, right: u32| {
            (top <= bottom && left <= right)
                .then(|| CellRange::new(CellRef::new(top, left), CellRef::new(bottom, right)))
        };
        let above = |to: u32| to.checked_sub(1);
        match part {
            PivotPart::Entire | PivotPart::LabelsAndValues => self.areas(),
            _ if self.has_no_fields() => vec![self.range],
            PivotPart::Values => block(row, col, end.row, end.col).into_iter().collect(),
            PivotPart::Labels => {
                let side = above(col).and_then(|right| block(start.row, start.col, end.row, right));
                let top = above(row).and_then(|bottom| block(start.row, col, bottom, end.col));
                let mut out: Vec<CellRange> = self.filter_area().into_iter().collect();
                out.extend(side);
                out.extend(top);
                out
            }
        }
    }

    /// Takes the table's fields off it, leaving it as Excel's Clear All
    /// does.
    fn clear(&mut self) {
        let (compact, outline) = (self.compact, self.outline);
        let fields = std::mem::take(&mut self.fields);
        self.fields = fields
            .into_iter()
            .filter(|f| f.database)
            .map(|f| {
                // A field of numbers in ranges lists its ranges, which go.
                let (items, group) = (f.cache_items, f.group);
                let calculated = |i: &String| f.calculated_items.iter().any(|c| c.name == *i);
                let cache_items = match group {
                    Some(_) => Vec::new(),
                    None => items.into_iter().filter(|i| !calculated(i)).collect(),
                };
                PivotField {
                    name: f.name,
                    cache_items,
                    compact,
                    outline,
                    ..PivotField::default()
                }
            })
            .collect();
        self.rows.clear();
        self.cols.clear();
        self.filters.clear();
        self.data.clear();
        self.formats.clear();
        self.data_on_rows = false;
        self.data_position = None;
        self.grand_total_caption = None;
        self.row_header_caption = None;
        self.col_header_caption = None;
    }

    /// Lets every item of every field through again.
    fn clear_filters(&mut self) {
        for (_, item) in &mut self.filters {
            *item = None;
        }
        for field in &mut self.fields {
            field.hidden.clear();
            field.label_filter = None;
            field.value_filter = None;
            field.multiple = false;
        }
    }
}

impl Book {
    /// Takes every field off pivot table `index` (Clear All), to be
    /// refreshed.
    pub fn clear_pivot(&mut self, index: usize) {
        self.arrange_pivot(index, PivotTable::clear);
    }

    /// Takes every filter of pivot table `index` off (Clear Filters), to
    /// be refreshed.
    pub fn clear_pivot_filters(&mut self, index: usize) {
        self.arrange_pivot(index, PivotTable::clear_filters);
    }

    /// Moves pivot table `index` to `sheet`, its first cell to `to` (or
    /// lower, for its filters to have room above it), its cells as they
    /// are. Refuses, changing nothing, where something is in the way.
    /// Returns the cells as they were, to undo with
    /// [`Book::apply_inputs`] beside a snapshot of the tables with both
    /// sheets ([`Book::pivot_snapshot_with`]).
    pub fn move_pivot(
        &mut self,
        index: usize,
        sheet: SheetId,
        to: CellRef,
    ) -> Result<Vec<(SheetId, CellRef, CellInput)>, PivotError> {
        let pivot = self.pivots.get(index).ok_or(PivotError::NoSuchTable)?;
        let (from, start, page_rows) = (pivot.sheet, pivot.range.start, pivot.page_rows);
        let mut to = to;
        if page_rows > 0 {
            to.row = to.row.max(page_rows + 1);
        }
        if (from, start) == (sheet, to) {
            return Ok(Vec::new());
        }
        let (rows, cols) = (
            i64::from(to.row) - i64::from(start.row),
            i64::from(to.col) - i64::from(start.col),
        );
        let old = pivot.areas();
        let new: Vec<CellRange> = old
            .iter()
            .map(|area| shifted_range(*area, rows, cols))
            .collect::<Option<_>>()
            .ok_or(PivotError::TooLarge)?;
        let own = |at: CellRef| sheet == from && old.iter().any(|a| a.contains(at));
        let old_range = pivot.range;
        let merging = pivot.labels_merged;
        for area in &new {
            let taken = self.inputs_in(sheet, *area);
            let cell = taken.into_iter().map(|(at, _)| at).find(|at| !own(*at));
            let other = self
                .pivots
                .iter()
                .enumerate()
                .filter(|(i, p)| *i != index && p.sheet == sheet)
                .find_map(|(_, p)| p.areas().iter().find_map(|a| a.intersection(area)));
            let table = || {
                self.tables_on(sheet)
                    .find_map(|t| t.range.intersection(area))
            };
            let merged = || {
                merging.then(|| {
                    let mut merges = self.merges_in(sheet, *area);
                    merges.find(|m| sheet != from || !encloses(&old_range, m))
                })?
            };
            let cell = cell.map(CellRange::single);
            if let Some(range) = cell.or(other).or_else(table).or_else(merged) {
                return Err(PivotError::WouldOverwrite(range));
            }
        }

        // How the cells look, in runs down each column.
        let mut looks: Vec<(CellRange, CellStyle, Option<NumberFormat>)> = Vec::new();
        for at in old.iter().flat_map(|a| by_column(*a)) {
            let (style, format) = (self.style_at(from, at), self.format_at(from, at).cloned());
            match looks.last_mut() {
                Some((run, s, f))
                    if run.end.col == at.col
                        && run.end.row + 1 == at.row
                        && *s == style
                        && *f == format =>
                {
                    run.end = at;
                }
                _ => looks.push((CellRange::single(at), style, format)),
            }
        }
        let clear: Vec<(SheetId, CellRef, CellInput)> = old
            .iter()
            .flat_map(|a| self.inputs_in(from, *a))
            .map(|(at, _)| (from, at, CellInput::Typed(String::new())))
            .collect();
        // Its merged labels go along.
        let labels: Vec<CellRange> = if self.pivots[index].labels_merged {
            let merges = self.merges(from).iter();
            merges
                .filter(|m| encloses(&old_range, m))
                .copied()
                .collect()
        } else {
            Vec::new()
        };
        if !labels.is_empty() {
            let kept = self.merges(from).iter().filter(|m| !labels.contains(m));
            self.set_merges(from, kept.copied().collect());
        }
        let before = self.apply_inputs(&clear);
        let cells: Vec<(SheetId, CellRef, CellInput)> = before
            .iter()
            .filter_map(|(_, at, input)| Some((sheet, shifted(*at, rows, cols)?, input.clone())))
            .collect();
        for area in &old {
            self.set_style(from, *area, StylePatch::clear());
            self.set_format(from, *area, NumberFormat::general());
        }
        let mut undo = self.apply_inputs(&cells);
        undo.extend(before);
        for (run, style, format) in looks {
            let Some(run) = shifted_range(run, rows, cols) else {
                continue;
            };
            self.set_style(sheet, run, StylePatch::from_style(style));
            self.set_format(sheet, run, format.unwrap_or_else(NumberFormat::general));
        }
        if !labels.is_empty() {
            let mut merges = self.merges(sheet).to_vec();
            let labels = labels.iter();
            merges.extend(labels.filter_map(|m| shifted_range(*m, rows, cols)));
            self.set_merges(sheet, merges);
        }
        // The rules of its conditional formats go with it.
        let (mut own_rules, others): (Vec<_>, Vec<_>) = {
            let formats = &self.pivots[index].formats;
            let ids: Vec<u32> = formats
                .iter()
                .filter_map(|f| match f.kind {
                    PivotFormatKind::Conditional(id) => Some(id),
                    _ => None,
                })
                .collect();
            let rules = self.conditional_rules(from).to_vec();
            rules
                .into_iter()
                .partition(|r| r.pivot.is_some_and(|id| ids.contains(&id)))
        };
        if !own_rules.is_empty() {
            for rule in &mut own_rules {
                rule.ranges = rule
                    .ranges
                    .iter()
                    .filter_map(|r| shifted_range(*r, rows, cols))
                    .collect();
            }
            self.set_conditional_rules(from, others);
            let mut all = self.conditional_rules(sheet).to_vec();
            all.extend(own_rules);
            self.set_conditional_rules(sheet, all);
        }
        let pivot = &mut self.pivots[index];
        // A source given without its sheet is on the table's own.
        if from != sheet && pivot.source.sheet.is_none() && pivot.source.range.is_some() {
            let name = self.sheets.iter().find(|s| s.id == from);
            pivot.source.sheet = name.map(|s| s.name.clone());
            pivot.refreshed = true;
        }
        let name = pivot.name.clone();
        pivot.sheet = sheet;
        pivot.range = shifted_range(pivot.range, rows, cols).unwrap_or(pivot.range);
        pivot.moved = true;
        self.recalculate(&[]);
        self.relink_pivot_charts((from, &name), (sheet, &name));
        self.sync_pivot_charts(index);
        Ok(undo)
    }

    /// Has pivot table `index` read `source` from now on, with a cache of
    /// its own, to be refreshed. Refuses, changing nothing, a source that
    /// is not a list with headings.
    pub fn change_pivot_source(&mut self, index: usize, source: PivotSource) -> Result<(), String> {
        let pivot = self
            .pivots
            .get(index)
            .ok_or("There is no PivotTable here")?
            .clone();
        let names = self.pivot_source_fields(&source, pivot.sheet)?;
        // The columns of the new data, each with the field it had.
        let mut taken = vec![false; pivot.fields.len()];
        let mut was: Vec<Option<usize>> = names
            .iter()
            .map(|name| {
                let at = pivot.fields.iter().enumerate().position(|(i, f)| {
                    !taken[i] && f.database && f.name.eq_ignore_ascii_case(name)
                })?;
                taken[at] = true;
                Some(at)
            })
            .collect();
        let mut fields: Vec<PivotField> = names
            .iter()
            .zip(&was)
            .map(|(name, at)| match at {
                Some(at) => PivotField {
                    name: name.clone(),
                    ..pivot.fields[*at].clone()
                },
                None => PivotField {
                    name: name.clone(),
                    compact: pivot.compact,
                    outline: pivot.outline,
                    ..PivotField::default()
                },
            })
            .collect();
        let gone: Vec<&str> = pivot
            .fields
            .iter()
            .enumerate()
            .filter(|(at, f)| f.database && !was.contains(&Some(*at)))
            .map(|(_, f)| f.name.as_str())
            .collect();
        // Then the calculated fields, and the groups whose field is there.
        for (at, field) in pivot.fields.iter().enumerate().filter(|(_, f)| !f.database) {
            let base = field.group.as_ref().map(|g| g.base);
            if field.formula.is_some() || base.is_some_and(|b| was.contains(&Some(b))) {
                was.push(Some(at));
                let formula = field.formula.as_ref();
                fields.push(PivotField {
                    formula: formula.map(|f| without_fields(f, &gone)),
                    ..field.clone()
                });
            }
        }
        let now = |f: usize| was.iter().position(|w| *w == Some(f));
        for field in &mut fields {
            if let Some(group) = &mut field.group {
                group.base = now(group.base).unwrap_or(group.base);
            }
        }
        let axis = |of: &[usize]| of.iter().filter_map(|f| now(*f)).collect::<Vec<_>>();
        // The values' place counts the fields before them.
        let placed = if pivot.data_on_rows {
            &pivot.rows
        } else {
            &pivot.cols
        };
        let position = pivot
            .data_position
            .map(|at| axis(&placed[..at.min(placed.len())]).len());
        let mut out = PivotTable {
            source,
            fields,
            rows: axis(&pivot.rows),
            cols: axis(&pivot.cols),
            filters: pivot
                .filters
                .iter()
                .filter_map(|(f, item)| Some((now(*f)?, item.clone())))
                .collect(),
            data: pivot
                .data
                .iter()
                .filter_map(|d| {
                    let mut d = d.clone();
                    d.field = now(d.field)?;
                    match now(d.base_field) {
                        Some(base) => d.base_field = base,
                        // What it is compared with is gone, and so is the
                        // calculation, as in Excel.
                        None if d.show_as.needs_field() => d.show_as_they_are(),
                        None => d.base_field = 0,
                    }
                    Some(d)
                })
                .collect(),
            data_position: position,
            cache_part: None,
            unsupported: None,
            ..pivot.clone()
        };
        if out.data.len() < 2 {
            out.data_on_rows = false;
            out.data_position = None;
        }
        self.pivots[index] = out;
        self.settle_items(index);
        // A heading may be written with other capitals than it was.
        let mut before = pivot;
        for (name, at) in names.iter().zip(&was) {
            let Some(at) = at else { continue };
            let old = std::mem::replace(&mut before.fields[*at].name, name.clone());
            let fields = before.fields.iter_mut();
            for field in fields.chain(&mut self.pivots[index].fields) {
                let by = field.sort.as_mut().and_then(|s| s.by.as_mut());
                for (named, _) in by.into_iter().flat_map(|by| &mut by.line) {
                    if *named == old {
                        named.clone_from(name);
                    }
                }
            }
        }
        self.settle_pivot(index, &before);
        // Its definition names its fields by their new places.
        self.pivots[index].rearranged = true;
        self.pivots[index].refreshed = true;
        Ok(())
    }

    /// Gives pivot table `index` the columns its data has now, as a refresh
    /// does in Excel: a field whose heading went (or is another now) comes
    /// off the table, and a new column is a new field. Data that is no
    /// list any more is left for the refresh to refuse. Returns the tables
    /// as they were where something changed.
    pub(super) fn follow_source_columns(&mut self, index: usize) -> Option<PivotSnapshot> {
        let pivot = self.pivots.get(index)?;
        if pivot.unsupported.is_some() {
            return None;
        }
        let names = self.pivot_source_fields(&pivot.source, pivot.sheet).ok()?;
        let had: Vec<&String> = pivot
            .fields
            .iter()
            .filter(|f| f.database)
            .map(|f| &f.name)
            .collect();
        let same = had.len() == names.len()
            && had
                .iter()
                .all(|h| names.iter().any(|n| n.eq_ignore_ascii_case(h)));
        if same {
            return None;
        }
        let (source, before) = (pivot.source.clone(), self.pivot_snapshot());
        self.change_pivot_source(index, source).ok()?;
        Some(before)
    }

    /// Gives pivot table `index`, whose data is another, the items that
    /// data has: those of each field gone from it leave the field.
    fn settle_items(&mut self, index: usize) {
        let mut pivot = self.pivots[index].clone();
        for at in 0..pivot.fields.len() {
            // Groups made by hand keep what they group, as Excel does;
            // those of dates and numbers follow below.
            if pivot.fields[at].formula.is_some() || pivot.fields[at].group.is_some() {
                continue;
            }
            if pivot.hand_parent(at).is_some() {
                continue;
            }
            let found = self.pivot_field_first_items(index, at);
            let field = &mut pivot.fields[at];
            let calculated: Vec<String> = field
                .calculated_items
                .iter()
                .map(|c| c.name.clone())
                .collect();
            let there = |i: &String| found.contains(i) || calculated.contains(i);
            field.items.retain(there);
            field.hidden.retain(there);
            // Every item the data has hidden would leave nothing.
            if found.iter().all(|i| field.hidden.contains(i)) {
                field.hidden.clear();
            }
            field.collapsed.retain(there);
            field.item_names.retain(|(i, _)| there(i));
            field.cache_items.clear();
            // New ones join by the refresh, after those there are, and
            // hidden where others are.
            if field.items.is_empty() {
                field.items = found;
            }
        }
        for (field, item) in &mut pivot.filters {
            let items = &pivot.fields[*field].items;
            if item.as_ref().is_some_and(|i| !items.contains(i)) {
                *item = None;
            }
        }
        self.pivots[index] = pivot;
        self.renew_pivot_groups(index);
    }

    /// Works out anew where the groups of dates and numbers of pivot
    /// table `index` start and end, where they go by the data ("Auto"),
    /// as a refresh does in Excel.
    pub(super) fn renew_pivot_groups(&mut self, index: usize) {
        for at in 0..self.pivots.get(index).map_or(0, |p| p.fields.len()) {
            let Some(group) = &self.pivots[index].fields[at].group else {
                continue;
            };
            let base = group.base;
            let (least, most) = {
                let values = self.pivot_field_values(index, base);
                let numbers = values.iter().filter_map(|v| match v {
                    CellValue::Number(n) => Some(*n),
                    _ => None,
                });
                numbers.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), n| {
                    (a.min(n), b.max(n))
                })
            };
            if least > most {
                continue;
            }
            let mut by = self.pivots[index].fields[at]
                .group
                .as_ref()
                .map(|g| g.by.clone());
            match &mut by {
                Some(GroupBy::Numbers {
                    start,
                    end,
                    auto_start,
                    auto_end,
                    ..
                }) => {
                    if *auto_start {
                        *start = least;
                    }
                    if *auto_end {
                        *end = most;
                    }
                }
                Some(GroupBy::Dates {
                    start,
                    end,
                    auto_start,
                    auto_end,
                    ..
                }) => {
                    if *auto_start {
                        *start = least.floor();
                    }
                    if *auto_end {
                        *end = most.floor() + 1.;
                    }
                }
                _ => continue,
            }
            let Some(by) = by else { continue };
            let field = &mut self.pivots[index].fields[at];
            let new = FieldGroup { base, by };
            if field.group.as_ref() == Some(&new) {
                continue;
            }
            field.cache_items = new.by.names();
            field.group = Some(new);
            let names = &field.cache_items;
            field.items.clone_from(names);
            field.hidden.retain(|i| names.contains(i));
            field.collapsed.retain(|i| names.contains(i));
            field.item_names.retain(|(i, _)| names.contains(i));
            self.pivots[index].rearranged = true;
        }
    }

    /// The headings of the data `source` names for a pivot table on `on`,
    /// or why a table cannot be made of it.
    pub fn pivot_source_fields(
        &self,
        source: &PivotSource,
        on: SheetId,
    ) -> Result<Vec<String>, String> {
        let (sheet, data) = self
            .pivot_source_cells(source, on)
            .ok_or("Data source reference is not valid.")?;
        if data.rows() < 2 {
            return Err("This command requires at least two rows of source data.".to_owned());
        }
        let blank = |col: u32| {
            let heading = item_text(self.get(sheet, CellRef::new(data.start.row, col)));
            heading.trim().is_empty() || heading == "(blank)"
        };
        if (data.start.col..=data.end.col).any(blank) {
            return Err(
                "The PivotTable field name is not valid. To create a PivotTable report, you must \
                 use data that is organized as a list with labeled columns."
                    .to_owned(),
            );
        }
        Ok(self.pivot_headings(sheet, data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Aggregate, DataField};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(at(a), at(b))
    }

    fn put(book: &mut Book, sheet: SheetId, from: &str, rows: &[&[&str]]) {
        let from = at(from);
        for (r, line) in rows.iter().enumerate() {
            for (c, text) in line.iter().enumerate() {
                let at = CellRef::new(from.row + r as u32, from.col + c as u32);
                book.set_input(sheet, at, text).unwrap();
            }
        }
    }

    /// The corpus's data at A1 of "Data", other data at G1 and a table of
    /// the first at A3 of "Pivot", as the probes of Excel had them.
    fn book() -> (Book, SheetId, SheetId) {
        let mut book = Book::new();
        let data = book.first_sheet();
        book.rename_sheet(data, "Data").unwrap();
        let sheet = book.add_sheet(Some("Pivot"), None).unwrap();
        put(
            &mut book,
            data,
            "A1",
            &[
                &["Region", "Product", "Quarter", "Amount", "Units"],
                &["North", "Apples", "Q1", "120", "10"],
                &["North", "Pears", "Q1", "80", "7"],
                &["South", "Apples", "Q1", "95", "9"],
                &["South", "Figs", "Q2", "40", "3"],
                &["North", "Apples", "Q2", "150", "12"],
                &["East", "Pears", "Q2", "60", "5"],
                &["East", "Apples", "Q1", "70", "6"],
                &["South", "Pears", "Q2", "110", "8"],
                &["North", "Figs", "Q2", "30", "2"],
                &["East", "Figs", "Q1", "25", "2"],
                &["South", "Apples", "Q2", "105", "9"],
                &["North", "Pears", "Q2", "90", "8"],
            ],
        );
        put(
            &mut book,
            data,
            "G1",
            &[
                &["Region", "Quarter", "Amount", "Extra"],
                &["West", "Q3", "7", "b"],
                &["South", "Q1", "9", "c"],
                &["North", "Q1", "5", "a"],
            ],
        );
        let named = |name: &str, items: &[&str]| PivotField {
            name: name.to_owned(),
            items: items.iter().map(|i| (*i).to_owned()).collect(),
            ..PivotField::default()
        };
        book.add_pivot_table(PivotTable {
            source: PivotSource {
                book: None,
                sheet: Some("Data".to_owned()),
                range: Some(range("A1:E13")),
                name: None,
            },
            fields: vec![
                named("Region", &["North", "South", "East"]),
                named("Product", &["Apples", "Pears", "Figs"]),
                named("Quarter", &["Q1", "Q2"]),
                named("Amount", &[]),
                named("Units", &[]),
            ],
            rows: vec![0, 1],
            cols: vec![2],
            data: vec![DataField {
                field: 3,
                name: "Sum of Amount".to_owned(),
                function: Aggregate::Sum,
                ..DataField::default()
            }],
            ..PivotTable::new("Sales", sheet, at("A3"))
        });
        book.refresh_pivot(0).unwrap();
        (book, data, sheet)
    }

    fn other_data() -> PivotSource {
        PivotSource {
            book: None,
            sheet: Some("Data".to_owned()),
            range: Some(range("G1:J4")),
            name: None,
        }
    }

    fn lines(book: &Book) -> Vec<String> {
        let p = &book.pivot_tables()[0];
        (p.range.start.row..=p.range.end.row)
            .map(|row| {
                (p.range.start.col..=p.range.end.col)
                    .map(|col| {
                        let shown = book.display(p.sheet, CellRef::new(row, col));
                        shown.unwrap_or_default()
                    })
                    .collect::<Vec<_>>()
                    .join("|")
            })
            .collect()
    }

    fn names(areas: &[CellRange]) -> Vec<String> {
        areas.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn the_parts_are_the_cells_excel_selects() {
        let (mut book, _, _) = book();
        let parts = |book: &Book| {
            [
                PivotPart::LabelsAndValues,
                PivotPart::Labels,
                PivotPart::Values,
            ]
            .map(|p| names(&book.pivot_tables()[0].part_areas(p)))
        };
        assert_eq!(
            parts(&book),
            [vec!["A3:D17"], vec!["A3:A17", "B3:D4"], vec!["B5:D17"]]
        );
        book.arrange_pivot(0, |p| {
            p.cols.clear();
            p.filters = vec![(2, None)];
        });
        book.refresh_pivot(0).unwrap();
        assert_eq!(
            parts(&book),
            [
                vec!["A1:B1", "A3:B16"],
                vec!["A1:B1", "A3:A16", "B3"],
                vec!["B4:B16"]
            ]
        );
    }

    #[test]
    fn a_table_moves_with_its_filters_and_looks_and_undoes() {
        let (mut book, _, sheet) = book();
        book.arrange_pivot(0, |p| {
            p.cols.clear();
            p.filters = vec![(2, None)];
        });
        book.refresh_pivot(0).unwrap();
        let bold = StylePatch {
            bold: Some(true),
            ..StylePatch::default()
        };
        book.set_style(sheet, range("B4:B5"), bold);
        let shown = lines(&book);
        let new = book.add_sheet(Some("New"), None).unwrap();
        let snapshot = book.pivot_snapshot_with(new);
        let undo = book.move_pivot(0, new, at("B5")).unwrap();
        let p = &book.pivot_tables()[0];
        assert_eq!(
            (p.sheet, names(&p.areas())),
            (new, vec!["B3:C3".into(), "B5:C18".into()])
        );
        assert_eq!(lines(&book), shown);
        assert_eq!(book.display(new, at("C3")).as_deref(), Some("(All)"));
        assert!(book.style_at(new, at("C7")).bold && !book.style_at(new, at("C8")).bold);
        assert!(!book.style_at(sheet, at("B4")).bold);
        assert!(book.used_range(sheet).is_none());

        book.apply_inputs(&undo);
        let again = book.restore_pivots(snapshot);
        assert_eq!(lines(&book), shown);
        assert!(book.style_at(sheet, at("B4")).bold && !book.style_at(new, at("C7")).bold);
        assert!(book.used_range(new).is_none());
        drop(again);

        // Room for the filters above; and over cells of its own.
        book.move_pivot(0, new, at("A1")).unwrap();
        assert_eq!(names(&book.pivot_tables()[0].areas()), ["A1:B1", "A3:B16"]);
        let undo = book.move_pivot(0, new, at("A4")).unwrap();
        assert_eq!(names(&book.pivot_tables()[0].areas()), ["A2:B2", "A4:B17"]);
        assert_eq!(lines(&book), shown);
        assert_eq!(book.display(new, at("A1")), None);
        assert!(!undo.is_empty());
        // Nothing is written over, and a refresh goes on from there.
        book.set_input(new, at("F10"), "x").unwrap();
        assert_eq!(
            book.move_pivot(0, new, at("E5")),
            Err(PivotError::WouldOverwrite(range("F10")))
        );
        assert!(book.move_pivot(0, new, at("XFD5")).is_err());
        book.refresh_pivot(0).unwrap();
        assert_eq!(lines(&book), shown);
    }

    #[test]
    fn a_table_cleared_keeps_its_place_style_and_totals() {
        let (mut book, _, _) = book();
        book.arrange_pivot(0, |p| {
            p.cols.clear();
            p.filters = vec![(2, None)];
            p.row_grand_totals = false;
            p.row_header_caption = Some("X".to_owned());
            p.fields[0].caption = Some("Area".to_owned());
            p.fields[0].hidden = vec!["North".to_owned()];
        });
        book.add_calculated_field(0, "Dbl", "Amount*2").unwrap();
        book.refresh_pivot(0).unwrap();
        book.clear_pivot(0);
        book.refresh_pivot(0).unwrap();
        let p = &book.pivot_tables()[0];
        assert_eq!(names(&p.areas()), ["A3:C20"]);
        assert!(p.has_no_fields() && !p.row_grand_totals && p.row_header_caption.is_none());
        let fields: Vec<&str> = p.fields.iter().map(|f| f.shown_name()).collect();
        assert_eq!(fields, ["Region", "Product", "Quarter", "Amount", "Units"]);
        assert!(p.fields.iter().all(|f| f.hidden.is_empty()));
        assert_eq!(p.name, "Sales");
    }

    #[test]
    fn clearing_the_filters_shows_every_item() {
        let (mut book, _, _) = book();
        let all = {
            book.arrange_pivot(0, |p| {
                p.cols.clear();
                p.filters = vec![(2, None)];
            });
            book.refresh_pivot(0).unwrap();
            lines(&book)
        };
        book.arrange_pivot(0, |p| {
            p.filters[0].1 = Some("Q2".to_owned());
            p.fields[0].hidden = vec!["North".to_owned()];
        });
        book.refresh_pivot(0).unwrap();
        assert_ne!(lines(&book), all);
        book.clear_pivot_filters(0);
        book.refresh_pivot(0).unwrap();
        assert_eq!(lines(&book), all);
    }

    #[test]
    fn a_table_does_not_cover_the_blank_cells_of_a_list() {
        let (mut book, _, sheet) = book();
        put(&mut book, sheet, "F2", &[&["One", "Two"]]);
        let column = |name: &str| crate::TableColumn {
            name: name.to_owned(),
            ..Default::default()
        };
        let columns = vec![column("One"), column("Two")];
        book.add_table(crate::Table::new(sheet, "List", range("F2:G30"), columns))
            .unwrap();
        let more = |p: &mut PivotTable| {
            p.data.push(DataField {
                field: 4,
                name: "Sum of Units".to_owned(),
                ..DataField::default()
            });
        };
        let before = book.pivot_snapshot();
        book.arrange_pivot(0, more);
        assert!(matches!(
            book.refresh_pivot(0),
            Err(PivotError::WouldOverwrite(_))
        ));
        book.restore_pivots(before);
        assert!(matches!(
            book.move_pivot(0, sheet, at("E5")),
            Err(PivotError::WouldOverwrite(_))
        ));
    }

    #[test]
    fn a_lists_totals_are_no_record() {
        let (mut book, data, _) = book();
        let shown = lines(&book);
        put(&mut book, data, "A14", &[&["Total", "", "", "975", ""]]);
        let column = |name: &&str| crate::TableColumn {
            name: (*name).to_owned(),
            ..Default::default()
        };
        let names = ["Region", "Product", "Quarter", "Amount", "Units"];
        let columns = names.iter().map(column).collect();
        let mut table = crate::Table::new(data, "List", range("A1:E14"), columns);
        table.totals_rows = 1;
        book.add_table(table).unwrap();
        let source = PivotSource {
            book: None,
            sheet: None,
            range: None,
            name: Some("List".to_owned()),
        };
        book.change_pivot_source(0, source).unwrap();
        book.refresh_pivot(0).unwrap();
        assert_eq!(lines(&book), shown);
    }

    #[test]
    fn a_refresh_follows_the_datas_headings() {
        // Excel's: the renamed column's field comes off the table, and
        // naming it back does not put it there again.
        let (mut book, data, _) = book();
        let names = |book: &Book| -> Vec<String> {
            let fields = &book.pivot_tables()[0].fields;
            fields.iter().map(|f| f.name.clone()).collect()
        };
        let without = [
            "Sum of Amount|Column Labels||",
            "Row Labels|Q1|Q2|Grand Total",
            "Apples|285|255|540",
            "Pears|80|260|340",
            "Figs|25|70|95",
            "Grand Total|390|585|975",
        ];
        book.set_input(data, at("A1"), "Zone").unwrap();
        book.refresh_pivot(0).unwrap();
        assert_eq!(lines(&book), without);
        assert_eq!(
            names(&book),
            ["Zone", "Product", "Quarter", "Amount", "Units"]
        );
        book.set_input(data, at("A1"), "Region").unwrap();
        book.refresh_pivot(0).unwrap();
        assert_eq!(lines(&book), without);
        // Refused, the table is as it was, fields and all.
        book.set_input(data, at("A1"), "Zone").unwrap();
        book.arrange_pivot(0, |p| p.cols.push(4));
        let was = book.pivot_tables()[0].clone();
        let sheet = was.sheet;
        book.set_input(sheet, at("F6"), "x").unwrap();
        assert!(book.refresh_pivot(0).is_err());
        assert_eq!(book.pivot_tables()[0], was);
    }

    #[test]
    fn headings_met_again_are_numbered() {
        // Excel's names for these headings.
        let mut book = Book::new();
        let data = book.first_sheet();
        let headings = ["A", "A", "A2", "A", "b", "B", "2024", "a2"];
        put(
            &mut book,
            data,
            "A1",
            &[&headings, &["1", "2", "3", "4", "5", "6", "7", "8"]],
        );
        let source = PivotSource {
            book: None,
            sheet: None,
            range: Some(range("A1:H2")),
            name: None,
        };
        let names = book.pivot_source_fields(&source, data).unwrap();
        assert_eq!(names, ["A", "A2", "A22", "A3", "b", "B2", "2024", "a23"]);
        let sheet = book.add_sheet(None, None).unwrap();
        let field = |name: String| PivotField {
            name,
            ..PivotField::default()
        };
        let source = PivotSource {
            sheet: Some(book.sheet_name(data).to_owned()),
            ..source
        };
        book.add_pivot_table(PivotTable {
            source,
            fields: names.into_iter().map(field).collect(),
            data: vec![DataField {
                field: 3,
                name: "Fourth".to_owned(),
                ..DataField::default()
            }],
            ..PivotTable::new("P", sheet, at("A3"))
        });
        book.refresh_pivot(0).unwrap();
        assert_eq!(lines(&book), ["Fourth", "4"]);
    }

    #[test]
    fn a_base_item_is_followed_wherever_it_goes() {
        use crate::{BaseItem, PivotSort, ShowAs};
        let (mut book, _, _) = book();
        book.arrange_pivot(0, |p| {
            p.rows = vec![0];
            p.cols.clear();
            p.data[0].set_show_as(ShowAs::Difference, 0, BaseItem::Item(1));
        });
        book.refresh_pivot(0).unwrap();
        let of = |book: &Book, name: &str| {
            let start = format!("{name}|");
            let line = lines(book).into_iter().find(|l| l.starts_with(&start));
            line.unwrap()[start.len()..].to_owned()
        };
        // North 470, South 350, East 155: from South.
        let south = |book: &Book| {
            assert_eq!([of(book, "North"), of(book, "East")], ["120", "-195"]);
            assert_eq!(of(book, "South"), "");
        };
        south(&book);
        for descending in [false, true] {
            book.arrange_pivot(0, |p| {
                p.fields[0].sort = Some(PivotSort {
                    descending,
                    by: None,
                });
            });
            book.refresh_pivot(0).unwrap();
            south(&book);
            book.refresh_pivot(0).unwrap();
            south(&book);
        }
        book.arrange_pivot(0, |p| {
            p.fields[0].sort = None;
            p.fields[0].items = ["South", "East", "North"].map(str::to_owned).to_vec();
        });
        book.refresh_pivot(0).unwrap();
        south(&book);

        // Data without it: the sums are shown as they are.
        book.arrange_pivot(0, |p| p.data[0].base_item = BaseItem::Item(1));
        book.change_pivot_source(0, other_data()).unwrap();
        book.refresh_pivot(0).unwrap();
        assert_eq!(of(&book, "North"), "5");
        assert_eq!(book.pivot_tables()[0].data[0].show_as, ShowAs::Normal);
    }

    #[test]
    fn a_sort_by_value_outlives_a_heading_in_other_capitals() {
        use crate::{PivotSort, PivotSortBy};
        let (mut book, data, _) = book();
        book.arrange_pivot(0, |p| {
            p.rows = vec![0];
            p.fields[0].sort = Some(PivotSort {
                descending: true,
                by: Some(PivotSortBy {
                    data: 0,
                    line: vec![("Quarter".to_owned(), "Q2".to_owned())],
                }),
            });
        });
        book.refresh_pivot(0).unwrap();
        let shown = lines(&book);
        book.set_input(data, at("C1"), "QUARTER").unwrap();
        let source = book.pivot_tables()[0].source.clone();
        book.change_pivot_source(0, source).unwrap();
        book.refresh_pivot(0).unwrap();
        assert_eq!(lines(&book), shown);
        assert!(
            book.pivot_tables()[0].fields[0]
                .sort
                .as_ref()
                .unwrap()
                .by
                .is_some()
        );
    }

    #[test]
    fn other_data_is_read_by_the_fields_names() {
        // Excel's tables for the same data and change of source.
        let (mut book, _, _) = book();
        book.arrange_pivot(0, |p| {
            p.fields[0].caption = Some("Area".to_owned());
            p.fields[0].items = ["East", "North", "South"].map(str::to_owned).to_vec();
            p.data.push(DataField {
                field: 4,
                name: "Sum of Units".to_owned(),
                ..DataField::default()
            });
        });
        book.refresh_pivot(0).unwrap();
        let before = book.pivot_snapshot();
        let mut change = |edit: &dyn Fn(&mut PivotTable)| {
            book.restore_pivots(before.clone());
            book.arrange_pivot(0, |p| edit(p));
            book.refresh_pivot(0).unwrap();
            book.pivots[0].cache_part = Some("cache".to_owned());
            book.change_pivot_source(0, other_data()).unwrap();
            assert_eq!(book.pivot_tables()[0].cache_part, None);
            book.refresh_pivot(0).unwrap();
            lines(&book)
        };
        assert_eq!(
            change(&|_| ()),
            [
                "Sum of Amount|Column Labels||",
                "Row Labels|Q1|Q3|Grand Total",
                "North|5||5",
                "South|9||9",
                "West||7|7",
                "Grand Total|14|7|21"
            ]
        );
        // A hidden item stays so, and hides the new one with it.
        assert_eq!(
            change(&|p| p.fields[0].hidden = vec!["North".to_owned()]),
            [
                "Sum of Amount|Column Labels|",
                "Row Labels|Q1|Grand Total",
                "South|9|9",
                "Grand Total|9|9"
            ]
        );
        // A filter set to an item the data has not lets all through.
        assert_eq!(
            change(&|p| {
                p.cols.clear();
                p.filters = vec![(2, Some("Q2".to_owned()))];
            }),
            [
                "Row Labels|Sum of Amount",
                "North|5",
                "South|9",
                "West|7",
                "Grand Total|21"
            ]
        );
        let fields: Vec<String> = book.pivot_tables()[0]
            .fields
            .iter()
            .map(|f| f.shown_name().to_owned())
            .collect();
        assert_eq!(fields, ["Area", "Quarter", "Amount", "Extra"]);
    }

    #[test]
    fn calculated_fields_and_groups_go_on_over_other_data() {
        let (mut book, _, _) = book();
        let picks = ["North", "South"].map(|i| (0, i.to_owned()));
        book.group_pivot_items(0, &picks).unwrap();
        book.refresh_pivot(0).unwrap();
        book.change_pivot_source(0, other_data()).unwrap();
        book.refresh_pivot(0).unwrap();
        assert_eq!(
            lines(&book),
            [
                "Sum of Amount|Column Labels||",
                "Row Labels|Q1|Q3|Grand Total",
                "Group1|14||14",
                "North|5||5",
                "South|9||9",
                "West||7|7",
                "West||7|7",
                "Grand Total|14|7|21"
            ]
        );
        let (mut book, _, _) = self::book();
        book.arrange_pivot(0, |p| p.cols.clear());
        book.add_calculated_field(0, "Dbl", "Amount*2").unwrap();
        book.add_calculated_field(0, "PerUnit", "Amount/Units")
            .unwrap();
        book.refresh_pivot(0).unwrap();
        book.change_pivot_source(0, other_data()).unwrap();
        book.refresh_pivot(0).unwrap();
        assert_eq!(lines(&book)[1], "North|5|10|#NAME?");
        assert_eq!(
            book.pivot_tables()[0].fields[5].formula.as_deref(),
            Some("Amount/#NAME?")
        );
    }

    #[test]
    fn data_without_any_of_the_fields_empties_the_table() {
        let (mut book, data, _) = book();
        put(&mut book, data, "G1", &[&["R", "Q", "A"]]);
        book.change_pivot_source(0, other_data()).unwrap();
        book.refresh_pivot(0).unwrap();
        let p = &book.pivot_tables()[0];
        assert!(p.has_no_fields());
        assert_eq!(p.range, range("A3:C20"));
        // What is no list is refused.
        for bad in ["G1:J1", "K1:L3"] {
            let source = PivotSource {
                range: Some(range(bad)),
                ..other_data()
            };
            let before = book.pivot_tables()[0].clone();
            assert!(book.change_pivot_source(0, source).is_err());
            assert_eq!(book.pivot_tables()[0], before);
        }
    }

    #[test]
    fn grouped_dates_follow_the_data_on_a_refresh() {
        use crate::{DateUnit, Grouping};
        let mut book = Book::new();
        let sheet = book.first_sheet();
        put(
            &mut book,
            sheet,
            "A1",
            &[&["Day", "N"], &["1/15/2024", "1"], &["3/2/2024", "2"]],
        );
        let field = |name: &str| PivotField {
            name: name.to_owned(),
            ..PivotField::default()
        };
        book.add_pivot_table(PivotTable {
            source: PivotSource {
                book: None,
                sheet: None,
                range: Some(range("A1:B9")),
                name: None,
            },
            fields: vec![field("Day"), field("N")],
            rows: vec![0],
            data: vec![DataField {
                field: 1,
                name: "Sum of N".to_owned(),
                ..DataField::default()
            }],
            ..PivotTable::new("P", sheet, at("E3"))
        });
        let years = Grouping::Dates {
            units: vec![DateUnit::Years],
            start: None,
            end: None,
            days: 1.,
        };
        book.group_pivot_field(0, 0, &years).unwrap();
        book.arrange_pivot(0, |p| p.rows.retain(|f| *f != 0));
        book.refresh_pivot(0).unwrap();
        assert_eq!(lines(&book)[1..], ["2024|3", "Grand Total|3"]);
        put(&mut book, sheet, "A4", &[&["5/5/2026", "4"]]);
        book.refresh_pivot(0).unwrap();
        assert_eq!(lines(&book)[1..], ["2024|3", "2026|4", "Grand Total|7"]);
    }
}
