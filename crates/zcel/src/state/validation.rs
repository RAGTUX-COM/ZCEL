//! Data validation in the grid: setting and clearing rules on the
//! selection, checking entries as they are committed, the alert shown for
//! one that breaks its rule, input messages, list choices, and circling
//! invalid data.
//!
//! As in Excel, only typing (and choosing from a list) is checked: pasting
//! replaces the target's rules with the copied cells' rules, and filling
//! copies the source's rules along with its cells.

use zcel_core::formula::Mended;
use zcel_core::{
    CellRange, CellRef, DataValidation, ErrorStyle, SheetId, ValidationSnapshot,
    validation::{ValidationKind, formula_from_entry},
};

use super::areas::without;
use super::{Change, Clip, GridState};

/// What Excel says when an alert has no message of its own.
const DEFAULT_MESSAGE: &str =
    "This value doesn't match the data validation restrictions defined for this cell.";

/// Rules to put back, reversing a step that changed them.
#[derive(Debug, Clone)]
pub(super) struct ValidationStep(ValidationSnapshot);

impl ValidationStep {
    pub(super) fn capture(state: &GridState) -> Self {
        Self(state.book.validation_snapshot())
    }

    /// Puts these rules back and returns the ones they replaced.
    pub(super) fn restore(self, book: &mut zcel_core::Book) -> Self {
        Self(book.restore_validations(self.0))
    }
}

/// What the commit an alert interrupted was on its way to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Resume {
    Stay,
    /// Enter or Shift+Enter.
    Confirm(bool),
    /// Tab or Shift+Tab.
    Tab(bool),
    /// Moving to (or extending the selection to) a cell.
    Select(CellRef, bool),
    /// Ctrl+Enter, into all of the selection.
    All,
    /// Ctrl+Shift+Enter.
    Array,
}

/// An entry that breaks its cell's rule, or a formula with a mistake that
/// can be put right, waiting for the user's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationAlert {
    pub style: ErrorStyle,
    pub title: String,
    pub message: String,
    /// The formula offered in place of the one typed, in the language
    /// formulas are typed in.
    mended: Option<String>,
    resume: Resume,
}

/// How the user answered an alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertChoice {
    /// Keep the entry (Warning's Yes, Information's OK).
    Accept,
    /// Go back to editing it (Stop's Retry, Warning's No).
    Retry,
    /// Abandon it, leaving the cell as it was.
    Cancel,
}

impl ValidationAlert {
    /// The alert's headline and the text under it.
    pub fn text(&self) -> (String, Option<String>) {
        if let Some(mended) = &self.mended {
            return (
                "There is a mistake in the formula. Enter this instead?".to_owned(),
                Some(mended.clone()),
            );
        }
        let message = if self.message.trim().is_empty() {
            DEFAULT_MESSAGE
        } else {
            &self.message
        };
        let (headline, mut detail) = if self.title.trim().is_empty() {
            (message.to_owned(), None)
        } else {
            (self.title.clone(), Some(message.to_owned()))
        };
        if self.style == ErrorStyle::Warning {
            detail = Some(match detail {
                Some(d) => format!("{d}\n\nContinue?"),
                None => "Continue?".to_owned(),
            });
        }
        (headline, detail)
    }

    /// The buttons to offer, in order, with what each one means.
    pub fn buttons(&self) -> &'static [(&'static str, AlertChoice)] {
        if self.mended.is_some() {
            return &[("Yes", AlertChoice::Accept), ("No", AlertChoice::Retry)];
        }
        match self.style {
            ErrorStyle::Stop => &[
                ("Retry", AlertChoice::Retry),
                ("Cancel", AlertChoice::Cancel),
            ],
            ErrorStyle::Warning => &[
                ("Yes", AlertChoice::Accept),
                ("No", AlertChoice::Retry),
                ("Cancel", AlertChoice::Cancel),
            ],
            ErrorStyle::Information => {
                &[("OK", AlertChoice::Accept), ("Cancel", AlertChoice::Cancel)]
            }
        }
    }
}

impl ValidationAlert {
    /// What closing the alert without a button means: a formula offered a
    /// correction is not lost by it.
    pub fn dismissed(&self) -> AlertChoice {
        match self.mended {
            Some(_) => AlertChoice::Retry,
            None => AlertChoice::Cancel,
        }
    }
}

/// Validation state that is not part of the book.
#[derive(Debug, Default)]
pub(super) struct Validating {
    alert: Option<ValidationAlert>,
    /// An entry the user chose to keep despite its rule.
    accepted: Option<(SheetId, CellRef, String)>,
    /// Circling cells whose values break their rules.
    circles: bool,
}

impl GridState {
    /// Whether committing `text` to the active cell may go ahead. When the
    /// entry breaks the cell's rule and the rule shows an alert, this
    /// raises the alert and keeps the editor open instead.
    pub(super) fn passes_validation(&mut self, text: &str) -> bool {
        let (sheet, at) = (self.sheet, self.active);
        if self.input(at).unwrap_or_default() == text {
            return true;
        }
        if self.validating.accepted.take() == Some((sheet, at, text.to_owned())) {
            return true;
        }
        match self.book.check_entry(sheet, at, text) {
            Some(rule) if rule.show_error => {
                self.validating.alert = Some(ValidationAlert {
                    style: rule.error_style,
                    title: rule.error_title,
                    message: rule.error_message,
                    mended: None,
                    resume: Resume::Stay,
                });
                false
            }
            _ => true,
        }
    }

    /// The formula to enter for `text`: with its brackets closed when that
    /// is all it lacks. `None` when it cannot be entered as it is: it is
    /// then being edited again, with the reason given, or with the alert
    /// raised when there is a correction to offer.
    pub(super) fn mended_entry(&mut self, text: String) -> Option<String> {
        let refused = text
            .strip_prefix('=')
            // A lone `=` is text.
            .filter(|src| !src.is_empty())
            .and_then(|src| Some((src, self.book.check_formula(src).err()?)));
        let Some((src, why)) = refused else {
            return Some(text);
        };
        match self.book.mend_formula(src) {
            Some(Mended::Closed(whole)) => return Some(format!("={whole}")),
            Some(Mended::Offered(whole)) => {
                let shown = self
                    .shown_input(&format!("={whole}"), self.entry_cell())
                    .into_owned();
                self.validating.alert = Some(ValidationAlert {
                    style: ErrorStyle::Warning,
                    title: String::new(),
                    message: String::new(),
                    mended: Some(shown),
                    resume: Resume::Stay,
                });
            }
            None => {}
        }
        self.refuse_typed(&why.to_string());
        None
    }

    /// Notes what a refused commit was for, so keeping the entry finishes it.
    pub(super) fn refused(&mut self, resume: Resume) {
        if let Some(alert) = &mut self.validating.alert {
            alert.resume = resume;
        }
    }

    /// The alert waiting for an answer, if an entry broke its rule.
    pub fn validation_alert(&self) -> Option<&ValidationAlert> {
        self.validating.alert.as_ref()
    }

    /// Acts on the answer to the alert: keeps the entry and carries on
    /// with what committing it was for, goes back to editing it, or
    /// abandons it.
    pub fn resolve_alert(&mut self, choice: AlertChoice) {
        let Some(alert) = self.validating.alert.take() else {
            return;
        };
        match choice {
            AlertChoice::Accept => {
                if let (Some(mended), Some(e)) = (alert.mended, &mut self.editor) {
                    let end = mended.len();
                    e.buffer.rewrite(mended, end);
                } else {
                    let Some(text) = self.entered_input() else {
                        return;
                    };
                    // The rule was asked of the formula with its brackets
                    // closed.
                    let Some(text) = self.mended_entry(text) else {
                        return;
                    };
                    self.validating.accepted = Some((self.sheet, self.active, text));
                }
                match alert.resume {
                    Resume::Stay => {
                        self.commit();
                    }
                    Resume::Confirm(forward) => self.confirm(forward),
                    Resume::Tab(forward) => self.tab(forward),
                    Resume::Select(cell, extend) => self.select(cell, extend),
                    Resume::All => self.confirm_all(),
                    Resume::Array => self.confirm_array(),
                }
                self.validating.accepted = None;
            }
            AlertChoice::Retry => {
                if let Some(editor) = &mut self.editor {
                    editor.kind = super::EditKind::Edit;
                    editor.point = None;
                }
            }
            AlertChoice::Cancel => self.cancel(),
        }
    }

    // ---- Rules on the selection --------------------------------------------

    /// The active cell's rule, with formulas as seen from it, to start the
    /// validation dialog from.
    pub fn active_validation(&self) -> Option<DataValidation> {
        self.book
            .validation_at(self.sheet, self.active)
            .map(|rule| rule.validation_for(self.active))
    }

    /// Selects every cell of the sheet with the settings the active cell
    /// has, beside those selected: what "Apply these changes to all other
    /// cells with the same settings" changes. Settings are the same when
    /// everything is, the messages too, with the references of formulas
    /// moving with the cells.
    pub fn select_same_validation(&mut self) {
        let Some(settings) = self.active_validation() else {
            return;
        };
        let rules = self.book.validations(self.sheet).iter();
        let same = rules.filter(|r| r.validation_for(self.active) == settings);
        let same = same.flat_map(|r| r.ranges().to_vec());
        // What is selected stays, and the rest of the cells goes with it.
        let selected = self.areas();
        let rest = same.flat_map(|area| {
            selected.iter().fold(vec![area], |left, s| {
                left.into_iter().flat_map(|a| without(a, *s)).collect()
            })
        });
        let mut areas: Vec<CellRange> = rest.collect();
        areas.extend(selected);
        self.select_areas(areas, self.active);
    }

    /// Sets `validation` on the selection, its formulas written for the
    /// active cell, as one undoable step. A rule allowing any value with no
    /// messages clears the selection's rules instead.
    pub fn set_validation(&mut self, validation: DataValidation) -> Result<(), String> {
        if !self.commit() {
            return Ok(());
        }
        let empty = !validation.restricts()
            && validation.input_title.is_empty()
            && validation.input_message.is_empty();
        if empty {
            self.clear_validation();
            return Ok(());
        }
        for f in validation.formulas() {
            self.book.check_rule_formula(f)?;
        }
        let before = ValidationStep::capture(self);
        let undo_len = self.undo.len();
        // One rule over every area selected, as in Excel.
        self.book
            .set_validation(self.sheet, &self.areas(), self.active, validation)
            .map_err(|e| e.to_string())?;
        self.record_validation(before, undo_len);
        Ok(())
    }

    /// Removes every rule from the selection, as one undoable step.
    pub fn clear_validation(&mut self) {
        if !self.commit() {
            return;
        }
        let before = ValidationStep::capture(self);
        let undo_len = self.undo.len();
        for area in self.areas() {
            self.book.clear_validation(self.sheet, area);
        }
        self.record_validation(before, undo_len);
    }

    /// Makes a change to rules (from `before`) undoable: as part of the
    /// step pushed since the undo stack was `undo_len` long, or as a step
    /// of its own. Does nothing if the rules did not change.
    fn record_validation(&mut self, before: ValidationStep, undo_len: usize) {
        if self.book.validation_snapshot() == before.0 {
            return;
        }
        if self.undo.len() > undo_len
            && let Some(change) = self.undo.last_mut()
        {
            change.validation = Some(before);
            return;
        }
        self.revision += 1;
        self.push_change(Change {
            validation: Some(before),
            ..Change::at(self.view())
        });
    }

    /// Turns a dialog entry into a rule formula (see
    /// [`formula_from_entry`]), checking that it parses.
    pub fn validation_formula(
        &self,
        kind: ValidationKind,
        text: &str,
        what: &'static str,
    ) -> Result<String, String> {
        let formula = formula_from_entry(kind, text, what, self.book.date_system())
            .map_err(|e| e.to_string())?;
        self.book
            .check_formula(&formula)
            .map_err(|e| format!("The {what} is not a valid formula: {e}"))?;
        Ok(formula)
    }

    // ---- Pasting and filling -------------------------------------------------

    /// Gives the cells a paste wrote (`dest`, tiled from the clip at
    /// `origins`) the copied cells' rules. Text from other apps leaves the
    /// target's rules alone; a cut moves its rules.
    pub(super) fn paste_validations(
        &mut self,
        clip: &Clip,
        dest: CellRange,
        origins: &[CellRef],
        before: ValidationStep,
        undo_len: usize,
    ) {
        // Text from elsewhere brings no rules and leaves the cells' own.
        if clip.sheet.is_none() && clip.validations.is_empty() {
            return;
        }
        if clip.cut
            && clip.follow
            && let Some(source_sheet) = clip.sheet
        {
            self.book
                .move_validations(source_sheet, clip.source, self.sheet, dest);
            self.record_validation(before, undo_len);
            return;
        }
        if clip.cut
            && let Some(source_sheet) = clip.sheet
        {
            self.book.clear_validation(source_sheet, clip.source);
        }
        let offsets: Vec<(i64, i64)> = origins
            .iter()
            .map(|o| {
                (
                    i64::from(o.row) - i64::from(clip.source.start.row),
                    i64::from(o.col) - i64::from(clip.source.start.col),
                )
            })
            .collect();
        self.book
            .place_validations(self.sheet, dest, &clip.validations, &offsets);
        self.record_validation(before, undo_len);
    }

    /// Starts a fill: copies the rules of `source` over `dest`, repeating
    /// along the fill. Returns what [`GridState::end_fill_validations`]
    /// needs to make it part of the fill's step.
    pub(super) fn fill_validations(
        &mut self,
        source: CellRange,
        dest: CellRange,
        vertical: bool,
    ) -> (ValidationStep, usize) {
        let state = (ValidationStep::capture(self), self.undo.len());
        let (s0, len, d0, d1) = if vertical {
            (
                source.start.row,
                source.rows(),
                dest.start.row,
                dest.end.row,
            )
        } else {
            (
                source.start.col,
                source.cols(),
                dest.start.col,
                dest.end.col,
            )
        };
        let (s0, len) = (i64::from(s0), i64::from(len));
        let tile = |line: u32| (i64::from(line) - s0).div_euclid(len);
        let offsets: Vec<(i64, i64)> = (tile(d0)..=tile(d1))
            .map(|k| if vertical { (k * len, 0) } else { (0, k * len) })
            .collect();
        let parts = self.book.validations_in(self.sheet, source);
        self.book
            .place_validations(self.sheet, dest, &parts, &offsets);
        state
    }

    pub(super) fn end_fill_validations(&mut self, (before, undo_len): (ValidationStep, usize)) {
        self.record_validation(before, undo_len);
    }

    // ---- Showing rules -----------------------------------------------------

    /// The active cell's input message, as `(title, message)`, when its
    /// rule shows one.
    pub fn input_message(&self) -> Option<(&str, &str)> {
        let rule = self
            .book
            .validation_at(self.sheet, self.active)?
            .validation();
        let shown =
            rule.show_input && !(rule.input_title.is_empty() && rule.input_message.is_empty());
        shown.then_some((rule.input_title.as_str(), rule.input_message.as_str()))
    }

    /// Whether the active cell offers a dropdown of list values.
    pub fn has_list_dropdown(&self) -> bool {
        self.book
            .validation_at(self.sheet, self.active)
            .is_some_and(|r| {
                r.validation().kind == ValidationKind::List && r.validation().in_cell_dropdown
            })
    }

    /// The values the active cell's dropdown offers, as they display.
    pub fn list_choices(&self) -> Vec<String> {
        if !self.has_list_dropdown() {
            return Vec::new();
        }
        self.book
            .list_items(self.sheet, self.active)
            .unwrap_or_default()
    }

    /// Enters a value chosen from the active cell's dropdown, as one
    /// undoable step.
    pub fn pick_choice(&mut self, value: &str) {
        let (sheet, at) = (self.sheet, self.active);
        let input = self.book.placed_into(sheet, at, value);
        if self.editor.is_some()
            || self.input(at).as_deref() == Some(value) && self.book.holds_entry(sheet, at, value)
        {
            return;
        }
        self.clip = None;
        self.apply_inputs_with(vec![(sheet, at, input)], None);
    }

    pub fn circles_shown(&self) -> bool {
        self.validating.circles
    }

    /// Circles (or stops circling) cells whose values break their rules.
    pub fn show_circles(&mut self, on: bool) {
        self.validating.circles = on;
    }

    /// Cells of `range` on the current sheet to circle.
    pub fn circled_cells(&self, range: CellRange) -> Vec<CellRef> {
        if !self.validating.circles {
            return Vec::new();
        }
        self.book.invalid_cells(self.sheet, range)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::state;
    use super::*;
    use zcel_core::{Axis, CellValue, Direction, ValidationOp};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn whole(style: ErrorStyle) -> DataValidation {
        DataValidation {
            op: ValidationOp::Between,
            formula1: "1".into(),
            formula2: "10".into(),
            error_style: style,
            error_title: "Out of range".into(),
            error_message: "Enter 1 to 10".into(),
            input_title: "Quantity".into(),
            input_message: "A whole number".into(),
            ..DataValidation::new(ValidationKind::WholeNumber)
        }
    }

    /// A state with `rule` on A1:A9 and the active cell on A1.
    fn with_rule(rule: DataValidation) -> GridState {
        let mut s = state();
        s.select(at("A1"), false);
        s.select(at("A9"), true);
        s.set_validation(rule).unwrap();
        s.select(at("A1"), false);
        s
    }

    fn type_and_enter(s: &mut GridState, text: &str) {
        s.type_text(text);
        s.confirm(true);
    }

    /// Read from Excel 365: a rule takes a name for such a range, and not
    /// the range.
    #[test]
    fn a_rule_takes_no_joined_references() {
        let mut s = state();
        for refused in [
            "$A$1:INDEX($A:$A,3)",
            "$A$1:$A$3 $A$2:$A$9",
            "($A$1,$A$3)",
            "OFFSET($A$1:INDEX($A:$A,3),0,0)",
        ] {
            let rule = DataValidation {
                formula1: refused.to_owned(),
                ..DataValidation::new(ValidationKind::List)
            };
            assert!(s.set_validation(rule).is_err(), "{refused}");
        }
        assert!(!s.can_undo());
        s.book
            .define_name("Rng", None, "Sheet1!$A$1:INDEX(Sheet1!$A:$A,3)")
            .unwrap();
        for taken in ["Rng", "OFFSET($A$1,0,0,3,1)", "$A$1:$A$3"] {
            let rule = DataValidation {
                formula1: taken.to_owned(),
                ..DataValidation::new(ValidationKind::List)
            };
            s.set_validation(rule).unwrap();
        }
    }

    #[test]
    fn stop_alerts_refuse_entries_until_fixed_or_cancelled() {
        let mut s = with_rule(whole(ErrorStyle::Stop));
        type_and_enter(&mut s, "42");
        let alert = s.validation_alert().unwrap().clone();
        assert_eq!(alert.text().0, "Out of range");
        assert_eq!(alert.text().1.as_deref(), Some("Enter 1 to 10"));
        assert_eq!(alert.buttons().len(), 2);
        // Nothing was written, and the editor waits.
        assert_eq!(s.input(at("A1")), None);
        assert_eq!((s.active(), s.mode_label()), (at("A1"), "Enter"));

        s.resolve_alert(AlertChoice::Retry);
        assert_eq!(s.mode_label(), "Edit");
        assert_eq!(s.formula_text(), "42");
        s.backspace();
        s.confirm(true);
        assert!(s.validation_alert().is_none());
        assert_eq!(s.value(at("A1")), Some(&CellValue::Number(4.)));
        assert_eq!(s.active(), at("A2"));

        type_and_enter(&mut s, "0");
        s.resolve_alert(AlertChoice::Cancel);
        assert_eq!((s.input(at("A2")), s.mode_label()), (None, "Ready"));
    }

    #[test]
    fn warnings_and_information_can_keep_the_entry() {
        let mut s = with_rule(whole(ErrorStyle::Warning));
        type_and_enter(&mut s, "42");
        let alert = s.validation_alert().unwrap().clone();
        assert!(alert.text().1.unwrap().ends_with("Continue?"));
        s.resolve_alert(AlertChoice::Accept);
        // Kept, and Enter's move down happens.
        assert_eq!(s.input(at("A1")).as_deref(), Some("42"));
        assert_eq!(s.active(), at("A2"));
        // No: back to editing.
        type_and_enter(&mut s, "43");
        s.resolve_alert(AlertChoice::Retry);
        assert_eq!((s.active(), s.mode_label()), (at("A2"), "Edit"));
        s.cancel();

        let mut s = with_rule(whole(ErrorStyle::Information));
        s.type_text("99");
        s.tab(true);
        s.resolve_alert(AlertChoice::Accept);
        assert_eq!(
            (s.input(at("A1")).as_deref(), s.active()),
            (Some("99"), at("B1"))
        );
        // Arrow keys commit too, and move on once kept.
        s.select(at("A2"), false);
        s.type_text("0");
        s.arrow(Direction::Down, false);
        assert!(s.validation_alert().is_some());
        s.resolve_alert(AlertChoice::Accept);
        assert_eq!(
            (s.input(at("A2")).as_deref(), s.active()),
            (Some("0"), at("A3"))
        );
    }

    #[test]
    fn rules_without_an_alert_let_anything_in() {
        let mut s = with_rule(DataValidation {
            show_error: false,
            ..whole(ErrorStyle::Stop)
        });
        type_and_enter(&mut s, "42");
        assert!(s.validation_alert().is_none());
        assert_eq!(s.input(at("A1")).as_deref(), Some("42"));
    }

    #[test]
    fn setting_and_clearing_rules_is_undoable() {
        let mut s = with_rule(whole(ErrorStyle::Stop));
        assert_eq!(s.input_message(), Some(("Quantity", "A whole number")));
        assert_eq!(s.active_validation().unwrap().formula2, "10");
        s.select(at("A1"), false);
        s.select(at("A3"), true);
        s.clear_validation();
        s.select(at("A2"), false);
        assert_eq!(s.input_message(), None);
        s.undo();
        s.select(at("A2"), false);
        assert!(s.active_validation().is_some());
        s.undo();
        assert!(s.book.validations(s.sheet()).is_empty());
        s.redo();
        assert_eq!(s.book.validations(s.sheet()).len(), 1);
    }

    #[test]
    fn dialog_entries_become_formulas() {
        let s = state();
        let f = |kind, text| s.validation_formula(kind, text, "minimum");
        assert_eq!(f(ValidationKind::Date, "2026-01-01").unwrap(), "46023");
        assert_eq!(f(ValidationKind::List, "=$B$1:$B$4").unwrap(), "$B$1:$B$4");
        assert!(f(ValidationKind::Decimal, "=SUM(").is_err());
        assert_eq!(
            f(ValidationKind::Decimal, "").unwrap_err(),
            "Enter a minimum"
        );
    }

    #[test]
    fn list_dropdown_offers_and_enters_values() {
        let mut s = state();
        for (cell, v) in [("D1", "Red"), ("D2", "Green")] {
            s.set_cell(at(cell), v).unwrap();
        }
        let rule = DataValidation {
            formula1: "$D$1:$D$3".into(),
            ..DataValidation::new(ValidationKind::List)
        };
        s.set_validation(rule).unwrap();
        assert!(s.has_list_dropdown());
        assert_eq!(s.list_choices(), ["Red", "Green"]);
        s.set_cell(at("D3"), "Blue").unwrap();
        assert_eq!(s.list_choices(), ["Red", "Green", "Blue"]);
        s.pick_choice("Blue");
        assert_eq!(s.input(at("A1")).as_deref(), Some("Blue"));
        s.undo();
        assert_eq!(s.input(at("A1")), None);
        type_and_enter(&mut s, "Purple");
        assert!(s.validation_alert().is_some());
    }

    #[test]
    fn pasting_replaces_rules_and_cutting_moves_them() {
        let mut s = with_rule(whole(ErrorStyle::Stop));
        s.select(at("C1"), false);
        s.set_validation(DataValidation::list(&["x"])).unwrap();
        // Copy A1:A2 (validated, empty) onto C1: C1:C2 get A's rule.
        s.select(at("A1"), false);
        s.select(at("A2"), true);
        s.copy(false);
        s.select(at("C1"), false);
        s.paste(None);
        let sheet = s.sheet();
        let kind = |s: &GridState, cell: &str| {
            s.book
                .validation_at(sheet, at(cell))
                .map(|r| r.validation().kind)
        };
        assert_eq!(kind(&s, "C1"), Some(ValidationKind::WholeNumber));
        assert_eq!(kind(&s, "C2"), Some(ValidationKind::WholeNumber));
        // Pasting does not check what it writes.
        s.set_cell(at("E1"), "500").unwrap();
        s.select(at("E1"), false);
        s.copy(false);
        s.select(at("A3"), false);
        s.paste(None);
        assert_eq!(s.input(at("A3")).as_deref(), Some("500"));
        assert_eq!(kind(&s, "A3"), None, "E1 had no rule");
        s.undo();
        assert_eq!(kind(&s, "A3"), Some(ValidationKind::WholeNumber));
        s.undo();
        assert_eq!(kind(&s, "C1"), Some(ValidationKind::List));

        // Cut and paste moves the rule.
        s.select(at("A5"), false);
        s.copy(true);
        s.select(at("F5"), false);
        s.paste(None);
        assert_eq!(kind(&s, "A5"), None);
        assert_eq!(kind(&s, "F5"), Some(ValidationKind::WholeNumber));
    }

    #[test]
    fn pasting_merged_validated_cells_is_one_step() {
        let mut s = with_rule(whole(ErrorStyle::Stop));
        s.select(at("A1"), false);
        s.select(at("B1"), true);
        s.merge_cells(super::super::MergeKind::Merge).unwrap();
        s.copy(false);
        s.select(at("D1"), false);
        s.paste(None);
        let sheet = s.sheet();
        let d1 = Some(CellRange::new(at("D1"), at("E1")));
        assert_eq!(s.merge_at(at("D1")), d1);
        assert!(s.book.validation_at(sheet, at("D1")).is_some());
        s.undo();
        assert_eq!(s.merge_at(at("D1")), None);
        assert!(s.book.validation_at(sheet, at("D1")).is_none());
        assert!(s.book.validation_at(sheet, at("A1")).is_some());

        // A fill refused for meeting merged cells copies no rules either.
        s.select(at("A1"), false);
        s.select(at("B3"), true);
        s.fill_down();
        assert!(s.book.validation_at(sheet, at("B2")).is_none());
    }

    #[test]
    fn filling_copies_rules() {
        let mut s = state();
        s.set_cell(at("B1"), "5").unwrap();
        s.set_validation(DataValidation {
            formula1: "A1>0".into(),
            ..DataValidation::new(ValidationKind::Custom)
        })
        .unwrap();
        s.select(at("A1"), false);
        s.select(at("A4"), true);
        s.fill_down();
        let sheet = s.sheet();
        let rule = s.book.validation_at(sheet, at("A4")).unwrap();
        assert_eq!(rule.validation_for(at("A4")).formula1, "A4>0");
        s.undo();
        assert!(s.book.validation_at(sheet, at("A4")).is_none());
        // Inserting rows moves rules, and undo puts them back.
        s.select(at("A1"), false);
        s.insert_lines(Axis::Rows).unwrap();
        assert!(s.book.validation_at(sheet, at("A2")).is_some());
        s.undo();
        assert!(s.book.validation_at(sheet, at("A1")).is_some());
    }

    #[test]
    fn invalid_values_are_circled_on_request() {
        let mut s = state();
        for (cell, v) in [("A1", "5"), ("A2", "50")] {
            s.set_cell(at(cell), v).unwrap();
        }
        s.select(at("A1"), false);
        s.select(at("A9"), true);
        s.set_validation(whole(ErrorStyle::Stop)).unwrap();
        let all = CellRange::new(at("A1"), at("Z99"));
        assert!(s.circled_cells(all).is_empty());
        s.show_circles(true);
        assert_eq!(s.circled_cells(all), [at("A2")]);
    }

    /// A rule over every other cell of a long column, as a file may have:
    /// what "Apply these changes to all other cells" does with it is done
    /// in a moment.
    #[test]
    fn a_rule_over_thousands_of_ranges_is_changed_in_time() {
        let mut s = GridState::new(zcel_core::Book::new());
        let sheet = s.sheet();
        let cell = |row: u32| CellRange::single(CellRef::new(row, 2));
        let ranges: Vec<CellRange> = (0..20_000).map(|i| cell(i * 2)).collect();
        let mut rule = DataValidation::new(ValidationKind::WholeNumber);
        (rule.formula1, rule.formula2) = ("1".into(), "5".into());
        s.book
            .set_validation(sheet, &ranges, ranges[0].start, rule.clone())
            .unwrap();
        // With the whole column selected, and with one cell of it.
        for all in [true, false] {
            let began = std::time::Instant::now();
            s.select(ranges[0].start, false);
            if all {
                s.select_columns(2, false);
            }
            s.select_same_validation();
            assert_eq!(s.areas().len(), if all { 1 } else { ranges.len() });
            rule.formula2.push('0');
            s.set_validation(rule.clone()).unwrap();
            let rules = s.book.validations(sheet);
            assert_eq!(rules.len(), 1);
            assert_eq!(rules[0].validation().formula2, rule.formula2);
            println!("{} in {:?}", rules[0].ranges().len(), began.elapsed());
            s.undo();
            rule.formula2.pop();
        }
    }
}
