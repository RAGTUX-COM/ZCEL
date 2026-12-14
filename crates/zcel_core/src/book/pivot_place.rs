//! What Excel's PivotTable Fields pane does with a field it is told only
//! to add: how the field's items are first listed, how its values are
//! summed up, and how its dates are grouped.

use super::Book;
use super::pivot_groups::{DateUnit, FieldKind};
use super::pivots::{Aggregate, item_order, item_text};
use crate::format::serial_to_datetime;
use crate::{CellRef, CellValue};

impl Book {
    /// The cell of field `field` in each record of pivot table `index`'s
    /// source, `None` where it is empty. A row with nothing in it at all
    /// is not a record.
    fn pivot_field_cells(&self, index: usize, field: usize) -> Vec<Option<&CellValue>> {
        let found = || {
            let pivot = self.pivots.get(index)?;
            let (sheet, source) = self.pivot_source(pivot)?;
            let name = pivot.fields.get(field)?.name.as_str();
            let col = (source.start.col..=source.end.col).find(|col| {
                item_text(self.get(sheet, CellRef::new(source.start.row, *col)))
                    .eq_ignore_ascii_case(name)
            })?;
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
        items.sort_by(|a, b| item_order(a, b));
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
            .map(|d| (d.year as i32, d.month as u32))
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
