//! Data > Data Analysis over the grid: a tool of the Analysis ToolPak run,
//! and what it gives written to a range, a new sheet or a new workbook as
//! one undoable step. The tool runs on a copy of the book, which may be on
//! another thread ([`ToolJob::run`]), and writes its results there too;
//! the grid then takes that copy for its own book.

use std::sync::Arc;

use zcel_core::toolpak::{Place, PlacedChart, Report, Tool};
use zcel_core::{Anchor, BatchUndo, Book, CellRef, DrawingKind, Follows, Marker, SheetId};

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

/// A tool ready to run, with the book as it was when it was asked for.
#[derive(Debug)]
pub struct ToolJob {
    tool: Tool,
    output: ToolOutput,
    book: Book,
    /// The sheet shown, which a new one goes before.
    shown: SheetId,
    revision: u64,
    /// What the tool gave, once it was found to go over something: it goes
    /// there now.
    agreed: Option<Report>,
}

/// What a tool's run came to.
#[derive(Debug)]
pub enum ToolMade {
    /// The results are written in the job's copy of the book.
    Written(Box<Written>),
    /// There is something where they would go: what to ask first, and the
    /// job that writes them all the same.
    Overwrites(String, Box<ToolJob>),
}

#[derive(Debug)]
pub struct Written {
    job: ToolJob,
    /// The sheet the results are on.
    sheet: SheetId,
    undo: BatchUndo,
    charts: Vec<PlacedChart>,
}

/// How the results ended up.
#[derive(Debug)]
pub enum ToolEnd {
    Done,
    /// They are in a workbook of their own, to be shown.
    Book(Box<Book>),
    /// The workbook was changed meanwhile, in another of its windows: the
    /// tool has to run again.
    Changed(Tool, ToolOutput),
}

impl ToolJob {
    /// The tool's name.
    pub fn name(&self) -> &'static str {
        self.tool.name()
    }

    /// Runs the tool and writes its results in the job's own book, calling
    /// `watch` with the share of the work that is done; `None` once that
    /// says to stop. The error is the message for the tool's dialog.
    pub fn run(mut self, watch: &mut dyn FnMut(f64) -> bool) -> Result<Option<ToolMade>, String> {
        let sheet = match &self.output {
            ToolOutput::Range(sheet, _) => *sheet,
            // Made first, for the results to be able to name it.
            ToolOutput::Sheet(name) => {
                let name = Some(name.trim())
                    .filter(|name| !name.is_empty() && self.book.sheet_by_name(name).is_none());
                let made =
                    (self.book.add_sheet(name, Some(self.shown))).map_err(|e| format!("{e}."))?;
                let index = self.book.sheet_index(self.shown).unwrap_or(0);
                self.book.move_sheet(made, index);
                made
            }
            ToolOutput::Book => Book::new().first_sheet(),
        };
        let mut apart = matches!(self.output, ToolOutput::Book).then(Book::new);
        let name = apart.as_ref().unwrap_or(&self.book).sheet_name(sheet);
        let place = match &self.output {
            ToolOutput::Range(_, at) => Place::Sheet(name, *at),
            ToolOutput::Sheet(_) => Place::Sheet(name, CellRef::new(0, 0)),
            ToolOutput::Book => Place::Book(name),
        };
        let agreed = self.agreed.is_some();
        let report = match self.agreed.take() {
            Some(report) => Some(report),
            None => (self.tool.run_watched(&self.book, place, watch)).map_err(|e| e.to_string())?,
        };
        let Some(report) = report.filter(|_| watch(1.)) else {
            return Ok(None);
        };
        if !agreed
            && matches!(self.output, ToolOutput::Range(..))
            && report.overwrites(&self.book, sheet)
        {
            let question = format!(
                "Output range will overwrite existing data. Press OK to overwrite data in \
                 range: {}",
                zcel_core::toolpak::absolute(name, report.block)
            );
            self.agreed = Some(report);
            return Ok(Some(ToolMade::Overwrites(question, Box::new(self))));
        }
        let book = apart.as_mut().unwrap_or(&mut self.book);
        let edits = report.edits(book, sheet);
        let undo = (book.apply_batch(sheet, edits)).map_err(|e| e.to_string())?;
        if let Some(apart) = apart {
            self.book = apart;
        }
        Ok(Some(ToolMade::Written(Box::new(Written {
            job: self,
            sheet,
            undo,
            charts: report.charts,
        }))))
    }
}

impl GridState {
    /// Makes `tool` ready to write its results to `output`; `None` when
    /// the workbook does not allow it and says so itself. The error is the
    /// message for the tool's dialog.
    pub fn prepare_tool(
        &mut self,
        tool: Tool,
        output: ToolOutput,
    ) -> Result<Option<ToolJob>, String> {
        let refused = match &output {
            ToolOutput::Range(..) => self.refuse_final(),
            ToolOutput::Sheet(_) => self.refuse_structure(),
            ToolOutput::Book => false,
        };
        if refused || !self.commit() {
            return Ok(None);
        }
        // Refused before it is made, so the dialog can say why.
        if let ToolOutput::Range(sheet, _) = &output
            && self.book.active_protection(*sheet).is_some()
        {
            return Err(DATA_TOOL.to_owned());
        }
        Ok(Some(ToolJob {
            tool,
            output,
            book: self.book.clone(),
            shown: self.sheet,
            revision: self.revision,
            agreed: None,
        }))
    }

    /// Takes the book a tool has written its results in, as one step.
    pub fn finish_tool(&mut self, made: Written) -> ToolEnd {
        let Written {
            job,
            sheet,
            undo,
            charts,
        } = made;
        if job.output == ToolOutput::Book {
            let mut made = GridState::new(job.book);
            made.place_tool_charts(&charts);
            return ToolEnd::Book(Box::new(made.book));
        }
        if job.revision != self.revision {
            return ToolEnd::Changed(job.tool, job.output);
        }
        let from = self.view();
        let mut book = job.book;
        book.look_as(&self.book);
        self.book = book;
        self.switch_sheet(sheet);
        if let ToolOutput::Sheet(_) = job.output {
            self.place_tool_charts(&charts);
            self.record_sheet(SheetStep::Added(sheet), from);
            return ToolEnd::Done;
        }
        let view = self.view();
        let drawings = DrawingStep::capture(self);
        self.place_tool_charts(&charts);
        self.revision += 1;
        self.clip = None;
        self.push_change(Change {
            batch: Some(undo),
            drawings: (!charts.is_empty()).then_some(drawings),
            ..Change::at(view)
        });
        ToolEnd::Done
    }

    /// Puts the charts of a report over the sheet shown.
    fn place_tool_charts(&mut self, charts: &[PlacedChart]) {
        let sheet = self.sheet;
        for placed in charts {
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

    /// Runs a tool to its end, agreeing to what it goes over.
    fn run(s: &mut GridState, tool: &Tool, output: &ToolOutput) -> Result<ToolEnd, String> {
        match made(s, tool, output)? {
            ToolMade::Written(written) => Ok(s.finish_tool(*written)),
            ToolMade::Overwrites(_, job) => match job.run(&mut |_| true)? {
                Some(ToolMade::Written(written)) => Ok(s.finish_tool(*written)),
                other => panic!("{other:?}"),
            },
        }
    }

    fn made(s: &mut GridState, tool: &Tool, output: &ToolOutput) -> Result<ToolMade, String> {
        let job = s.prepare_tool(tool.clone(), output.clone())?.unwrap();
        Ok(job.run(&mut |_| true)?.expect("nothing stopped it"))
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
        assert!(matches!(run(&mut s, &tool, &output), Ok(ToolEnd::Done)));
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
        let Ok(ToolMade::Overwrites(question, _)) = made(&mut s, &tool, &output) else {
            panic!("not asked");
        };
        assert!(question.ends_with("range: Sheet1!$D$1:$E$3"), "{question}");
        assert_eq!(s.value(at("E3")), Some(&CellValue::Text("mine".into())));
        run(&mut s, &tool, &output).unwrap();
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
        run(&mut s, &tool, &ToolOutput::Sheet("Results".into())).unwrap();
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
        run(&mut s, &tool, &ToolOutput::Sheet("results".into())).unwrap();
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
            let refused = run(&mut s, &tool, &output).unwrap_err();
            assert_eq!(refused, "Input range contains non-numeric data.");
        }
        assert_eq!((s.undo.len(), s.book.sheet_ids().len()), (steps, 1));
    }

    #[test]
    fn a_new_workbook_has_the_results_and_this_one_no_step() {
        let mut s = data();
        let tool = histogram(&s);
        let steps = s.undo.len();
        let Ok(ToolEnd::Book(book)) = run(&mut s, &tool, &ToolOutput::Book) else {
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
            run(&mut s, &tool, &output).unwrap_err(),
            DATA_TOOL.to_owned()
        );
    }

    /// A tool that has to run again, after its sheet was deleted in another
    /// window of the workbook, is refused or writes elsewhere: it neither
    /// panics nor brings the sheet back.
    #[test]
    fn a_tool_asked_of_a_sheet_that_has_gone_does_no_harm() {
        let mut s = data();
        let gone = s.sheet();
        let tools = [largest(&s), histogram(&s)];
        s.add_sheet();
        s.switch_sheet(gone);
        s.remove_sheet().unwrap();
        assert!(!s.book.contains_sheet(gone));
        let steps = s.undo.len();
        for tool in &tools {
            for output in [
                ToolOutput::Range(gone, at("D1")),
                ToolOutput::Sheet(String::new()),
                ToolOutput::Book,
            ] {
                assert!(run(&mut s, tool, &output).is_err(), "{output:?}");
            }
        }
        assert_eq!((s.undo.len(), s.book.sheet_ids().len()), (steps, 1));
    }

    /// Stopped, or overtaken by a change in another window of the
    /// workbook, a tool has written nothing.
    #[test]
    fn a_tool_writes_only_to_the_book_it_read() {
        let mut s = data();
        let tool = largest(&s);
        let steps = s.undo.len();
        for output in [
            ToolOutput::Range(s.sheet(), at("D1")),
            ToolOutput::Sheet(String::new()),
        ] {
            let stopped = s.prepare_tool(tool.clone(), output.clone()).unwrap();
            assert!(stopped.unwrap().run(&mut |_| false).unwrap().is_none());
            let Ok(ToolMade::Written(late)) = made(&mut s, &tool, &output) else {
                panic!("not written");
            };
            let changed = format!("{}", 30 + s.undo.len());
            s.select(at("A1"), false);
            s.type_text(&changed);
            assert!(s.commit());
            assert!(matches!(s.finish_tool(*late), ToolEnd::Changed(..)));
            assert_eq!(s.value(at("D1")), None);
            assert_eq!(s.book.sheet_ids().len(), 1);
            assert_eq!(s.input(at("A1")).as_deref(), Some(&*changed));
        }
        assert_eq!(s.undo.len(), steps + 2);
    }
}
