use std::fmt;
use std::str::FromStr;

/// A zero-based cell coordinate, e.g. `A1` is `CellRef { row: 0, col: 0 }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CellRef {
    pub row: u32,
    pub col: u32,
}

impl CellRef {
    pub const fn new(row: u32, col: u32) -> Self {
        Self { row, col }
    }
}

/// Converts a zero-based column index to its letter name (`0` → `A`, `26` → `AA`).
pub fn column_name(mut col: u32) -> String {
    let mut name = Vec::new();
    loop {
        name.push(b'A' + (col % 26) as u8);
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    name.reverse();
    String::from_utf8(name).expect("column names are ASCII")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseCellRefError(String);

impl fmt::Display for ParseCellRefError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid cell reference: {:?}", self.0)
    }
}

impl std::error::Error for ParseCellRefError {}

impl FromStr for CellRef {
    type Err = ParseCellRefError;

    /// Parses A1-style references, case-insensitively (`"b3"` → row 2, col 1).
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || ParseCellRefError(s.to_owned());
        let split = s.find(|c: char| c.is_ascii_digit()).ok_or_else(err)?;
        let (letters, digits) = s.split_at(split);
        if letters.is_empty() || !letters.chars().all(|c| c.is_ascii_alphabetic()) {
            return Err(err());
        }

        let mut col: u32 = 0;
        for c in letters.bytes() {
            let digit = u32::from(c.to_ascii_uppercase() - b'A' + 1);
            col = col
                .checked_mul(26)
                .and_then(|v| v.checked_add(digit))
                .ok_or_else(err)?;
        }

        let row: u32 = digits.parse().map_err(|_| err())?;
        if row == 0 {
            return Err(err());
        }
        Ok(CellRef::new(row - 1, col - 1))
    }
}

impl fmt::Display for CellRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", column_name(self.col), self.row + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_names() {
        assert_eq!(column_name(0), "A");
        assert_eq!(column_name(25), "Z");
        assert_eq!(column_name(26), "AA");
        assert_eq!(column_name(701), "ZZ");
        assert_eq!(column_name(702), "AAA");
    }

    #[test]
    fn parse_and_display_round_trip() {
        for s in ["A1", "Z99", "AA1", "XFD1048576"] {
            assert_eq!(s.parse::<CellRef>().unwrap().to_string(), s);
        }
        assert_eq!("b3".parse::<CellRef>().unwrap(), CellRef::new(2, 1));
    }

    #[test]
    fn rejects_invalid() {
        for s in ["", "A", "1", "A0", "1A", "A-1", "A1B"] {
            assert!(s.parse::<CellRef>().is_err(), "{s:?} should be rejected");
        }
    }
}
