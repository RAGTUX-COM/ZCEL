//! Shared formulas in the files zcel writes. Copies of one formula down a
//! column, across a row or over a block, each the first one copied to its
//! cell, are written as Excel writes a filled range: the first one's text
//! once, marked `t="shared"` with the range and a number, and the others
//! as `<f t="shared" si="..."/>`, which Excel and zcel's reader expand by
//! copying the first one's text to their cell. Excel itself writes a
//! block filled right and then down as one shared formula over the block.
//!
//! Runs are found from the text written, so a run is shared exactly when
//! each cell's text is what copying the first one there writes (see
//! [`zcel_core::formula::shift_references`]). Only formulas the book
//! shares between copies are written so, and of those not ones whose
//! references name a sheet or a table: Excel 365 refuses to open a file
//! with a shared formula reading another sheet, its own sheet by name, a
//! run of sheets or a table (`Sales[@Q1]`, `Sales[Q2]`), and opens those
//! using defined names, LET and LAMBDA (checked with the open check).

use std::collections::{BTreeMap, HashMap, HashSet};

use zcel_core::formula::{
    may_be_copy, shift_references, shift_references_checked, shift_references_wrapping,
};
use zcel_core::{CellRange, CellRef};

/// The text a shared formula has in the cell `to`, given its `text` and the
/// cell that is for, both by zero-based row and column: what copying it
/// there writes, but that a reference going past an edge of the sheet
/// comes back in at the other one, as in Excel, which holds these
/// references as distances.
pub(crate) fn expand(text: &str, from: (u32, u32), to: (u32, u32)) -> String {
    let rows = i64::from(to.0) - i64::from(from.0);
    let cols = i64::from(to.1) - i64::from(from.1);
    if let Some(copy) = shift_references_checked(text, rows, cols) {
        return copy;
    }
    let wrapped = shift_references_wrapping(text, rows, cols);
    if wrapped != text {
        return wrapped;
    }
    // Text zcel does not read, which stays the file's.
    shift_references(text, rows, cols)
}

/// A run of formulas written as one shared formula: a column, a row or a
/// block of them, the first, top left, holding the text.
pub(crate) type Run = CellRange;

/// The runs of one sheet, found once its formulas are written.
#[derive(Debug, Default)]
pub(crate) struct Runs {
    /// Each formula that can be part of a run, by row then column.
    cells: BTreeMap<(u32, u32), String>,
}

impl Runs {
    /// Notes the formula written as `text` (in file form, without `=`) in
    /// `at`. Only formulas written plainly, not as arrays, count, and only
    /// those `shared` in the book can be part of a run.
    pub fn add(&mut self, at: CellRef, text: &str, shared: bool) {
        if shared && shareable(text) {
            self.cells.insert((at.row, at.col), text.to_owned());
        }
    }

    /// Every run of two formulas or more, by first row and column. From
    /// each formula not yet in one, top left first, the run is the block
    /// of copies of it reaching right and down, or the column of them
    /// below it when that holds more.
    pub fn finish(self) -> Vec<Run> {
        let mut taken: HashSet<(u32, u32)> = HashSet::new();
        let mut out = Vec::new();
        for (&(row, col), src) in &self.cells {
            if taken.contains(&(row, col)) {
                continue;
            }
            // Whether the cell `(rows, cols)` on is a copy of this one.
            let copy = |rows: u32, cols: u32| {
                let Some(at) = row.checked_add(rows).zip(col.checked_add(cols)) else {
                    return false;
                };
                if taken.contains(&at) {
                    return false;
                }
                self.cells.get(&at).is_some_and(|text| {
                    may_be_copy(src, text)
                        && shift_references_checked(src, rows.into(), cols.into()).as_deref()
                            == Some(text.as_str())
                })
            };
            let mut width = 1;
            while copy(0, width) {
                width += 1;
            }
            let mut height = 1;
            while (0..width).all(|c| copy(height, c)) {
                height += 1;
            }
            let mut column = height;
            while copy(column, 0) {
                column += 1;
            }
            if column > width * height {
                (width, height) = (1, column);
            }
            if width * height < 2 {
                continue;
            }
            for r in row..row + height {
                for c in col..col + width {
                    taken.insert((r, c));
                }
            }
            out.push(CellRange::new(
                CellRef::new(row, col),
                CellRef::new(row + height - 1, col + width - 1),
            ));
        }
        out
    }
}

/// The cells of a run, row by row.
fn cells(run: &Run) -> impl Iterator<Item = CellRef> + '_ {
    (run.start.row..=run.end.row)
        .flat_map(move |r| (run.start.col..=run.end.col).map(move |c| CellRef::new(r, c)))
}

/// Whether formula text can head a shared formula. References naming a
/// sheet (a `!` outside text in quotes), table and external references
/// (a `[` outside quotes) stay written out in full, as do formulas too
/// long for a shared formula's text.
fn shareable(text: &str) -> bool {
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            '!' | '[' if !quoted => return false,
            _ => {}
        }
    }
    text.len() < 8192
}

/// Worksheet XML with each run's formulas written as one shared formula.
/// A run whose cells are not all written as plain `<f>` formulas is left
/// as it was.
pub(crate) fn with_shared_formulas(xml: &str, runs: &[Run]) -> String {
    // Where each formula's `<f>...</f>` stands, by cell.
    let mut wanted: HashMap<CellRef, usize> = HashMap::new();
    for (i, run) in runs.iter().enumerate() {
        for at in cells(run) {
            wanted.insert(at, i);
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
        .map(|run| cells(run).all(|at| found.contains_key(&at)))
        .collect();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut si = 0;
    for (run, complete) in runs.iter().zip(&complete) {
        if !complete {
            continue;
        }
        for cell in cells(run) {
            let (start, end) = found[&cell];
            let text = if cell == run.start {
                let range = format!("{}:{}", run.start, run.end);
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
    fn followers_have_the_text_copying_writes() {
        // Kept as they are: strings, functions, names, sheets, tables.
        assert_eq!(
            expand(
                r#"IF(A1="B2",LOG10(B2),Q1.x)+Sales[@Q1]+'A1 B2'!C3+Q1!D4"#,
                (0, 0),
                (2, 1)
            ),
            r#"IF(B3="B2",LOG10(C4),Q1.x)+Sales[@Q1]+'A1 B2'!D5+Q1!E6"#
        );
        assert_eq!(
            expand(
                "SUM(A1:B2,$A1,A$1,$A$1,3:4,C:D)+[1]Sheet1!E5",
                (0, 0),
                (2, 1)
            ),
            "SUM(B3:C4,$A3,B$1,$A$1,5:6,D:E)+[1]Sheet1!F7"
        );
        // Text that is no formula has its references moved too.
        assert_eq!(expand("A1+#", (0, 0), (1, 0)), "A2+#");
    }

    /// As Excel 365 reads them, measured with a file made by hand.
    #[test]
    fn followers_go_round_the_edges_of_the_sheet() {
        assert_eq!(expand("XFC5+$XFD$7", (0, 0), (0, 1)), "XFD5+$XFD$7");
        assert_eq!(expand("XFC5+$XFD$7", (0, 0), (0, 2)), "A5+$XFD$7");
        assert_eq!(expand("SUM(XFC1:XFD2)", (2, 0), (2, 1)), "SUM(XFD1:A2)");
    }

    /// What another reader makes of plain formulas is the same.
    #[test]
    fn followers_are_as_another_reader_has_them() {
        for text in [
            "A1*2+$B$3",
            "SUM(A1:A9)/COUNT($A$1:$A$9)",
            r#"IF(C4>0,"C4",LOG10(D5))"#,
            "SUM(4:5)+SUM(B:C)",
        ] {
            for to in [(0, 0), (1, 0), (0, 3), (700, 30)] {
                let theirs = calamine::expand_shared_formula(text, (0, 0), to).unwrap();
                assert_eq!(expand(text, (0, 0), to), theirs);
            }
        }
    }

    fn runs_of(cells: &[(&str, &str)]) -> Vec<String> {
        let mut runs = Runs::default();
        for (cell, text) in cells {
            runs.add(at(cell), text, true);
        }
        runs.finish().iter().map(|r| format!("{r}")).collect()
    }

    #[test]
    fn runs_are_copies_down_a_column() {
        let found = runs_of(&[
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
            ("F1", "'My sheet'!A1"),
            ("F2", "'My sheet'!A2"),
        ]);
        assert_eq!(found, ["B1:B3", "C1:C2", "B4:B5"]);
    }

    #[test]
    fn runs_go_across_rows_and_over_blocks_as_excel_writes_them() {
        // What Excel wrote filling D8 right to H8, and C10 right to F10
        // and then down to row 14: the block from D10 and the column from
        // C11, C10 alone (Excel writes the cell filled from as it was).
        let mut owned: Vec<(String, String)> = ["B8+C$1", "C8+D$1", "D8+E$1", "E8+F$1", "F8+G$1"]
            .iter()
            .zip(["D8", "E8", "F8", "G8", "H8"])
            .map(|(t, c)| (c.to_owned(), (*t).to_owned()))
            .collect();
        for r in 10..=14 {
            for c in ["C", "D", "E", "F"] {
                owned.push((format!("{c}{r}"), format!("$A{r}*{c}$1")));
            }
        }
        let cells: Vec<(&str, &str)> = owned.iter().map(|(c, t)| (&c[..], &t[..])).collect();
        assert_eq!(runs_of(&cells), ["D8:H8", "C10:F14"]);
        // A column longer than the block beside its top is a column, and
        // the copies beside it a run of their own.
        let mut owned = Vec::new();
        for r in 1..=6 {
            owned.push((format!("A{r}"), format!("X{r}*2")));
        }
        owned.push(("B1".to_owned(), "Y1*2".to_owned()));
        owned.push(("C1".to_owned(), "Z1*2".to_owned()));
        let cells: Vec<(&str, &str)> = owned.iter().map(|(c, t)| (&c[..], &t[..])).collect();
        assert_eq!(runs_of(&cells), ["A1:A6", "B1:C1"]);
    }

    #[test]
    fn names_let_and_lambda_share_and_text_in_quotes_does_not_count() {
        let found = runs_of(&[
            ("A1", "B1*Rate"),
            ("A2", "B2*Rate"),
            ("C1", "_xlfn.LET(_xlpm.x,B1,_xlpm.x*2)"),
            ("C2", "_xlfn.LET(_xlpm.x,B2,_xlpm.x*2)"),
            ("D1", r#"B1&"!""#),
            ("D2", r#"B2&"!""#),
            ("E1", r#"B1&"[x]""#),
            ("E2", r#"B2&"[x]""#),
            ("F1", "Data!Rate+B1"),
            ("F2", "Data!Rate+B2"),
        ]);
        assert_eq!(found, ["A1:A2", "C1:C2", "D1:D2", "E1:E2"]);
    }

    #[test]
    fn written_as_excel_writes_them() {
        let xml = concat!(
            r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" s="1"><f>A1*2</f><v>2</v></c></row>"#,
            r#"<row r="2"><c r="B2" t="str"><f>A2&amp;"x"</f><v>2x</v></c></row>"#,
            r#"<row r="3"><c r="B3"><f>A3*2</f><v>6</v></c></row></sheetData>"#,
        );
        let runs = [CellRange::new(at("B1"), at("B3"))];
        assert_eq!(
            with_shared_formulas(xml, &runs),
            concat!(
                r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" s="1"><f t="shared" ref="B1:B3" si="0">A1*2</f><v>2</v></c></row>"#,
                r#"<row r="2"><c r="B2" t="str"><f t="shared" si="0"/><v>2x</v></c></row>"#,
                r#"<row r="3"><c r="B3"><f t="shared" si="0"/><v>6</v></c></row></sheetData>"#,
            )
        );
        // A cell of the run written some other way leaves it alone.
        let runs = [CellRange::new(at("B1"), at("B4"))];
        assert_eq!(with_shared_formulas(xml, &runs), xml);
    }
}
