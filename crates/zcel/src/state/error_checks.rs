//! Error checking over the grid: the cells with a green corner, and the
//! steps of the Error Checking dialog. The rules are the engine's
//! (`zcel_core/src/book/error_check.rs`); which are switched on is the
//! application's setting, held by every window.

use zcel_core::{
    CellInput, CellRange, CellRef, ErrorCheck, ErrorCheckOptions, IgnoredError, NumberFormat,
    SheetId, StylePatch,
};

use super::{Change, FormatLayers, FormatStep, GridState};

/// The marked cells of the parts of the sheet last drawn, kept until
/// the book, the sheet or the rules change.
#[derive(Debug, Clone, Default)]
pub(super) struct MarkCache {
    of: Option<(SheetId, u64, ErrorCheckOptions)>,
    parts: Vec<(CellRange, Vec<CellRef>)>,
}

/// The parts kept: four panes, each with its frozen lines, and some to
/// scroll back to.
const PARTS: usize = 32;

/// What the dialog's first button does to the cell shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorFix {
    ConvertToNumber,
    /// Gives the year this century.
    Century(u8),
    /// The formula of the cells above and below, or left and right.
    CopyFormula,
    Lock,
    /// Grows the formula's range over the numbers beside it.
    IncludeCells,
    /// The formula of the table column the cell is in.
    ColumnFormula,
    /// The number format of the cell the formula reads.
    UpdateFormat,
}

impl GridState {
    pub fn error_options(&self) -> ErrorCheckOptions {
        self.error_options
    }

    pub fn set_error_options(&mut self, options: ErrorCheckOptions) {
        self.error_options = options;
    }

    /// The cells of `range` with a green corner.
    pub fn marked_cells(&self, range: CellRange) -> Vec<CellRef> {
        if !self.error_options.background {
            return Vec::new();
        }
        let of = Some((self.sheet, self.revision, self.error_options));
        let mut cache = self.error_marks.borrow_mut();
        if cache.of != of {
            cache.of = of;
            cache.parts.clear();
        }
        if let Some((_, cells)) = cache.parts.iter().find(|(part, _)| *part == range) {
            return cells.clone();
        }
        let marked = self
            .book
            .marked_errors(self.sheet, range, &self.error_options);
        let cells: Vec<CellRef> = marked.into_iter().map(|(at, _)| at).collect();
        if cache.parts.len() >= PARTS {
            cache.parts.remove(0);
        }
        cache.parts.push((range, cells.clone()));
        cells
    }

    /// The error the dialog shows at `from` or the first after it, or
    /// with `back` before it. Background checking off hides the corners
    /// only.
    pub fn error_from(&self, from: CellRef, back: bool) -> Option<(CellRef, ErrorCheck)> {
        let mut options = self.error_options;
        options.background = true;
        self.book
            .marked_error_from(self.sheet, from, back, &options)
    }

    /// The error after the cell `at`, or with `back` before it.
    pub fn error_beside(&self, at: CellRef, back: bool) -> Option<(CellRef, ErrorCheck)> {
        let from = if back {
            match at.col.checked_sub(1) {
                Some(col) => CellRef::new(at.row, col),
                None => CellRef::new(at.row.checked_sub(1)?, zcel_core::MAX_COLS - 1),
            }
        } else {
            CellRef::new(at.row, at.col + 1)
        };
        self.error_from(from, back)
    }

    /// The rule that marks the active cell with a green corner.
    pub fn active_error(&self) -> Option<ErrorCheck> {
        self.book
            .error_check(self.sheet, self.active, &self.error_options)
    }

    /// The selected cells `check` marks: what the menu beside the active
    /// cell acts on.
    pub fn selected_errors(&self, check: ErrorCheck) -> Vec<CellRef> {
        self.book
            .marked_errors(self.sheet, self.selection(), &self.error_options)
            .into_iter()
            .filter(|(_, marked)| *marked == check)
            .map(|(at, _)| at)
            .collect()
    }

    /// Ignore Error: the rule no longer marks the cells, as one undoable
    /// step.
    pub fn ignore_errors(&mut self, cells: &[CellRef], check: ErrorCheck) {
        if cells.is_empty() {
            return;
        }
        let view = self.view();
        let mut ignored = self.book.ignored_errors(self.sheet).to_vec();
        ignored.extend(runs(cells).into_iter().map(|range| IgnoredError {
            range,
            checks: vec![check],
        }));
        let before = self.book.set_ignored_errors(self.sheet, ignored);
        self.record_ignored(before, view);
    }

    /// Reset Ignored Errors: every error of the sheet counts again.
    pub fn reset_ignored_errors(&mut self) {
        if self.book.ignored_errors(self.sheet).is_empty() {
            return;
        }
        let view = self.view();
        let before = self.book.set_ignored_errors(self.sheet, Vec::new());
        self.record_ignored(before, view);
    }

    fn record_ignored(&mut self, before: Vec<IgnoredError>, view: super::View) {
        self.revision += 1;
        self.push_change(Change {
            ignored: Some((self.sheet, before)),
            ..Change::at(view)
        });
    }

    /// The fixes the dialog offers for `check` in the cell, with their
    /// buttons' words.
    pub fn error_fixes(&self, at: CellRef, check: ErrorCheck) -> Vec<(ErrorFix, String)> {
        match check {
            ErrorCheck::NumberAsText => self
                .book
                .number_of_text(self.sheet, at)
                .map(|_| (ErrorFix::ConvertToNumber, "Convert to Number".to_owned()))
                .into_iter()
                .collect(),
            ErrorCheck::TextDate => [19, 20]
                .map(|century| {
                    let words = format!("Convert XX to {century}XX");
                    (ErrorFix::Century(century), words)
                })
                .to_vec(),
            ErrorCheck::InconsistentFormula => self
                .book
                .formula_of_neighbours(self.sheet, at)
                .map(|(_, above)| {
                    let side = if above { "Above" } else { "Left" };
                    (ErrorFix::CopyFormula, format!("Copy Formula from {side}"))
                })
                .into_iter()
                .collect(),
            ErrorCheck::UnlockedFormula => vec![(ErrorFix::Lock, "Lock Cell".to_owned())],
            ErrorCheck::OmitsCells => self
                .book
                .formula_including_cells(self.sheet, at)
                .map(|_| {
                    let words = "Update Formula to Include Cells".to_owned();
                    (ErrorFix::IncludeCells, words)
                })
                .into_iter()
                .collect(),
            ErrorCheck::InconsistentColumnFormula => self
                .book
                .column_formula_at(self.sheet, at)
                .map(|_| {
                    let words = "Restore to Calculated Column Formula".to_owned();
                    (ErrorFix::ColumnFormula, words)
                })
                .into_iter()
                .collect(),
            ErrorCheck::MisleadingFormat => self
                .book
                .format_read_by(self.sheet, at)
                .map(|_| (ErrorFix::UpdateFormat, "Update Format".to_owned()))
                .into_iter()
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Puts the cells right, as one undoable step.
    pub fn fix_errors(&mut self, cells: &[CellRef], fix: ErrorFix) {
        let (sheet, view) = (self.sheet, self.view());
        let mut step = Change::at(view);
        let input = |at: CellRef| {
            let input = match fix {
                ErrorFix::ConvertToNumber => CellInput::Number {
                    value: self.book.number_of_text(sheet, at)?,
                    format: None,
                },
                ErrorFix::Century(century) => {
                    CellInput::Typed(self.book.text_date_in(sheet, at, century)?)
                }
                ErrorFix::CopyFormula => {
                    CellInput::Typed(self.book.formula_of_neighbours(sheet, at)?.0)
                }
                ErrorFix::IncludeCells => {
                    CellInput::Typed(self.book.formula_including_cells(sheet, at)?)
                }
                ErrorFix::ColumnFormula => {
                    CellInput::Typed(self.book.column_formula_at(sheet, at)?)
                }
                ErrorFix::Lock | ErrorFix::UpdateFormat => return None,
            };
            Some((sheet, at, input))
        };
        let inputs: Vec<(SheetId, CellRef, CellInput)> =
            cells.iter().filter_map(|at| input(*at)).collect();
        // A cell formatted as Text would take a number typed into it as
        // text again: it becomes General.
        let text: Vec<CellRef> = inputs
            .iter()
            .map(|(_, at, _)| *at)
            .filter(|at| {
                fix == ErrorFix::ConvertToNumber
                    && self
                        .book
                        .format_at(sheet, *at)
                        .is_some_and(NumberFormat::is_text)
            })
            .collect();
        let locked = match fix {
            ErrorFix::Lock => runs(cells),
            _ => Vec::new(),
        };
        let formats: Vec<(CellRef, NumberFormat)> = match fix {
            ErrorFix::UpdateFormat => cells
                .iter()
                .filter_map(|at| Some((*at, self.book.format_read_by(sheet, *at)?)))
                .collect(),
            _ => Vec::new(),
        };
        if inputs.is_empty() && locked.is_empty() && formats.is_empty() {
            return;
        }
        if !text.is_empty() || !locked.is_empty() || !formats.is_empty() {
            step.formats = Some(FormatStep::Layers(FormatLayers::capture(&self.book, sheet)));
        }
        for range in runs(&text) {
            self.book.set_format(sheet, range, NumberFormat::general());
        }
        for (at, format) in formats {
            self.book.set_format(sheet, CellRange::single(at), format);
        }
        for range in locked {
            let patch = StylePatch {
                unlocked: Some(false),
                ..StylePatch::default()
            };
            self.book.set_style(sheet, range, patch);
        }
        step.edits = self.book.apply_inputs(&inputs);
        self.revision += 1;
        self.push_change(step);
    }
}

/// The cells as ranges one column wide, those under one another together.
fn runs(cells: &[CellRef]) -> Vec<CellRange> {
    let mut cells = cells.to_vec();
    cells.sort_unstable_by_key(|at| (at.col, at.row));
    let mut runs: Vec<CellRange> = Vec::new();
    for at in cells {
        match runs.last_mut() {
            Some(run) if run.end.col == at.col && run.end.row + 1 == at.row => run.end = at,
            _ => runs.push(CellRange::single(at)),
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::super::tests::state;
    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn with(cells: &[(&str, &str)]) -> GridState {
        let mut s = state();
        for (cell, input) in cells {
            s.set_cell(at(cell), input).unwrap();
        }
        s
    }

    fn marked(s: &GridState) -> Vec<String> {
        s.marked_cells(CellRange::new(at("F1"), at("K20")))
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn ignoring_takes_the_corner_away_and_undo_puts_it_back() {
        let mut s = with(&[("F1", "'7"), ("F3", "=1/0")]);
        assert_eq!(marked(&s), ["F1", "F3"]);
        s.ignore_errors(&[at("F1")], ErrorCheck::NumberAsText);
        assert_eq!(marked(&s), ["F3"]);
        s.undo();
        assert_eq!(marked(&s), ["F1", "F3"]);
        s.redo();
        assert_eq!(marked(&s), ["F3"]);
        s.reset_ignored_errors();
        assert_eq!(marked(&s), ["F1", "F3"]);
        let mut options = s.error_options();
        options.set(ErrorCheck::EvaluatesToError, false);
        s.set_error_options(options);
        assert_eq!(marked(&s), ["F1"]);
        options.background = false;
        s.set_error_options(options);
        assert!(marked(&s).is_empty());
        // The dialog goes on checking.
        let found = s.error_from(at("F1"), false);
        assert_eq!(found, Some((at("F1"), ErrorCheck::NumberAsText)));
        assert_eq!(s.error_beside(at("F1"), false), None);
    }

    #[test]
    fn text_is_converted_to_a_number_in_one_step() {
        let mut s = with(&[("F1", "'1,200"), ("F2", "=SUM(F1)")]);
        s.select(at("F1"), false);
        s.set_number_format(NumberFormat::new("@"));
        let (fix, words) = s.error_fixes(at("F1"), ErrorCheck::NumberAsText)[0].clone();
        assert_eq!(words, "Convert to Number");
        s.fix_errors(&[at("F1")], fix);
        assert_eq!(s.display(at("F2")).as_deref(), Some("1200"));
        assert!(!marked(&s).contains(&"F1".to_owned()));
        s.undo();
        assert_eq!(s.display(at("F2")).as_deref(), Some("0"));
        assert_eq!(s.display(at("F1")).as_deref(), Some("1,200"));
        assert!(
            s.book
                .format_at(s.sheet(), at("F1"))
                .is_some_and(NumberFormat::is_text)
        );
    }

    #[test]
    fn a_year_gets_its_century_and_a_formula_its_neighbours() {
        let mut s = with(&[
            ("F1", "'1/5/25"),
            ("H1", "=G1*2"),
            ("H2", "=G2*3"),
            ("H3", "=G3*2"),
        ]);
        let words = |s: &GridState, cell: &str, check| -> Vec<String> {
            let fixes = s.error_fixes(at(cell), check);
            fixes.into_iter().map(|(_, words)| words).collect()
        };
        assert_eq!(
            words(&s, "F1", ErrorCheck::TextDate),
            ["Convert XX to 19XX", "Convert XX to 20XX"]
        );
        assert_eq!(
            words(&s, "H2", ErrorCheck::InconsistentFormula),
            ["Copy Formula from Above"]
        );
        s.fix_errors(&[at("H2")], ErrorFix::CopyFormula);
        assert_eq!(s.input(at("H2")).as_deref(), Some("=G2*2"));
        s.fix_errors(&[at("F1")], ErrorFix::Century(20));
        assert!(marked(&s).is_empty());
        s.undo();
        s.undo();
        assert_eq!(s.input(at("H2")).as_deref(), Some("=G2*3"));
    }

    #[test]
    fn a_selection_is_put_right_or_ignored_at_once() {
        let mut s = with(&[
            ("F1", "'1"),
            ("F2", "'2"),
            ("F3", "words"),
            ("F4", "'4"),
            ("G1", "=1/0"),
            ("G4", "=SUM(F1:F4)"),
        ]);
        s.select(at("F1"), false);
        s.select(at("G4"), true);
        assert_eq!(s.active_error(), Some(ErrorCheck::NumberAsText));
        let cells = s.selected_errors(ErrorCheck::NumberAsText);
        assert_eq!(cells, [at("F1"), at("F2"), at("F4")]);
        s.ignore_errors(&cells, ErrorCheck::NumberAsText);
        assert_eq!(marked(&s), ["G1"]);
        let ranges: Vec<String> = s
            .book
            .ignored_errors(s.sheet())
            .iter()
            .map(|i| i.range.to_string())
            .collect();
        assert_eq!(ranges, ["F1:F2", "F4"]);
        s.undo();
        assert_eq!(marked(&s), ["F1", "G1", "F2", "F4"]);
        s.fix_errors(&cells, ErrorFix::ConvertToNumber);
        assert_eq!(s.display(at("G4")).as_deref(), Some("7"));
        s.undo();
        assert_eq!(s.display(at("G4")).as_deref(), Some("0"));
        s.redo();
        assert_eq!(s.display(at("G4")).as_deref(), Some("7"));
    }

    #[test]
    fn a_range_is_grown_and_a_format_taken_from_the_cell_read() {
        let mut s = with(&[
            ("F1", "1"),
            ("F2", "2"),
            ("F3", "3"),
            ("F4", "=SUM(F2:F3)"),
            ("H1", "45000"),
            ("I1", "=H1"),
        ]);
        s.select(at("H1"), false);
        s.set_number_format(NumberFormat::new("m/d/yyyy"));
        assert_eq!(marked(&s), ["I1", "F4"]);
        let (fix, words) = s.error_fixes(at("F4"), ErrorCheck::OmitsCells)[0].clone();
        assert_eq!(words, "Update Formula to Include Cells");
        s.fix_errors(&[at("F4")], fix);
        assert_eq!(s.input(at("F4")).as_deref(), Some("=SUM(F1:F3)"));
        let (fix, words) = s.error_fixes(at("I1"), ErrorCheck::MisleadingFormat)[0].clone();
        assert_eq!(words, "Update Format");
        let shown = s.display(at("H1"));
        s.fix_errors(&[at("I1")], fix);
        assert_eq!(s.display(at("I1")), shown);
        assert!(marked(&s).is_empty());
        s.undo();
        assert_eq!(s.display(at("I1")).as_deref(), Some("45000"));
        s.undo();
        assert_eq!(s.input(at("F4")).as_deref(), Some("=SUM(F2:F3)"));
        assert_eq!(marked(&s), ["I1", "F4"]);
    }

    #[test]
    fn an_odd_cell_of_a_table_column_gets_the_columns_formula_back() {
        let mut s = with(&[
            ("F1", "Thing"),
            ("G1", "Score"),
            ("H1", "Dbl"),
            ("F2", "ant"),
            ("G2", "1"),
            ("F3", "bee"),
            ("G3", "2"),
            ("F4", "cat"),
            ("G4", "3"),
        ]);
        let table = CellRange::new(at("F1"), at("H4"));
        s.insert_table(table, true).unwrap();
        s.select(at("H2"), false);
        s.type_text("=[@Score]*2");
        s.confirm(true);
        assert_eq!(s.input(at("H4")).as_deref(), Some("=[@Score]*2"));
        s.select(at("H3"), false);
        s.type_text("9");
        s.confirm(true);
        let check = ErrorCheck::InconsistentColumnFormula;
        let marked = s.book.error_check(s.sheet(), at("H3"), &s.error_options());
        assert_eq!(marked, Some(check));
        let (fix, words) = s.error_fixes(at("H3"), check)[0].clone();
        assert_eq!(words, "Restore to Calculated Column Formula");
        s.fix_errors(&[at("H3")], fix);
        assert_eq!(s.input(at("H3")).as_deref(), Some("=[@Score]*2"));
        assert_eq!(s.display(at("H3")).as_deref(), Some("4"));
        s.undo();
        assert_eq!(s.input(at("H3")).as_deref(), Some("9"));
    }
}
