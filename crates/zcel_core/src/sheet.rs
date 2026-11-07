use std::collections::HashMap;
use std::fmt;

use crate::CellRef;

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

/// A sparse grid of cells. Empty cells take no memory.
#[derive(Debug, Default, Clone)]
pub struct Sheet {
    cells: HashMap<CellRef, CellValue>,
}

impl Sheet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, at: CellRef) -> Option<&CellValue> {
        self.cells.get(&at)
    }

    /// Sets a cell from raw user input; empty input clears the cell.
    pub fn set_input(&mut self, at: CellRef, input: &str) {
        match CellValue::parse_input(input) {
            Some(value) => {
                self.cells.insert(at, value);
            }
            None => {
                self.cells.remove(&at);
            }
        }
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
        sheet.set_input(a1, "");
        assert!(sheet.is_empty());
    }
}
