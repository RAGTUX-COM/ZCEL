//! Compares what zcel computes for a file with the values the file holds.
//! Excel (or whatever wrote the file) saved a value for every cell, so a
//! file saved by Excel is thousands of Excel-computed assertions about
//! zcel's results; this module checks them.

use std::path::Path;

use calamine::{Data, Reader};
use zcel_core::{Book, CellRef, CellValue, SheetId};

use crate::{Error, cell_at, data_to_input, error_name};

/// How far apart two numbers may be and still count as the same result:
/// relative to the larger magnitude, and never tighter than this in
/// absolute terms (sums are done in a different order than Excel's).
pub const TOLERANCE: f64 = 1e-9;

/// The file, which calamine clones as it finds out the format.
type File = std::io::Cursor<std::sync::Arc<[u8]>>;

/// A cell whose value in zcel differs from the one saved in the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Mismatch {
    pub sheet: String,
    pub at: CellRef,
    /// The formula in the cell, without `=`, when it has one of its own.
    pub formula: Option<String>,
    /// What the file holds; `None` when the file has an empty cell.
    pub cached: Option<CellValue>,
    /// What zcel computes; `None` for an empty cell.
    pub computed: Option<CellValue>,
}

impl std::fmt::Display for Mismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let show = |v: &Option<CellValue>| match v {
            Some(CellValue::Text(s)) => format!("{s:?}"),
            Some(v) => v.to_string(),
            None => "(empty)".to_owned(),
        };
        write!(
            f,
            "{}!{}: file has {}, zcel has {}",
            self.sheet,
            self.at,
            show(&self.cached),
            show(&self.computed)
        )?;
        if let Some(formula) = &self.formula {
            write!(f, "  ={formula}")?;
        }
        Ok(())
    }
}

/// The outcome of comparing one file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Comparison {
    /// Cells the file holds a value for.
    pub compared: usize,
    /// Of those, formula cells.
    pub formulas: usize,
    pub mismatches: Vec<Mismatch>,
}

impl Comparison {
    pub fn is_clean(&self) -> bool {
        self.mismatches.is_empty()
    }
}

/// Loads `path`, recalculates it as loading does, and compares every
/// cell's value with the one saved in the file. Cells holding a volatile
/// formula (NOW, TODAY, RAND, RANDBETWEEN, RANDARRAY) are skipped, as
/// are the cells they spill into.
pub fn compare_cached(path: &Path) -> Result<Comparison, Error> {
    let book = crate::load(path)?.book;
    compare_with(path, &book)
}

/// Compares `book`, loaded from `path`, with the values saved in `path`.
pub fn compare_with(path: &Path, book: &Book) -> Result<Comparison, Error> {
    let mut bytes = std::fs::read(path)?;
    // An .xls file is compared as the package zcel makes of it: calamine's
    // reader of them panics on some.
    if bytes.starts_with(&crate::encryption::COMPOUND_FILE) {
        let package = crate::binary::convert(&bytes)?;
        bytes = package
            .ok_or_else(|| Error::Corrupt("it holds no workbook".into()))?
            .bytes;
    }
    let mut workbook = calamine::open_workbook_auto_from_rs(File::new(bytes.into()))?;
    let error_metadata = crate::metadata::read_error_metadata(path);
    let mut out = Comparison::default();
    for name in workbook.sheet_names() {
        let Some(sheet) = book.sheet_by_name(&name) else {
            continue;
        };
        let mut cached = cached_values(&mut workbook, path, &name)?;
        if let Some(errors) = error_metadata.get(&name) {
            for (at, value) in &mut cached {
                if *value == CellValue::Error(zcel_core::CellError::Value)
                    && let Some(e) = errors.get(at)
                {
                    *value = CellValue::Error(*e);
                }
            }
        }
        let formulas = formula_texts(&mut workbook, &name)?;
        let volatile: Vec<CellRef> = formulas
            .iter()
            .filter(|(_, f)| is_volatile(f))
            .map(|(at, _)| *at)
            .collect();
        for (at, value) in cached {
            // calamine gives the cells an array spills into its formula too;
            // only the cell holding it counts as a formula cell.
            let spilled_into = book
                .spill_range(sheet, at)
                .is_some_and(|area| area.start != at);
            let formula = formulas
                .iter()
                .find(|(cell, _)| *cell == at && !spilled_into)
                .map(|(_, f)| f.clone());
            if skip(book, sheet, at, &volatile) {
                continue;
            }
            out.compared += 1;
            if formula.is_some() {
                out.formulas += 1;
            }
            let computed = book.get(sheet, at).cloned();
            if !same(&value, computed.as_ref()) {
                out.mismatches.push(Mismatch {
                    sheet: name.clone(),
                    at,
                    formula,
                    cached: Some(value),
                    computed,
                });
            }
        }
    }
    Ok(out)
}

/// Whether the cell is volatile, or spilled from a volatile formula.
fn skip(book: &Book, sheet: SheetId, at: CellRef, volatile: &[CellRef]) -> bool {
    if volatile.contains(&at) {
        return true;
    }
    book.spill_range(sheet, at)
        .is_some_and(|area| volatile.contains(&area.start))
}

fn is_volatile(formula: &str) -> bool {
    let upper = formula.to_ascii_uppercase();
    ["NOW(", "TODAY(", "RAND(", "RANDBETWEEN(", "RANDARRAY("]
        .iter()
        .any(|f| upper.contains(f))
}

/// The saved value of every non-empty cell of the sheet.
fn cached_values(
    workbook: &mut calamine::Sheets<File>,
    path: &Path,
    name: &str,
) -> Result<Vec<(CellRef, CellValue)>, Error> {
    let mut out = Vec::new();
    match workbook.worksheet_range(name) {
        Ok(range) => {
            if let Some((row0, col0)) = range.start() {
                for (r, c, data) in range.used_cells() {
                    let at =
                        cell_at(row0 as usize + r, col0 as usize + c).ok_or(Error::TooLarge)?;
                    if let Some(value) = data_to_value(data) {
                        out.push((at, value));
                    }
                }
            }
        }
        // As in loading: a sheet calamine refuses is read directly.
        Err(e) => {
            let inputs = crate::cells::read_inputs(path, name).ok_or(e)?;
            for (at, input) in inputs {
                if let Some(value) = CellValue::parse_input(&input) {
                    out.push((at, value));
                }
            }
        }
    }
    Ok(out)
}

/// The formula of every formula cell of the sheet, as zcel writes it.
fn formula_texts(
    workbook: &mut calamine::Sheets<File>,
    name: &str,
) -> Result<Vec<(CellRef, String)>, Error> {
    let mut out = Vec::new();
    let range = workbook.worksheet_formula(name)?;
    if let Some((row0, col0)) = range.start() {
        for (r, c, text) in range.used_cells() {
            if text.is_empty() {
                continue;
            }
            let at = cell_at(row0 as usize + r, col0 as usize + c).ok_or(Error::TooLarge)?;
            out.push((at, crate::arrays::from_file(text)));
        }
    }
    Ok(out)
}

/// A saved value as a cell value, or `None` for an empty cell.
fn data_to_value(data: &Data) -> Option<CellValue> {
    Some(match data {
        Data::Empty => return None,
        Data::Int(n) => CellValue::Number(*n as f64),
        Data::Float(n) => CellValue::Number(*n),
        Data::Bool(b) => CellValue::Bool(*b),
        Data::DateTime(d) => CellValue::Number(d.as_f64()),
        Data::Error(e) => CellValue::Error(error_name(e)),
        Data::String(_) | Data::DateTimeIso(_) | Data::DurationIso(_) => {
            // The same path loading takes, so text that loading reads
            // as text compares as text.
            data_to_input(data).and_then(|input| CellValue::parse_input(&input))?
        }
    })
}

/// Whether zcel's value matches the saved one, numbers within
/// [`TOLERANCE`].
pub fn same(cached: &CellValue, computed: Option<&CellValue>) -> bool {
    use zcel_core::CellError as E;
    match (cached, computed) {
        (CellValue::Number(a), Some(CellValue::Number(b))) => {
            let scale = a.abs().max(b.abs()).max(1.);
            (a - b).abs() <= TOLERANCE * scale
        }
        // Excel saves the newer errors as `#VALUE!` in the cell, for older
        // versions, with the real kind in value metadata (`vm`) that is
        // not read here.
        (CellValue::Error(E::Value), Some(CellValue::Error(E::Spill | E::Calc))) => true,
        // An empty string saved for a formula is what a blank shows as.
        (CellValue::Text(s), None) => s.is_empty(),
        (a, Some(b)) => a == b,
        (_, None) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_compare_within_tolerance() {
        let n = |x: f64| CellValue::Number(x);
        assert!(same(&n(0.3), Some(&n(0.1 + 0.2))));
        assert!(same(&n(1e15), Some(&n(1e15 + 1.))));
        assert!(!same(&n(1.), Some(&n(1.001))));
        assert!(!same(&n(1.), None));
        assert!(same(&CellValue::Text(String::new()), None));
        assert!(!same(&CellValue::Text("x".into()), None));
        assert!(same(&CellValue::Bool(true), Some(&CellValue::Bool(true))));
        let e = |e| CellValue::Error(e);
        assert!(same(
            &e(zcel_core::CellError::Value),
            Some(&e(zcel_core::CellError::Spill))
        ));
        assert!(!same(
            &e(zcel_core::CellError::Value),
            Some(&e(zcel_core::CellError::Div0))
        ));
        assert!(!same(&n(1.), Some(&CellValue::Text("1".into()))));
    }

    #[test]
    fn a_file_zcel_wrote_matches_itself() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in [
            ("A1", "3"),
            ("A2", "4"),
            ("A3", "=A1*A2"),
            ("A4", "=IF(A3>10,\"big\",\"small\")"),
            ("A5", "=1/0"),
            ("A6", "=SEQUENCE(2)"),
            ("B1", "2026-11-07"),
            ("B2", "=B1+1"),
            ("B3", "=NOW()"),
        ] {
            book.set_input(sheet, cell.parse().unwrap(), input).unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("self.xlsx");
        crate::save(&book, sheet, &path).unwrap();
        let comparison = compare_cached(&path).unwrap();
        assert_eq!(comparison.mismatches, []);
        // Nine inputs, one spilled cell, NOW skipped.
        assert_eq!(comparison.compared, 9);
        assert_eq!(comparison.formulas, 5);
    }
}
