//! Names made from labels: Formulas > Create from Selection. A block of
//! cells has labels along its top row, left column, bottom row or right
//! column, and each label names the cells of its column or row between
//! the labels. The names, the cells they stand for and the sides Excel
//! ticks to begin with are `Range.CreateNames`' (see
//! `tools/oracle/windows/create-names.ps1` and
//! `tests/create_names_oracle.rs`).

use crate::{Book, CellRange, CellRef, CellValue, MAX_COLS, MAX_ROWS, SheetId};

/// The sides of a block that hold labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LabelSides {
    pub top: bool,
    pub left: bool,
    pub bottom: bool,
    pub right: bool,
}

impl LabelSides {
    pub fn any(self) -> bool {
        self.top || self.left || self.bottom || self.right
    }
}

/// The longest name, in characters.
const MAX_NAME: usize = 255;

/// A character Excel leaves in a name made from a label; every other
/// becomes `_`. Letters and digits of any script, and of the signs those
/// that were tried and kept.
fn kept(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.' | '\\' | '?' | '€' | '§' | '°' | '№')
}

/// `B2`, `xfd1048576`, `A01`: a cell of the sheet in A1 notation.
fn is_cell(name: &str) -> bool {
    let letters = name.chars().take_while(char::is_ascii_alphabetic).count();
    let digits = &name[letters..];
    if !(1..=3).contains(&letters) || digits.is_empty() {
        return false;
    }
    let col = name[..letters].chars().fold(0u32, |n, c| {
        n * 26 + (c.to_ascii_uppercase() as u32 - 'A' as u32 + 1)
    });
    col <= MAX_COLS && number(digits).is_some_and(|row| (1..=u64::from(MAX_ROWS)).contains(&row))
}

/// The number `digits` are, when they are digits alone.
fn number(digits: &str) -> Option<u64> {
    let all = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
    all.then(|| digits.parse().unwrap_or(u64::MAX))
}

/// Whether `name` starts as a reference in R1C1 notation with a row or a
/// column that exists: `R2`, `C3`, `RC1`, and so `R2D2` and `C3PO`,
/// which Excel does not take as names either.
fn starts_as_r1c1(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    let leading = |s: &str, most: u32| {
        let digits = s.bytes().take_while(u8::is_ascii_digit).count();
        number(&s[..digits]).map(|n| (1..=u64::from(most)).contains(&n))
    };
    if let Some(rest) = upper.strip_prefix('R') {
        return match leading(rest, MAX_ROWS) {
            Some(in_sheet) => in_sheet,
            None => rest
                .strip_prefix('C')
                .is_some_and(|rest| leading(rest, MAX_COLS) == Some(true)),
        };
    }
    upper
        .strip_prefix('C')
        .is_some_and(|rest| leading(rest, MAX_COLS) == Some(true))
}

/// Whether Excel takes `name`, made of characters it keeps, as a name.
fn stands(name: &str) -> bool {
    let Some(first) = name.chars().next() else {
        return false;
    };
    let reserved = ["R", "C", "RC", "TRUE", "FALSE"]
        .iter()
        .any(|word| name.eq_ignore_ascii_case(word));
    !(first.is_ascii_digit() || matches!(first, '.' | '?' | '€'))
        && !reserved
        && !is_cell(name)
        && !starts_as_r1c1(name)
}

/// The name Create from Selection makes of a label's text, or `None`
/// where it makes none: what is not a letter, a digit, `_`, `.`, `\` or
/// `?` becomes `_` (and is dropped at either end); a name that cannot
/// stand as it is (`2024`, `Q1`, `TRUE`) gets a `_` after it, or before
/// it where that does not help (`_2024`, `Q1_`, `TRUE_`, `_R1C1`).
pub fn name_from_label(label: &str) -> Option<String> {
    let chars: Vec<char> = label.chars().take(MAX_NAME).collect();
    let first = chars.iter().position(|&c| kept(c))?;
    let last = chars.iter().rposition(|&c| kept(c))?;
    let name: String = chars[first..=last]
        .iter()
        .map(|&c| if kept(c) { c } else { '_' })
        .collect();
    // Excel makes no name of `_` alone, nor of `\` with more after it.
    if name == "_" || (name.starts_with('\\') && name.len() > 1) {
        return None;
    }
    if stands(&name) {
        return Some(name);
    }
    let after = format!("{name}_");
    Some(if stands(&after) {
        after
    } else {
        format!("_{name}")
    })
}

impl Book {
    /// The text of a cell that can be a label: a text, or a date as it
    /// is shown. Numbers, times, logical values and errors are none.
    fn label_text(&self, sheet: SheetId, at: CellRef) -> Option<String> {
        match self.get(sheet, at)? {
            CellValue::Text(text) => (!text.is_empty()).then(|| text.clone()),
            CellValue::Number(_) => {
                let dated = self
                    .format_at(sheet, at)
                    .is_some_and(crate::NumberFormat::has_calendar_date);
                dated.then(|| self.display(sheet, at)).flatten()
            }
            _ => None,
        }
    }

    /// The sides Create from Selection ticks when it opens on `range`,
    /// as `Range.CreateNames` chooses them when told none: the top row
    /// when its second cell is a label, the left column when its second
    /// cell is one, and the bottom row and the right column, read the
    /// same way, only where the side across is not ticked.
    pub fn guess_label_sides(&self, sheet: SheetId, range: CellRange) -> LabelSides {
        let (rows, cols) = (range.rows() > 1, range.cols() > 1);
        let row = range.start.row + u32::from(rows);
        let col = range.start.col + u32::from(cols);
        let label = |row, col| self.label_text(sheet, CellRef::new(row, col)).is_some();
        let top = rows && label(range.start.row, col);
        let left = cols && label(row, range.start.col);
        LabelSides {
            top,
            left,
            bottom: rows && !top && label(range.end.row, col),
            right: cols && !left && label(row, range.end.col),
        }
    }

    /// The names the labels on `sides` of `range` make, each with the
    /// cells it stands for, or `None` when the labels leave no cells
    /// between them. A label names its column or its row within the
    /// cells between the labels, and one in a corner where two sides
    /// meet names them all. A name made twice keeps the later cells:
    /// the top row is read first, then the left column, the bottom row
    /// and the right column.
    pub fn names_from_labels(
        &self,
        sheet: SheetId,
        range: CellRange,
        sides: LabelSides,
    ) -> Option<Vec<(String, CellRange)>> {
        let tall = u32::from(sides.top) + u32::from(sides.bottom);
        let wide = u32::from(sides.left) + u32::from(sides.right);
        if range.rows() <= tall || range.cols() <= wide {
            return None;
        }
        let inside = CellRange::new(
            CellRef::new(
                range.start.row + u32::from(sides.top),
                range.start.col + u32::from(sides.left),
            ),
            CellRef::new(
                range.end.row - u32::from(sides.bottom),
                range.end.col - u32::from(sides.right),
            ),
        );
        // Labels are looked for where the sheet has cells.
        let Some(used) = self.used_range(sheet).and_then(|u| u.intersection(&range)) else {
            return Some(Vec::new());
        };
        let mut names: Vec<(String, CellRange)> = Vec::new();
        let mut name = |at: CellRef, cells: CellRange| {
            let Some(name) = self
                .label_text(sheet, at)
                .and_then(|text| name_from_label(&text))
            else {
                return;
            };
            names.retain(|(n, _)| n.to_lowercase() != name.to_lowercase());
            names.push((name, cells));
        };
        let on_side = |col: u32| {
            (sides.left && col == range.start.col) || (sides.right && col == range.end.col)
        };
        let on_end = |row: u32| {
            (sides.top && row == range.start.row) || (sides.bottom && row == range.end.row)
        };
        let column = |col: u32| {
            CellRange::new(
                CellRef::new(inside.start.row, col),
                CellRef::new(inside.end.row, col),
            )
        };
        let line = |row: u32| {
            CellRange::new(
                CellRef::new(row, inside.start.col),
                CellRef::new(row, inside.end.col),
            )
        };
        let across = |row: u32, name: &mut dyn FnMut(CellRef, CellRange)| {
            for col in used.start.col..=used.end.col {
                let cells = if on_side(col) { inside } else { column(col) };
                name(CellRef::new(row, col), cells);
            }
        };
        let down = |col: u32, name: &mut dyn FnMut(CellRef, CellRange)| {
            for row in used.start.row..=used.end.row {
                let cells = if on_end(row) { inside } else { line(row) };
                name(CellRef::new(row, col), cells);
            }
        };
        if sides.top {
            across(range.start.row, &mut name);
        }
        if sides.left {
            down(range.start.col, &mut name);
        }
        if sides.bottom {
            across(range.end.row, &mut name);
        }
        if sides.right {
            down(range.end.col, &mut name);
        }
        Some(names)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_become_names_excel_would_take() {
        let name = |label: &str| name_from_label(label);
        assert_eq!(name("Total Sales").as_deref(), Some("Total_Sales"));
        assert_eq!(name("Tax (net)").as_deref(), Some("Tax__net"));
        assert_eq!(name("2024").as_deref(), Some("_2024"));
        assert_eq!(name("Q1").as_deref(), Some("Q1_"));
        assert_eq!(name("R1C1").as_deref(), Some("_R1C1"));
        assert_eq!(name("C3PO").as_deref(), Some("_C3PO"));
        assert_eq!(name("true").as_deref(), Some("true_"));
        assert_eq!(name("%"), None);
        assert_eq!(name(""), None);
    }

    #[test]
    fn the_names_made_can_be_defined() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in [("A1", "Region"), ("B1", "Q1"), ("A2", "North"), ("B2", "5")] {
            book.set_input(sheet, cell.parse().unwrap(), input).unwrap();
        }
        let range = CellRange::new("A1".parse().unwrap(), "B2".parse().unwrap());
        let sides = book.guess_label_sides(sheet, range);
        assert!(sides.top && sides.left && !sides.bottom && !sides.right);
        let names = book.names_from_labels(sheet, range, sides).unwrap();
        let b2 = CellRange::single("B2".parse().unwrap());
        assert_eq!(
            names,
            [
                ("Q1_".to_owned(), b2),
                ("Region".to_owned(), b2),
                ("North".to_owned(), b2)
            ]
        );
        for (name, _) in &names {
            book.define_name(name, None, "Sheet1!$B$2").unwrap();
        }
        // Nothing between the labels: no names.
        let row = CellRange::new("A1".parse().unwrap(), "B1".parse().unwrap());
        let top = LabelSides {
            top: true,
            ..LabelSides::default()
        };
        assert_eq!(book.names_from_labels(sheet, row, top), None);
    }
}
