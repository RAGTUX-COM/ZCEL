//! What Review > Workbook Statistics counts, on a sheet and in the whole
//! book, as Excel 365 counts it (`tools/oracle/windows`,
//! `workbook-statistics.ps1`).

use super::{Book, DrawingKind};
use crate::{CellRef, SheetId};

/// What the dialog counts of the sheet in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SheetStatistics {
    /// The last cell with something in it, or with a note, a fill or a
    /// border; none where that is `A1` or there is no such cell.
    pub end: Option<CellRef>,
    /// Cells with a value, those a formula spills into among them.
    pub cells: usize,
    pub tables: usize,
    pub pivot_tables: usize,
    /// Cells a formula gives their value: formulas, the cells their
    /// arrays fill, and the results of data tables.
    pub formulas: usize,
    pub charts: usize,
    pub images: usize,
    pub form_controls: usize,
    /// Shapes, lines and text boxes; a group counts, and so does each
    /// thing in it.
    pub objects: usize,
    /// Threads of comments.
    pub comments: usize,
    pub notes: usize,
}

/// What the dialog counts of the book, hidden sheets included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BookStatistics {
    pub sheets: usize,
    pub cells: usize,
    pub tables: usize,
    pub pivot_tables: usize,
    pub formulas: usize,
    pub charts: usize,
}

/// One line of the dialog: what is counted, and how many.
pub type StatisticLine = (&'static str, String);

/// `always` as they are, the others only when there are any, as the
/// dialog leaves out what a book has none of.
fn lines(counts: &[(&'static str, usize, bool)]) -> Vec<StatisticLine> {
    counts
        .iter()
        .filter(|(_, n, always)| *always || *n > 0)
        .map(|(label, n, _)| (*label, n.to_string()))
        .collect()
}

impl SheetStatistics {
    /// The dialog's lines under "Current Sheet".
    pub fn lines(&self) -> Vec<StatisticLine> {
        let mut out = Vec::new();
        if let Some(end) = self.end {
            out.push(("End of sheet", end.to_string()));
        }
        out.extend(lines(&[
            ("Cells with data", self.cells, true),
            ("Tables", self.tables, true),
            ("PivotTables", self.pivot_tables, false),
            ("Formulas", self.formulas, true),
            ("Charts", self.charts, false),
            ("Images", self.images, false),
            ("Form controls", self.form_controls, false),
            ("Objects", self.objects, false),
            ("Comments", self.comments, false),
            ("Notes", self.notes, false),
        ]));
        out
    }
}

impl BookStatistics {
    /// The dialog's lines under "Workbook". Whether the workbook has
    /// `macros` is its file's to say: Excel counts the project, not the
    /// macros in it.
    pub fn lines(&self, macros: bool) -> Vec<StatisticLine> {
        lines(&[
            ("Sheets", self.sheets, true),
            ("Cells with data", self.cells, true),
            ("Tables", self.tables, true),
            ("PivotTables", self.pivot_tables, false),
            ("Formulas", self.formulas, true),
            ("Charts", self.charts, false),
            ("Macros", usize::from(macros), false),
        ])
    }
}

/// How many shapes the anchor element `xml` of a drawing holds: a group
/// is one, and what is in it.
fn shapes_in(xml: &str) -> usize {
    ["sp", "cxnSp", "grpSp", "pic", "graphicFrame"]
        .iter()
        .map(|name| {
            xml.split('<')
                .filter(|tag| {
                    let tag = tag.split([' ', '>', '/']).next().unwrap_or_default();
                    // An end tag starts with its slash, and is none here.
                    tag.rsplit(':').next() == Some(name)
                })
                .count()
        })
        .sum()
}

impl Book {
    /// What is on `sheet`.
    pub fn sheet_statistics(&self, sheet: SheetId) -> SheetStatistics {
        let mut out = SheetStatistics::default();
        let Some(grid) = self.grid(sheet) else {
            return out;
        };
        for (at, cell) in grid.cells.iter() {
            out.cells += 1;
            if cell.formula().is_some() || self.data_table_at(sheet, at).is_some() {
                out.formulas += 1;
            }
        }
        for area in self.spill_areas(sheet) {
            // The formula's own cell is counted above.
            let spilled = area.rows() as usize * area.cols() as usize - 1;
            out.cells += spilled;
            out.formulas += spilled;
        }
        out.end = Some(self.end_of_sheet(sheet)).filter(|end| *end != CellRef::new(0, 0));
        out.tables = self.tables().iter().filter(|t| t.sheet == sheet).count();
        out.pivot_tables = self
            .pivot_tables()
            .iter()
            .filter(|p| p.sheet == sheet)
            .count();
        for drawing in self.drawings(sheet) {
            let xml = drawing.source.as_ref().map_or("", |(xml, _)| xml);
            match &drawing.kind {
                DrawingKind::Chart(_) => out.charts += 1,
                DrawingKind::Picture(_) | DrawingKind::Signature(_) => out.images += 1,
                DrawingKind::Other(kind) if &**kind == "pic" => out.images += 1,
                // Form controls are drawn beside the sheet's older
                // drawing, which their shapes name.
                _ if xml.contains("compatExt") => out.form_controls += 1,
                _ => out.objects += shapes_in(xml).max(1),
            }
        }
        for note in self.notes(sheet).into_iter().flatten() {
            if note.1.threaded {
                out.comments += 1;
            } else {
                out.notes += 1;
            }
        }
        out
    }

    /// The last row and column in use: with something in a cell, or a
    /// cell with a note, a fill or a border. Other formatting, and that of whole
    /// rows and columns, does not count.
    fn end_of_sheet(&self, sheet: SheetId) -> CellRef {
        let mut end = self
            .used_range(sheet)
            .map_or(CellRef::new(0, 0), |used| used.end);
        for at in self.notes(sheet).into_iter().flat_map(|n| n.keys()) {
            end = CellRef::new(end.row.max(at.row), end.col.max(at.col));
        }
        for at in self.styled_cells(sheet) {
            if at.row <= end.row && at.col <= end.col {
                continue;
            }
            let style = self.style_at(sheet, at);
            let filled = style.fill.is_some()
                || style.gradient.is_some()
                || style.fill_pattern != crate::FillPattern::default();
            if filled || style.borders != crate::Borders::default() {
                end = CellRef::new(end.row.max(at.row), end.col.max(at.col));
            }
        }
        end
    }

    /// What is in the book, its hidden sheets included.
    pub fn statistics(&self) -> BookStatistics {
        let mut out = BookStatistics::default();
        for sheet in self.sheet_ids() {
            let s = self.sheet_statistics(sheet);
            out.sheets += 1;
            out.cells += s.cells;
            out.tables += s.tables;
            out.pivot_tables += s.pivot_tables;
            out.formulas += s.formulas;
            out.charts += s.charts;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_book_has_none_of_is_left_out() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let texts = |lines: Vec<StatisticLine>| -> Vec<String> {
            lines.iter().map(|(l, n)| format!("{l}={n}")).collect()
        };
        assert_eq!(
            texts(book.sheet_statistics(sheet).lines()),
            ["Cells with data=0", "Tables=0", "Formulas=0"]
        );
        book.set_input(sheet, "B2".parse().unwrap(), "=SEQUENCE(3)")
            .unwrap();
        assert_eq!(
            texts(book.sheet_statistics(sheet).lines()),
            [
                "End of sheet=B4",
                "Cells with data=3",
                "Tables=0",
                "Formulas=3"
            ]
        );
        book.add_sheet(None, None).unwrap();
        assert_eq!(
            texts(book.statistics().lines(true)),
            [
                "Sheets=2",
                "Cells with data=3",
                "Tables=0",
                "Formulas=3",
                "Macros=1"
            ]
        );
    }

    #[test]
    fn a_group_counts_with_what_is_in_it() {
        let group = "<xdr:twoCellAnchor><xdr:grpSp><xdr:nvGrpSpPr/><xdr:sp macro=\"\">\
                     <xdr:spPr/></xdr:sp><xdr:sp></xdr:sp></xdr:grpSp></xdr:twoCellAnchor>";
        assert_eq!(shapes_in(group), 3);
        assert_eq!(shapes_in("<a><xdr:cxnSp/></a>"), 1);
    }
}
