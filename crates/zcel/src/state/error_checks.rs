//! Error checking over the grid: the cells with a green corner, and the
//! steps of the Error Checking dialog. The rules are the engine's
//! (`zcel_core/src/book/error_check.rs`); which are switched on is the
//! application's setting, held by every window.

use zcel_core::{
    CellInput, CellRange, CellRef, ErrorCheck, ErrorCheckOptions, IgnoredError, NumberFormat,
    SheetId, StylePatch,
};

use super::{Change, FormatLayers, FormatStep, GridState, StyleStep};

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

    /// Ignore Error: the rule no longer marks the cell, as one undoable
    /// step.
    pub fn ignore_error(&mut self, at: CellRef, check: ErrorCheck) {
        let view = self.view();
        let before = self
            .book
            .ignore_error(self.sheet, CellRange::single(at), check);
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
                .into_iter()
                .filter_map(|century| {
                    let text = self.book.text_date_in(self.sheet, at, century)?;
                    let year = text.get(text.len().checked_sub(2)?..)?.to_owned();
                    Some((
                        ErrorFix::Century(century),
                        format!("Convert {year} to {century}{year}"),
                    ))
                })
                .collect(),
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
            _ => Vec::new(),
        }
    }

    /// Puts the cell right, as one undoable step.
    pub fn fix_error(&mut self, at: CellRef, fix: ErrorFix) {
        let (sheet, view) = (self.sheet, self.view());
        let mut step = Change::at(view);
        match fix {
            ErrorFix::ConvertToNumber => {
                let Some(number) = self.book.number_of_text(sheet, at) else {
                    return;
                };
                // A cell formatted as Text would take it as text again
                // when next typed into.
                let text = self
                    .book
                    .format_at(sheet, at)
                    .is_some_and(NumberFormat::is_text);
                if text {
                    let before = FormatLayers::capture(&self.book, sheet);
                    step.formats = Some(FormatStep::Layers(before));
                    self.book
                        .set_format(sheet, CellRange::single(at), NumberFormat::general());
                }
                step.edits = self.book.set_number(sheet, at, number);
            }
            ErrorFix::Century(century) => {
                let Some(text) = self.book.text_date_in(sheet, at, century) else {
                    return;
                };
                step.edits = self
                    .book
                    .apply_inputs(&[(sheet, at, CellInput::Typed(text))]);
            }
            ErrorFix::CopyFormula => {
                let Some((formula, _)) = self.book.formula_of_neighbours(sheet, at) else {
                    return;
                };
                step.edits = self
                    .book
                    .apply_inputs(&[(sheet, at, CellInput::Typed(formula))]);
            }
            ErrorFix::Lock => {
                let patch = StylePatch {
                    unlocked: Some(false),
                    ..StylePatch::default()
                };
                let edit = self.book.set_style(sheet, CellRange::single(at), patch);
                step.formats = Some(FormatStep::Style(StyleStep::Undo(edit)));
            }
        }
        self.revision += 1;
        self.push_change(step);
    }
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
        s.ignore_error(at("F1"), ErrorCheck::NumberAsText);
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
        s.fix_error(at("F1"), fix);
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
            ["Convert 25 to 1925", "Convert 25 to 2025"]
        );
        assert_eq!(
            words(&s, "H2", ErrorCheck::InconsistentFormula),
            ["Copy Formula from Above"]
        );
        s.fix_error(at("H2"), ErrorFix::CopyFormula);
        assert_eq!(s.input(at("H2")).as_deref(), Some("=G2*2"));
        s.fix_error(at("F1"), ErrorFix::Century(20));
        assert!(marked(&s).is_empty());
        s.undo();
        s.undo();
        assert_eq!(s.input(at("H2")).as_deref(), Some("=G2*3"));
    }
}
