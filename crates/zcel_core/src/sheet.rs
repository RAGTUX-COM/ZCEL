use std::collections::HashMap;
use std::fmt;

use crate::{CellRange, CellRef, Direction, MAX_COLS, MAX_ROWS};

/// The value stored in a single cell.
#[derive(Debug, Clone, PartialEq)]
pub enum CellValue {
    Number(f64),
    Text(String),
    Bool(bool),
}

impl CellValue {
    /// Interprets raw user input the way a spreadsheet would.
    pub fn parse_input(input: &str) -> Option<Self> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Ok(n) = trimmed.parse::<f64>() {
            return Some(Self::Number(n));
        }
        match trimmed.to_ascii_uppercase().as_str() {
            "TRUE" => Some(Self::Bool(true)),
            "FALSE" => Some(Self::Bool(false)),
            _ => Some(Self::Text(input.to_owned())),
        }
    }
}

impl fmt::Display for CellValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(n) => write!(f, "{n}"),
            Self::Text(s) => f.write_str(s),
            Self::Bool(true) => f.write_str("TRUE"),
            Self::Bool(false) => f.write_str("FALSE"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Cell {
    /// Exactly what the user typed, shown when the cell is edited.
    input: String,
    value: CellValue,
}

/// A sparse grid of cells. Empty cells take no memory.
#[derive(Debug, Default, Clone)]
pub struct Sheet {
    cells: HashMap<CellRef, Cell>,
}

impl Sheet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, at: CellRef) -> Option<&CellValue> {
        self.cells.get(&at).map(|c| &c.value)
    }

    /// The raw text the user entered in a cell.
    pub fn input(&self, at: CellRef) -> Option<&str> {
        self.cells.get(&at).map(|c| c.input.as_str())
    }

    pub fn is_occupied(&self, at: CellRef) -> bool {
        self.cells.contains_key(&at)
    }

    /// Sets a cell from raw user input; empty input clears the cell.
    pub fn set_input(&mut self, at: CellRef, input: &str) {
        match CellValue::parse_input(input) {
            Some(value) => {
                let input = input.to_owned();
                self.cells.insert(at, Cell { input, value });
            }
            None => {
                self.cells.remove(&at);
            }
        }
    }

    /// Clears every cell in `range`.
    pub fn clear_range(&mut self, range: CellRange) {
        self.cells.retain(|at, _| !range.contains(*at));
    }

    /// Occupied cells inside `range`, in no particular order.
    pub fn values_in(&self, range: CellRange) -> impl Iterator<Item = (CellRef, &CellValue)> {
        self.cells
            .iter()
            .filter(move |(at, _)| range.contains(**at))
            .map(|(at, c)| (*at, &c.value))
    }

    /// Where a data-edge jump (Ctrl/Cmd + arrow) from `from` lands.
    ///
    /// Inside a run of filled cells it stops at the last filled cell of the run;
    /// otherwise it stops at the next filled cell, or the sheet edge if none.
    pub fn jump(&self, from: CellRef, dir: Direction) -> CellRef {
        let Some(next) = from.step(dir) else {
            return from;
        };
        if self.is_occupied(from) && self.is_occupied(next) {
            let mut at = next;
            while let Some(n) = at.step(dir).filter(|n| self.is_occupied(*n)) {
                at = n;
            }
            return at;
        }

        // Nearest occupied cell beyond `from` on the same line, without
        // walking up to a million empty cells.
        let ahead = |at: &CellRef| match dir {
            Direction::Up => at.col == from.col && at.row < from.row,
            Direction::Down => at.col == from.col && at.row > from.row,
            Direction::Left => at.row == from.row && at.col < from.col,
            Direction::Right => at.row == from.row && at.col > from.col,
        };
        let distance = |at: &CellRef| from.row.abs_diff(at.row) + from.col.abs_diff(at.col);
        self.cells
            .keys()
            .filter(|at| ahead(at))
            .min_by_key(|at| distance(at))
            .copied()
            .unwrap_or_else(|| {
                let (dr, dc) = dir.delta();
                let far = i64::from(MAX_ROWS.max(MAX_COLS));
                from.offset(dr * far, dc * far)
            })
    }

    pub fn len(&self) -> usize {
        self.cells.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_parsing() {
        assert_eq!(CellValue::parse_input("42"), Some(CellValue::Number(42.0)));
        assert_eq!(CellValue::parse_input("true"), Some(CellValue::Bool(true)));
        assert_eq!(
            CellValue::parse_input("hello"),
            Some(CellValue::Text("hello".into()))
        );
        assert_eq!(CellValue::parse_input("   "), None);
    }

    #[test]
    fn set_and_clear() {
        let mut sheet = Sheet::new();
        let a1 = CellRef::new(0, 0);
        sheet.set_input(a1, "3.5");
        assert_eq!(sheet.get(a1), Some(&CellValue::Number(3.5)));
        assert_eq!(sheet.input(a1), Some("3.5"));
        sheet.set_input(a1, "");
        assert!(sheet.is_empty());
    }

    #[test]
    fn keeps_raw_input() {
        let mut sheet = Sheet::new();
        let a1 = CellRef::new(0, 0);
        sheet.set_input(a1, "3.50");
        assert_eq!(sheet.input(a1), Some("3.50"));
        assert_eq!(sheet.get(a1), Some(&CellValue::Number(3.5)));
    }

    #[test]
    fn clear_range_only_touches_range() {
        let mut sheet = Sheet::new();
        for r in ["A1", "B2", "C3"] {
            sheet.set_input(r.parse().unwrap(), "x");
        }
        let range = CellRange::new("A1".parse().unwrap(), "B2".parse().unwrap());
        assert_eq!(sheet.values_in(range).count(), 2);
        sheet.clear_range(range);
        assert_eq!(sheet.len(), 1);
        assert!(sheet.is_occupied("C3".parse().unwrap()));
    }

    #[test]
    fn data_edge_jumps() {
        // Column A: rows 1-3 filled, gap, row 7 filled.
        let mut sheet = Sheet::new();
        for r in ["A1", "A2", "A3", "A7"] {
            sheet.set_input(r.parse().unwrap(), "x");
        }
        let at = |s: &str| s.parse::<CellRef>().unwrap();
        // Inside a run: go to its end.
        assert_eq!(sheet.jump(at("A1"), Direction::Down), at("A3"));
        // At the end of a run: go to the next filled cell.
        assert_eq!(sheet.jump(at("A3"), Direction::Down), at("A7"));
        // Nothing beyond: go to the sheet edge.
        assert_eq!(
            sheet.jump(at("A7"), Direction::Down),
            CellRef::new(MAX_ROWS - 1, 0)
        );
        assert_eq!(sheet.jump(at("A7"), Direction::Up), at("A3"));
        assert_eq!(sheet.jump(at("A1"), Direction::Up), at("A1"));
        // Empty cell on an empty row: go to the right edge.
        assert_eq!(
            sheet.jump(at("C5"), Direction::Right),
            CellRef::new(4, MAX_COLS - 1)
        );
        assert_eq!(sheet.jump(at("C2"), Direction::Left), at("A2"));
    }
}
