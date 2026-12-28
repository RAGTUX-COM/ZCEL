//! What Excel's PivotTable Fields pane does with a field it is told only
//! to add: how the field's items are first listed, how its values are
//! summed up, and how its dates are grouped.

use super::Book;
use super::pivot_groups::{DateUnit, FieldKind};
use super::pivot_options::sort_items;
use super::pivots::{Aggregate, PivotDim, PivotLine, PivotTable, item_text};
use crate::format::serial_to_datetime;
use crate::{CellRef, CellValue, SheetId};

impl Book {
    /// The rows of `sheet` its pivot tables start a printed page at: after
    /// each item of a field down the side that asks for one ("Insert page
    /// break after each item"), so above the line that follows its group.
    pub fn pivot_page_breaks(&self, sheet: SheetId) -> Vec<u32> {
        let mut out = Vec::new();
        for pivot in self.pivots.iter().filter(|p| p.sheet == sheet) {
            let asked: Vec<usize> = pivot
                .row_dims()
                .iter()
                .enumerate()
                .filter(|(_, dim)| match dim {
                    PivotDim::Field(f) => pivot.fields.get(*f).is_some_and(|f| f.page_break),
                    _ => false,
                })
                .map(|(level, _)| level)
                .collect();
            if asked.is_empty() {
                continue;
            }
            let first = pivot.range.start.row + pivot.header_rows;
            let starts = self.pivot_item_starts(pivot);
            for level in asked {
                // Whether the item met last has lines under it. As Excel
                // does it, the first that has none (collapsed, or of the
                // innermost field) ends the breaks of its field.
                let mut open: Option<bool> = None;
                for (at, top, deepest) in &starts {
                    if *top <= level {
                        match open {
                            Some(true) => out.push(first + at),
                            Some(false) => break,
                            None => {}
                        }
                        open = (*deepest >= level).then_some(*deepest > level);
                    } else {
                        open = open.map(|_| true);
                    }
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// The lines of `pivot` items have, each with the outermost and the
    /// innermost level an item starts at on it.
    fn pivot_item_starts(&self, pivot: &PivotTable) -> Vec<(u32, usize, usize)> {
        let dims = pivot.row_dims();
        let start = pivot.range.start;
        let own_line = |dim: PivotDim| match dim {
            PivotDim::Field(f) => pivot.fields.get(f).is_some_and(|f| f.outline),
            PivotDim::Values => pivot.outline_data,
        };
        let mut last = vec![String::new(); dims.len()];
        let mut out = Vec::new();
        for (at, line) in (0..).zip(&pivot.lines) {
            let PivotLine::Item { level } = line else {
                continue;
            };
            let level = usize::from(*level);
            let row = start.row + pivot.header_rows + at;
            // An outer item in the tabular form starts beside its first
            // inner one; its label may be repeated down the group.
            let mut top = level;
            for outer in (0..level).filter(|l| !own_line(dims[*l])) {
                let label = pivot
                    .label_place(outer)
                    .and_then(|(col, _)| {
                        self.display(pivot.sheet, CellRef::new(row, start.col + col))
                    })
                    .unwrap_or_default();
                if !label.is_empty() && label != last[outer] {
                    top = top.min(outer);
                    last[outer] = label;
                    last[outer + 1..].fill(String::new());
                }
            }
            last[level + 1..].fill(String::new());
            out.push((at, top, level));
        }
        out
    }

    /// The cell of field `field` in each record of pivot table `index`'s
    /// source, `None` where it is empty. A row with nothing in it at all
    /// is not a record.
    pub(super) fn pivot_field_cells(&self, index: usize, field: usize) -> Vec<Option<&CellValue>> {
        let found = || {
            let pivot = self.pivots.get(index)?;
            let (sheet, source) = self.pivot_source(pivot)?;
            let name = pivot.fields.get(field)?.name.as_str();
            let col = self.pivot_column(sheet, source, name)?;
            let last = self
                .used_range(sheet)
                .map_or(source.start.row, |u| u.end.row)
                .min(source.end.row);
            Some(
                (source.start.row + 1..=last)
                    .filter(|row| {
                        (source.start.col..=source.end.col)
                            .any(|c| self.get(sheet, CellRef::new(*row, c)).is_some())
                    })
                    .map(|row| self.get(sheet, CellRef::new(row, col)))
                    .collect(),
            )
        };
        found().unwrap_or_default()
    }

    /// The items of field `field` of pivot table `index` in the order
    /// Excel lists them when the field first goes on the table: numbers
    /// up, then text A to Z, then the blank. Items met later go after
    /// them, as a refresh adds them.
    pub fn pivot_field_first_items(&self, index: usize, field: usize) -> Vec<String> {
        let mut items: Vec<String> = Vec::new();
        for cell in self.pivot_field_cells(index, field) {
            let text = item_text(cell);
            if !items.contains(&text) {
                items.push(text);
            }
        }
        let lists = self.pivots.get(index).map_or(&[][..], |p| self.lists_of(p));
        sort_items(&mut items, &str::to_owned, lists);
        items
    }

    /// How Excel sums up field `field` of pivot table `index` when it is
    /// added to the values: Sum where every record has a number, Count
    /// where one is text or empty.
    pub fn pivot_field_summary(&self, index: usize, field: usize) -> Aggregate {
        let cells = self.pivot_field_cells(index, field);
        if !cells.is_empty()
            && cells
                .iter()
                .all(|c| matches!(c, Some(CellValue::Number(_))))
        {
            Aggregate::Sum
        } else {
            Aggregate::Count
        }
    }

    /// The units Excel groups the dates of field `field` of pivot table
    /// `index` by when the field is added to the rows or columns: months,
    /// and quarters and years too where the dates are of more than one
    /// year. None where the field does not hold dates, or holds them all
    /// in one month.
    pub fn pivot_date_units(&self, index: usize, field: usize) -> Vec<DateUnit> {
        if self.pivot_field_kind(index, field) != FieldKind::Dates {
            return Vec::new();
        }
        let months: Vec<(i32, u32)> = self
            .pivot_field_cells(index, field)
            .into_iter()
            .filter_map(|c| match c {
                Some(CellValue::Number(n)) => serial_to_datetime(*n),
                _ => None,
            })
            .map(|d| (d.year as i32, d.month))
            .collect();
        let Some(first) = months.first() else {
            return Vec::new();
        };
        if months.iter().any(|m| m.0 != first.0) {
            vec![DateUnit::Months, DateUnit::Quarters, DateUnit::Years]
        } else if months.iter().any(|m| m != first) {
            vec![DateUnit::Months]
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        Aggregate, Book, CellRange, CellRef, DateUnit, PivotField, PivotSource, PivotTable,
    };

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    #[test]
    fn a_field_is_listed_summed_and_grouped_as_excel_first_does() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let rows = [
            ["Region", "Date", "Qty", "Note", "Day"],
            ["North", "1/15/2024", "3", "7", "3/1/2024"],
            ["south", "2/20/2024", "7", "", "3/9/2024"],
            ["East", "1/9/2025", "1", "x", "3/20/2024"],
            ["", "", "", "", ""],
            ["North", "3/3/2024", "4", "2", "3/2/2024"],
        ];
        for (r, line) in rows.iter().enumerate() {
            for (c, text) in line.iter().enumerate() {
                book.set_input(sheet, CellRef::new(r as u32, c as u32), text)
                    .unwrap();
            }
        }
        let index = book.add_pivot_table(PivotTable {
            source: PivotSource {
                book: None,
                sheet: None,
                range: Some(CellRange::new(at("A1"), at("E9"))),
                name: None,
            },
            fields: rows[0]
                .map(|name| PivotField {
                    name: name.to_owned(),
                    ..PivotField::default()
                })
                .to_vec(),
            ..PivotTable::new("PT1", sheet, at("H3"))
        });
        assert_eq!(
            book.pivot_field_first_items(index, 0),
            ["East", "North", "south"]
        );
        assert_eq!(
            book.pivot_field_first_items(index, 3),
            ["2", "7", "x", "(blank)"]
        );
        assert_eq!(book.pivot_field_summary(index, 2), Aggregate::Sum);
        assert_eq!(book.pivot_field_summary(index, 0), Aggregate::Count);
        // A record with nothing for the field makes it a count.
        assert_eq!(book.pivot_field_summary(index, 3), Aggregate::Count);
        assert_eq!(
            book.pivot_date_units(index, 1),
            [DateUnit::Months, DateUnit::Quarters, DateUnit::Years]
        );
        assert!(book.pivot_date_units(index, 4).is_empty());
        assert!(book.pivot_date_units(index, 2).is_empty());
        book.set_input(sheet, at("E3"), "4/9/2024").unwrap();
        assert_eq!(book.pivot_date_units(index, 4), [DateUnit::Months]);
    }
}
