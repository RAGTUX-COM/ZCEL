//! The Rules Manager's work on the workbook's conditional formats: a copy
//! of every sheet's rules that is changed in the dialog and goes into the
//! workbook with OK or Apply, as one undoable step, or not at all.

use zcel_core::{CellRange, ConditionalRule, Rule, SheetId, StylePatch, formula};

use super::protection::FORMAT;
use super::{Change, GridState};

/// The rules as the Rules Manager has them.
#[derive(Debug, Clone, Default)]
pub struct RuleDraft {
    sheets: Vec<DraftSheet>,
}

#[derive(Debug, Clone)]
struct DraftSheet {
    sheet: SheetId,
    /// Highest priority first.
    rules: Vec<ConditionalRule>,
    changed: bool,
}

impl RuleDraft {
    /// The rules of `sheet`, highest priority first.
    pub fn rules(&self, sheet: SheetId) -> &[ConditionalRule] {
        let found = self.sheets.iter().find(|s| s.sheet == sheet);
        found.map_or(&[], |s| &s.rules)
    }

    /// Whether something was changed that Apply has not put into the
    /// workbook.
    pub fn is_changed(&self) -> bool {
        self.sheets.iter().any(|s| s.changed)
    }

    /// Changes the rules of `sheet` with `f`, which says whether it did.
    fn change(&mut self, sheet: SheetId, f: impl FnOnce(&mut Vec<ConditionalRule>) -> bool) {
        if let Some(s) = self.sheets.iter_mut().find(|s| s.sheet == sheet) {
            s.changed |= f(&mut s.rules);
        }
    }

    pub fn insert(&mut self, sheet: SheetId, index: usize, rule: ConditionalRule) {
        self.change(sheet, |rules| {
            rules.insert(index.min(rules.len()), rule);
            true
        });
    }

    pub fn replace(&mut self, sheet: SheetId, index: usize, rule: ConditionalRule) {
        self.change(sheet, |rules| match rules.get_mut(index) {
            Some(was) if *was != rule => {
                *was = rule;
                true
            }
            _ => false,
        });
    }

    pub fn remove(&mut self, sheet: SheetId, index: usize) {
        self.change(sheet, |rules| {
            let there = index < rules.len();
            if there {
                rules.remove(index);
            }
            there
        });
    }

    /// Copies a rule, the copy going in just before it as Excel's
    /// Duplicate Rule puts it. A pivot table's rule is copied as a rule of
    /// the cells.
    pub fn duplicate(&mut self, sheet: SheetId, index: usize) {
        if let Some(mut copy) = self.rules(sheet).get(index).cloned() {
            copy.pivot = None;
            self.insert(sheet, index, copy);
        }
    }

    /// Moves a rule to the place `to`, past those between.
    pub fn move_to(&mut self, sheet: SheetId, index: usize, to: usize) {
        self.change(sheet, |rules| {
            let can = index != to && index.max(to) < rules.len();
            if can {
                let rule = rules.remove(index);
                rules.insert(to, rule);
            }
            can
        });
    }

    /// Switches "Stop If True" for a rule that sets a format.
    pub fn toggle_stop(&mut self, sheet: SheetId, index: usize) {
        self.change(sheet, |rules| match rules.get_mut(index) {
            Some(rule) if rule.rule.has_format() => {
                rule.stop_if_true ^= true;
                true
            }
            _ => false,
        });
    }

    /// Gives a rule other cells. Its formulas are rewritten for them, so
    /// that they mean the same in each cell, as Excel does.
    pub fn set_ranges(&mut self, sheet: SheetId, index: usize, ranges: Vec<CellRange>) {
        self.change(sheet, |rules| match rules.get_mut(index) {
            Some(rule) if rule.ranges != ranges && !ranges.is_empty() => {
                rule.apply_to(ranges);
                // A pivot table would take its cells back.
                rule.pivot = None;
                true
            }
            _ => false,
        });
    }
}

impl GridState {
    /// A copy of the rules of every sheet that has cells.
    pub fn rule_draft(&self) -> RuleDraft {
        let sheets = self.book.sheet_ids().into_iter();
        let sheets = sheets.filter(|s| !self.book.is_chart_sheet(*s));
        RuleDraft {
            sheets: sheets
                .map(|sheet| DraftSheet {
                    sheet,
                    rules: self.book.conditional_rules(sheet).to_vec(),
                    changed: false,
                })
                .collect(),
        }
    }

    /// A rule for `ranges` made of what the New (or Edit) Formatting Rule
    /// dialog says, checked. `existing` is the rule it takes the place of.
    pub fn made_rule(
        &self,
        existing: Option<&ConditionalRule>,
        ranges: Vec<CellRange>,
        rule: Rule,
        format: StylePatch,
        stop_if_true: bool,
    ) -> Result<ConditionalRule, String> {
        self.check_rule_formulas(&rule)?;
        let mut made = ConditionalRule::new(ranges, rule, format);
        // What the dialog does not show of the format stays, unless the
        // format is cleared.
        if let Some(was) = existing
            && made.rule.has_format()
            && (!format.is_empty() || was.format.is_empty())
        {
            made.number_format.clone_from(&was.number_format);
            made.kept.clone_from(&was.kept);
        }
        // A pivot table's stays its own.
        made.pivot = existing.and_then(|was| was.pivot);
        made.stop_if_true = stop_if_true && made.rule.has_format();
        let checked = self.book.check_conditional_rule(&made);
        checked.map(|()| made).map_err(|e| e.to_string())
    }

    /// The cells of `sheet` typed as `text` in "Applies to": references,
    /// several with the language's separator, that name no other sheet.
    pub fn typed_rule_ranges(&self, sheet: SheetId, text: &str) -> Result<Vec<CellRange>, String> {
        let typed = text.trim().trim_start_matches('=');
        let list = self.typed_reference(&format!("({typed})"));
        let parsed = formula::parse_with(&list, &|name| self.book.worksheet_by_name(name));
        let areas = parsed
            .ok()
            .and_then(|expr| self.book.areas_meant_by(sheet, &expr))
            .filter(|(on, _)| *on == sheet);
        areas
            .map(|(_, ranges)| ranges)
            .ok_or_else(|| "Reference isn't valid.".to_owned())
    }

    /// The cells a rule applies to as the box shows them: `=$C$2:$C$6`.
    pub fn shown_rule_ranges(&self, rule: &ConditionalRule) -> String {
        let ranges = rule.ranges.iter().map(|r| {
            let lines = r.is_whole_columns() || r.is_whole_rows();
            match lines {
                true => absolute_lines(*r),
                false => super::names::absolute(*r),
            }
        });
        let ranges: Vec<String> = ranges.collect();
        self.shown_reference(&format!("={}", ranges.join(",")))
    }

    /// The ranges selected on `sheet`, for a new rule there.
    pub fn ranges_for_rule(&self, sheet: SheetId) -> Vec<CellRange> {
        if sheet == self.sheet {
            return self.areas();
        }
        let view = self.views.get(&sheet);
        let first = CellRange::single(zcel_core::CellRef::new(0, 0));
        vec![view.map_or(first, |v| CellRange::new(v.anchor, v.extent))]
    }

    /// Puts the rules of the sheets `draft` changed into the workbook, as
    /// one undoable step. False when a protected sheet refuses them, which
    /// is said.
    pub fn apply_rule_draft(&mut self, draft: &mut RuleDraft) -> bool {
        if !self.commit() {
            return false;
        }
        // Not only the sheet shown: the dialog changes any.
        let kept = |s: &&DraftSheet| {
            let protection = self.book.active_protection(s.sheet);
            s.changed && protection.is_some_and(|p| !p.format_cells)
        };
        if draft.sheets.iter().any(|s| kept(&s)) {
            self.refuse(FORMAT);
            return false;
        }
        let changed = draft.sheets.iter_mut().filter(|s| s.changed);
        let mut before = Vec::new();
        for s in changed {
            s.changed = false;
            let was = self.book.conditional_rules(s.sheet).to_vec();
            if was != s.rules {
                self.book.set_conditional_rules(s.sheet, s.rules.clone());
                before.push((s.sheet, was));
            }
        }
        if before.is_empty() {
            return true;
        }
        let refusals = self.refusal_count();
        self.revision += 1;
        self.push_change(Change {
            rules: before,
            ..Change::at(self.view())
        });
        self.refusal_count() == refusals
    }
}

/// Whole columns or rows with their `$` signs: `$C:$D`, `$4:$5`.
fn absolute_lines(range: CellRange) -> String {
    let text = range.to_string();
    let ends: Vec<String> = text.split(':').map(|end| format!("${end}")).collect();
    ends.join(":")
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, Color};

    use super::*;

    fn rule(formula: &str, ranges: &[&str]) -> ConditionalRule {
        let ranges = ranges
            .iter()
            .map(|r| zcel_core::print::parse_range(r).unwrap());
        let format = StylePatch {
            fill: Some(Some(Color::rgb(0xFFC7CE))),
            ..StylePatch::default()
        };
        ConditionalRule::new(ranges.collect(), Rule::Expression(formula.into()), format)
    }

    fn formula_of(rule: &ConditionalRule) -> String {
        rule.rule.formulas()[0].to_owned()
    }

    /// Excel's own, for each of these ranges given to a rule of C2:C6
    /// (`ModifyAppliesToRange`, and what its file says).
    #[test]
    fn a_rule_given_other_cells_means_the_same_in_each() {
        for (to, formula) in [
            (&["C4:C6"][..], "$C4+C4+A$1>3"),
            (&["C1:C6"], "$C1+C1+A$1>3"),
            (&["E4:E6"], "$C4+E4+C$1>3"),
            (&["D2:D6"], "$C2+D2+B$1>3"),
            (&["B8", "C2:C6"], "$C2+B2+XFD$1>3"),
            (&["C2:C6", "A1"], "$C1+A1+XFC$1>3"),
        ] {
            let mut s = GridState::new(Book::new());
            let sheet = s.sheet();
            let was = rule("$C2+C2+A$1>3", &["C2:C6"]);
            s.book.add_conditional_rule(sheet, was).unwrap();
            let mut draft = s.rule_draft();
            let to = to.join(",");
            let ranges = s.typed_rule_ranges(sheet, &format!("={to}")).unwrap();
            draft.set_ranges(sheet, 0, ranges);
            assert_eq!(formula_of(&draft.rules(sheet)[0]), formula, "{to}");
        }
    }

    #[test]
    fn a_draft_goes_into_the_workbook_as_one_step() {
        let mut s = GridState::new(Book::new());
        let sheet = s.sheet();
        let other = s.book.add_sheet(Some("Other"), None).unwrap();
        for (on, text) in [(sheet, "A1>1"), (sheet, "A1>2"), (other, "A1>3")] {
            s.book
                .add_conditional_rule(on, rule(text, &["A1:A5"]))
                .unwrap();
        }
        let texts = |s: &GridState, sheet| {
            let rules = s.book.conditional_rules(sheet).iter();
            rules.map(formula_of).collect::<Vec<_>>().join(" ")
        };
        let mut draft = s.rule_draft();
        assert!(!draft.is_changed());
        draft.move_to(sheet, 0, 1);
        draft.duplicate(other, 0);
        draft.toggle_stop(other, 1);
        assert!(draft.is_changed());
        // Nothing of it is in the workbook before it is applied.
        assert_eq!(
            (texts(&s, sheet), s.can_undo()),
            ("A1>2 A1>1".into(), false)
        );
        assert!(s.apply_rule_draft(&mut draft));
        assert!(!draft.is_changed());
        assert_eq!(texts(&s, sheet), "A1>1 A1>2");
        assert_eq!(texts(&s, other), "A1>3 A1>3");
        assert!(s.book.conditional_rules(other)[1].stop_if_true);
        s.undo();
        assert_eq!(texts(&s, sheet), "A1>2 A1>1");
        assert_eq!(texts(&s, other), "A1>3");
        assert!(!s.can_undo());
        s.redo();
        assert_eq!(texts(&s, other), "A1>3 A1>3");
        // Applied again it changes nothing.
        s.undo();
        let mut same = s.rule_draft();
        same.toggle_stop(sheet, 0);
        same.toggle_stop(sheet, 0);
        assert!(s.apply_rule_draft(&mut same) && !s.can_undo());
    }

    #[test]
    fn a_protected_sheet_keeps_its_rules() {
        let mut s = GridState::new(Book::new());
        let sheet = s.sheet();
        s.book
            .add_conditional_rule(sheet, rule("A1>1", &["A1:A5"]))
            .unwrap();
        s.protect_sheet(zcel_core::SheetProtection::default(), "");
        let mut draft = s.rule_draft();
        draft.remove(sheet, 0);
        assert!(!s.apply_rule_draft(&mut draft));
        assert!(s.take_refusal().is_some() && draft.is_changed());
        assert_eq!(s.book.conditional_rules(sheet).len(), 1);
    }

    #[test]
    fn the_cells_of_a_rule_are_shown_and_typed() {
        let mut s = GridState::new(Book::new());
        let sheet = s.sheet();
        s.book.add_sheet(Some("Other"), None).unwrap();
        let shown = |s: &GridState, ranges: &[&str]| {
            let shown = s.shown_rule_ranges(&rule("1", ranges));
            let typed = s.typed_rule_ranges(sheet, &shown).unwrap();
            let back: Vec<String> = typed.iter().map(ToString::to_string).collect();
            assert_eq!(back, ranges);
            shown
        };
        assert_eq!(shown(&s, &["C2:C6", "G2"]), "=$C$2:$C$6,$G$2");
        assert_eq!(shown(&s, &["C:C", "4:5"]), "=$C:$C,$4:$5");
        assert!(s.typed_rule_ranges(sheet, "=Sheet1!$C$2").is_ok());
        for wrong in ["", "=", "=Other!$C$2", "=5", "=$5$2:$B$6"] {
            assert!(s.typed_rule_ranges(sheet, wrong).is_err(), "{wrong}");
        }
        s.set_formula_locale(formula::FormulaLocale::DeDe);
        assert_eq!(shown(&s, &["C2:C6", "G2"]), "=$C$2:$C$6;$G$2");
    }

    #[test]
    fn a_pivot_tables_rule_stays_its_own_when_it_is_edited() {
        let mut s = GridState::new(Book::new());
        let sheet = s.sheet();
        let mut was = rule("A1>1", &["A1:A5"]);
        was.pivot = Some(3);
        s.book.add_conditional_rule(sheet, was.clone()).unwrap();
        let mut draft = s.rule_draft();
        let to = Rule::Expression("A1>2".into());
        let ranges = was.ranges.clone();
        let made = s.made_rule(Some(&was), ranges, to, was.format, false);
        draft.replace(sheet, 0, made.unwrap());
        assert_eq!(draft.rules(sheet)[0].pivot, Some(3));
        // Given other cells it is a rule of those: the table would take
        // them back when it is refreshed.
        let ranges = s.typed_rule_ranges(sheet, "=C1:C5").unwrap();
        draft.set_ranges(sheet, 0, ranges);
        assert_eq!(draft.rules(sheet)[0].pivot, None);
    }
}
