//! Data > Data Analysis over the grid: a tool of the Analysis ToolPak run,
//! and what it gives written to a range, a new sheet or a new workbook as
//! one undoable step.

use std::sync::Arc;

use zcel_core::toolpak::{Place, Report, Tool};
use zcel_core::{Anchor, Book, CellRef, DrawingKind, Follows, Marker, SheetId};

use super::drawings::{DrawingStep, Rect};
use super::protection::DATA_TOOL;
use super::{Change, GridState, SheetStep};

/// How far right of its cell's left edge a chart starts, and how large it
/// is, in columns and rows of the default size.
const CHART_INSET: f32 = 0.39;
const CHART_COLS: f32 = 6.;
const CHART_ROWS: f32 = 10.;

/// Where the results go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolOutput {
    Range(SheetId, CellRef),
    /// A new sheet of this name, or of the next free one if it is empty or
    /// taken.
    Sheet(String),
    Book,
}

/// How a tool ended.
#[derive(Debug)]
pub enum ToolEnd {
    /// The results are there, or the workbook did not allow them and says
    /// so itself.
    Done,
    /// There is something where they would go: what to ask first.
    Overwrites(String),
    /// They are in a workbook of their own, to be shown.
    Book(Box<Book>),
}

impl GridState {
    /// Runs `tool` and writes its results to `output`: over what is there
    /// only when `overwrite` says so. The error is the message for the
    /// tool's dialog.
    pub fn run_tool(
        &mut self,
        tool: &Tool,
        output: &ToolOutput,
        overwrite: bool,
    ) -> Result<ToolEnd, String> {
        match output {
            ToolOutput::Range(sheet, at) => self.tool_to_range(tool, *sheet, *at, overwrite),
            ToolOutput::Sheet(name) => self.tool_to_sheet(tool, name).map(|()| ToolEnd::Done),
            ToolOutput::Book => {
                let mut made = GridState::new(Book::new());
                let name = made.book.sheet_name(made.sheet).to_owned();
                let report =
                    (tool.run(&self.book, Place::Book(&name))).map_err(|e| e.to_string())?;
                made.write_report(&report)?;
                Ok(ToolEnd::Book(Box::new(made.book)))
            }
        }
    }

    fn tool_to_range(
        &mut self,
        tool: &Tool,
        sheet: SheetId,
        at: CellRef,
        overwrite: bool,
    ) -> Result<ToolEnd, String> {
        if self.refuse_final() || !self.commit() {
            return Ok(ToolEnd::Done);
        }
        // Refused before it is made, so the dialog can say why.
        if self.book.active_protection(sheet).is_some() {
            return Err(DATA_TOOL.to_owned());
        }
        let name = self.book.sheet_name(sheet).to_owned();
        let report = (tool.run(&self.book, Place::Sheet(&name, at))).map_err(|e| e.to_string())?;
        if !overwrite && report.overwrites(&self.book, sheet) {
            return Ok(ToolEnd::Overwrites(format!(
                "Output range will overwrite existing data. Press OK to overwrite data in \
                 range: {}",
                zcel_core::toolpak::absolute(&name, report.block)
            )));
        }
        self.switch_sheet(sheet);
        let view = self.view();
        let drawings = DrawingStep::capture(self);
        let batch = self.write_report(&report)?;
        self.revision += 1;
        self.clip = None;
        self.push_change(Change {
            batch: Some(batch),
            drawings: (!report.charts.is_empty()).then_some(drawings),
            ..Change::at(view)
        });
        Ok(ToolEnd::Done)
    }

    fn tool_to_sheet(&mut self, tool: &Tool, name: &str) -> Result<(), String> {
        if self.refuse_structure() || !self.commit() {
            return Ok(());
        }
        let name = match name.trim() {
            "" => None,
            name => Some(name).filter(|name| self.book.sheet_by_name(name).is_none()),
        };
        let view = self.view();
        // Made first, for the results to be able to name it.
        let here = self.sheet;
        let made = self
            .book
            .add_sheet(name, Some(here))
            .map_err(|e| format!("{e}."))?;
        let index = self.book.sheet_index(here).unwrap_or(0);
        self.book.move_sheet(made, index);
        let called = self.book.sheet_name(made).to_owned();
        let place = Place::Sheet(&called, CellRef::new(0, 0));
        let report = match tool.run(&self.book, place) {
            Ok(report) => report,
            Err(e) => {
                let _ = self.revert_sheet(SheetStep::Added(made));
                return Err(e.to_string());
            }
        };
        self.switch_sheet(made);
        self.write_report(&report)?;
        self.record_sheet(SheetStep::Added(made), view);
        Ok(())
    }

    /// Writes `report` on the sheet shown, its charts over it.
    fn write_report(&mut self, report: &Report) -> Result<zcel_core::BatchUndo, String> {
        let sheet = self.sheet;
        let edits = report.edits(&self.book, sheet);
        let undo = (self.book.apply_batch(sheet, edits)).map_err(|e| e.to_string())?;
        for placed in &report.charts {
            let chart = zcel_io::chart_in_its_style(&placed.chart, &self.book, sheet);
            let col = self.default_col_width();
            let rect = Rect {
                x: self.col_span(0, placed.at.col) + CHART_INSET * col,
                y: self.row_span(0, placed.at.row),
                w: CHART_COLS * col,
                h: CHART_ROWS * self.default_row_height(),
            };
            let like = Anchor::TwoCell {
                from: Marker::default(),
                to: Marker::default(),
                follows: Follows::MoveAndSize,
                size: None,
            };
            let anchor = self.anchor_at(&like, rect);
            let kind = DrawingKind::Chart(Arc::new(chart));
            self.book.add_drawing(sheet, anchor, kind, None);
        }
        Ok(undo)
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::CellValue;
    use zcel_core::toolpak::{Describe, GroupedBy, Histogram, Input};

    use super::super::tests::state;
    use super::*;

    fn at(cell: &str) -> CellRef {
        cell.parse().unwrap()
    }

    fn data() -> GridState {
        let mut s = state();
        for (row, value) in ["3", "5", "8", "2", "9"].into_iter().enumerate() {
            s.set_cell(CellRef::new(row as u32, 0), value).unwrap();
        }
        s
    }

    fn input(s: &GridState) -> Input {
        Input {
            sheet: s.sheet(),
            range: zcel_core::CellRange::new(at("A1"), at("A5")),
        }
    }

    fn histogram(s: &GridState) -> Tool {
        Tool::Histogram(Histogram {
            input: input(s),
            bins: None,
            labels: false,
            pareto: false,
            cumulative: true,
            chart: true,
        })
    }

    fn largest(s: &GridState) -> Tool {
        Tool::Describe(Describe {
            input: input(s),
            by: GroupedBy::Columns,
            labels: false,
            summary: false,
            largest: Some(1.),
            smallest: None,
            confidence: None,
        })
    }

    fn charts(s: &GridState) -> usize {
        s.book.drawings(s.sheet()).count()
    }

    #[test]
    fn a_range_takes_the_table_and_its_chart_in_one_step() {
        let mut s = data();
        let tool = histogram(&s);
        let output = ToolOutput::Range(s.sheet(), at("D1"));
        let steps = s.undo.len();
        assert!(matches!(
            s.run_tool(&tool, &output, false),
            Ok(ToolEnd::Done)
        ));
        assert_eq!(s.undo.len(), steps + 1);
        assert_eq!(s.value(at("D1")), Some(&CellValue::Text("Bin".into())));
        assert_eq!(s.display(at("F4")), Some("100.00%".to_owned()));
        assert_eq!(charts(&s), 1);
        s.undo();
        assert_eq!((s.value(at("D1")), charts(&s)), (None, 0));
        s.redo();
        assert_eq!(s.value(at("D1")), Some(&CellValue::Text("Bin".into())));
        assert_eq!(charts(&s), 1);
    }

    #[test]
    fn what_is_in_the_way_is_asked_about_first() {
        let mut s = data();
        s.set_cell(at("E3"), "mine").unwrap();
        let tool = largest(&s);
        let output = ToolOutput::Range(s.sheet(), at("D1"));
        let Ok(ToolEnd::Overwrites(question)) = s.run_tool(&tool, &output, false) else {
            panic!("not asked");
        };
        assert!(question.ends_with("range: Sheet1!$D$1:$E$3"), "{question}");
        assert_eq!(s.value(at("E3")), Some(&CellValue::Text("mine".into())));
        s.run_tool(&tool, &output, true).unwrap();
        assert_eq!(s.value(at("E3")), Some(&CellValue::Number(9.)));
        s.undo();
        assert_eq!(s.value(at("E3")), Some(&CellValue::Text("mine".into())));
    }

    #[test]
    fn a_new_sheet_goes_before_the_one_shown() {
        let mut s = data();
        let source = s.sheet();
        let tool = largest(&s);
        let steps = s.undo.len();
        s.run_tool(&tool, &ToolOutput::Sheet("Results".into()), false)
            .unwrap();
        let made = s.sheet();
        assert_eq!(s.book.sheet_ids(), [made, source]);
        assert_eq!(s.book.sheet_name(made), "Results");
        assert_eq!(s.undo.len(), steps + 1);
        s.undo();
        assert_eq!(s.book.sheet_ids(), [source]);
        s.redo();
        assert_eq!(s.book.sheet_ids().len(), 2);
        // A name that is taken gives way to the next free one.
        s.switch_sheet(source);
        s.run_tool(&tool, &ToolOutput::Sheet("results".into()), false)
            .unwrap();
        assert_eq!(s.book.sheet_name(s.sheet()), "Sheet3");
    }

    #[test]
    fn a_tool_that_cannot_run_leaves_nothing_behind() {
        let mut s = data();
        s.set_cell(at("A2"), "text").unwrap();
        let tool = largest(&s);
        let steps = s.undo.len();
        for output in [
            ToolOutput::Range(s.sheet(), at("D1")),
            ToolOutput::Sheet(String::new()),
            ToolOutput::Book,
        ] {
            let refused = s.run_tool(&tool, &output, false).unwrap_err();
            assert_eq!(refused, "Input range contains non-numeric data.");
        }
        assert_eq!((s.undo.len(), s.book.sheet_ids().len()), (steps, 1));
    }

    #[test]
    fn a_new_workbook_has_the_results_and_this_one_no_step() {
        let mut s = data();
        let tool = histogram(&s);
        let steps = s.undo.len();
        let Ok(ToolEnd::Book(book)) = s.run_tool(&tool, &ToolOutput::Book, false) else {
            panic!("no workbook");
        };
        let sheet = book.first_sheet();
        assert_eq!(
            book.get(sheet, at("A1")),
            Some(&CellValue::Text("Bin".into()))
        );
        assert_eq!(book.drawings(sheet).count(), 1);
        assert_eq!(s.undo.len(), steps);
    }

    #[test]
    fn a_protected_sheet_takes_no_results() {
        let mut s = data();
        let tool = largest(&s);
        s.book
            .set_sheet_protection(s.sheet, Some(zcel_core::SheetProtection::default()));
        let output = ToolOutput::Range(s.sheet(), at("D1"));
        assert_eq!(
            s.run_tool(&tool, &output, false).unwrap_err(),
            DATA_TOOL.to_owned()
        );
    }
}
