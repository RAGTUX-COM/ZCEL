//! Conditional formats on the current sheet: what they do to the cells on
//! screen, and adding, reordering and clearing rules, each one undoable
//! step.

use std::collections::HashMap;

use zcel_core::{
    CellRef, ConditionalEval, ConditionalLook, ConditionalRule, Rule, SheetId, StylePatch,
};

use super::GridState;

/// Looks kept at most; past this the cache starts over.
const MAX_LOOKS: usize = 200_000;

/// What the current sheet's conditional formats do to cells, worked out
/// as cells are drawn and kept until the sheet changes.
#[derive(Debug, Default)]
pub(super) struct LookCache {
    /// The revision and sheet the looks are for.
    key: Option<(u64, SheetId)>,
    eval: Option<ConditionalEval>,
    looks: HashMap<CellRef, Option<ConditionalLook>>,
}

impl GridState {
    /// What conditional formats do to a cell of the current sheet, for the
    /// values it holds now.
    pub fn conditional_look(&self, at: CellRef) -> Option<ConditionalLook> {
        if self.book.conditional_rules(self.sheet).is_empty() {
            return None;
        }
        let mut cache = self.conditional.borrow_mut();
        let key = (self.revision, self.sheet);
        if cache.looks.len() >= MAX_LOOKS {
            // What the rules worked out of their ranges stays.
            cache.looks.clear();
        }
        if cache.key != Some(key) {
            *cache = LookCache {
                key: Some(key),
                eval: Some(self.book.conditional_eval(self.sheet)),
                looks: HashMap::new(),
            };
        }
        let LookCache { eval, looks, .. } = &mut *cache;
        let eval = eval.as_ref()?;
        looks
            .entry(at)
            .or_insert_with(|| self.book.conditional_look(eval, at))
            .clone()
    }

    /// The colour of a cell's text whose style gives `own` and the section
    /// of whose number format gives `format`.
    pub fn text_color(
        &self,
        at: CellRef,
        own: Option<zcel_core::Color>,
        format: Option<zcel_core::Color>,
    ) -> Option<zcel_core::Color> {
        let ruled = || self.conditional_look(at).is_some_and(|l| l.colors_text());
        format.filter(|_| !ruled()).or(own)
    }

    /// The current sheet's conditional formats, highest priority first.
    pub fn conditional_rules(&self) -> &[ConditionalRule] {
        self.book.conditional_rules(self.sheet)
    }

    /// Refuses what Excel does not take in a rule's formula.
    fn check_rule_formulas(&self, rule: &Rule) -> Result<(), String> {
        rule.formulas()
            .into_iter()
            .try_for_each(|f| self.book.check_rule_formula(f))
    }

    /// Adds a rule for the selection, ahead of the sheet's other rules, as
    /// one undoable step. Formulas are written for the selection's
    /// top-left cell.
    pub fn add_conditional_rule(
        &mut self,
        rule: Rule,
        format: StylePatch,
        stop_if_true: bool,
    ) -> Result<(), String> {
        self.check_rule_formulas(&rule)?;
        let mut result = Ok(());
        // One rule over every area selected, as in Excel.
        let areas = self.areas();
        self.restyle_if(|book, sheet, _| {
            let mut rule = ConditionalRule::new(areas, rule, format);
            rule.stop_if_true = stop_if_true && rule.rule.has_format();
            match book.add_conditional_rule(sheet, rule) {
                Ok(()) => true,
                Err(e) => {
                    result = Err(e.to_string());
                    false
                }
            }
        });
        result
    }

    /// Changes the rule at `index`, keeping its ranges, as one undoable
    /// step.
    pub fn replace_conditional_rule(
        &mut self,
        index: usize,
        rule: Rule,
        format: StylePatch,
        stop_if_true: bool,
    ) -> Result<(), String> {
        self.check_rule_formulas(&rule)?;
        let mut result = Ok(());
        self.restyle_if(|book, sheet, _| {
            let Some(existing) = book.conditional_rules(sheet).get(index).cloned() else {
                result = Err("That rule is gone".to_owned());
                return false;
            };
            let mut replaced = ConditionalRule::new(existing.ranges, rule, format);
            // What the dialog does not show of the format stays, unless
            // the format is cleared.
            if replaced.rule.has_format() && (!format.is_empty() || existing.format.is_empty()) {
                replaced.number_format = existing.number_format;
                replaced.kept = existing.kept;
            }
            replaced.stop_if_true = stop_if_true && replaced.rule.has_format();
            match book.replace_conditional_rule(sheet, index, replaced) {
                Ok(()) => true,
                Err(e) => {
                    result = Err(e.to_string());
                    false
                }
            }
        });
        result
    }

    /// Removes the rule at `index`, as one undoable step.
    pub fn remove_conditional_rule(&mut self, index: usize) {
        self.restyle_if(|book, sheet, _| book.remove_conditional_rule(sheet, index).is_some());
    }

    /// Copies the rule at `index`, the copy going in just before it as
    /// Excel's Duplicate Rule puts it, as one undoable step. A pivot
    /// table's rule is copied as a rule of the cells.
    pub fn duplicate_conditional_rule(&mut self, index: usize) {
        self.restyle_if(|book, sheet, _| {
            let Some(mut copy) = book.conditional_rules(sheet).get(index).cloned() else {
                return false;
            };
            copy.pivot = None;
            book.insert_conditional_rule(sheet, index, copy).is_ok()
        });
    }

    /// Raises (or lowers) the rule at `index` past its neighbour, as one
    /// undoable step.
    pub fn move_conditional_rule(&mut self, index: usize, up: bool) {
        self.restyle_if(|book, sheet, _| book.move_conditional_rule(sheet, index, up));
    }

    /// Switches "stop if true" for the rule at `index`, as one undoable step.
    pub fn toggle_stop_if_true(&mut self, index: usize) {
        self.restyle_if(|book, sheet, _| {
            let Some(mut rule) = book.conditional_rules(sheet).get(index).cloned() else {
                return false;
            };
            if !rule.rule.has_format() {
                return false;
            }
            rule.stop_if_true ^= true;
            book.replace_conditional_rule(sheet, index, rule).is_ok()
        });
    }

    /// Takes the selection out of every rule's ranges (or with
    /// `whole_sheet`, removes every rule of the sheet), as one undoable
    /// step. Returns whether there was anything to clear.
    pub fn clear_conditional_rules(&mut self, whole_sheet: bool) -> bool {
        if !whole_sheet {
            let mut cleared = false;
            if self.over_areas(|s| cleared |= s.clear_conditional_rules(false)) {
                return cleared;
            }
        }
        self.restyle_if(|book, sheet, range| {
            book.clear_conditional_rules(sheet, (!whole_sheet).then_some(range))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Book, Color, Comparison};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn state() -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_viewport(10. * crate::state::DEFAULT_ROW_H, 500.);
        s
    }

    const RED: Color = Color::rgb(0xFFC7CE);

    fn red() -> StylePatch {
        StylePatch {
            fill: Some(Some(RED)),
            ..StylePatch::default()
        }
    }

    fn over(n: &str) -> Rule {
        Rule::CellIs {
            op: Comparison::Greater,
            value: n.into(),
            second: None,
        }
    }

    /// Excel's order, read off its PDF.
    #[test]
    fn a_sections_colour_goes_between_a_rules_and_the_cells() {
        let mut s = state();
        s.set_cell(at("A1"), "7").unwrap();
        let (blue, section) = (Color::rgb(0x0000FF), Color::rgb(0xFF0000));
        assert_eq!(s.text_color(at("A1"), Some(blue), None), Some(blue));
        assert_eq!(
            s.text_color(at("A1"), Some(blue), Some(section)),
            Some(section)
        );
        s.add_conditional_rule(over("5"), red(), false).unwrap();
        assert_eq!(
            s.text_color(at("A1"), Some(blue), Some(section)),
            Some(section),
            "a rule that sets no text colour"
        );
        let green = StylePatch {
            font_color: Some(Some(Color::rgb(0x00FF00))),
            ..StylePatch::default()
        };
        s.add_conditional_rule(over("5"), green, false).unwrap();
        let own = s.style_at(at("A1")).font_color;
        assert_eq!(own, Some(Color::rgb(0x00FF00)));
        assert_eq!(s.text_color(at("A1"), own, Some(section)), own);
    }

    /// Excel lets them change where the sheet allows formatting cells.
    #[test]
    fn a_protected_sheet_that_allows_formatting_allows_rules() {
        let mut s = state();
        s.protect_sheet(zcel_core::SheetProtection::default(), "");
        let _ = s.add_conditional_rule(over("5"), red(), false);
        assert!(s.conditional_rules().is_empty());
        s.unprotect_sheet("").unwrap();
        let allow = zcel_core::SheetProtection {
            format_cells: true,
            ..zcel_core::SheetProtection::default()
        };
        s.protect_sheet(allow, "");
        s.add_conditional_rule(over("5"), red(), false).unwrap();
        assert_eq!(s.conditional_rules().len(), 1);
    }

    #[test]
    fn rules_colour_cells_and_follow_their_values() {
        let mut s = state();
        s.set_cell(at("A1"), "5").unwrap();
        s.set_cell(at("A2"), "50").unwrap();
        s.select(at("A1"), false);
        s.select(at("A3"), true);
        s.add_conditional_rule(over("10"), red(), false).unwrap();
        assert_eq!(s.style_at(at("A2")).fill, Some(RED));
        assert_eq!(s.style_at(at("A1")).fill, None);

        // Typing a new value recolours the cell.
        s.select(at("A1"), false);
        s.type_text("99");
        s.confirm(true);
        assert_eq!(s.style_at(at("A1")).fill, Some(RED));
        // Toggles go by the cell's own style, not what rules lay over it.
        s.select(at("A1"), false);
        s.add_conditional_rule(
            Rule::Expression("TRUE".into()),
            StylePatch {
                bold: Some(true),
                ..StylePatch::default()
            },
            false,
        )
        .unwrap();
        assert!(s.style_at(at("A1")).bold);
        s.toggle_font(crate::state::FontToggle::Bold);
        assert!(s.book.style_at(s.sheet(), at("A1")).bold, "turned on");
    }

    #[test]
    fn rule_changes_are_undoable() {
        let mut s = state();
        s.set_cell(at("B2"), "20").unwrap();
        s.select(at("B2"), false);
        assert!(
            s.add_conditional_rule(Rule::Expression("1+".into()), red(), false)
                .is_err()
        );
        // Excel takes no such references in a rule.
        for joined in ["SUM($A$1:INDEX($A:$A,3))>1", "SUM({1,2})>1"] {
            let rule = Rule::Expression(joined.into());
            assert!(s.add_conditional_rule(rule, red(), false).is_err());
        }
        assert!(!s.can_undo(), "a bad formula changes nothing");

        s.add_conditional_rule(over("10"), red(), false).unwrap();
        s.add_conditional_rule(over("15"), StylePatch::default(), true)
            .unwrap();
        assert_eq!(s.conditional_rules().len(), 2);
        assert!(s.conditional_rules()[0].stop_if_true);
        assert_eq!(s.style_at(at("B2")).fill, None, "stopped by the first");

        s.toggle_stop_if_true(0);
        assert_eq!(s.style_at(at("B2")).fill, Some(RED));
        s.move_conditional_rule(1, true);
        assert_eq!(s.conditional_rules()[0].rule, over("10"));
        s.remove_conditional_rule(1);
        assert_eq!(s.conditional_rules().len(), 1);

        for _ in 0..3 {
            s.undo();
        }
        assert_eq!(s.conditional_rules()[0].rule, over("15"));
        assert!(s.conditional_rules()[0].stop_if_true);
        assert_eq!(s.style_at(at("B2")).fill, None);
        s.undo();
        s.undo();
        assert!(s.conditional_rules().is_empty());
        assert_eq!(s.style_at(at("B2")).fill, None);
        s.redo();
        assert_eq!(s.style_at(at("B2")).fill, Some(RED));
    }

    #[test]
    fn clearing_from_the_selection_or_the_sheet() {
        let mut s = state();
        s.select(at("A1"), false);
        s.select(at("C3"), true);
        s.add_conditional_rule(Rule::Blanks { not: false }, red(), false)
            .unwrap();
        s.select(at("E5"), false);
        let depth = s.undo.len();
        assert!(!s.clear_conditional_rules(false), "nothing there");
        assert_eq!(s.undo.len(), depth, "and no step to undo");

        s.select(at("A1"), false);
        s.select(at("C1"), true);
        assert!(s.clear_conditional_rules(false));
        assert_eq!(s.style_at(at("B1")).fill, None);
        assert_eq!(s.style_at(at("B2")).fill, Some(RED));
        assert!(s.clear_conditional_rules(true));
        assert!(s.conditional_rules().is_empty());
        s.undo();
        // Clear Formatting takes rules off the selection too.
        s.select(at("B2"), false);
        s.clear_formatting();
        assert_eq!(s.style_at(at("B2")).fill, None);
        assert_eq!(s.style_at(at("B3")).fill, Some(RED));
        s.undo();
        assert_eq!(s.style_at(at("B2")).fill, Some(RED));
        s.undo();
        assert_eq!(s.style_at(at("B1")).fill, Some(RED));
    }

    #[test]
    fn rules_move_with_inserted_rows_and_undo() {
        let mut s = state();
        s.select(at("A2"), false);
        s.add_conditional_rule(Rule::Blanks { not: false }, red(), false)
            .unwrap();
        s.select(at("A1"), false);
        s.insert_lines(zcel_core::Axis::Rows).unwrap();
        assert_eq!(s.style_at(at("A3")).fill, Some(RED));
        assert_eq!(s.style_at(at("A2")).fill, None);
        s.undo();
        assert_eq!(s.style_at(at("A2")).fill, Some(RED));
    }
}
