//! Allow Edit Ranges (Excel's Review > Allow Edit Ranges): the ranges of
//! a sheet that stay editable once it is protected, each with a title,
//! the cells it refers to and a password or none. They are listed,
//! added, changed and deleted only while the sheet is not protected, as
//! in Excel, whose automation refuses each of these on a protected
//! sheet. A password is kept as the spun SHA-512 hash Excel writes.
//!
//! Like protecting a sheet, a change here is not undoable and drops the
//! undo history (see `protection.rs`).

use zcel_core::{CellRange, CellRef, PasswordHash, ProtectedRange, column_name};

use super::GridState;

pub const PROTECTED: &str = "Allow Edit Ranges can't be changed while the sheet is protected. \
                             Unprotect the sheet (Sheet > Unprotect Sheet) first.";
const NO_TITLE: &str = "Type a title for the range.";
const TITLE_TAKEN: &str = "Another range on this sheet already has that title.";
const BAD_CELLS: &str = "Type the cells the range refers to, such as =$A$1:$B$4,$D$2.";

/// What a protected sheet lets be done to one of its editable ranges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeAccess {
    /// No password: anyone may edit its cells once the sheet is protected.
    Open,
    /// Its password is asked for before its cells are changed.
    Locked,
    /// Its password was given since the sheet was protected: its cells
    /// may be changed until the sheet is protected again.
    Unlocked,
}

impl RangeAccess {
    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "No password",
            Self::Locked => "Password",
            Self::Unlocked => "Unlocked",
        }
    }
}

/// One editable range as the dialog lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditRange {
    pub title: String,
    /// The cells, as Excel shows them (`=$B$2:$C$4,$E$1`).
    pub refers_to: String,
    pub access: RangeAccess,
}

/// How a password is changed when a range is modified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewPassword<'a> {
    /// Keep the one it has (or none).
    Keep,
    /// This one; empty takes the password away.
    Set(&'a str),
}

/// `=$B$2:$C$4,$E$1` for `ranges`.
pub fn refers_to(ranges: &[CellRange]) -> String {
    let cell = |at: CellRef| format!("${}${}", column_name(at.col), at.row + 1);
    let parts: Vec<String> = ranges
        .iter()
        .map(|r| {
            if r.is_single() {
                cell(r.start)
            } else {
                format!("{}:{}", cell(r.start), cell(r.end))
            }
        })
        .collect();
    format!("={}", parts.join(","))
}

/// The cells typed into "Refers to cells": references on `sheet` (named
/// or not), absolute or not, separated by commas, with or without `=`.
fn parse_cells(text: &str, sheet: &str) -> Option<Vec<CellRange>> {
    let text = text.trim();
    let text = text.strip_prefix('=').unwrap_or(text);
    let mut ranges = Vec::new();
    for part in text.split(',') {
        let part = part.trim();
        let part = match part.rsplit_once('!') {
            Some((name, rest)) => {
                let name = name.trim_matches('\'').replace("''", "'");
                if !name.eq_ignore_ascii_case(sheet) {
                    return None;
                }
                rest
            }
            None => part,
        };
        let part = part.replace('$', "");
        let (a, b) = part.split_once(':').unwrap_or((&part, &part));
        let (a, b): (CellRef, CellRef) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
        ranges.push(CellRange::new(a, b));
    }
    (!ranges.is_empty()).then_some(ranges)
}

impl GridState {
    /// The current sheet's editable ranges, in the file's order.
    pub fn edit_ranges(&self) -> Vec<EditRange> {
        self.book
            .protected_ranges(self.sheet)
            .iter()
            .map(|r| EditRange {
                title: r.name.clone(),
                refers_to: refers_to(&r.ranges),
                access: match (&r.password, r.unlocked) {
                    (None, _) => RangeAccess::Open,
                    (Some(_), false) => RangeAccess::Locked,
                    (Some(_), true) => RangeAccess::Unlocked,
                },
            })
            .collect()
    }

    /// The title Excel offers a new range: `Range1`, or the first number
    /// no range has.
    pub fn next_range_title(&self) -> String {
        let ranges = self.book.protected_ranges(self.sheet);
        (1..)
            .map(|n| format!("Range{n}"))
            .find(|t| !ranges.iter().any(|r| r.name.eq_ignore_ascii_case(t)))
            .expect("some number is free")
    }

    /// The selection, as a new range's cells are offered.
    pub fn selection_refers_to(&self) -> String {
        self.shown_reference(&refers_to(&self.areas()))
    }

    /// Adds an editable range titled `title` over the cells `cells`
    /// names, under `password` (none when empty).
    pub fn add_edit_range(
        &mut self,
        title: &str,
        cells: &str,
        password: &str,
    ) -> Result<(), &'static str> {
        let (title, ranges) = self.check_range(None, title, cells)?;
        let mut all = self.book.protected_ranges(self.sheet).to_vec();
        all.push(ProtectedRange {
            name: title,
            ranges,
            password: (!password.is_empty()).then(|| PasswordHash::new(password)),
            file_extras: Vec::new(),
            unlocked: false,
        });
        self.set_edit_ranges(all);
        Ok(())
    }

    /// Changes the `index`-th editable range's title, cells and, unless
    /// kept, password.
    pub fn modify_edit_range(
        &mut self,
        index: usize,
        title: &str,
        cells: &str,
        password: NewPassword<'_>,
    ) -> Result<(), &'static str> {
        let (title, ranges) = self.check_range(Some(index), title, cells)?;
        let mut all = self.book.protected_ranges(self.sheet).to_vec();
        let Some(range) = all.get_mut(index) else {
            return Ok(());
        };
        range.name = title;
        range.ranges = ranges;
        if let NewPassword::Set(p) = password {
            range.password = (!p.is_empty()).then(|| PasswordHash::new(p));
            // A new password is asked for afresh.
            range.unlocked = false;
        }
        self.set_edit_ranges(all);
        Ok(())
    }

    /// Deletes the `index`-th editable range.
    pub fn delete_edit_range(&mut self, index: usize) -> Result<(), &'static str> {
        if self.book.active_protection(self.sheet).is_some() {
            return Err(PROTECTED);
        }
        let mut all = self.book.protected_ranges(self.sheet).to_vec();
        if index < all.len() {
            all.remove(index);
            self.set_edit_ranges(all);
        }
        Ok(())
    }

    /// The title and cells of a range being added (`index` `None`) or
    /// changed, or why they cannot be.
    fn check_range(
        &self,
        index: Option<usize>,
        title: &str,
        cells: &str,
    ) -> Result<(String, Vec<CellRange>), &'static str> {
        if self.book.active_protection(self.sheet).is_some() {
            return Err(PROTECTED);
        }
        let title = title.trim();
        if title.is_empty() {
            return Err(NO_TITLE);
        }
        let taken = self
            .book
            .protected_ranges(self.sheet)
            .iter()
            .enumerate()
            .any(|(i, r)| Some(i) != index && r.name.eq_ignore_ascii_case(title));
        if taken {
            return Err(TITLE_TAKEN);
        }
        let ranges = parse_cells(
            &self.typed_reference(cells),
            self.book.sheet_name(self.sheet),
        )
        .ok_or(BAD_CELLS)?;
        Ok((title.to_owned(), ranges))
    }

    fn set_edit_ranges(&mut self, ranges: Vec<ProtectedRange>) {
        if !self.commit() {
            return;
        }
        self.book.set_protected_ranges(self.sheet, ranges);
        self.protection_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::state;
    use super::*;
    use zcel_core::SheetProtection;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    #[test]
    fn ranges_are_added_changed_and_deleted_with_excels_hash() {
        let mut s = state();
        s.select(at("B2"), false);
        s.select(at("C4"), true);
        assert_eq!(s.next_range_title(), "Range1");
        assert_eq!(s.selection_refers_to(), "=$B$2:$C$4");
        s.add_edit_range("Range1", "=$B$2:$C$4", "secret").unwrap();
        s.add_edit_range("Open", "e1:e3, Sheet1!$G$5", "").unwrap();
        assert_eq!(s.next_range_title(), "Range2");
        let listed = s.edit_ranges();
        assert_eq!(listed[0].refers_to, "=$B$2:$C$4");
        assert_eq!(listed[0].access, RangeAccess::Locked);
        assert_eq!(listed[1].refers_to, "=$E$1:$E$3,$G$5");
        assert_eq!(listed[1].access, RangeAccess::Open);
        let ranges = s.book.protected_ranges(s.sheet);
        let PasswordHash::Modern {
            algorithm,
            spin_count,
            ..
        } = ranges[0].password.clone().unwrap()
        else {
            panic!("Excel's kind of hash");
        };
        assert_eq!((algorithm.as_str(), spin_count), ("SHA-512", 100_000));
        assert_eq!(
            ranges[0].password.as_ref().unwrap().verify("secret"),
            Some(true)
        );

        // Excel refuses a title already taken, or none.
        assert_eq!(s.add_edit_range("range1", "A1", ""), Err(TITLE_TAKEN));
        assert_eq!(s.add_edit_range(" ", "A1", ""), Err(NO_TITLE));
        assert_eq!(s.add_edit_range("X", "Other!A1", ""), Err(BAD_CELLS));

        s.modify_edit_range(1, "Renamed", "E1:E4", NewPassword::Keep)
            .unwrap();
        assert_eq!(s.edit_ranges()[1].title, "Renamed");
        assert_eq!(s.edit_ranges()[1].refers_to, "=$E$1:$E$4");
        s.modify_edit_range(0, "Range1", "B2:C4", NewPassword::Set(""))
            .unwrap();
        assert_eq!(s.edit_ranges()[0].access, RangeAccess::Open);
        s.delete_edit_range(0).unwrap();
        assert_eq!(s.edit_ranges().len(), 1);
    }

    #[test]
    fn a_protected_sheet_lists_its_ranges_and_which_are_unlocked_but_refuses_changes() {
        let mut s = state();
        s.add_edit_range("Mine", "A1:A3", "pw").unwrap();
        s.add_edit_range("Theirs", "C1", "other").unwrap();
        s.protect_sheet(SheetProtection::default(), "");
        assert_eq!(s.add_edit_range("New", "D1", ""), Err(PROTECTED));
        assert_eq!(s.delete_edit_range(0), Err(PROTECTED));
        assert_eq!(
            s.modify_edit_range(0, "Mine", "A1", NewPassword::Keep),
            Err(PROTECTED)
        );
        assert_eq!(s.book.unlock_ranges(s.sheet, "pw"), Some(1));
        let access: Vec<RangeAccess> = s.edit_ranges().iter().map(|r| r.access).collect();
        assert_eq!(access, [RangeAccess::Unlocked, RangeAccess::Locked]);
        // Protected anew, the range locks again.
        s.unprotect_sheet("").unwrap();
        s.protect_sheet(SheetProtection::default(), "");
        assert_eq!(s.edit_ranges()[0].access, RangeAccess::Locked);
    }
}
