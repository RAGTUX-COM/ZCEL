//! Sheet and workbook protection, as spreadsheet files keep it: whether a
//! sheet is protected and what it still allows, the ranges that stay
//! editable, the workbook's locked structure, and the password hashes
//! both are kept under (Excel's old 16-bit hash, or a salted hash spun
//! many times). The book stores and checks them; refusing edits is the
//! grid's job, which asks [`Book::cell_locked`].

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use sha2::Digest;

use super::Book;
use crate::{CellRange, CellRef, LineEdit, MAX_COLS, MAX_ROWS, SheetId};

/// A password as a file stores it: never the password itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasswordHash {
    /// Excel's old 16-bit hash, as four hex digits (`CC1A`).
    Legacy(String),
    /// A salted hash spun `spin_count` times, base64 as written.
    Modern {
        algorithm: String,
        hash: String,
        salt: String,
        spin_count: u32,
    },
}

/// How many times new passwords are spun, as Excel does.
pub const SPIN_COUNT: u32 = 100_000;

impl PasswordHash {
    /// The hash Excel's newer versions store for `password`: SHA-512
    /// with a fresh salt, spun [`SPIN_COUNT`] times.
    pub fn new(password: &str) -> Self {
        let mut salt = [0u8; 16];
        if getrandom::getrandom(&mut salt).is_err() {
            // No randomness to be had: a salt from the clock still differs
            // from file to file.
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            salt.copy_from_slice(&now.to_le_bytes());
        }
        let hash = spun_hash("SHA-512", &salt, password, SPIN_COUNT).expect("SHA-512 is known");
        Self::Modern {
            algorithm: "SHA-512".to_owned(),
            hash: STANDARD.encode(hash),
            salt: STANDARD.encode(salt),
            spin_count: SPIN_COUNT,
        }
    }

    /// Excel's old 16-bit hash of `password`.
    pub fn legacy(password: &str) -> Self {
        Self::Legacy(format!("{:04X}", legacy_hash(password)))
    }

    /// Whether `password` is the one hashed. `None` when the hash uses an
    /// algorithm zcel cannot compute.
    pub fn verify(&self, password: &str) -> Option<bool> {
        match self {
            Self::Legacy(hex) => {
                let stored = u16::from_str_radix(hex.trim(), 16).ok()?;
                Some(stored == legacy_hash(password))
            }
            Self::Modern {
                algorithm,
                hash,
                salt,
                spin_count,
            } => {
                let salt = STANDARD.decode(salt.trim()).ok()?;
                let stored = STANDARD.decode(hash.trim()).ok()?;
                let computed = spun_hash(algorithm, &salt, password, *spin_count)?;
                Some(computed == stored)
            }
        }
    }
}

/// Excel's 16-bit password hash (the `password` attribute of files).
fn legacy_hash(password: &str) -> u16 {
    let bytes: Vec<u16> = password.chars().map(|c| (c as u32 & 0xff) as u16).collect();
    let mut hash: u16 = 0;
    for &b in bytes.iter().rev() {
        hash = ((hash >> 14) & 0x01) | ((hash << 1) & 0x7fff);
        hash ^= b;
    }
    hash = ((hash >> 14) & 0x01) | ((hash << 1) & 0x7fff);
    hash ^= bytes.len() as u16;
    hash ^ 0xCE4B
}

/// `algorithm` of the salt and the password (UTF-16LE), then of the hash
/// and each iteration's number, `spin` times, as files spin passwords.
fn spun_hash(algorithm: &str, salt: &[u8], password: &str, spin: u32) -> Option<Vec<u8>> {
    let utf16: Vec<u8> = password.encode_utf16().flat_map(u16::to_le_bytes).collect();
    fn run<D: Digest>(salt: &[u8], utf16: &[u8], spin: u32) -> Vec<u8> {
        let mut hash = D::new().chain_update(salt).chain_update(utf16).finalize();
        for i in 0..spin {
            hash = D::new()
                .chain_update(&hash)
                .chain_update(i.to_le_bytes())
                .finalize();
        }
        hash.to_vec()
    }
    Some(match algorithm.to_ascii_uppercase().as_str() {
        "SHA-512" | "SHA512" => run::<sha2::Sha512>(salt, &utf16, spin),
        "SHA-384" | "SHA384" => run::<sha2::Sha384>(salt, &utf16, spin),
        "SHA-256" | "SHA256" => run::<sha2::Sha256>(salt, &utf16, spin),
        "MD5" => run::<md5::Md5>(salt, &utf16, spin),
        _ => return None,
    })
}

/// The first cell of the block `lo..=hi` (in (major, minor) order, each
/// line of the block running from `lo.1` to `hi.1`) after `p`, or its
/// first cell when `p` is `None`.
fn after(p: Option<(u32, u32)>, lo: (u32, u32), hi: (u32, u32)) -> Option<(u32, u32)> {
    let Some((a, b)) = p else {
        return Some(lo);
    };
    if a < lo.0 {
        Some(lo)
    } else if a > hi.0 {
        None
    } else if b < lo.1 {
        Some((a, lo.1))
    } else if b < hi.1 {
        Some((a, b + 1))
    } else if a < hi.0 {
        Some((a + 1, lo.1))
    } else {
        None
    }
}

/// The last cell of the block `lo..=hi` before `p` (see [`after`]).
fn before(p: Option<(u32, u32)>, lo: (u32, u32), hi: (u32, u32)) -> Option<(u32, u32)> {
    let Some((a, b)) = p else {
        return Some(hi);
    };
    if a > hi.0 {
        Some(hi)
    } else if a < lo.0 {
        None
    } else if b > hi.1 {
        Some((a, hi.1))
    } else if b > lo.1 {
        Some((a, b - 1))
    } else if a > lo.0 {
        Some((a - 1, hi.1))
    } else {
        None
    }
}

/// A sheet's protection: whether it is on, its password, and what may
/// still be done to the locked cells and the sheet (Excel's "Allow all
/// users of this worksheet to" list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetProtection {
    /// Protection is on. A file may keep a password and settings with
    /// protection off.
    pub on: bool,
    pub password: Option<PasswordHash>,
    pub select_locked_cells: bool,
    pub select_unlocked_cells: bool,
    pub format_cells: bool,
    pub format_columns: bool,
    pub format_rows: bool,
    pub insert_columns: bool,
    pub insert_rows: bool,
    pub insert_hyperlinks: bool,
    pub delete_columns: bool,
    pub delete_rows: bool,
    pub sort: bool,
    pub auto_filter: bool,
    pub pivot_tables: bool,
    pub edit_objects: bool,
    pub edit_scenarios: bool,
}

impl Default for SheetProtection {
    /// What Excel's Protect Sheet offers ticked: selecting cells, and
    /// nothing else.
    fn default() -> Self {
        Self {
            on: true,
            password: None,
            select_locked_cells: true,
            select_unlocked_cells: true,
            format_cells: false,
            format_columns: false,
            format_rows: false,
            insert_columns: false,
            insert_rows: false,
            insert_hyperlinks: false,
            delete_columns: false,
            delete_rows: false,
            sort: false,
            auto_filter: false,
            pivot_tables: false,
            edit_objects: false,
            edit_scenarios: false,
        }
    }
}

/// A range users may edit on a protected sheet (Excel's "Allow Users to
/// Edit Ranges"), with a password or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectedRange {
    pub name: String,
    pub ranges: Vec<CellRange>,
    pub password: Option<PasswordHash>,
    /// Attributes zcel does not model (`securityDescriptor`), as written.
    pub file_extras: Vec<(String, String)>,
    /// Its password was given in this session, so its cells can be
    /// changed until the sheet is protected again. Never saved.
    pub unlocked: bool,
}

impl ProtectedRange {
    /// Whether its cells may be changed on a protected sheet: it has no
    /// password, or the password was given.
    pub fn open(&self) -> bool {
        self.password.is_none() || self.unlocked
    }

    pub fn contains(&self, at: CellRef) -> bool {
        self.ranges.iter().any(|r| r.contains(at))
    }

    /// The range after rows or columns are inserted or deleted, as Excel
    /// moves it: inserting at a range's first line moves it, inserting
    /// inside it or on the line just after it grows it, and deleting
    /// shrinks it. `None` when all of it is deleted.
    pub fn after(&self, edit: &LineEdit) -> Option<Self> {
        let ranges: Vec<CellRange> = self
            .ranges
            .iter()
            .filter_map(|r| {
                let (lo, hi) = (edit.axis.of(r.start), edit.axis.of(r.end));
                if edit.insert && lo < edit.start && hi.checked_add(1) == Some(edit.start) {
                    let last = edit.axis.size() - 1;
                    let hi = hi.saturating_add(edit.count).min(last);
                    return Some(CellRange {
                        start: r.start,
                        end: edit.axis.with(r.end, hi),
                    });
                }
                edit.map_range(*r)
            })
            .collect();
        (!ranges.is_empty()).then(|| Self {
            ranges,
            ..self.clone()
        })
    }
}

/// The workbook's protection: its structure (sheets cannot be added,
/// deleted, renamed, moved, hidden or shown) and its windows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkbookProtection {
    pub structure: bool,
    pub windows: bool,
    pub password: Option<PasswordHash>,
}

impl Book {
    /// A sheet's protection, whether on or not, as stored.
    pub fn sheet_protection(&self, sheet: SheetId) -> Option<&SheetProtection> {
        self.grid(sheet)?.protection.as_ref()
    }

    /// A sheet's protection when it is on.
    pub fn active_protection(&self, sheet: SheetId) -> Option<&SheetProtection> {
        self.sheet_protection(sheet).filter(|p| p.on)
    }

    /// Sets a sheet's protection. Ranges unlocked with their password
    /// lock again, as they do in Excel when a sheet is protected anew.
    pub fn set_sheet_protection(&mut self, sheet: SheetId, protection: Option<SheetProtection>) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.protection = protection;
            for r in &mut grid.protected_ranges {
                r.unlocked = false;
            }
        }
    }

    pub fn protected_ranges(&self, sheet: SheetId) -> &[ProtectedRange] {
        self.grid(sheet).map_or(&[], |g| &g.protected_ranges)
    }

    pub fn set_protected_ranges(&mut self, sheet: SheetId, ranges: Vec<ProtectedRange>) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.protected_ranges = ranges;
        }
    }

    pub fn workbook_protection(&self) -> Option<&WorkbookProtection> {
        self.workbook_protection.as_ref()
    }

    pub fn set_workbook_protection(&mut self, protection: Option<WorkbookProtection>) {
        self.workbook_protection = protection;
    }

    /// Whether the workbook's structure is locked.
    pub fn structure_locked(&self) -> bool {
        self.workbook_protection
            .as_ref()
            .is_some_and(|p| p.structure)
    }

    /// Whether `at` cannot be changed: its sheet is protected, the cell is
    /// locked (as cells are unless formatted otherwise), and no editable
    /// range covers it that has no password or was unlocked with its own.
    pub fn cell_locked(&self, sheet: SheetId, at: CellRef) -> bool {
        self.active_protection(sheet).is_some()
            && !self.style_at(sheet, at).unlocked
            && !self
                .protected_ranges(sheet)
                .iter()
                .any(|r| r.open() && r.contains(at))
    }

    /// The name of the editable range whose password would let `at` be
    /// changed, when `at` is locked and one covers it.
    pub fn range_to_unlock(&self, sheet: SheetId, at: CellRef) -> Option<&str> {
        if !self.cell_locked(sheet, at) {
            return None;
        }
        self.protected_ranges(sheet)
            .iter()
            .find(|r| r.contains(at))
            .map(|r| r.name.as_str())
    }

    /// Unlocks, until the sheet is protected again, every editable range
    /// of `sheet` that `password` opens (Excel takes a password for all
    /// the sheet's ranges that share it). Returns how many it unlocked,
    /// or `None` when none and some range's hash cannot be checked.
    pub fn unlock_ranges(&mut self, sheet: SheetId, password: &str) -> Option<usize> {
        let Some(grid) = self.grid_mut(sheet) else {
            return Some(0);
        };
        let (mut opened, mut unknown) = (0, false);
        for r in grid.protected_ranges.iter_mut().filter(|r| !r.open()) {
            match r.password.as_ref().and_then(|h| h.verify(password)) {
                Some(true) => {
                    r.unlocked = true;
                    opened += 1;
                }
                Some(false) => {}
                None => unknown = true,
            }
        }
        (opened > 0 || !unknown).then_some(opened)
    }

    /// The next cell formatted as unlocked after `from`, or before it
    /// when not `forward`, reading the sheet a row at a time (`by_rows`,
    /// as Tab and Left and Right go) or a column at a time (as Enter and
    /// Up and Down go), and wrapping round the sheet's ends. `None` when
    /// no other cell is unlocked. This is how Excel moves when only
    /// unlocked cells may be selected.
    pub fn next_unlocked(
        &self,
        sheet: SheetId,
        from: CellRef,
        forward: bool,
        by_rows: bool,
    ) -> Option<CellRef> {
        let grid = self.grid(sheet)?;
        // Every unlocked cell is in one of these, though a later layer
        // may lock some of their cells again.
        let mut rects: Vec<CellRange> = Vec::new();
        rects.extend(
            grid.cell_styles
                .iter()
                .filter(|(_, s)| s.unlocked)
                .map(|(at, _)| CellRange::single(*at)),
        );
        rects.extend(
            grid.row_styles
                .iter()
                .filter(|(_, s)| s.unlocked)
                .map(|(r, _)| CellRange::new(CellRef::new(*r, 0), CellRef::new(*r, MAX_COLS - 1))),
        );
        rects.extend(
            grid.col_styles
                .iter()
                .filter(|(_, s)| s.unlocked)
                .map(|(c, _)| CellRange::new(CellRef::new(0, *c), CellRef::new(MAX_ROWS - 1, *c))),
        );
        rects.extend(
            grid.styles
                .iter()
                .filter(|(_, p)| p.unlocked == Some(true))
                .map(|(r, _)| *r),
        );
        // Work in (major, minor) pairs: (row, col) by rows, else (col, row).
        let key = |at: CellRef| {
            if by_rows {
                (at.row, at.col)
            } else {
                (at.col, at.row)
            }
        };
        let cell = |(a, b): (u32, u32)| {
            if by_rows {
                CellRef::new(a, b)
            } else {
                CellRef::new(b, a)
            }
        };
        let spans: Vec<((u32, u32), (u32, u32))> =
            rects.iter().map(|r| (key(r.start), key(r.end))).collect();
        let step = |p: Option<(u32, u32)>| -> Option<(u32, u32)> {
            let near = spans.iter().filter_map(|&(lo, hi)| {
                if forward {
                    after(p, lo, hi)
                } else {
                    before(p, lo, hi)
                }
            });
            if forward { near.min() } else { near.max() }
        };
        let start = key(from);
        let mut p = Some(start);
        let mut wrapped = false;
        // A layer may lock many cells of a larger unlocked one; give up
        // rather than walk them all.
        for _ in 0..100_000 {
            match step(p) {
                Some(next) => {
                    if wrapped
                        && (if forward {
                            next >= start
                        } else {
                            next <= start
                        })
                    {
                        return None;
                    }
                    if self.style_at(sheet, cell(next)).unlocked {
                        return Some(cell(next));
                    }
                    p = Some(next);
                }
                None if wrapped => return None,
                None => {
                    wrapped = true;
                    p = None;
                }
            }
        }
        None
    }

    /// The first locked cell of `range`, looking only where something
    /// could be: the cells that hold something and the cell styles,
    /// unless the range is small.
    pub fn first_locked_in(&self, sheet: SheetId, range: CellRange) -> Option<CellRef> {
        self.active_protection(sheet)?;
        let area = u64::from(range.rows()) * u64::from(range.cols());
        if area <= 1 << 16 {
            for row in range.start.row..=range.end.row {
                for col in range.start.col..=range.end.col {
                    let at = CellRef::new(row, col);
                    if self.cell_locked(sheet, at) {
                        return Some(at);
                    }
                }
            }
            return None;
        }
        // A large range is all locked unless every cell in it is unlocked,
        // which only a style over the whole of it can say.
        let corner = range.start;
        self.cell_locked(sheet, corner)
            .then_some(corner)
            .or_else(|| {
                self.inputs_in(sheet, range)
                    .into_iter()
                    .map(|(at, _)| at)
                    .find(|at| self.cell_locked(sheet, *at))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Axis, CellStyle, StylePatch};

    #[test]
    fn legacy_hashes_match_excels() {
        // Hashes Excel (and openpyxl) store for these passwords.
        assert_eq!(
            PasswordHash::legacy("test"),
            PasswordHash::Legacy("CBEB".into())
        );
        assert_eq!(
            PasswordHash::legacy("secret"),
            PasswordHash::Legacy("DAA7".into())
        );
        assert_eq!(PasswordHash::legacy("test").verify("test"), Some(true));
        assert_eq!(PasswordHash::legacy("test").verify("Test"), Some(false));
    }

    #[test]
    fn spun_hashes_verify_and_unknown_algorithms_say_so() {
        let quick = |password: &str| {
            let salt = [7u8; 16];
            PasswordHash::Modern {
                algorithm: "SHA-512".into(),
                hash: STANDARD.encode(spun_hash("SHA-512", &salt, password, 10).unwrap()),
                salt: STANDARD.encode(salt),
                spin_count: 10,
            }
        };
        assert_eq!(quick("pass").verify("pass"), Some(true));
        assert_eq!(quick("pass").verify("pas"), Some(false));
        let odd = PasswordHash::Modern {
            algorithm: "WHIRLPOOL".into(),
            hash: String::new(),
            salt: String::new(),
            spin_count: 1,
        };
        assert_eq!(odd.verify("x"), None);
    }

    #[test]
    fn locked_cells_are_the_unformatted_ones_outside_open_ranges() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let at = |c: &str| c.parse::<CellRef>().unwrap();
        assert!(!book.cell_locked(s, at("A1")), "not protected");
        book.set_sheet_protection(s, Some(SheetProtection::default()));
        assert!(book.cell_locked(s, at("A1")));
        book.set_style(
            s,
            CellRange::single(at("B2")),
            StylePatch {
                unlocked: Some(true),
                ..StylePatch::default()
            },
        );
        assert!(!book.cell_locked(s, at("B2")));
        book.set_protected_ranges(
            s,
            vec![ProtectedRange {
                name: "Open".into(),
                ranges: vec![CellRange::new(at("D1"), at("D9"))],
                password: None,
                file_extras: Vec::new(),
                unlocked: false,
            }],
        );
        assert!(!book.cell_locked(s, at("D5")));
        assert_eq!(
            book.first_locked_in(s, CellRange::new(at("B2"), at("C2"))),
            Some(at("C2"))
        );
    }

    fn at(c: &str) -> CellRef {
        c.parse().unwrap()
    }

    fn unlock(book: &mut Book, s: SheetId, cells: &[&str]) {
        for c in cells {
            book.set_style(
                s,
                CellRange::single(at(c)),
                StylePatch {
                    unlocked: Some(true),
                    ..StylePatch::default()
                },
            );
        }
    }

    #[test]
    fn the_next_unlocked_cell_goes_as_excels_tab_and_enter_do() {
        // As Excel 365 moved over these with only unlocked cells
        // selectable: a row at a time for Tab, Left and Right, a column
        // at a time for Enter, Up and Down, round the sheet's ends.
        let mut book = Book::new();
        let s = book.first_sheet();
        unlock(&mut book, s, &["B2", "D2", "E3", "B4", "C5", "B8"]);
        let walk = |from: &str, forward: bool, by_rows: bool, n: usize| {
            let mut at_ = at(from);
            (0..n)
                .map(|_| {
                    at_ = book.next_unlocked(s, at_, forward, by_rows).unwrap();
                    at_.to_string()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            walk("B2", true, true, 6),
            ["D2", "E3", "B4", "C5", "B8", "B2"]
        );
        assert_eq!(
            walk("C5", true, false, 7),
            ["D2", "E3", "B2", "B4", "B8", "C5", "D2"]
        );
        assert_eq!(walk("D2", false, false, 1), ["C5"]);
        assert_eq!(walk("B2", false, true, 2), ["B8", "C5"]);
        // A locked cell inside an unlocked block is passed over, and a
        // lone unlocked cell has nowhere to go.
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_style(
            s,
            CellRange::new(at("A1"), at("C1")),
            StylePatch {
                unlocked: Some(true),
                ..StylePatch::default()
            },
        );
        book.set_style(
            s,
            CellRange::single(at("B1")),
            StylePatch {
                unlocked: Some(false),
                ..StylePatch::default()
            },
        );
        assert_eq!(book.next_unlocked(s, at("A1"), true, true), Some(at("C1")));
        assert_eq!(book.next_unlocked(s, at("C1"), true, true), Some(at("A1")));
        let mut lone = Book::new();
        let s = lone.first_sheet();
        unlock(&mut lone, s, &["F6"]);
        assert_eq!(lone.next_unlocked(s, at("F6"), true, false), None);
        assert_eq!(lone.next_unlocked(s, at("A1"), true, false), Some(at("F6")));
        // Whole unlocked columns, as files keep them.
        lone.set_col_style(
            s,
            3,
            Some(CellStyle {
                unlocked: true,
                ..CellStyle::default()
            }),
        );
        assert_eq!(lone.next_unlocked(s, at("D7"), true, false), Some(at("D8")));
        assert_eq!(lone.next_unlocked(s, at("A7"), true, true), Some(at("D7")));
    }

    fn range(name: &str, cells: &str, password: Option<&str>) -> ProtectedRange {
        ProtectedRange {
            name: name.into(),
            ranges: cells
                .split(',')
                .map(|c| match c.split_once(':') {
                    Some((a, b)) => CellRange::new(at(a), at(b)),
                    None => CellRange::single(at(c)),
                })
                .collect(),
            password: password.map(PasswordHash::legacy),
            file_extras: Vec::new(),
            unlocked: false,
        }
    }

    #[test]
    fn ranges_move_with_lines_as_excels_do() {
        // What Excel 365 made of these ranges after each edit.
        let ranges = [
            range("Box", "B3:D6", None),
            range("Two", "B3:B4,F8:G9", None),
            range("Row", "A5:XFD5", None),
            range("Pw", "H2", None),
        ];
        let after = |edit: LineEdit| {
            ranges
                .iter()
                .map(|r| match r.after(&edit) {
                    Some(r) => r
                        .ranges
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(","),
                    None => "-".to_owned(),
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        let rows = Axis::Rows;
        let cols = Axis::Cols;
        assert_eq!(
            after(LineEdit::insert(rows, 3, 2)),
            "B3:D8 B3:B6,F10:G11 7:7 H2"
        );
        assert_eq!(
            after(LineEdit::insert(rows, 0, 2)),
            "B5:D8 B5:B6,F10:G11 7:7 H4"
        );
        assert_eq!(
            after(LineEdit::insert(rows, 2, 1)),
            "B4:D7 B4:B5,F9:G10 6:6 H2:H3"
        );
        assert_eq!(
            after(LineEdit::insert(rows, 6, 1)),
            "B3:D7 B3:B4,F9:G10 5:5 H2"
        );
        assert_eq!(after(LineEdit::delete(rows, 3, 2)), "B3:D4 B3,F6:G7 - H2");
        assert_eq!(after(LineEdit::delete(rows, 1, 6)), "- F2:G3 - -");
        assert_eq!(
            after(LineEdit::delete(rows, 4, 1)),
            "B3:D5 B3:B4,F7:G8 - H2"
        );
        assert_eq!(
            after(LineEdit::insert(cols, 2, 1)),
            "B3:E6 B3:C4,G8:H9 5:5 I2"
        );
        assert_eq!(after(LineEdit::delete(cols, 1, 3)), "- C8:D9 5:5 E2");
        assert_eq!(
            after(LineEdit::delete(cols, 7, 1)),
            "B3:D6 B3:B4,F8:G9 5:5 -"
        );
    }

    #[test]
    fn a_password_unlocks_every_range_it_opens_until_protected_again() {
        let mut book = Book::new();
        let s = book.first_sheet();
        book.set_sheet_protection(s, Some(SheetProtection::default()));
        book.set_protected_ranges(
            s,
            vec![
                range("One", "A1:A3", Some("one")),
                range("Same", "C1:C3", Some("one")),
                range("Two", "E1:E3", Some("two")),
            ],
        );
        assert!(book.cell_locked(s, at("A1")));
        assert_eq!(book.range_to_unlock(s, at("A2")), Some("One"));
        assert_eq!(book.range_to_unlock(s, at("B2")), None);
        assert_eq!(book.unlock_ranges(s, "One"), Some(0));
        assert_eq!(book.unlock_ranges(s, "one"), Some(2));
        assert!(!book.cell_locked(s, at("A1")) && !book.cell_locked(s, at("C3")));
        assert!(book.cell_locked(s, at("E1")));
        assert_eq!(book.range_to_unlock(s, at("A2")), None);
        // Protecting the sheet again locks them again.
        book.set_sheet_protection(s, Some(SheetProtection::default()));
        assert!(book.cell_locked(s, at("A1")));
    }
}
