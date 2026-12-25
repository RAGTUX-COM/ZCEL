//! What is behind a pivot table's cells: the records a value sums, as
//! Excel's Show Details lists them, and the labels whose items can be
//! expanded and collapsed. The order of the records is the one Excel 365
//! gave the tables of `tools/oracle/windows/make-pivot-drill.ps1`.

use std::collections::HashSet;

use super::pivot_hand::label_in;
use super::pivots::{PivotDim, PivotLine, PivotTable, is_pivot_item};
use super::rich::text_input;
use super::{Book, CellInput, TableError};
use crate::formula::{PivotBody, pivot_data_formula, quote_sheet_name};
use crate::{CellRange, CellRef, CellValue, DateSystem, NumberFormat, SheetId};

/// The room a button takes, measured in Excel at 175 %: 26 device pixels.
pub(crate) const BUTTON_ROOM: u8 = 15;
/// An indent, in pixels.
const INDENT: u8 = 9;

/// The records behind a value of a pivot table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PivotDetails {
    /// Where the records are: the source with its headers.
    pub sheet: SheetId,
    pub source: CellRange,
    /// The records' rows there, in the order Excel lists them.
    pub rows: Vec<u32>,
}

/// A label with a button that expands or collapses its item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PivotDrill {
    pub at: CellRef,
    pub field: usize,
    pub item: String,
    /// What is under the item is shown.
    pub expanded: bool,
}

impl PivotTable {
    /// Whether field `field` is on an axis with a field inside it, whose
    /// items it can hide.
    pub fn field_can_collapse(&self, field: usize) -> bool {
        [self.row_dims(), self.col_dims()].iter().any(|dims| {
            dims.iter()
                .position(|d| *d == PivotDim::Field(field))
                .is_some_and(|level| Self::can_collapse(dims, level))
        })
    }

    /// How far a label at `at` moves in, in pixels at 100 %, to make room
    /// for the buttons that collapse items, beside its indent: a label
    /// down the side in a column that has buttons goes 15 pixels in for
    /// each field in the column up to its own, where an indent is 9, and
    /// one across the top 15.
    pub fn button_room(&self, at: CellRef) -> u8 {
        let start = self.range.start;
        if !self.show_buttons || !self.range.contains(at) {
            return 0;
        }
        let (row, col) = (at.row - start.row, at.col - start.col);
        if row >= self.header_rows && col < self.label_cols {
            let Some(PivotLine::Item { level: own }) =
                self.lines.get((row - self.header_rows) as usize)
            else {
                return 0;
            };
            let dims = self.row_dims();
            let here = |l: &usize| self.label_place(*l).filter(|(c, _)| *c == col);
            let buttons =
                (0..dims.len()).any(|l| here(&l).is_some() && Self::can_collapse(&dims, l));
            // The fields in the column up to its own.
            let levels = (0..=usize::from(*own)).filter(|l| here(l).is_some());
            match levels.count().min(17) as u8 {
                0 => 0,
                _ if !buttons => 0,
                n => BUTTON_ROOM + (BUTTON_ROOM - INDENT) * (n - 1),
            }
        } else if row >= self.caption_rows() && row < self.header_rows && col >= self.label_cols {
            let level = (row - self.caption_rows()) as usize;
            let column = self.columns.get((col - self.label_cols) as usize);
            let item = matches!(column, Some(PivotLine::Item { .. }));
            if item && Self::can_collapse(&self.col_dims(), level) {
                BUTTON_ROOM
            } else {
                0
            }
        } else {
            0
        }
    }

    /// Whether the cell `at` is one of the table's values, totals among
    /// them, and not a label, a heading or a blank line.
    pub fn is_value_cell(&self, at: CellRef) -> bool {
        let start = self.range.start;
        self.range.contains(at)
            && !self.data.is_empty()
            && at.row >= start.row + self.header_rows
            && at.col >= start.col + self.label_cols
            && !matches!(
                self.lines
                    .get((at.row - start.row - self.header_rows) as usize),
                Some(PivotLine::Blank { .. })
            )
    }
}

impl Book {
    /// The formula, without its `=`, Excel writes for the value at `at` of
    /// `sheet` clicked while a formula of sheet `home` is typed:
    /// `GETPIVOTDATA("Amount",$A$3,"Region","North")`. `None` where the
    /// cell is no pivot table's value, or one no such formula finds, whose
    /// plain reference is written.
    pub fn pivot_formula_at(&self, sheet: SheetId, at: CellRef, home: SheetId) -> Option<String> {
        let index = self.pivot_at(sheet, at)?;
        let pivot = &self.pivots[index];
        if !pivot.is_value_cell(at) {
            return None;
        }
        let (line_keys, column_keys) = self.pivot_keys(index)?;
        let body = PivotBody {
            lines: &pivot.lines,
            columns: &pivot.columns,
            line_keys: &line_keys,
            column_keys: &column_keys,
        };
        let line = (at.row - pivot.range.start.row - pivot.header_rows) as usize;
        let column = (at.col - pivot.range.start.col - pivot.label_cols) as usize;
        let name = (sheet != home).then(|| quote_sheet_name(self.sheet_name(sheet)));
        // Another system's dates are written as their numbers.
        let system = self.date_system() == DateSystem::From1900;
        let dates = |field| system && self.pivot_field_date_format(index, field).is_some();
        pivot_data_formula(pivot, &body, line, column, name.as_deref(), &dates)
    }

    /// The records behind the value at `at` of pivot table `index`, as
    /// its source holds them now. `None` for a cell that is no value, one
    /// a calculated item is in, or a table that cannot be worked out.
    pub fn pivot_details(&self, index: usize, at: CellRef) -> Option<PivotDetails> {
        let pivot = self.pivots.get(index)?;
        if !pivot.is_value_cell(at) {
            return None;
        }
        let (sheet, source) = self.pivot_source(pivot)?;
        let worked = self.pivot_output(index).ok()?;
        let line = (at.row - pivot.range.start.row - pivot.header_rows) as usize;
        let column = (at.col - pivot.range.start.col - pivot.label_cols) as usize;
        let known = pivot.line_keys.len() == pivot.lines.len()
            && pivot.column_keys.len() == pivot.columns.len();
        let (line, column) = if known {
            (pivot.line_keys.get(line)?, pivot.column_keys.get(column)?)
        } else {
            // A table as a file left it: its lines are a refresh's only
            // where nothing changed since.
            if worked.lines != pivot.lines || worked.columns != pivot.columns {
                return None;
            }
            (worked.line_keys.get(line)?, worked.column_keys.get(column)?)
        };
        // The items a line or column is on, without its value field.
        let items = |dims: Vec<PivotDim>, key: &[String]| -> Vec<(usize, String)> {
            dims.into_iter()
                .zip(key)
                .filter_map(|(dim, item)| match dim {
                    PivotDim::Field(f) if is_pivot_item(item) => Some((f, item.clone())),
                    _ => None,
                })
                .collect()
        };
        let (down, across) = (
            items(pivot.row_dims(), line),
            items(pivot.col_dims(), column),
        );
        let calculated = down.iter().chain(&across).any(|(f, item)| {
            pivot.fields[*f]
                .calculated_items
                .iter()
                .any(|c| c.name == *item)
        });
        if calculated {
            return None;
        }
        let on = |fields: &[usize], key: &[String], items: &[(usize, String)]| {
            items.iter().all(|(field, item)| {
                let at = fields.iter().position(|f| f == field);
                at.and_then(|at| key.get(at)) == Some(item)
            })
        };
        // Sorted by the innermost row field first, then the ones around
        // it, then the column fields the same way; the page's fields
        // sort nothing, and records alike stay as the source has them.
        let place = |field: usize, item: &String| {
            worked.items[field]
                .iter()
                .position(|i| i == item)
                .unwrap_or(usize::MAX)
        };
        let mut found: Vec<(Vec<usize>, u32)> = worked
            .records
            .iter()
            .filter(|(r, c, _)| on(&pivot.rows, r, &down) && on(&pivot.cols, c, &across))
            .map(|(r, c, row)| {
                let rows = pivot.rows.iter().zip(r).rev();
                let cols = pivot.cols.iter().zip(c).rev();
                (rows.chain(cols).map(|(f, i)| place(*f, i)).collect(), *row)
            })
            .collect();
        found.sort();
        Some(PivotDetails {
            sheet,
            source,
            rows: found.into_iter().map(|(_, row)| row).collect(),
        })
    }

    /// Writes `details` to the empty sheet `sheet` as Excel's Show Details
    /// does: a table of the source's columns under their names, dates
    /// formatted as dates and nothing else formatted. A value with no
    /// records leaves the table an empty line. Returns its cells.
    pub fn write_pivot_details(
        &mut self,
        details: &PivotDetails,
        sheet: SheetId,
    ) -> Result<CellRange, TableError> {
        let source = details.source;
        let from = std::iter::once(source.start.row).chain(details.rows.iter().copied());
        let mut inputs = Vec::new();
        let mut dates = Vec::new();
        for (r, row) in (0u32..).zip(from) {
            for (c, col) in (0u32..).zip(source.start.col..=source.end.col) {
                let (was, at) = (CellRef::new(row, col), CellRef::new(r, c));
                let input = match self.get(details.sheet, was) {
                    None => continue,
                    Some(CellValue::Number(value)) if r > 0 => {
                        if self
                            .format_at(details.sheet, was)
                            .is_some_and(NumberFormat::is_date)
                        {
                            dates.push(at);
                        }
                        CellInput::Number {
                            value: *value,
                            format: None,
                        }
                    }
                    Some(CellValue::Text(text)) => CellInput::Typed(text_input(text)),
                    // The source's names are text in a table's headings.
                    Some(_) if r == 0 => CellInput::Typed(text_input(
                        &self.display(details.sheet, was).unwrap_or_default(),
                    )),
                    Some(value) => CellInput::Typed(value.to_string()),
                };
                inputs.push((sheet, at, input));
            }
        }
        self.apply_inputs(&inputs);
        for at in dates {
            self.set_cell_format(sheet, at, Some(NumberFormat::new("m/d/yyyy")));
        }
        let last = CellRef::new((details.rows.len() as u32).max(1), source.cols() - 1);
        let range = CellRange::new(CellRef::new(0, 0), last);
        let (table, headings) = self.plan_table(sheet, range, true)?;
        let headings: Vec<_> = headings
            .into_iter()
            .map(|(at, input)| (sheet, at, input))
            .collect();
        self.apply(&headings);
        self.add_table(table)?;
        Ok(range)
    }

    /// The collapsed items each field of pivot table `index` has once the
    /// item labelled at `at` is shown down to field `to` of its axis, or
    /// up to it (Excel's Expand to and Collapse to, asked of it as
    /// `PivotItem.DrillTo`): to a field around it, or its own, the item of
    /// that field there is collapsed; to one inside it, the item and those
    /// under it are expanded as far as that field, whose items under it
    /// are collapsed. `None` where no item is or `to` is not on its axis.
    pub fn pivot_drilled_to(
        &self,
        index: usize,
        at: CellRef,
        to: usize,
    ) -> Option<Vec<(usize, Vec<String>)>> {
        let pivot = self.pivots.get(index)?;
        if !pivot.range.contains(at) {
            return None;
        }
        let (lines, columns) = self.pivot_keys(index)?;
        let (field, _) = label_in(pivot, &lines, &columns, at)?;
        let down = pivot.rows.contains(&field);
        let (axis, dims, key) = if down {
            let line = at
                .row
                .checked_sub(pivot.range.start.row + pivot.header_rows)?;
            (&pivot.rows, pivot.row_dims(), lines.get(line as usize)?)
        } else {
            let column = at
                .col
                .checked_sub(pivot.range.start.col + pivot.label_cols)?;
            (&pivot.cols, pivot.col_dims(), columns.get(column as usize)?)
        };
        let item_of = |field: usize| {
            let level = dims.iter().position(|d| *d == PivotDim::Field(field))?;
            key.get(level).cloned()
        };
        let own = axis.iter().position(|f| *f == field)?;
        let target = axis.iter().position(|f| *f == to)?;
        let collapsed = |level: usize| pivot.fields[axis[level]].collapsed.clone();
        if target <= own {
            let (mut items, item) = (collapsed(target), item_of(to)?);
            if !items.contains(&item) {
                items.push(item);
            }
            return Some(vec![(to, items)]);
        }
        let path: Vec<String> = axis[..=own]
            .iter()
            .map(|f| item_of(*f))
            .collect::<Option<_>>()?;
        let worked = self.pivot_output(index).ok()?;
        let mut under: Vec<HashSet<&String>> = vec![HashSet::new(); axis.len()];
        for (rows, cols, _) in &worked.records {
            let items = if down { rows } else { cols };
            if items.starts_with(&path) {
                for (level, item) in items.iter().enumerate() {
                    under[level].insert(item);
                }
            }
        }
        let mut out = Vec::new();
        for level in own..target {
            let mut items = collapsed(level);
            items.retain(|i| !under[level].contains(i));
            out.push((axis[level], items));
        }
        if pivot.field_can_collapse(to) {
            let mut items = collapsed(target);
            let new = pivot.fields[to].items.iter();
            let new: Vec<String> = new
                .filter(|i| under[target].contains(i) && !items.contains(i))
                .cloned()
                .collect();
            items.extend(new);
            out.push((to, items));
        }
        Some(out)
    }

    /// The labels of pivot table `index` whose items can be expanded and
    /// collapsed, each where its item is first named.
    pub fn pivot_drills(&self, index: usize) -> Vec<PivotDrill> {
        let Some(pivot) = self.pivots.get(index) else {
            return Vec::new();
        };
        let (row_dims, col_dims) = (pivot.row_dims(), pivot.col_dims());
        let any = |dims: &[PivotDim]| (0..dims.len()).any(|l| PivotTable::can_collapse(dims, l));
        if !any(&row_dims) && !any(&col_dims) {
            return Vec::new();
        }
        let Some((lines, columns)) = self.pivot_keys(index) else {
            return Vec::new();
        };
        let start = pivot.range.start;
        let mut out = Vec::new();
        let mut take = |at: CellRef, dims: &[PivotDim], keys: &[Vec<String>], n: usize| {
            if self.get(pivot.sheet, at).is_none() {
                return;
            }
            let Some((field, item)) = label_in(pivot, &lines, &columns, at) else {
                return;
            };
            let Some(level) = dims.iter().position(|d| *d == PivotDim::Field(field)) else {
                return;
            };
            // A label repeated on the lines under it has one button.
            let again = n > 0 && keys[n - 1].get(..=level) == keys[n].get(..=level);
            if PivotTable::can_collapse(dims, level) && !again {
                let expanded = !pivot.fields[field].collapsed.contains(&item);
                out.push(PivotDrill {
                    at,
                    field,
                    item,
                    expanded,
                });
            }
        };
        if any(&row_dims) {
            for n in 0..lines.len() {
                for col in 0..pivot.label_cols {
                    let at =
                        CellRef::new(start.row + pivot.header_rows + n as u32, start.col + col);
                    take(at, &row_dims, &lines, n);
                }
            }
        }
        if any(&col_dims) {
            for row in pivot.caption_rows()..pivot.header_rows {
                for n in 0..columns.len() {
                    let at = CellRef::new(start.row + row, start.col + pivot.label_cols + n as u32);
                    take(at, &col_dims, &columns, n);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Aggregate, DataField, PivotField, PivotSource};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// Region, Product and Quarter down the side with Amount summed, at E1.
    fn book() -> Book {
        let mut book = Book::new();
        let sheet = book.sheet_ids()[0];
        let rows = [
            ["Region", "Product", "Amount"],
            ["North", "Pears", "1"],
            ["South", "Apples", "2"],
            ["North", "Apples", "4"],
            ["North", "Pears", "8"],
        ];
        for (r, row) in rows.iter().enumerate() {
            for (c, text) in row.iter().enumerate() {
                let _ = book.set_input(sheet, CellRef::new(r as u32, c as u32), text);
            }
        }
        let mut pivot = PivotTable::new("P".to_owned(), sheet, at("E1"));
        pivot.source = PivotSource {
            sheet: Some(book.sheet_name(sheet).to_owned()),
            range: Some(CellRange::new(at("A1"), at("C5"))),
            name: None,
        };
        pivot.fields = ["Region", "Product", "Amount"]
            .map(|name| PivotField {
                name: name.to_owned(),
                subtotal: true,
                ..PivotField::default()
            })
            .to_vec();
        pivot.rows = vec![0, 1];
        pivot.data = vec![DataField {
            field: 2,
            name: "Sum of Amount".to_owned(),
            function: Aggregate::Sum,
            ..DataField::default()
        }];
        let index = book.add_pivot_table(pivot);
        book.refresh_pivot(index).unwrap();
        book
    }

    fn shown(book: &Book, cell: &str) -> String {
        book.display(book.sheet_ids()[0], at(cell))
            .unwrap_or_default()
    }

    #[test]
    fn a_collapsed_item_is_a_line_with_its_total() {
        let mut book = book();
        assert_eq!(
            book.pivot_tables()[0].range,
            CellRange::new(at("E1"), at("F7"))
        );
        let drills = book.pivot_drills(0);
        assert_eq!(
            drills
                .iter()
                .map(|d| (d.at, d.item.as_str(), d.expanded))
                .collect::<Vec<_>>(),
            [(at("E2"), "North", true), (at("E5"), "South", true)]
        );
        book.arrange_pivot(0, |p| p.fields[0].collapsed = vec!["North".to_owned()]);
        book.refresh_pivot(0).unwrap();
        assert_eq!(
            book.pivot_tables()[0].range,
            CellRange::new(at("E1"), at("F5"))
        );
        assert_eq!(
            (shown(&book, "E2"), shown(&book, "F2")),
            ("North".into(), "13".into())
        );
        assert_eq!(shown(&book, "E3"), "South");
        assert!(!book.pivot_drills(0)[0].expanded);
        // The records behind it are still all of North's.
        let details = book.pivot_details(0, at("F2")).unwrap();
        assert_eq!(details.rows.len(), 3);
    }

    #[test]
    fn the_records_behind_a_value_go_by_the_innermost_field_first() {
        let book = book();
        let first = |cell: &str| {
            book.pivot_details(0, at(cell)).map(|d| {
                d.rows
                    .iter()
                    .map(|r| match book.get(d.sheet, CellRef::new(*r, 2)) {
                        Some(CellValue::Number(n)) => *n as i32,
                        _ => 0,
                    })
                    .collect::<Vec<_>>()
            })
        };
        // Apples come before Pears.
        assert_eq!(first("F2"), Some(vec![4, 1, 8]));
        assert_eq!(first("F7"), Some(vec![4, 2, 1, 8]));
        assert_eq!(first("E2"), None, "a label");
        assert_eq!(first("F1"), None, "a heading");
        assert_eq!(first("A1"), None, "not in the table");
    }
}
