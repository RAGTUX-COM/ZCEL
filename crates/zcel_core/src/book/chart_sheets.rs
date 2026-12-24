//! Chart sheets: sheets that are one chart, without cells. A chart sheet
//! is a sheet of the book like any other (its name, tab, place and
//! visibility work the same) whose one drawing is its chart, so what
//! edits, copies and saves embedded charts does chart sheets too.

use std::sync::Arc;

use super::{Book, SheetError, SheetId};
use crate::chart::Chart;
use crate::formula::{self, Expr, FormulaError};
use crate::print::Orientation;
use crate::{Anchor, Drawing, DrawingKind};

/// The size Excel gives the chart of a new chart sheet, in EMU: about 9.5
/// by 6.9 inches, a landscape page less its margins.
pub const CHART_SHEET_SIZE: (i64, i64) = (8_664_269, 6_284_601);

impl Book {
    /// Whether the sheet is a chart sheet.
    pub fn is_chart_sheet(&self, sheet: SheetId) -> bool {
        self.data(sheet).is_some_and(|s| s.chart_sheet)
    }

    /// Makes a sheet a chart sheet, as a file has it.
    pub fn set_chart_sheet(&mut self, sheet: SheetId) {
        if let Some(data) = self.sheets.iter_mut().find(|s| s.id == sheet) {
            data.chart_sheet = true;
        }
    }

    /// The drawing that is a chart sheet's chart: `None` for a worksheet,
    /// and for a chart sheet whose chart zcel cannot read.
    pub fn sheet_chart(&self, sheet: SheetId) -> Option<&Drawing> {
        self.drawings(sheet)
            .find(|d| self.is_chart_sheet(sheet) && matches!(d.kind, DrawingKind::Chart(_)))
    }

    /// How large a chart sheet's chart is at 100%, in pixels: its page
    /// less the margins, which it fills.
    pub fn chart_sheet_size(&self, sheet: SheetId) -> (f32, f32) {
        let setup = self.page_setup(sheet);
        let (w, h) = setup.paper_points();
        let m = &setup.margins;
        let side = |paper: f32, margins: f64| ((paper / 72. - margins as f32) * 96.).max(96.);
        (side(w, m.left + m.right), side(h, m.top + m.bottom))
    }

    /// Reads formula text (without its `=`) that somebody typed. Excel
    /// refuses one that names a chart sheet, and so does this, saying why.
    pub(crate) fn parse_entry(&self, src: &str) -> Result<Expr, FormulaError> {
        let named = std::cell::RefCell::new(None);
        let lookup = |name: &str| {
            let sheet = self.sheet_by_name(name)?;
            if self.is_chart_sheet(sheet) {
                named
                    .borrow_mut()
                    .get_or_insert_with(|| self.sheet_name(sheet).to_owned());
                return None;
            }
            Some(sheet)
        };
        formula::parse_with(src, &lookup).map_err(|e| match named.take() {
            Some(name) if e.message.starts_with("There is no sheet named") => FormulaError {
                message: format!("\"{name}\" is a chart sheet, which has no cells to refer to"),
                ..e
            },
            _ => e,
        })
    }

    /// The first of "Chart1", "Chart2"… no sheet is named: what Excel
    /// names a new chart sheet.
    pub fn next_chart_sheet_name(&self) -> String {
        (1..)
            .map(|n| format!("Chart{n}"))
            .find(|n| self.sheet_by_name(n).is_none())
            .expect("some number is free")
    }

    /// Adds a sheet that is `chart`, before the sheet `before`, as Excel
    /// puts it, printing landscape.
    pub fn add_chart_sheet(
        &mut self,
        name: &str,
        before: SheetId,
        chart: Chart,
    ) -> Result<SheetId, SheetError> {
        let index = self.sheet_index(before).ok_or(SheetError::NoSuchSheet)?;
        let sheet = self.add_sheet(Some(name), None)?;
        self.move_sheet(sheet, index);
        self.set_chart_sheet(sheet);
        let mut setup = self.page_setup(sheet).clone();
        setup.orientation = Orientation::Landscape;
        self.set_page_setup(sheet, setup);
        self.add_drawing(
            sheet,
            Anchor::Absolute {
                pos: (0, 0),
                size: CHART_SHEET_SIZE,
            },
            DrawingKind::Chart(Arc::new(chart)),
            None,
        );
        Ok(sheet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CellRange;
    use crate::chart::ChartType;
    use crate::print::{PrintWhat, print_job};

    /// What Excel 365 does with each; it does not open a file with one of
    /// those it refuses.
    #[test]
    fn no_formula_refers_to_a_chart_sheet() {
        let mut book = Book::new();
        let data = book.first_sheet();
        let at: crate::CellRef = "C1".parse().unwrap();
        book.set_input(data, "A1".parse().unwrap(), "3").unwrap();
        let cells = CellRange::single("A1".parse().unwrap());
        let chart = book.chart_from_range(data, cells, ChartType::Column);
        book.add_chart_sheet("Chart1", data, chart.unwrap())
            .unwrap();
        for refused in [
            "=Chart1!A1",
            "=SUM(chart1!A1:B2)",
            "=SHEET(Chart1!A1)",
            "=Chart1!Total",
        ] {
            assert!(book.set_input(data, at, refused).is_err(), "{refused}");
            assert!(book.define_name("Total", None, refused).is_err());
        }
        let mut shows = |text: &str| {
            book.set_input(data, at, text).unwrap();
            book.display(data, at).unwrap()
        };
        assert_eq!(shows("=INDIRECT(\"Chart1!A1\")"), "#REF!");
        assert_eq!(shows("=SHEET(\"Chart1\")"), "1");
        assert_eq!(shows("=SHEET(\"Sheet1\")"), "2");
    }

    #[test]
    fn a_chart_sheet_goes_before_its_data_and_prints_on_one_page() {
        let mut book = Book::new();
        let data = book.first_sheet();
        for (at, text) in [("A1", "x"), ("B1", "n"), ("A2", "a"), ("B2", "3")] {
            book.set_input(data, at.parse().unwrap(), text).unwrap();
        }
        let chart = book
            .chart_from_range(
                data,
                CellRange::new("A1".parse().unwrap(), "B2".parse().unwrap()),
                ChartType::Column,
            )
            .unwrap();
        let name = book.next_chart_sheet_name();
        assert_eq!(name, "Chart1");
        let sheet = book.add_chart_sheet(&name, data, chart).unwrap();
        assert_eq!(book.sheet_ids(), [sheet, data]);
        assert!(book.is_chart_sheet(sheet) && !book.is_chart_sheet(data));
        assert!(book.sheet_chart(sheet).is_some() && book.sheet_chart(data).is_none());
        assert_eq!(book.next_chart_sheet_name(), "Chart2");
        // Nothing can read its cells.
        for formula in ["=chart1!A1", "=SUM(Sheet1:Chart1!A1)"] {
            let refused = book.set_input(data, "D1".parse().unwrap(), formula);
            assert_eq!(
                refused.unwrap_err().to_string(),
                "\"Chart1\" is a chart sheet, which has no cells to refer to"
            );
        }
        let refused = book.check_formula("Nope!A1").unwrap_err();
        assert_eq!(refused.to_string(), "There is no sheet named \"Nope\"");
        // A copy is a chart sheet too, and so is one deleted and put back.
        let copy = book.duplicate_sheet(sheet).unwrap();
        assert!(book.is_chart_sheet(copy) && book.sheet_chart(copy).is_some());
        let gone = book.take_sheet(copy).unwrap();
        book.restore_sheet(gone);
        assert!(book.is_chart_sheet(copy));

        let job = print_job(&book, sheet, PrintWhat::Sheet);
        assert_eq!(job.len(), 1);
        assert_eq!(job[0].pagination.pages.len(), 1);
        let (w, h) = job[0].pagination.paper;
        assert!(w > h);
        let page = crate::print::layout_page(
            &book,
            sheet,
            &job[0].setup,
            &job[0].pagination,
            0,
            &crate::print::ApproxMeasure,
            &crate::print::HeaderContext::now("Chart1", None),
        );
        // The chart reaches across the page, within its margins.
        let right = page
            .items
            .iter()
            .filter_map(|i| match i {
                crate::print::Item::Shape { points, .. } => {
                    points.iter().map(|p| p.0).reduce(f32::max)
                }
                _ => None,
            })
            .fold(0., f32::max);
        assert!(right > w * 0.8 && right < w, "{right} of {w}");
    }
}
