//! Several edits of one sheet made and undone as one: what a data tool
//! does (Subtotal inserts rows, writes labels and formulas, groups the
//! rows; Remove Duplicates moves rows up; Text to Columns writes cells).
//! A tool works out its edits as a list of [`SheetEdit`]s, each written
//! for the sheet as the edits before it leave it, and
//! [`Book::apply_batch`] makes them in order. Should one be refused (rows
//! that would push data off the sheet), those made before it are taken
//! back and the book is as it was.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use super::data_tables::{DataTable, DataTableError};
use super::duplicates::KeepUndo;
use super::names::DefinedName;
use super::outline::{OutlineError, OutlineUndo};
use super::{
    Book, CellInput, Consolidation, FilterSnapshot, Scenarios, SolverModel, StyleEdit, Table,
};
use crate::print::PageSetup;
use crate::{
    Axis, CellRange, CellRef, LineEdit, LinesError, LinesUndo, NumberFormat, SheetId, StylePatch,
};

/// One edit of a sheet in a batch.
#[derive(Debug, Clone, PartialEq)]
pub enum SheetEdit {
    /// Rows or columns inserted or deleted.
    Lines(LineEdit),
    /// Cells typed, as [`Book::apply`] takes them: `""` empties a cell.
    Inputs(Vec<(CellRef, String)>),
    /// Numbers put in cells to their last digit, more of them than typing
    /// keeps.
    Numbers(Vec<(CellRef, f64)>),
    /// A style laid over a range.
    Style(CellRange, StylePatch),
    /// A number format laid over a range.
    Format(CellRange, NumberFormat),
    /// The groups along an axis: the lines of `clear` leave their groups,
    /// then each line of `levels` is put in that many, and summary lines
    /// are put before or after their groups when `summary_before` says.
    Outline {
        axis: Axis,
        clear: Option<RangeInclusive<u32>>,
        levels: Vec<(u32, u8)>,
        summary_before: Option<bool>,
    },
    /// The merged cells that reach into a range come apart.
    Unmerge(CellRange),
    /// Rows hidden or shown, the groups' marks following.
    HideRows(RangeInclusive<u32>, bool),
    /// The rows of `keep` (in order) move up to the top of `rows`, within
    /// its columns, and the cells of the others go: see `duplicates.rs`.
    KeepRows { rows: CellRange, keep: Vec<u32> },
    /// Manual page breaks above rows, taken away and put in.
    RowBreaks { remove: Vec<u32>, add: Vec<u32> },
    /// An advanced filter ran over `list`: any AutoFilter there goes, and
    /// in place just the rows of `hidden` are hidden in the list.
    AdvancedFilter {
        list: CellRange,
        hidden: Option<Vec<u32>>,
    },
    /// What the sheet remembers of Consolidate.
    Consolidation(Option<Box<Consolidation>>),
    /// The sheet's scenarios.
    Scenarios(Option<Box<Scenarios>>),
    /// The sheet's Solver model, kept in its hidden names.
    SolverModel(Option<Box<SolverModel>>),
    /// What Solver found, put in its variable cells to the last digit, in
    /// the formats they had.
    Solution(Vec<(CellRef, f64)>),
    /// A name of the sheet's own defined, or with `None` taken away.
    Name {
        name: &'static str,
        formula: Option<String>,
    },
}

/// What undoes one edit, or makes it again.
#[derive(Debug, Clone)]
enum Step {
    LinesUndo(Box<LinesUndo>),
    LinesRedo(Vec<LineEdit>),
    Inputs(Vec<(SheetId, CellRef, CellInput)>),
    StyleUndo(Box<StyleEdit>),
    StyleRedo(Vec<CellRange>, StylePatch),
    /// The sheet's number formats, to put in place of what it has.
    Formats(Vec<(CellRange, NumberFormat)>),
    Outline(Box<OutlineUndo>),
    /// The sheet's merged cells, to put in place of those it has.
    Merges(Vec<CellRange>),
    /// The sheet's data tables, to put in place of those it has.
    DataTables(Vec<DataTable>),
    Page(Box<PageSetup>),
    KeepUndo(Box<KeepUndo>),
    KeepRedo(CellRange, Vec<u32>),
    /// The sheet's filters and hidden rows, and the book's tables, to put
    /// back.
    Filter(Box<(FilterSnapshot, Vec<Table>)>),
    Name(&'static str, Option<String>),
    Scenarios(Option<Box<Scenarios>>),
    Consolidation(Option<Box<Consolidation>>),
    /// The names the sheet's Solver model was kept in.
    SolverNames(Vec<DefinedName>),
}

/// What [`Book::apply_batch`] did, for [`Book::undo_batch`] to take back;
/// and what that returns, to make it again.
#[derive(Debug, Clone)]
pub struct BatchUndo {
    sheet: SheetId,
    /// In the order to run them.
    steps: Vec<Step>,
}

impl BatchUndo {
    pub fn sheet(&self) -> SheetId {
        self.sheet
    }

    /// Whether it only changed the sheet's scenarios, or showed one: what
    /// a protected sheet allows, its locked cells left alone.
    pub fn of_scenarios(&self) -> bool {
        let of = |s: &Step| matches!(s, Step::Scenarios(_) | Step::Inputs(_) | Step::Formats(_));
        self.steps.iter().all(of) && self.steps.iter().any(|s| matches!(s, Step::Scenarios(_)))
    }
}

/// Why a batch was not made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchError {
    Lines(LinesError),
    Outline(OutlineError),
    /// Cells of a pivot table would be written.
    Pivot,
    /// Some of a data table's results would be written, and not all.
    DataTable(DataTableError),
}

impl std::fmt::Display for BatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Lines(e) => e.fmt(f),
            Self::Outline(e) => e.fmt(f),
            Self::Pivot => f.write_str("You can\u{2019}t change this part of a PivotTable"),
            Self::DataTable(e) => f.write_str(e.message()),
        }
    }
}

impl std::error::Error for BatchError {}

impl Book {
    /// Makes `edits` on `sheet` in order, or none of them.
    pub fn apply_batch(
        &mut self,
        sheet: SheetId,
        edits: Vec<SheetEdit>,
    ) -> Result<BatchUndo, BatchError> {
        let mut steps = Vec::with_capacity(edits.len());
        let mut edits = edits.into_iter().peekable();
        while let Some(edit) = edits.next() {
            let made = match edit {
                SheetEdit::Lines(first) => {
                    let mut lines = vec![first];
                    while let Some(SheetEdit::Lines(next)) =
                        edits.next_if(|e| matches!(e, SheetEdit::Lines(_)))
                    {
                        lines.push(next);
                    }
                    self.apply_lines(sheet, lines, &mut steps)
                }
                SheetEdit::Inputs(cells) => {
                    let cells = cells
                        .into_iter()
                        .map(|(at, text)| (sheet, at, CellInput::made(text)));
                    let cells: Vec<_> = cells.collect();
                    let entered: Vec<_> = cells.iter().map(|(s, at, _)| (*s, *at)).collect();
                    let made = self.write_cells(sheet, cells, &mut steps);
                    if made.is_ok() {
                        self.imply_formats(&entered);
                    }
                    made
                }
                SheetEdit::Numbers(cells) => {
                    let cells = cells.into_iter().map(|(at, value)| {
                        let format = None;
                        (sheet, at, CellInput::Number { value, format })
                    });
                    self.write_cells(sheet, cells.collect(), &mut steps)
                }
                SheetEdit::Solution(values) => {
                    let cells = self.solution_inputs(sheet, &values);
                    self.write_cells(sheet, cells, &mut steps)
                }
                edit => self.apply_edit(sheet, edit).map(|step| steps.push(step)),
            };
            match made {
                Ok(()) => {}
                Err(e) => {
                    steps.reverse();
                    self.undo_batch(BatchUndo { sheet, steps });
                    return Err(e);
                }
            }
        }
        steps.reverse();
        self.styles_laid(&steps);
        Ok(BatchUndo { sheet, steps })
    }

    /// Takes back what a batch did (or makes again what was taken back),
    /// returning what reverses that.
    pub fn undo_batch(&mut self, undo: BatchUndo) -> BatchUndo {
        let sheet = undo.sheet;
        let mut steps: Vec<Step> = undo
            .steps
            .into_iter()
            .filter_map(|step| self.revert_step(sheet, step))
            .collect();
        steps.reverse();
        self.styles_laid(&steps);
        BatchUndo { sheet, steps }
    }

    /// Works out the formulas that read how cells look, once for all the
    /// styles a batch laid or took away.
    fn styles_laid(&mut self, steps: &[Step]) {
        let styled = |s: &Step| matches!(s, Step::StyleUndo(_) | Step::StyleRedo(..));
        if steps.iter().any(styled) {
            self.appearance_changed();
        }
    }

    /// Edits of lines one after another, in one pass over the sheet when
    /// the book takes them so. Those made are in `steps`, refused or not.
    fn apply_lines(
        &mut self,
        sheet: SheetId,
        edits: Vec<LineEdit>,
        steps: &mut Vec<Step>,
    ) -> Result<(), BatchError> {
        let passes = match self.takes_runs(sheet, &edits) {
            true => vec![edits],
            false => edits.into_iter().map(|e| vec![e]).collect(),
        };
        for pass in passes {
            let undo = self.edit_runs(sheet, pass).map_err(BatchError::Lines)?;
            steps.push(Step::LinesUndo(Box::new(undo)));
        }
        Ok(())
    }

    /// Writes cells, as every other change does refusing a pivot table's
    /// and part of a data table's; a data table written over whole ends.
    fn write_cells(
        &mut self,
        sheet: SheetId,
        cells: Vec<(SheetId, CellRef, CellInput)>,
        steps: &mut Vec<Step>,
    ) -> Result<(), BatchError> {
        if cells
            .iter()
            .any(|(_, at, _)| self.pivot_at(sheet, *at).is_some())
        {
            return Err(BatchError::Pivot);
        }
        let mut ended = Vec::new();
        if !self.data_tables(sheet).is_empty() {
            let written: BTreeSet<CellRef> = cells.iter().map(|(_, at, _)| *at).collect();
            ended = self
                .data_tables_written(sheet, &written)
                .map_err(BatchError::DataTable)?;
        }
        if !ended.is_empty() {
            steps.push(Step::DataTables(self.data_tables(sheet).to_vec()));
            self.end_data_tables(sheet, &ended);
        }
        steps.push(Step::Inputs(self.apply_inputs(&cells)));
        Ok(())
    }

    fn apply_edit(&mut self, sheet: SheetId, edit: SheetEdit) -> Result<Step, BatchError> {
        Ok(match edit {
            SheetEdit::Lines(edit) => Step::LinesUndo(Box::new(
                self.edit_lines(sheet, edit).map_err(BatchError::Lines)?,
            )),
            SheetEdit::Inputs(_) | SheetEdit::Numbers(_) | SheetEdit::Solution(_) => {
                unreachable!("written by `write_cells`")
            }
            SheetEdit::Unmerge(range) => {
                let before = self.merges(sheet).to_vec();
                self.unmerge(sheet, range);
                Step::Merges(before)
            }
            SheetEdit::Style(range, patch) => {
                Step::StyleUndo(Box::new(self.lay_style(sheet, &[range], patch)))
            }
            SheetEdit::Format(range, format) => {
                let before = self.format_layers(sheet).to_vec();
                self.set_format(sheet, range, format);
                Step::Formats(before)
            }
            SheetEdit::Outline {
                axis,
                clear,
                levels,
                summary_before,
            } => Step::Outline(Box::new(
                self.set_outline(sheet, axis, clear, &levels, summary_before)
                    .map_err(BatchError::Outline)?,
            )),
            SheetEdit::HideRows(rows, hidden) => Step::Outline(Box::new(
                self.hide_lines(sheet, Axis::Rows, rows, hidden)
                    .map_err(BatchError::Outline)?,
            )),
            SheetEdit::KeepRows { rows, keep } => {
                if self.pivot_in(sheet, rows).is_some() {
                    return Err(BatchError::Pivot);
                }
                Step::KeepUndo(Box::new(self.keep_rows(sheet, rows, keep)))
            }
            SheetEdit::RowBreaks { remove, add } => {
                let before = self.page_setup(sheet).clone();
                let mut setup = before.clone();
                let mut breaks: BTreeSet<u32> = setup.row_breaks.iter().copied().collect();
                for row in remove {
                    breaks.remove(&row);
                }
                breaks.extend(add);
                setup.row_breaks = breaks.into_iter().collect();
                self.set_page_setup(sheet, setup);
                Step::Page(Box::new(before))
            }
            SheetEdit::AdvancedFilter { list, hidden } => {
                let before = (self.filter_snapshot(sheet), self.tables().to_vec());
                self.lay_advanced_filter(sheet, list, hidden);
                Step::Filter(Box::new(before))
            }
            SheetEdit::Consolidation(c) => {
                Step::Consolidation(self.set_consolidation(sheet, c.map(|c| *c)).map(Box::new))
            }
            SheetEdit::Scenarios(s) => {
                Step::Scenarios(self.set_scenarios(sheet, s.map(|s| *s)).map(Box::new))
            }
            SheetEdit::SolverModel(model) => {
                Step::SolverNames(self.set_solver_model(sheet, model.as_deref()))
            }
            SheetEdit::Name { name, formula } => self.set_name(sheet, name, formula),
        })
    }

    /// Defines the sheet's own `name`, or takes it away.
    fn set_name(&mut self, sheet: SheetId, name: &'static str, formula: Option<String>) -> Step {
        let before = self.name_formula(name, Some(sheet)).map(str::to_owned);
        match formula {
            // The names and definitions the tools write are sound.
            Some(formula) => drop(self.define_name(name, Some(sheet), &formula)),
            None => drop(self.remove_name(name, Some(sheet))),
        }
        Step::Name(name, before)
    }

    /// Reverses one step, returning the step that reverses that. `None`
    /// for an edit that cannot be made again, which the book being as it
    /// was when the edit first worked rules out.
    fn revert_step(&mut self, sheet: SheetId, step: Step) -> Option<Step> {
        Some(match step {
            Step::LinesUndo(undo) => {
                let (_, edits) = self.undo_lines(*undo);
                Step::LinesRedo(edits)
            }
            Step::LinesRedo(edits) => Step::LinesUndo(Box::new(self.edit_runs(sheet, edits).ok()?)),
            Step::Inputs(cells) => Step::Inputs(self.restore_inputs(&cells)),
            Step::StyleUndo(edit) => {
                let (ranges, patch) = (edit.ranges().to_vec(), edit.patch());
                self.undo_style(*edit);
                Step::StyleRedo(ranges, patch)
            }
            Step::StyleRedo(ranges, patch) => {
                Step::StyleUndo(Box::new(self.lay_style(sheet, &ranges, patch)))
            }
            Step::Formats(layers) => {
                let now = self.format_layers(sheet).to_vec();
                self.set_format_layers(sheet, layers);
                Step::Formats(now)
            }
            Step::Outline(undo) => Step::Outline(Box::new(self.undo_outline(*undo))),
            Step::Merges(merges) => {
                let now = self.merges(sheet).to_vec();
                self.set_merges(sheet, merges);
                Step::Merges(now)
            }
            Step::DataTables(tables) => Step::DataTables(self.set_data_tables(sheet, tables)),
            Step::KeepUndo(undo) => {
                let (rows, keep) = self.undo_keep_rows(sheet, *undo);
                Step::KeepRedo(rows, keep)
            }
            Step::KeepRedo(rows, keep) => {
                Step::KeepUndo(Box::new(self.keep_rows(sheet, rows, keep)))
            }
            Step::Filter(before) => {
                let now = (self.filter_snapshot(sheet), self.tables().to_vec());
                let (filter, tables) = *before;
                if tables != now.1 {
                    self.set_tables(tables);
                }
                self.restore_filter(sheet, filter);
                Step::Filter(Box::new(now))
            }
            Step::Consolidation(c) => {
                Step::Consolidation(self.set_consolidation(sheet, c.map(|c| *c)).map(Box::new))
            }
            Step::Scenarios(s) => {
                Step::Scenarios(self.set_scenarios(sheet, s.map(|s| *s)).map(Box::new))
            }
            Step::SolverNames(names) => Step::SolverNames(self.put_solver_names(sheet, names)),
            Step::Name(name, formula) => self.set_name(sheet, name, formula),
            Step::Page(setup) => {
                let now = self.page_setup(sheet).clone();
                self.set_page_setup(sheet, *setup);
                Step::Page(Box::new(now))
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: SheetId = SheetId(0);

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn cells(book: &Book) -> String {
        let Some(used) = book.used_range(S) else {
            return String::new();
        };
        (used.start.row..=used.end.row)
            .flat_map(|row| (used.start.col..=used.end.col).map(move |col| CellRef::new(row, col)))
            .filter_map(|c| Some(format!("{c}={}", book.input(S, c)?)))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn a_batch_is_made_undone_and_made_again_as_one() {
        let mut book = Book::new();
        for (cell, input) in [("A1", "1"), ("A2", "2"), ("B2", "=A1+A2")] {
            book.set_input(S, at(cell), input).unwrap();
        }
        let before = cells(&book);
        let edits = vec![
            SheetEdit::Lines(LineEdit::insert(Axis::Rows, 1, 1)),
            SheetEdit::Inputs(vec![(at("A2"), "mid".into()), (at("C1"), "=B3".into())]),
            SheetEdit::Style(
                CellRange::new(at("A2"), at("A2")),
                StylePatch {
                    bold: Some(true),
                    ..StylePatch::default()
                },
            ),
            SheetEdit::Outline {
                axis: Axis::Rows,
                clear: None,
                levels: vec![(0, 1), (1, 1)],
                summary_before: Some(true),
            },
            SheetEdit::RowBreaks {
                remove: vec![],
                add: vec![2],
            },
        ];
        let undo = book.apply_batch(S, edits).unwrap();
        let after = cells(&book);
        assert_eq!(after, "A1=1 C1==B3 A2=mid A3=2 B3==A1+A3");
        assert!(book.style_at(S, at("A2")).bold);
        assert_eq!(book.outline_level(S, Axis::Rows, 1), 1);
        assert!(book.outline_summary_before(S, Axis::Rows));
        assert_eq!(book.page_setup(S).row_breaks, [2].into());
        let redo = book.undo_batch(undo);
        assert_eq!(cells(&book), before);
        assert!(!book.style_at(S, at("A2")).bold);
        assert_eq!(book.outline_level(S, Axis::Rows, 1), 0);
        assert!(!book.outline_summary_before(S, Axis::Rows));
        assert!(book.page_setup(S).row_breaks.is_empty());
        let undo = book.undo_batch(redo);
        assert_eq!(cells(&book), after);
        assert!(book.style_at(S, at("A2")).bold);
        assert_eq!(book.page_setup(S).row_breaks, [2].into());
        book.undo_batch(undo);
        assert_eq!(cells(&book), before);
    }

    #[test]
    fn a_batch_one_of_whose_edits_is_refused_changes_nothing() {
        let mut book = Book::new();
        book.set_input(S, at("A1"), "top").unwrap();
        let last = CellRef::new(crate::MAX_ROWS - 1, 0);
        book.set_input(S, last, "end").unwrap();
        let edits = vec![
            SheetEdit::Inputs(vec![(at("B1"), "written".into())]),
            SheetEdit::Lines(LineEdit::insert(Axis::Rows, 1, 1)),
        ];
        assert_eq!(
            book.apply_batch(S, edits).unwrap_err(),
            BatchError::Lines(LinesError::WouldPushOff(Axis::Rows))
        );
        assert_eq!(book.input(S, at("B1")), None);
        assert_eq!(book.input(S, last).as_deref(), Some("end"));
    }

    #[test]
    fn a_pivot_tables_cells_are_not_written() {
        let mut book = Book::new();
        book.set_input(S, at("H3"), "Row Labels").unwrap();
        let index = book.add_pivot_table(crate::PivotTable::new("PT1", S, at("H3")));
        assert_eq!(book.pivot_at(S, at("H3")), Some(index));
        let typed = |cell: &str| (at(cell), "7".to_owned());
        let edits = vec![SheetEdit::Inputs(vec![typed("G3"), typed("H3")])];
        assert_eq!(book.apply_batch(S, edits).unwrap_err(), BatchError::Pivot);
        assert_eq!(book.input(S, at("G3")), None);
        assert_eq!(book.input(S, at("H3")).as_deref(), Some("Row Labels"));
    }

    #[test]
    fn rows_of_a_pivot_table_do_not_move() {
        let mut book = Book::new();
        for cell in ["G3", "G4"] {
            book.set_input(S, at(cell), "x").unwrap();
        }
        book.add_pivot_table(crate::PivotTable::new("PT1", S, at("H3")));
        let remove = |book: &mut Book, end: &str| {
            let list = CellRange::new(at("G3"), at(end));
            let found = book.remove_duplicates_edits(S, list, &[6], false).unwrap();
            assert_eq!(found.removed, 1);
            book.apply_batch(S, found.edits).map(drop)
        };
        assert_eq!(remove(&mut book, "H4"), Err(BatchError::Pivot));
        assert_eq!(cells(&book), "G3=x G4=x");
        assert_eq!(remove(&mut book, "G4"), Ok(()));
        assert_eq!(cells(&book), "G3=x");
    }

    #[test]
    fn a_data_table_is_written_over_whole_or_not_at_all() {
        let mut book = Book::new();
        for (cell, input) in [("C1", "=B9*2"), ("B2", "1"), ("B3", "2"), ("B9", "5")] {
            book.set_input(S, at(cell), input).unwrap();
        }
        let block = CellRange::new(at("B1"), at("C3"));
        book.make_data_table(S, block, None, Some(at("B9")))
            .unwrap();
        let tables = book.data_tables(S).to_vec();
        assert_eq!(tables.len(), 1);
        let write = |cells: &[&str]| {
            let cells = cells.iter().map(|c| (at(c), "7".to_owned())).collect();
            vec![
                SheetEdit::Inputs(vec![(at("E1"), "x".into())]),
                SheetEdit::Inputs(cells),
            ]
        };
        let refused = book.apply_batch(S, write(&["C2"])).unwrap_err();
        assert!(matches!(refused, BatchError::DataTable(_)));
        assert_eq!(book.input(S, at("E1")), None);
        let undo = book.apply_batch(S, write(&["C2", "C3"])).unwrap();
        assert!(book.data_tables(S).is_empty());
        let redo = book.undo_batch(undo);
        assert_eq!(book.data_tables(S), tables);
        assert_eq!(book.display(S, at("C3")).as_deref(), Some("4"));
        book.undo_batch(redo);
        assert!(book.data_tables(S).is_empty());
        assert_eq!(book.display(S, at("C3")).as_deref(), Some("7"));
    }

    /// Runs of rows put in or taken out in one pass leave the book as the
    /// same edits made one at a time do, and so does undoing them.
    #[test]
    fn rows_edited_in_one_pass_end_up_as_in_turn() {
        let mut book = Book::new();
        let other = book.add_sheet(None, None).unwrap();
        for row in 1..=30 {
            let typed = [
                (S, format!("A{row}"), format!("{row}")),
                (S, format!("B{row}"), format!("=A{row}*2")),
                (S, format!("C{row}"), format!("=SUM(A$1:A{row})")),
                (other, format!("A{row}"), format!("=Sheet1!B{row}+1")),
            ];
            for (sheet, cell, input) in typed {
                book.set_input(sheet, at(&cell), &input).unwrap();
            }
        }
        book.set_input(S, at("E5"), "=SUM(A:A)+SUM(A8:A12)")
            .unwrap();
        book.set_input(S, at("E20"), "=ROW(A9:A11)").unwrap();
        let range = |s: &str| crate::print::parse_range(s).unwrap();
        let bold = StylePatch {
            bold: Some(true),
            ..StylePatch::default()
        };
        book.set_style(S, range("A4:B9"), bold);
        book.set_style(S, range("A12"), bold);
        book.set_format(S, range("A7:A20"), NumberFormat::new("0.00"));
        book.merge(S, range("G8:H12")).unwrap();
        book.set_outline(S, Axis::Rows, None, &[(5, 1), (6, 1), (7, 2)], None)
            .unwrap();
        book.hide_lines(S, Axis::Rows, 14..=15, true).unwrap();
        let look = |book: &Book| {
            let mut out = String::new();
            for row in 0..50 {
                for col in 0..8 {
                    let c = CellRef::new(row, col);
                    out += &format!("{:?} {:?} ", book.input(S, c), book.display(S, c));
                    out += &format!("{:?} {:?} ", book.style_at(S, c).bold, book.format_at(S, c));
                }
                let c = CellRef::new(row, 0);
                out += &format!("{:?} {:?} ", book.input(other, c), book.display(other, c));
                out += &format!("{} ", book.outline_level(S, Axis::Rows, row));
                out += &format!("{}\n", book.is_line_hidden(S, Axis::Rows, row));
            }
            out + &format!("{:?}", book.merges(S))
        };
        let insert = |start, count| LineEdit::insert(Axis::Rows, start, count);
        let delete = |start, count| LineEdit::delete(Axis::Rows, start, count);
        for edits in [
            vec![insert(0, 1), insert(6, 2), insert(10, 1), insert(16, 3)],
            vec![delete(25, 2), delete(14, 1), delete(8, 3), delete(0, 1)],
            // Another order is made in turn.
            vec![insert(9, 1), insert(4, 1), delete(2, 1)],
        ] {
            let mut turns = book.clone();
            for edit in &edits {
                turns.edit_lines(S, *edit).unwrap();
            }
            let mut once = book.clone();
            let batch = edits.iter().copied().map(SheetEdit::Lines).collect();
            let undo = once.apply_batch(S, batch).unwrap();
            assert_eq!(look(&once), look(&turns), "{edits:?}");
            let redo = once.undo_batch(undo);
            assert_eq!(look(&once), look(&book), "{edits:?}");
            once.undo_batch(redo);
            assert_eq!(look(&once), look(&turns), "{edits:?}");
        }
    }
}
