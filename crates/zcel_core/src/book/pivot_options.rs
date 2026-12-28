//! What PivotTable Options sets of a table beyond its fields: merged
//! labels, the indent of the compact form, where the report filters go,
//! what empty cells and errors show, items kept after the data lost them,
//! sorting by custom lists, printing and the alternative text. What each
//! does was read from tables Excel 365 made
//! (`tools/oracle/windows/make-pivot-options.ps1`).

use std::cmp::Ordering;
use std::collections::HashMap;

use super::Book;
use super::merges::{encloses, intersects};
use super::pivot_formats::{PivotFormat, PivotFormatKind};
use super::pivots::{PivotDim, PivotLine, PivotTable, item_order, item_text};
use crate::{CellRange, CellRef, CellValue, HAlign, SheetId, StylePatch, VAlign};

/// The settings of a table's PivotTable Options dialog that are not of
/// its layout alone, as Excel gives them to a new table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PivotOptions {
    /// Merge and center cells with labels (`mergeItem`).
    pub merge_labels: bool,
    /// How far each field of the compact form is indented under the one
    /// before, in indents (`indent`): 0 to 127.
    pub indent: u8,
    /// Report filters go over, then down, rather than down, then over
    /// (`pageOverThenDown`)...
    pub filters_over: bool,
    /// ...this many to a column (or a row), or all in one with 0
    /// (`pageWrap`).
    pub filters_wrap: u32,
    /// Errors among the values show `error_text` (`showError`,
    /// `errorCaption`).
    pub errors_as_text: bool,
    pub error_text: String,
    /// Values with no records show `empty_text` (`showMissing`,
    /// `missingCaption`), or 0 when not.
    pub empty_as_text: bool,
    pub empty_text: String,
    /// What the user formats stays at a refresh (`preserveFormatting`).
    pub preserve_formatting: bool,
    /// Items sort in the order of the custom lists they are in
    /// (`customListSort`).
    pub custom_lists: bool,
    /// Resting on a value says what it is of (`showDataTips`).
    pub tooltips: bool,
    /// The buttons that expand and collapse items print (`printDrill`).
    pub print_buttons: bool,
    /// An item's label prints again where its group goes on to another
    /// page (`itemPrintTitles`).
    pub repeat_on_pages: bool,
    /// The table's headings and labels are the sheet's print titles
    /// (`fieldPrintTitles`).
    pub print_titles: bool,
    /// A value can be asked for its records (`enableDrill`).
    pub show_details: bool,
    /// The alternative text: its title (`altText`) and description
    /// (`altTextSummary`).
    pub alt_title: String,
    pub alt_text: String,
    /// The rest is the cache's, so every table's reading it. The records
    /// are saved with the file (`saveData`).
    pub save_data: bool,
    /// How many items the data has no more a field keeps: as many as
    /// Excel sees fit with none (`missingItemsLimit`).
    pub retain_items: Option<u32>,
}

impl Default for PivotOptions {
    fn default() -> Self {
        Self {
            merge_labels: false,
            indent: 1,
            filters_over: false,
            filters_wrap: 0,
            errors_as_text: false,
            error_text: String::new(),
            empty_as_text: true,
            empty_text: String::new(),
            preserve_formatting: true,
            custom_lists: true,
            tooltips: true,
            print_buttons: false,
            repeat_on_pages: true,
            print_titles: false,
            show_details: true,
            alt_title: String::new(),
            alt_text: String::new(),
            save_data: true,
            retain_items: None,
        }
    }
}

impl PivotOptions {
    /// The most items a field can keep (Max in the dialog).
    pub const MAX_RETAINED: u32 = 1_048_576;
    /// The furthest indent, and the most filters to a column.
    pub const MAX_INDENT: u8 = 127;
    pub const MAX_WRAP: u32 = 255;

    /// These with the cache's settings of `other`.
    #[must_use]
    pub fn with_cache_of(&self, other: &Self) -> Self {
        Self {
            save_data: other.save_data,
            retain_items: other.retain_items,
            ..self.clone()
        }
    }

    /// What a value with no records behind it shows, `None` for nothing.
    pub(super) fn for_empty(&self) -> Option<CellValue> {
        if self.empty_as_text {
            stand_in(&self.empty_text)
        } else {
            Some(CellValue::Number(0.))
        }
    }

    /// What the value `value` shows: itself, or the text for errors.
    pub(super) fn shown(&self, value: CellValue) -> Option<CellValue> {
        if self.errors_as_text && matches!(value, CellValue::Error(_)) {
            stand_in(&self.error_text)
        } else {
            Some(value)
        }
    }

    /// Where each of `count` report filters goes, as lines and columns of
    /// filters, and how many of both there are.
    pub(super) fn filter_places(&self, count: usize) -> (u32, u32, Vec<(u32, u32)>) {
        let count = count as u32;
        let wrap = match self.filters_wrap {
            0 => count.max(1),
            n => n,
        };
        let places: Vec<(u32, u32)> = (0..count)
            .map(|n| match self.filters_over {
                true => (n / wrap, n % wrap),
                false => (n % wrap, n / wrap),
            })
            .collect();
        let most = |of: fn(&(u32, u32)) -> u32| places.iter().map(of).max().map_or(0, |n| n + 1);
        (most(|p| p.0), most(|p| p.1), places)
    }
}

/// The text of an option as the cell holds it: a whole number written in
/// digits is that number, a minus or spaces alone 0, as Excel has it, and
/// all else text; nothing for no text.
fn stand_in(text: &str) -> Option<CellValue> {
    if text.is_empty() {
        return None;
    }
    let trimmed = text.trim();
    let digits = trimmed.strip_prefix('-').unwrap_or(trimmed);
    if digits.is_empty() {
        return Some(CellValue::Number(0.));
    }
    let whole = digits
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| trimmed.parse::<i32>().ok())
        .flatten();
    Some(match whole {
        Some(n) => CellValue::Number(f64::from(n)),
        None => CellValue::Text(text.to_owned()),
    })
}

/// The columns from one report filter to the one beside it: its name, its
/// item and one left blank.
pub(super) const FILTER_STRIDE: u32 = 3;

/// Puts `items` in Excel's order, those in one of `lists` first and in its
/// order. Two in different lists go by their text, so that the order of
/// items from several lists is no order of all pairs (Excel's own depends
/// on how they stood before): they are put in place one by one.
pub(super) fn sort_items(
    items: &mut [String],
    shown: &dyn Fn(&str) -> String,
    lists: &[Vec<String>],
) {
    // Where an item is in each list with it.
    type Places = Vec<(usize, usize)>;
    let mut known: HashMap<String, Places> = HashMap::new();
    for (l, list) in lists.iter().enumerate() {
        for (at, word) in list.iter().enumerate() {
            known.entry(word.to_lowercase()).or_default().push((l, at));
        }
    }
    let mut listed: Vec<(String, String, &Places)> = Vec::new();
    let mut others: Vec<(String, String)> = Vec::new();
    for item in items.iter() {
        let text = shown(item);
        match known.get(&text.to_lowercase()) {
            Some(places) => {
                let before = |(_, other, theirs): &(String, String, &Places)| {
                    let both = places.iter().find_map(|(l, at)| {
                        let (_, there) = theirs.iter().find(|(m, _)| m == l)?;
                        Some(there.cmp(at))
                    });
                    both.unwrap_or_else(|| item_order(other, &text)) != Ordering::Greater
                };
                let at = listed.iter().rposition(before).map_or(0, |n| n + 1);
                listed.insert(at, (item.clone(), text, places));
            }
            None => others.push((item.clone(), text)),
        }
    }
    others.sort_by(|a, b| item_order(&a.1, &b.1));
    let sorted = listed.into_iter().map(|l| l.0);
    for (slot, item) in items
        .iter_mut()
        .zip(sorted.chain(others.into_iter().map(|o| o.0)))
    {
        *slot = item;
    }
}

/// How a label stands in its cell with merged labels: centred, and one
/// that can be merged also in the middle, on several lines.
fn centered(middle: bool) -> StylePatch {
    StylePatch {
        h_align: Some(HAlign::Center),
        v_align: middle.then_some(VAlign::Center),
        wrap: middle.then_some(true),
        ..StylePatch::default()
    }
}

impl PivotTable {
    /// The cells whose labels are merged into one with Merge and center
    /// cells with labels, as the table is laid out: across the top, an
    /// item over what is under it and a total down to the last heading;
    /// down the side, in the tabular form, an item beside what is under it
    /// and a total across the other fields' columns.
    pub(super) fn merged_labels(&self) -> Vec<CellRange> {
        let mut out = Vec::new();
        if self.line_keys.len() != self.lines.len() || self.column_keys.len() != self.columns.len()
        {
            return out;
        }
        let start = self.range.start;
        let (rows, cols) = (self.row_dims(), self.col_dims());
        let mut add = |top: u32, left: u32, bottom: u32, right: u32| {
            if (top, left) != (bottom, right) {
                let cell = |r, c| CellRef::new(start.row + r, start.col + c);
                out.push(CellRange::new(cell(top, left), cell(bottom, right)));
            }
        };
        // How many lines from `at` on are of the item at `level` there,
        // its own total and the blank line under it not among them; none
        // where the item began before.
        let run = |kinds: &[PivotLine], keys: &[Vec<String>], at: usize, level: usize| {
            let own = keys[at].get(..=level);
            let within = |i: usize| {
                let inside = match kinds[i] {
                    PivotLine::Item { .. } => true,
                    PivotLine::Subtotal { level: l, .. } | PivotLine::Blank { level: l } => {
                        usize::from(l) > level
                    }
                    PivotLine::Grand => false,
                };
                inside && keys[i].get(..=level) == own
            };
            if own.is_none() || (at > 0 && within(at - 1)) {
                return 0;
            }
            (at..kinds.len()).take_while(|i| within(*i)).count() as u32
        };

        let body = self.header_rows;
        let last = self.label_cols.saturating_sub(1);
        let tabular = |level: usize| rows.get(level).is_some_and(|d| !self.dim_is_outline(*d));
        let col_of = |level: usize| self.label_place(level).map(|(col, _)| col);
        for (i, line) in self.lines.iter().enumerate() {
            let row = body + i as u32;
            match line {
                PivotLine::Item { level } => {
                    let level = usize::from(*level);
                    for l in (0..level).filter(|l| tabular(*l)) {
                        let lines = run(&self.lines, &self.line_keys, i, l);
                        if let Some(col) = col_of(l).filter(|_| lines > 1) {
                            add(row, col, row + lines - 1, col);
                        }
                    }
                    // One collapsed goes across like its total.
                    if level + 1 < rows.len()
                        && tabular(level)
                        && let Some(col) = col_of(level)
                    {
                        add(row, col, row, last);
                    }
                }
                PivotLine::Subtotal { level, .. } | PivotLine::Blank { level } => {
                    let level = usize::from(*level);
                    if let Some(col) = col_of(level).filter(|_| tabular(level)) {
                        add(row, col, row, last);
                    }
                }
                PivotLine::Grand if tabular(0) => add(row, 0, row, last),
                PivotLine::Grand => {}
            }
        }

        let top = self.caption_rows();
        let depth = cols.len();
        for (i, column) in self.columns.iter().enumerate() {
            let col = self.label_cols + i as u32;
            match column {
                PivotLine::Item { level } => {
                    let level = usize::from(*level);
                    for l in 0..level {
                        let columns = run(&self.columns, &self.column_keys, i, l);
                        if columns > 1 {
                            add(top + l as u32, col, top + l as u32, col + columns - 1);
                        }
                    }
                    if level + 1 < depth {
                        add(top + level as u32, col, body - 1, col);
                    }
                }
                PivotLine::Subtotal { level, .. } if depth > 0 => {
                    add(top + u32::from(*level), col, body - 1, col);
                }
                PivotLine::Grand if depth > 0 => add(top, col, body - 1, col),
                _ => {}
            }
        }
        out
    }

    /// How the label or heading at `at` stands in its cell with Merge and
    /// center cells with labels; nothing for the labels of the compact
    /// form, which stay left, and for the values.
    pub(super) fn merged_look(&self, at: CellRef) -> Option<StylePatch> {
        if !self.options.merge_labels || !self.range.contains(at) {
            return None;
        }
        let start = self.range.start;
        let (row, col) = (at.row - start.row, at.col - start.col);
        if row < self.header_rows {
            let heading = row >= self.caption_rows() && col >= self.label_cols;
            return Some(centered(heading));
        }
        if col >= self.label_cols {
            return None;
        }
        // The field the cell's column is of, the total of one being where
        // its label is.
        let dims = self.row_dims();
        let own = match self.lines.get((row - self.header_rows) as usize)? {
            PivotLine::Item { level }
            | PivotLine::Subtotal { level, .. }
            | PivotLine::Blank { level } => usize::from(*level),
            PivotLine::Grand => 0,
        };
        let level = (0..=own)
            .rev()
            .find(|l| self.label_place(*l).is_some_and(|(c, _)| c == col))
            .unwrap_or(own);
        let dim: PivotDim = *dims.get(level)?;
        (!self.dim_is_compact(dim)).then(|| centered(!self.dim_is_outline(dim)))
    }

    /// The rows and columns the table's headings and labels take, its
    /// filters' among them, for the sheet's print titles.
    pub fn title_lines(&self) -> Titles {
        let start = self.range.start;
        let top = self.filter_area().map_or(start.row, |a| a.start.row);
        let end = |first: u32, count: u32| (first + count).checked_sub(1);
        (
            end(start.row, self.header_rows)
                .filter(|last| self.header_rows > 0 && *last >= top)
                .map(|last| (top, last)),
            end(start.col, self.label_cols)
                .filter(|_| self.label_cols > 0)
                .map(|last| (start.col, last)),
        )
    }
}

/// What of a pivot table's sheet its options change, to undo: the merged
/// cells and the print titles.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct SheetUndo {
    sheet: SheetId,
    merges: Vec<CellRange>,
    titles: Titles,
}

/// The rows and the columns a sheet prints on every page.
type Titles = (Option<(u32, u32)>, Option<(u32, u32)>);

impl Book {
    /// The custom lists PivotTables sort by (File > Options).
    pub fn sort_lists(&self) -> &[Vec<String>] {
        &self.sort_lists
    }

    pub fn set_sort_lists(&mut self, lists: Vec<Vec<String>>) {
        self.sort_lists = lists.into();
    }

    /// The lists pivot table `pivot` sorts its items by.
    pub(super) fn lists_of(&self, pivot: &PivotTable) -> &[Vec<String>] {
        if pivot.options.custom_lists {
            &self.sort_lists
        } else {
            &[]
        }
    }

    /// Takes from the fields of pivot table `index` the items its data has
    /// no more, but for as many as it retains. Grouped fields list their
    /// groups whatever the data has.
    pub(super) fn drop_missing_items(&mut self, index: usize) {
        let pivot = &self.pivots[index];
        let Some(limit) = pivot.options.retain_items else {
            return;
        };
        if limit >= PivotOptions::MAX_RETAINED {
            return;
        }
        let grouped = |at: usize| {
            pivot.fields[at].group.is_some()
                || pivot
                    .fields
                    .iter()
                    .any(|f| f.group.as_ref().is_some_and(|g| g.base == at))
        };
        let mut gone: Vec<(usize, Vec<String>)> = Vec::new();
        for (at, field) in pivot.fields.iter().enumerate() {
            if !field.database || field.items.is_empty() || grouped(at) {
                continue;
            }
            let cells = self.pivot_field_cells(index, at);
            let found: std::collections::HashSet<String> =
                cells.into_iter().map(item_text).collect();
            let missing = field.items.iter().filter(|i| {
                !found.contains(*i) && !field.calculated_items.iter().any(|c| c.name == **i)
            });
            let missing: Vec<String> = missing.skip(limit as usize).cloned().collect();
            if !missing.is_empty() {
                gone.push((at, missing));
            }
        }
        let pivot = &mut self.pivots[index];
        for (at, missing) in gone {
            let field = &mut pivot.fields[at];
            let stays = |i: &String| !missing.contains(i);
            field.items.retain(stays);
            field.hidden.retain(stays);
            field.collapsed.retain(stays);
            field.item_names.retain(|(i, _)| stays(i));
            for (_, item) in pivot.filters.iter_mut().filter(|(f, _)| *f == at) {
                // A filter set to one that went lets all through again.
                if item.as_ref().is_some_and(|i| !stays(i)) {
                    *item = None;
                }
            }
            pivot.rearranged = true;
        }
    }

    /// The first merged cells in the way of pivot table `index`'s labels
    /// in `area`: some outside `own`, the cells it has now.
    pub(super) fn merges_in_the_way_of_pivot(
        &self,
        sheet: SheetId,
        area: CellRange,
        own: CellRange,
    ) -> Option<CellRange> {
        self.merges(sheet)
            .iter()
            .find(|m| intersects(m, &area) && !encloses(&own, m))
            .copied()
    }

    /// Takes the merged labels of pivot table `index` apart over `old`,
    /// the cells it had, before it is written again.
    pub(super) fn part_pivot_labels(&mut self, index: usize, old: CellRange) {
        if !self.pivots[index].labels_merged {
            return;
        }
        let sheet = self.pivots[index].sheet;
        let kept = self.merges(sheet).iter().copied();
        let kept = kept.filter(|m| !encloses(&old, m)).collect();
        self.set_merges(sheet, kept);
        // The file's cells are centred themselves.
        let plain = StylePatch {
            h_align: Some(HAlign::General),
            v_align: Some(VAlign::Bottom),
            wrap: Some(false),
            ..StylePatch::default()
        };
        for cell in by_label(&self.pivots[index], old) {
            self.set_style(sheet, cell, plain);
        }
        self.pivots[index].labels_merged = false;
    }

    /// Takes what the user formatted off the cells in `areas` of pivot
    /// table `index`, where its options do not preserve it: the cells'
    /// own looks and the formats the table keeps for its parts.
    pub(super) fn reset_pivot_looks(&mut self, index: usize, areas: [Option<CellRange>; 4]) {
        let pivot = &mut self.pivots[index];
        if pivot.options.preserve_formatting {
            return;
        }
        let cells = |f: &PivotFormat| matches!(f.kind, PivotFormatKind::Cells(_));
        pivot.formats.retain(|f| !cells(f));
        let sheet = pivot.sheet;
        for area in areas.into_iter().flatten() {
            self.set_style(sheet, area, StylePatch::clear());
        }
    }

    /// Merges the labels of pivot table `index` as it is now laid out,
    /// where its options ask for it.
    pub(super) fn merge_pivot_labels(&mut self, index: usize) {
        let pivot = &self.pivots[index];
        if !pivot.options.merge_labels {
            return;
        }
        let (sheet, merges) = (pivot.sheet, pivot.merged_labels());
        let area = pivot.range;
        let kept = self.merges(sheet).iter().copied();
        // Nothing else is in the way: the refresh made sure of it.
        let all = kept
            .filter(|m| !intersects(m, &area))
            .chain(merges)
            .collect();
        self.set_merges(sheet, all);
        self.pivots[index].labels_merged = true;
    }

    /// Has the sheet of pivot table `index` print its headings and labels
    /// on every page, where its options ask for it: in place of those it
    /// had `before`, or of none. Titles of the user's own stay, and all
    /// stay when the option is taken off, as in Excel.
    pub(super) fn put_pivot_titles(&mut self, index: usize, before: Titles) {
        let pivot = &self.pivots[index];
        if !pivot.options.print_titles {
            return;
        }
        let (sheet, now) = (pivot.sheet, pivot.title_lines());
        let mut setup = self.page_setup(sheet).clone();
        let had = (setup.title_rows, setup.title_cols);
        if had != now && (had == before || had == (None, None)) {
            (setup.title_rows, setup.title_cols) = now;
            self.set_page_setup(sheet, setup);
        }
    }

    /// Whether another pivot table of its sheet than `index` prints its
    /// titles, which Excel lets one alone do.
    pub fn pivot_titles_taken(&self, index: usize) -> bool {
        let sheet = self.pivots.get(index).map(|p| p.sheet);
        self.pivots
            .iter()
            .enumerate()
            .any(|(i, p)| i != index && Some(p.sheet) == sheet && p.options.print_titles)
    }

    /// The labels of items a page that begins with row `top` goes on with,
    /// of the pivot tables of `sheet` that repeat them: the cell each goes
    /// in and the one it is of. An item's label in the compact form, in
    /// the column of what is under it, is not repeated.
    pub(crate) fn carried_pivot_labels(&self, sheet: SheetId, top: u32) -> Vec<(CellRef, CellRef)> {
        let mut out = Vec::new();
        for (index, pivot) in self.pivots.iter().enumerate() {
            let first = pivot.range.start.row + pivot.header_rows;
            if pivot.sheet != sheet
                || !pivot.options.repeat_on_pages
                || top <= first
                || top > pivot.range.end.row
            {
                continue;
            }
            let at = (top - first) as usize;
            let own = match pivot.lines.get(at) {
                Some(PivotLine::Item { level } | PivotLine::Subtotal { level, .. }) => *level,
                _ => continue,
            };
            let Some((keys, _)) = self.pivot_keys(index) else {
                continue;
            };
            let own_place = pivot.label_place(own.into());
            for level in 0..usize::from(own) {
                let Some((col, _)) = pivot.label_place(level) else {
                    continue;
                };
                if own_place.is_none_or(|(c, _)| c == col) {
                    continue;
                }
                let item = keys[at].get(..=level);
                let same = |i: &usize| keys[*i].get(..=level) == item;
                let begins = (0..at).rev().take_while(same).last();
                let cell = CellRef::new(top, pivot.range.start.col + col);
                if let Some(from) = begins
                    && item.is_some()
                    && (self.get(sheet, cell).is_none() || self.merge_at(sheet, cell).is_some())
                {
                    out.push((cell, CellRef::new(first + from as u32, cell.col)));
                }
            }
        }
        out
    }

    /// The labels on `sheet` whose buttons print, each with whether its
    /// item is expanded.
    pub(crate) fn printed_pivot_buttons(&self, sheet: SheetId) -> HashMap<CellRef, bool> {
        self.pivots
            .iter()
            .enumerate()
            .filter(|(_, p)| p.sheet == sheet && p.show_buttons && p.options.print_buttons)
            .flat_map(|(i, _)| self.pivot_drills(i))
            .map(|d| (d.at, d.expanded))
            .collect()
    }

    /// The room for printed buttons before the label at `at`, in pixels
    /// at 100%.
    pub(crate) fn printed_button_room(&self, sheet: SheetId, at: CellRef) -> u8 {
        self.pivot_at(sheet, at)
            .map(|i| &self.pivots[i])
            .filter(|p| p.options.print_buttons)
            .map_or(0, |p| p.button_room(at))
    }

    /// The merged cells and print titles of `sheet`.
    pub(super) fn pivot_sheet_undo(&self, sheet: SheetId) -> SheetUndo {
        let setup = self.page_setup(sheet);
        SheetUndo {
            sheet,
            merges: self.merges(sheet).to_vec(),
            titles: (setup.title_rows, setup.title_cols),
        }
    }

    /// Puts back what [`Book::pivot_sheet_undo`] recorded, and returns
    /// what was there.
    pub(super) fn restore_pivot_sheet(&mut self, undo: SheetUndo) -> SheetUndo {
        let now = self.pivot_sheet_undo(undo.sheet);
        if now.merges != undo.merges {
            self.set_merges(undo.sheet, undo.merges);
        }
        if now.titles != undo.titles {
            let mut setup = self.page_setup(undo.sheet).clone();
            (setup.title_rows, setup.title_cols) = undo.titles;
            self.set_page_setup(undo.sheet, setup);
        }
        now
    }
}

/// The cells of `area`, those `pivot` has, that hold its labels and its
/// headings.
fn by_label(pivot: &PivotTable, area: CellRange) -> Vec<CellRange> {
    let CellRange { start, end } = area;
    let mut out = Vec::new();
    if pivot.header_rows > 0 {
        let last = (start.row + pivot.header_rows - 1).min(end.row);
        out.push(CellRange::new(start, CellRef::new(last, end.col)));
    }
    if pivot.label_cols > 0 {
        let last = (start.col + pivot.label_cols - 1).min(end.col);
        out.push(CellRange::new(start, CellRef::new(end.row, last)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::pivots::{PivotError, PivotSource};
    use crate::book::{DataField, PivotSort};
    use crate::print::{HeaderContext, Item, PageSetup, layout_page, paginate};

    const ROWS: [(&str, &str, &str, f64); 8] = [
        ("North", "Apples", "Q1", 10.),
        ("North", "Pears", "Q1", 20.),
        ("North", "Pears", "Q2", 25.),
        ("South", "Apples", "Q1", 5.),
        ("South", "Figs", "Q2", 7.),
        ("East", "Apples", "Q2", 3.),
        ("East", "Pears", "Q2", 4.),
        ("East", "Figs", "Q1", 1.),
    ];

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// `ROWS` on "Data", and on "Pivot" a table of them at A3 with
    /// `change` made to it, worked out: Region, Product and Quarter are
    /// fields 0 to 2.
    fn book(change: impl FnOnce(&mut PivotTable)) -> (Book, SheetId) {
        let mut book = Book::new();
        let data = book.first_sheet();
        book.rename_sheet(data, "Data").unwrap();
        let sheet = book.add_sheet(Some("Pivot"), None).unwrap();
        let heads = ["Region", "Product", "Quarter", "Amount"];
        for (col, head) in heads.iter().enumerate() {
            book.set_input(data, CellRef::new(0, col as u32), head)
                .unwrap();
        }
        for (row, (region, product, quarter, amount)) in ROWS.iter().enumerate() {
            let amount = amount.to_string();
            for (col, text) in [*region, product, quarter, &amount].iter().enumerate() {
                let cell = CellRef::new(row as u32 + 1, col as u32);
                book.set_input(data, cell, text).unwrap();
            }
        }
        let mut pivot = PivotTable::new("P", sheet, at("A3"));
        pivot.source = PivotSource {
            book: None,
            sheet: Some("Data".to_owned()),
            range: Some(CellRange::new(at("A1"), at("D9"))),
            name: None,
        };
        pivot.fields = heads
            .map(|name| crate::book::PivotField {
                name: name.to_owned(),
                database: true,
                subtotal: true,
                ..Default::default()
            })
            .to_vec();
        pivot.data = vec![DataField {
            name: "Sum of Amount".to_owned(),
            field: 3,
            ..DataField::default()
        }];
        change(&mut pivot);
        let index = book.add_pivot_table(pivot);
        book.refresh_pivot(index).unwrap();
        (book, sheet)
    }

    fn tabular(p: &mut PivotTable) {
        (p.rows, p.cols) = (vec![0, 1], Vec::new());
        p.set_layout(crate::PivotLayout::Tabular);
        p.options.merge_labels = true;
    }

    fn merges(book: &Book, sheet: SheetId) -> Vec<String> {
        let mut out: Vec<String> = book.merges(sheet).iter().map(ToString::to_string).collect();
        out.sort();
        out
    }

    #[test]
    fn a_text_for_empty_cells_is_a_number_where_it_is_whole() {
        let number = |n: f64| Some(CellValue::Number(n));
        for (text, value) in [
            ("5", number(5.)),
            (" 007", number(7.)),
            ("-5", number(-5.)),
            ("-", number(0.)),
            (" ", number(0.)),
            ("", None),
        ] {
            assert_eq!(stand_in(text), value, "{text:?}");
        }
        for text in ["1.5", "+5", "--", "TRUE", "1e3", "2147483648", "n/a"] {
            assert_eq!(stand_in(text), Some(CellValue::Text(text.to_owned())));
        }
    }

    #[test]
    fn items_sort_by_the_lists_they_are_in() {
        let list = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        let lists = [list(&["Low", "Mid", "High"]), list(&["Mon", "Tue"])];
        let mut items = list(&["High", "12", "apple", "low", "3", "Mid", "(blank)"]);
        sort_items(&mut items, &str::to_owned, &lists);
        assert_eq!(
            items,
            list(&["low", "Mid", "High", "3", "12", "apple", "(blank)"])
        );
        // From several lists none is lost.
        let mut items = list(&["Tue", "High", "Mon", "Low", "x"]);
        sort_items(&mut items, &str::to_owned, &lists);
        assert_eq!(items.len(), 5);
        assert_eq!(items[4], "x");
        let place = |i: &str| items.iter().position(|x| x == i).unwrap();
        assert!(place("Mon") < place("Tue") && place("Low") < place("High"));

        // In a table, unless its option is off.
        let months = |p: &mut PivotTable| {
            (p.rows, p.cols) = (vec![1], Vec::new());
            p.fields[1].sort = Some(PivotSort {
                descending: false,
                by: None,
            });
        };
        let (mut book, sheet) = book(months);
        book.set_sort_lists(vec![list(&["Pears", "Apples"])]);
        let first = |book: &Book| book.display(sheet, at("A4")).unwrap();
        book.refresh_pivot(0).unwrap();
        assert_eq!(first(&book), "Pears");
        book.arrange_pivot(0, |p| p.options.custom_lists = false);
        book.refresh_pivot(0).unwrap();
        assert_eq!(first(&book), "Apples");
    }

    #[test]
    fn merged_labels_come_go_move_and_are_undone() {
        let (mut book, sheet) = book(tabular);
        let merged = [
            "A10:B10", "A11:A12", "A13:B13", "A14:B14", "A4:A6", "A7:B7", "A8:A9",
        ];
        assert_eq!(merges(&book, sheet), merged);
        assert_eq!(book.display(sheet, at("A4")).as_deref(), Some("East"));
        let look = book.pivot_look(sheet, at("A4")).unwrap();
        assert_eq!(
            (look.h_align, look.wrap),
            (Some(HAlign::Center), Some(true))
        );

        // The table one down, its labels with it.
        let before = book.pivot_snapshot_with(sheet);
        let undo = book.move_pivot(0, sheet, at("C4")).unwrap();
        assert!(merges(&book, sheet).contains(&"C5:C7".to_owned()));
        assert_eq!(merges(&book, sheet).len(), 7);
        book.apply_inputs(&undo);
        let redo = book.restore_pivots(before);
        assert_eq!(merges(&book, sheet), merged);
        book.restore_pivots(redo);
        assert!(merges(&book, sheet).contains(&"C5:C7".to_owned()));

        // Taken off, the cells are apart and lie as any.
        book.arrange_pivot(0, |p| p.options.merge_labels = false);
        book.refresh_pivot(0).unwrap();
        assert!(merges(&book, sheet).is_empty());
        assert_eq!(book.style_at(sheet, at("C5")).h_align, HAlign::General);
    }

    #[test]
    fn merged_cells_of_the_users_are_not_taken_apart() {
        let (mut book, sheet) = book(|p| (p.rows, p.cols) = (vec![0], Vec::new()));
        // Beside the table, where its labels would go.
        let theirs = CellRange::new(at("C5"), at("D5"));
        book.merge(sheet, theirs).unwrap();
        book.arrange_pivot(0, |p| {
            tabular(p);
            p.rows = vec![0, 1];
        });
        assert_eq!(
            book.refresh_pivot(0),
            Err(PivotError::WouldOverwrite(theirs))
        );
        assert_eq!(book.merges(sheet), [theirs]);
    }

    #[test]
    fn items_the_data_lost_are_kept_as_far_as_the_option_says() {
        for (retain, kept) in [(None, 3), (Some(0), 2), (Some(1), 3)] {
            let (mut book, _) = book(|p| {
                (p.rows, p.cols) = (vec![1], Vec::new());
                p.options.retain_items = retain;
            });
            let data = book.sheet_by_name("Data").unwrap();
            for cell in ["B6", "B9"] {
                book.set_input(data, at(cell), "Pears").unwrap();
            }
            book.refresh_pivot(0).unwrap();
            assert_eq!(book.pivot_tables()[0].fields[1].items.len(), kept);
        }
        // A hidden one that goes hides nothing any more.
        let (mut book, _) = book(|p| {
            (p.rows, p.cols) = (vec![1], Vec::new());
            p.options.retain_items = Some(0);
        });
        book.arrange_pivot(0, |p| p.fields[1].hidden = vec!["Figs".to_owned()]);
        let data = book.sheet_by_name("Data").unwrap();
        for cell in ["B6", "B9"] {
            book.set_input(data, at(cell), "Plums").unwrap();
        }
        book.refresh_pivot(0).unwrap();
        let field = &book.pivot_tables()[0].fields[1];
        assert!(field.hidden.is_empty(), "{:?}", field.hidden);
        assert!(field.items.contains(&"Plums".to_owned()));
    }

    #[test]
    fn print_titles_follow_the_table_and_leave_the_users_own() {
        let titles = |book: &Book, sheet| {
            let setup = book.page_setup(sheet);
            (setup.title_rows, setup.title_cols)
        };
        let (mut book, sheet) = book(|p| {
            (p.rows, p.cols) = (vec![0], vec![2]);
            p.options.print_titles = true;
        });
        assert_eq!(titles(&book, sheet), (Some((2, 3)), Some((0, 0))));
        // Over the filters too, and undone with the change.
        let before = book.pivot_snapshot();
        book.arrange_pivot(0, |p| p.filters = vec![(1, None)]);
        book.refresh_pivot(0).unwrap();
        assert_eq!(titles(&book, sheet), (Some((0, 3)), Some((0, 0))));
        book.restore_pivots(before);
        assert_eq!(titles(&book, sheet), (Some((2, 3)), Some((0, 0))));

        let mut setup = book.page_setup(sheet).clone();
        (setup.title_rows, setup.title_cols) = (Some((0, 0)), None);
        book.set_page_setup(sheet, setup);
        book.refresh_pivot(0).unwrap();
        assert_eq!(titles(&book, sheet), (Some((0, 0)), None));
    }

    #[test]
    fn filters_go_down_and_over() {
        let cells = |over: bool, wrap: u32| {
            let (book, _) = book(|p| {
                (p.rows, p.cols) = (Vec::new(), Vec::new());
                p.filters = vec![(0, None), (1, None), (2, None)];
                p.options.filters_over = over;
                p.options.filters_wrap = wrap;
            });
            let pivot = &book.pivot_tables()[0];
            let cells: Vec<String> = pivot
                .filter_cells()
                .iter()
                .map(|(c, _)| c.to_string())
                .collect();
            (cells.join(" "), pivot.filter_area().unwrap().to_string())
        };
        let of = |cells: &str, area: &str| (cells.to_owned(), area.to_owned());
        assert_eq!(cells(false, 0), of("B1 B2 B3", "A1:B3"));
        assert_eq!(cells(false, 2), of("B1 B2 E1", "A1:E2"));
        assert_eq!(cells(true, 0), of("B1 E1 H1", "A1:H1"));
        assert_eq!(cells(true, 2), of("B1 E1 B2", "A1:E2"));
    }

    #[test]
    fn labels_repeat_on_the_next_page_and_buttons_print() {
        let page = |change: fn(&mut PivotTable)| {
            let (mut book, sheet) = book(|p| {
                tabular(p);
                p.options.merge_labels = false;
                change(p);
            });
            // The second page begins with East's second product.
            let mut setup = PageSetup::default();
            setup.row_breaks.insert(4);
            book.set_page_setup(sheet, setup.clone());
            let pages = paginate(&book, sheet, &setup);
            let context = HeaderContext::default();
            let measure = &crate::print::ApproxMeasure;
            layout_page(&book, sheet, &setup, &pages, 1, measure, &context)
        };
        let words = |change| -> Vec<String> {
            let page = page(change);
            let text = |i: &Item| match i {
                Item::Text { text, .. } => Some(text.clone()),
                _ => None,
            };
            page.items.iter().filter_map(text).collect()
        };
        assert!(words(|_| ()).contains(&"East".to_owned()));
        assert!(!words(|p| p.options.repeat_on_pages = false).contains(&"East".to_owned()));
        let boxes = |change| {
            let shape = |i: &&Item| matches!(i, Item::Shape { closed: true, .. });
            page(change).items.iter().filter(shape).count()
        };
        assert_eq!(boxes(|_| ()), 0);
        // North's and South's.
        assert_eq!(boxes(|p| p.options.print_buttons = true), 2);
    }

    #[test]
    fn formatting_that_is_not_preserved_goes_at_a_refresh() {
        for (preserve, stays) in [(true, true), (false, false)] {
            let (mut book, sheet) = book(|p| {
                (p.rows, p.cols) = (vec![0], Vec::new());
                p.options.preserve_formatting = preserve;
            });
            let bold = StylePatch {
                bold: Some(true),
                ..StylePatch::default()
            };
            book.set_style(sheet, CellRange::single(at("B4")), bold);
            book.refresh_pivot(0).unwrap();
            assert_eq!(book.style_at(sheet, at("B4")).bold, stays);
        }
    }
}
