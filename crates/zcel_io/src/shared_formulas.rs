//! Shared formulas in the files zcel writes. A run of formulas down a
//! column, each the one above it copied down a row, is written as Excel
//! writes a filled column: the first one's text once, marked
//! `t="shared"` with the run's range and a number, and the others as
//! `<f t="shared" si="..."/>`, which Excel and zcel's reader expand by
//! copying the first one's text to their cell.
//!
//! Runs are found from the text written, as the cells are written row by
//! row, so a run is shared exactly when each cell's text is what copying
//! the first one there writes (see [`zcel_core::formula::shift_references`]).
//! Only formulas the book shares between copies, which read plain cells
//! and ranges, are written so, and not those naming a sheet: Excel 365
//! refuses to open a file whose shared formula reads another sheet, or
//! names its own.

use std::collections::HashMap;

use zcel_core::CellRef;
use zcel_core::formula::{may_be_copy, shift_references_checked};

/// A run of formulas written as one shared formula.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Run {
    /// The cell holding the text.
    pub first: CellRef,
    /// The run's last row, below `first`.
    pub last_row: u32,
}

/// The runs of one sheet, found as its formulas are written.
#[derive(Debug, Default)]
pub(crate) struct Runs {
    /// The run still open in each column: its first cell and text, and the
    /// row it reaches.
    open: HashMap<u32, (CellRef, String, u32)>,
    done: Vec<Run>,
}

impl Runs {
    /// Notes the formula written as `text` (in file form, without `=`) in
    /// `at`, cells coming row by row. Only formulas written plainly, not
    /// as arrays, count, and only those `shared` in the book can be part
    /// of a run.
    pub fn add(&mut self, at: CellRef, text: &str, shared: bool) {
        if let Some((first, src, last)) = self.open.get_mut(&at.col)
            && shared
            && *last + 1 == at.row
            && may_be_copy(src, text)
            && shift_references_checked(src, i64::from(at.row - first.row), 0).as_deref()
                == Some(text)
        {
            *last = at.row;
            return;
        }
        if let Some(open) = self.open.remove(&at.col) {
            self.close(open);
        }
        if shared && shareable(text) {
            self.open.insert(at.col, (at, text.to_owned(), at.row));
        }
    }

    fn close(&mut self, (first, _, last_row): (CellRef, String, u32)) {
        if last_row > first.row {
            self.done.push(Run { first, last_row });
        }
    }

    /// Every run of two formulas or more.
    pub fn finish(mut self) -> Vec<Run> {
        let open: Vec<_> = self.open.drain().map(|(_, open)| open).collect();
        for open in open {
            self.close(open);
        }
        self.done
            .sort_unstable_by_key(|r| (r.first.row, r.first.col));
        self.done
    }
}

/// Whether formula text can head a shared formula. References naming a
/// sheet (anything with a `!`), table and external references (anything
/// in brackets) stay written out in full, as do formulas too long for a
/// shared formula's text.
fn shareable(text: &str) -> bool {
    !text.contains(['!', '[']) && text.len() < 8192
}

/// Worksheet XML with each run's formulas written as one shared formula.
/// A run whose cells are not all written as plain `<f>` formulas is left
/// as it was.
pub(crate) fn with_shared_formulas(xml: &str, runs: &[Run]) -> String {
    // Where each formula's `<f>...</f>` stands, by cell.
    let mut wanted: HashMap<CellRef, usize> = HashMap::new();
    for (i, run) in runs.iter().enumerate() {
        for row in run.first.row..=run.last_row {
            wanted.insert(CellRef::new(row, run.first.col), i);
        }
    }
    let mut found: HashMap<CellRef, (usize, usize)> = HashMap::new();
    let mut at = 0;
    while let Some(start) = xml[at..].find("<c r=\"").map(|i| at + i) {
        let name_start = start + "<c r=\"".len();
        let Some(name_end) = xml[name_start..].find('"').map(|i| name_start + i) else {
            break;
        };
        at = name_end;
        let Ok(cell) = xml[name_start..name_end].parse::<CellRef>() else {
            continue;
        };
        if !wanted.contains_key(&cell) {
            continue;
        }
        // The cell's own markup: up to `/>` for an empty one, else `</c>`.
        let Some(open_end) = xml[name_end..].find('>').map(|i| name_end + i) else {
            break;
        };
        if xml[..open_end].ends_with('/') {
            continue;
        }
        let Some(close) = xml[open_end..].find("</c>").map(|i| open_end + i) else {
            break;
        };
        let body = &xml[open_end + 1..close];
        if let Some(f) = body.find("<f>")
            && let Some(f_end) = body[f..].find("</f>").map(|i| f + i + "</f>".len())
        {
            found.insert(cell, (open_end + 1 + f, open_end + 1 + f_end));
        }
        at = close;
    }
    let complete: Vec<bool> = runs
        .iter()
        .map(|run| {
            (run.first.row..=run.last_row)
                .all(|row| found.contains_key(&CellRef::new(row, run.first.col)))
        })
        .collect();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut si = 0;
    for (run, complete) in runs.iter().zip(&complete) {
        if !complete {
            continue;
        }
        for row in run.first.row..=run.last_row {
            let cell = CellRef::new(row, run.first.col);
            let (start, end) = found[&cell];
            let text = if row == run.first.row {
                let range = format!(
                    "{}:{}",
                    run.first,
                    CellRef::new(run.last_row, run.first.col)
                );
                let inner = &xml[start + "<f>".len()..end - "</f>".len()];
                format!("<f t=\"shared\" ref=\"{range}\" si=\"{si}\">{inner}</f>")
            } else {
                format!("<f t=\"shared\" si=\"{si}\"/>")
            };
            edits.push((start, end, text));
        }
        si += 1;
    }
    if edits.is_empty() {
        return xml.to_owned();
    }
    edits.sort_unstable_by_key(|e| e.0);
    let mut out = String::with_capacity(xml.len());
    let mut copied = 0;
    for (start, end, text) in edits {
        out.push_str(&xml[copied..start]);
        out.push_str(&text);
        copied = end;
    }
    out.push_str(&xml[copied..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    #[test]
    fn runs_are_copies_down_a_column() {
        let mut runs = Runs::default();
        for (cell, text) in [
            ("B1", "A1*2"),
            ("C1", "SUM($A$1:A1)"),
            ("B2", "A2*2"),
            ("C2", "SUM($A$1:A2)"),
            ("B3", "A3*2"),
            ("C3", "A3+1"),
            ("B4", "A4*3"),
            ("B5", "A5*3"),
            // A row left out ends the run.
            ("B7", "A7*3"),
            ("D1", "Sales[@Q1]"),
            ("D2", "Sales[@Q1]"),
            ("E1", "Other!A1"),
            ("E2", "Other!A2"),
        ] {
            runs.add(at(cell), text, true);
        }
        let first_last = |r: &Run| (r.first.to_string(), r.last_row + 1);
        let found: Vec<_> = runs.finish().iter().map(first_last).collect();
        assert_eq!(
            found,
            [
                ("B1".to_owned(), 3),
                ("C1".to_owned(), 2),
                ("B4".to_owned(), 5)
            ]
        );
    }

    #[test]
    fn written_as_excel_writes_them() {
        let xml = concat!(
            r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" s="1"><f>A1*2</f><v>2</v></c></row>"#,
            r#"<row r="2"><c r="B2" t="str"><f>A2&amp;"x"</f><v>2x</v></c></row>"#,
            r#"<row r="3"><c r="B3"><f>A3*2</f><v>6</v></c></row></sheetData>"#,
        );
        let runs = [Run {
            first: at("B1"),
            last_row: 2,
        }];
        assert_eq!(
            with_shared_formulas(xml, &runs),
            concat!(
                r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" s="1"><f t="shared" ref="B1:B3" si="0">A1*2</f><v>2</v></c></row>"#,
                r#"<row r="2"><c r="B2" t="str"><f t="shared" si="0"/><v>2x</v></c></row>"#,
                r#"<row r="3"><c r="B3"><f t="shared" si="0"/><v>6</v></c></row></sheetData>"#,
            )
        );
        // A cell of the run written some other way leaves it alone.
        let runs = [Run {
            first: at("B1"),
            last_row: 3,
        }];
        assert_eq!(with_shared_formulas(xml, &runs), xml);
    }
}
