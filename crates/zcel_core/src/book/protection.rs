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
use crate::{CellRange, CellRef, SheetId};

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

    pub fn set_sheet_protection(&mut self, sheet: SheetId, protection: Option<SheetProtection>) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.protection = protection;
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
    /// range without a password covers it.
    pub fn cell_locked(&self, sheet: SheetId, at: CellRef) -> bool {
        self.active_protection(sheet).is_some()
            && !self.style_at(sheet, at).unlocked
            && !self
                .protected_ranges(sheet)
                .iter()
                .any(|r| r.password.is_none() && r.ranges.iter().any(|g| g.contains(at)))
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
    use crate::StylePatch;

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
            }],
        );
        assert!(!book.cell_locked(s, at("D5")));
        assert_eq!(
            book.first_locked_in(s, CellRange::new(at("B2"), at("C2"))),
            Some(at("C2"))
        );
    }
}
