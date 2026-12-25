//! Show Report Filter Pages: the items of a report filter that get a
//! sheet, and the copy of the table each sheet shows.

use super::pivot_groups::FieldKind;
use super::pivots::PivotTable;
use super::{Book, MAX_SHEET_NAME};
use crate::{CellRange, CellRef, SheetId};

impl Book {
    /// The items of report filter `field` of pivot table `index` that
    /// Excel makes a page of, in the field's order: every one the filter
    /// lets through or, with the filter set to one item, every other one,
    /// that one being shown already. None where it is no report filter.
    pub fn pivot_page_items(&self, index: usize, field: usize) -> Vec<String> {
        let Some(pivot) = self.pivots.get(index) else {
            return Vec::new();
        };
        let Some((_, chosen)) = pivot.filters.iter().find(|(f, _)| *f == field) else {
            return Vec::new();
        };
        let f = &pivot.fields[field];
        let shown = |item: &&String| match chosen {
            Some(chosen) => *item != chosen,
            None => !f.hidden.contains(item),
        };
        f.items.iter().filter(shown).cloned().collect()
    }

    /// Pivot table `index` with report filter `field` set to `item`, as it
    /// goes on `sheet`, which is empty: at A1, the filters included, and to
    /// be worked out there.
    pub fn pivot_page(
        &self,
        index: usize,
        field: usize,
        item: &str,
        sheet: SheetId,
    ) -> Option<PivotTable> {
        let pivot = self.pivots.get(index)?;
        let mut page = pivot.clone();
        let filter = page.filters.iter_mut().find(|(f, _)| *f == field)?;
        filter.1 = Some(item.to_owned());
        page.fields[field].multiple = false;
        page.fields[field].hidden.clear();
        // A source given without its sheet is on the table's own.
        if page.source.sheet.is_none() && page.source.range.is_some() {
            page.source.sheet = Some(self.sheet_name(pivot.sheet).to_owned());
        }
        page.name = self.fresh_pivot_name();
        page.sheet = sheet;
        let row = match pivot.page_rows {
            0 => 0,
            rows => rows + 1,
        };
        page.range = CellRange::single(CellRef::new(row, 0));
        // Nothing of it is laid out yet, nor in the file.
        (page.page_rows, page.page_cols) = (0, 0);
        page.lines.clear();
        page.columns.clear();
        page.line_keys.clear();
        page.column_keys.clear();
        page.labels_merged = false;
        page.part = None;
        page.cache_part = None;
        page.moved = false;
        page.refreshed = true;
        page.rearranged = true;
        // Excel's pages are not connected to the slicers of the table.
        page.slicers.clear();
        page.timelines.clear();
        Some(page)
    }

    /// What Excel calls the sheet of report filter `field`'s `item`: what
    /// the table shows for the item, numbered where a sheet has that name.
    /// None where no sheet can have it, for which Excel leaves the new
    /// sheet's own name.
    pub fn pivot_page_name(&self, index: usize, field: usize, item: &str) -> Option<String> {
        let f = self.pivots.get(index)?.fields.get(field)?;
        let name = f.item_caption(item);
        // A date is shown with slashes, which no sheet's name has.
        if name == item
            && self.pivot_field_kind(index, field) == FieldKind::Dates
            && item.parse::<f64>().is_ok()
        {
            return None;
        }
        if self.sheet_by_name(name).is_none() {
            return self.validate_name(name, None).is_ok().then(|| name.into());
        }
        (2..=self.sheets.len() + 2)
            .map(|n| {
                let end = format!(" ({n})");
                let room = MAX_SHEET_NAME.saturating_sub(end.len());
                let start: String = name.chars().take(room).collect();
                start + &end
            })
            .find(|n| self.validate_name(n, None).is_ok())
    }
}
