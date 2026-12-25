//! Compares what zcel computes for a file with the values the file holds.
//! Excel (or whatever wrote the file) saved a value for every cell, so a
//! file saved by Excel is thousands of Excel-computed assertions about
//! zcel's results; this module checks them. The saved values are read by
//! calamine, a reader that shares nothing with zcel's.

use std::path::Path;

use calamine::{CellErrorType, Data, Reader};
use zcel_core::{Book, CellError, CellRef, CellValue, MAX_COLS, MAX_ROWS, SheetId};
use zcel_io::Error;

/// How far apart two numbers may be and still count as the same result:
/// relative to the larger magnitude, and never tighter than this in
/// absolute terms (sums are done in a different order than Excel's).
const TOLERANCE: f64 = 1e-9;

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

/// Loads `path`, recalculates it as loading does, and compares every
/// cell's value with the one saved in the file. Cells holding a volatile
/// formula (NOW, TODAY, RAND, RANDBETWEEN, RANDARRAY) are skipped, as
/// are the cells they spill into.
pub fn compare_cached(path: &Path) -> Result<Comparison, Error> {
    let book = zcel_io::load(path)?.book;
    compare_with(path, &book)
}

/// Compares `book`, loaded from `path`, with the values saved in `path`.
pub fn compare_with(path: &Path, book: &Book) -> Result<Comparison, Error> {
    let (bytes, error_metadata) = zcel_io::cached_package(path)?;
    let mut workbook =
        calamine::open_workbook_auto_from_rs(File::new(bytes.into())).map_err(unread)?;
    let mut out = Comparison::default();
    for name in workbook.sheet_names() {
        let Some(sheet) = book.sheet_by_name(&name) else {
            continue;
        };
        let mut cached = cached_values(&mut workbook, &name)?;
        if let Some(errors) = error_metadata.get(&name) {
            for (at, value) in &mut cached {
                if *value == CellValue::Error(CellError::Value)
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

fn unread(e: calamine::Error) -> Error {
    Error::Xlsx(format!("calamine: {e}"))
}

fn cell_at(start: (u32, u32), row: usize, col: usize) -> Result<CellRef, Error> {
    let row = start.0 as usize + row;
    let col = start.1 as usize + col;
    if row >= MAX_ROWS as usize || col >= MAX_COLS as usize {
        return Err(Error::TooLarge);
    }
    Ok(CellRef::new(row as u32, col as u32))
}

/// The saved value of every non-empty cell of the sheet.
fn cached_values(
    workbook: &mut calamine::Sheets<File>,
    name: &str,
) -> Result<Vec<(CellRef, CellValue)>, Error> {
    let mut out = Vec::new();
    let range = workbook.worksheet_range(name).map_err(unread)?;
    if let Some(start) = range.start() {
        for (r, c, data) in range.used_cells() {
            if let Some(value) = data_to_value(data) {
                out.push((cell_at(start, r, c)?, value));
            }
        }
    }
    Ok(out)
}

/// The formula of every formula cell of the sheet, without the prefixes
/// files give newer functions.
fn formula_texts(
    workbook: &mut calamine::Sheets<File>,
    name: &str,
) -> Result<Vec<(CellRef, String)>, Error> {
    let mut out = Vec::new();
    let range = workbook.worksheet_formula(name).map_err(unread)?;
    if let Some(start) = range.start() {
        for (r, c, text) in range.used_cells() {
            if !text.is_empty() {
                let text = text.replace("_xlfn.", "").replace("_xlws.", "");
                out.push((cell_at(start, r, c)?, text));
            }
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
        Data::Error(e) => CellValue::Error(error(e)),
        Data::String(s) | Data::DateTimeIso(s) | Data::DurationIso(s) => CellValue::Text(s.clone()),
    })
}

/// An error zcel has no kind for is `#UNKNOWN!`.
fn error(e: &CellErrorType) -> CellError {
    CellError::parse(&e.to_string()).unwrap_or(CellError::Unknown)
}

/// Whether zcel's value matches the saved one, numbers within
/// [`TOLERANCE`].
pub fn same(cached: &CellValue, computed: Option<&CellValue>) -> bool {
    use CellError as E;
    match (cached, computed) {
        (CellValue::Number(a), Some(CellValue::Number(b))) => {
            let scale = a.abs().max(b.abs()).max(1.);
            (a - b).abs() <= TOLERANCE * scale
        }
        // Excel saves the newer errors as `#VALUE!` in the cell, for older
        // versions, with the real kind in value metadata (`vm`) that is
        // not read here.
        (CellValue::Error(E::Value), Some(CellValue::Error(E::Spill | E::Calc))) => true,
        // Nor is a picture, which is one to a reader that knows none.
        (CellValue::Error(E::Value), Some(CellValue::Picture(_))) => true,
        // An empty string saved for a formula is what a blank shows as.
        (CellValue::Text(s), None) => s.is_empty(),
        (a, Some(b)) => a == b,
        (_, None) => false,
    }
}
