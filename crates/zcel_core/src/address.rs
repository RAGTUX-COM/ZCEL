use std::fmt;
use std::str::FromStr;

/// Number of rows in a sheet (rows `1..=1_048_576`).
pub const MAX_ROWS: u32 = 1 << 20;
/// Number of columns in a sheet (columns `A..=XFD`).
pub const MAX_COLS: u32 = 1 << 14;

/// One of the four grid directions, used for navigation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

impl Direction {
    /// The `(row, col)` delta of a single step in this direction.
    pub const fn delta(self) -> (i64, i64) {
        match self {
            Self::Up => (-1, 0),
            Self::Down => (1, 0),
            Self::Left => (0, -1),
            Self::Right => (0, 1),
        }
    }
}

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

    /// Moves by `(rows, cols)`, clamping to the sheet bounds.
    pub fn offset(self, rows: i64, cols: i64) -> Self {
        let clamp =
            |v: u32, d: i64, max: u32| (i64::from(v) + d).clamp(0, i64::from(max) - 1) as u32;
        Self::new(
            clamp(self.row, rows, MAX_ROWS),
            clamp(self.col, cols, MAX_COLS),
        )
    }

    /// The cell with rows and columns changed over round `origin`, which
    /// stays. May lie past the sheet's last column.
    pub fn transposed(self, origin: Self) -> Self {
        Self::new(
            origin.row + (self.col - origin.col),
            origin.col + (self.row - origin.row),
        )
    }

    /// The neighbouring cell in `dir`, or `None` at the sheet edge.
    pub fn step(self, dir: Direction) -> Option<Self> {
        let (dr, dc) = dir.delta();
        let next = self.offset(dr, dc);
        (next != self).then_some(next)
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

/// The zero-based index of a column from its letters (`A` → `0`, `aa` →
/// `26`), or `None` past `XFD` or for anything but letters.
pub(crate) fn parse_column_name(letters: &str) -> Option<u32> {
    if letters.is_empty() || !letters.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let mut col: u32 = 0;
    for c in letters.bytes() {
        let digit = u32::from(c.to_ascii_uppercase() - b'A' + 1);
        col = col.checked_mul(26)?.checked_add(digit)?;
    }
    (col <= MAX_COLS).then(|| col - 1)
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

        let col = parse_column_name(letters).ok_or_else(err)?;
        let row: u32 = digits.parse().map_err(|_| err())?;
        if row == 0 || row > MAX_ROWS {
            return Err(err());
        }
        Ok(CellRef::new(row - 1, col))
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
    fn offset_clamps_to_sheet() {
        let a1 = CellRef::new(0, 0);
        assert_eq!(a1.offset(-5, -5), a1);
        assert_eq!(a1.offset(3, 2), CellRef::new(3, 2));
        assert_eq!(
            a1.offset(i64::from(MAX_ROWS) * 2, i64::from(MAX_COLS) * 2),
            CellRef::new(MAX_ROWS - 1, MAX_COLS - 1)
        );
        assert_eq!(a1.step(Direction::Up), None);
        assert_eq!(a1.step(Direction::Right), Some(CellRef::new(0, 1)));
    }

    #[test]
    fn rejects_invalid() {
        for s in ["", "A", "1", "A0", "1A", "A-1", "A1B", "XFE1", "A1048577"] {
            assert!(s.parse::<CellRef>().is_err(), "{s:?} should be rejected");
        }
    }
}
