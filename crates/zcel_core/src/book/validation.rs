//! Data validation rules on sheets: which cells they cover, checking
//! entries and existing values against them, list sources, and keeping
//! them in step as rows and columns move.
//!
//! The cells of a sheet's rules never overlap: setting a rule on cells
//! takes them out of any other rule. A rule's formulas are written for its
//! anchor cell, and relative references in them move for every other cell,
//! as if each cell had the formula copied to it.

use std::collections::{HashMap, HashSet};

use super::{Book, Grid, sort};
use crate::formula::{self, Expr};
use crate::validation::{self, DataValidation, ValidationError, ValidationKind};
use crate::{CellRange, CellRef, CellValue, LineEdit, MAX_COLS, MAX_ROWS, SheetId};

/// List sources longer than this offer only their first values.
const MAX_LIST_ITEMS: usize = 32_767;

/// A rule and the cells it covers on its sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidationRule {
    pub(super) ranges: Vec<CellRange>,
    pub(super) anchor: CellRef,
    pub(super) validation: DataValidation,
}

impl ValidationRule {
    /// The blocks of cells the rule covers, which never overlap.
    pub fn ranges(&self) -> &[CellRange] {
        &self.ranges
    }

    /// The cell the rule's formulas are written for.
    pub fn anchor(&self) -> CellRef {
        self.anchor
    }

    pub fn validation(&self) -> &DataValidation {
        &self.validation
    }

    pub fn contains(&self, at: CellRef) -> bool {
        self.ranges.iter().any(|r| r.contains(at))
    }

    /// `formula` as written for cell `at`.
    fn formula_for(&self, formula: &str, at: CellRef) -> String {
        let (rows, cols) = offset(self.anchor, at);
        if (rows, cols) == (0, 0) {
            formula.to_owned()
        } else {
            formula::shift_references(formula, rows, cols)
        }
    }

    /// The same rule with its formulas written for `at`.
    pub fn anchored_at(&self, at: CellRef) -> Self {
        let mut rule = self.clone();
        for f in rule.validation.formulas_mut() {
            *f = self.formula_for(f, at);
        }
        rule.anchor = at;
        rule
    }

    /// The rule with its cells turned round `origin`, rows for columns, as
    /// a transposed paste brings it; its formulas read the cells they did
    /// from the rule's first, as in Excel.
    pub fn transposed(mut self, origin: CellRef) -> Self {
        self.anchor = self.anchor.transposed(origin);
        for range in &mut self.ranges {
            *range = range.transposed(origin);
        }
        self
    }

    /// The rule's settings with formulas written for `at`, as a dialog
    /// opened on that cell shows them.
    pub fn validation_for(&self, at: CellRef) -> DataValidation {
        self.anchored_at(at).validation
    }
}

/// Every sheet's rules, kept to undo a change to them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ValidationSnapshot(Vec<(SheetId, Vec<ValidationRule>)>);

fn offset(from: CellRef, to: CellRef) -> (i64, i64) {
    (
        i64::from(to.row) - i64::from(from.row),
        i64::from(to.col) - i64::from(from.col),
    )
}

fn intersect(a: &CellRange, b: &CellRange) -> Option<CellRange> {
    let start = CellRef::new(a.start.row.max(b.start.row), a.start.col.max(b.start.col));
    let end = CellRef::new(a.end.row.min(b.end.row), a.end.col.min(b.end.col));
    (start.row <= end.row && start.col <= end.col).then_some(CellRange { start, end })
}

/// What is left of `r` with `cut` taken out: up to four blocks.
pub(super) fn subtract(r: CellRange, cut: &CellRange) -> Vec<CellRange> {
    let Some(i) = intersect(&r, cut) else {
        return vec![r];
    };
    let rect = |r0, c0, r1, c1| CellRange::new(CellRef::new(r0, c0), CellRef::new(r1, c1));
    let mut out = Vec::with_capacity(4);
    if r.start.row < i.start.row {
        out.push(rect(r.start.row, r.start.col, i.start.row - 1, r.end.col));
    }
    if i.end.row < r.end.row {
        out.push(rect(i.end.row + 1, r.start.col, r.end.row, r.end.col));
    }
    if r.start.col < i.start.col {
        out.push(rect(i.start.row, r.start.col, i.end.row, i.start.col - 1));
    }
    if i.end.col < r.end.col {
        out.push(rect(i.start.row, i.end.col + 1, i.end.row, r.end.col));
    }
    out
}

/// `r` moved by `(rows, cols)` and cut to `within`, or `None` if nothing
/// of it lands there.
fn moved_into(r: &CellRange, (rows, cols): (i64, i64), within: &CellRange) -> Option<CellRange> {
    let clamp = |v: u32, d: i64, max: u32| (i64::from(v) + d).clamp(-1, i64::from(max));
    let (r0, r1) = (
        clamp(r.start.row, rows, MAX_ROWS),
        clamp(r.end.row, rows, MAX_ROWS),
    );
    let (c0, c1) = (
        clamp(r.start.col, cols, MAX_COLS),
        clamp(r.end.col, cols, MAX_COLS),
    );
    let lo = |v: i64, w: u32| v.max(i64::from(w)) as u32;
    let hi = |v: i64, w: u32| v.min(i64::from(w));
    let (r1, c1) = (hi(r1, within.end.row), hi(c1, within.end.col));
    if r1 < 0 || c1 < 0 {
        return None;
    }
    let start = CellRef::new(lo(r0, within.start.row), lo(c0, within.start.col));
    let end = CellRef::new(r1 as u32, c1 as u32);
    (start.row <= end.row && start.col <= end.col).then_some(CellRange { start, end })
}

/// A cell of `r` that survives `edit`, if any does.
fn surviving(r: &CellRange, edit: &LineEdit) -> Option<CellRef> {
    let (lo, hi) = (edit.axis.of(r.start), edit.axis.of(r.end));
    let line = if edit.insert || lo < edit.start {
        lo
    } else {
        edit.start + edit.count
    };
    let at = edit.axis.with(r.start, line);
    (line <= hi && edit.map_cell(at).is_some()).then_some(at)
}

/// Adds `rule` to `rules`, joining a rule that says the same for its own
/// cells, so copies of one rule stay one rule.
fn add_rule(rules: &mut Vec<ValidationRule>, rule: ValidationRule) {
    let same = rules
        .iter_mut()
        .find(|r| r.validation == rule.validation_for(r.anchor));
    match same {
        Some(existing) => existing.ranges.extend(rule.ranges),
        None => rules.push(rule),
    }
}

impl Book {
    /// The rules of a sheet, in no particular order.
    pub fn validations(&self, sheet: SheetId) -> &[ValidationRule] {
        self.grid(sheet).map_or(&[], |g| g.validations.as_slice())
    }

    /// Replaces the rules of a sheet, as [`Book::plan_shift_cells`] gives
    /// them.
    pub fn set_validations(&mut self, sheet: SheetId, rules: Vec<ValidationRule>) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.validations = rules.into();
        }
    }

    /// The rule covering a cell, if any.
    pub fn validation_at(&self, sheet: SheetId, at: CellRef) -> Option<&ValidationRule> {
        self.grid(sheet)?.validations.first_at(at)
    }

    /// Sets `validation` on the cells of `ranges`, taking them out of other
    /// rules. Its formulas are written for `anchor`, the cell a dialog was
    /// opened on. Fails, changing nothing, when a formula does not parse.
    pub fn set_validation(
        &mut self,
        sheet: SheetId,
        ranges: &[CellRange],
        anchor: CellRef,
        validation: DataValidation,
    ) -> Result<(), ValidationError> {
        for f in validation.formulas() {
            formula::parse_with(f, &|n| self.worksheet_by_name(n))
                .map_err(|e| ValidationError::Formula(e.to_string()))?;
        }
        // A rule changed on all its cells goes whole: taking thousands of
        // ranges out of as many, one after another, takes its time.
        if ranges.len() > 1
            && let Some(grid) = self.grid_mut(sheet)
        {
            let whole: HashSet<CellRange> = ranges.iter().copied().collect();
            for rule in &mut grid.validations {
                rule.ranges.retain(|r| !whole.contains(r));
            }
            grid.validations.retain(|r| !r.ranges.is_empty());
        }
        for range in ranges {
            self.clear_validation(sheet, *range);
        }
        if let Some(grid) = self.grid_mut(sheet) {
            grid.validations.push(ValidationRule {
                ranges: ranges.to_vec(),
                anchor,
                validation,
            });
        }
        Ok(())
    }

    /// Takes the cells of `range` out of every rule.
    pub fn clear_validation(&mut self, sheet: SheetId, range: CellRange) {
        if let Some(grid) = self.grid_mut(sheet) {
            // Left alone when nothing is cut, so the rules' index is kept.
            let cut = |r: &CellRange| intersect(r, &range).is_some();
            if !grid.validations.iter().any(|v| v.ranges.iter().any(cut)) {
                return;
            }
            for rule in &mut grid.validations {
                rule.ranges = rule
                    .ranges
                    .iter()
                    .flat_map(|r| subtract(*r, &range))
                    .collect();
            }
            grid.validations.retain(|r| !r.ranges.is_empty());
        }
    }

    /// The parts of the sheet's rules inside `range`, each anchored at its
    /// own first cell, as copying keeps them.
    pub fn validations_in(&self, sheet: SheetId, range: CellRange) -> Vec<ValidationRule> {
        let mut out = Vec::new();
        for rule in self.validations(sheet) {
            let parts: Vec<CellRange> = rule
                .ranges
                .iter()
                .filter_map(|r| intersect(r, &range))
                .collect();
            if let Some(first) = parts.first() {
                let mut part = rule.anchored_at(first.start);
                part.ranges = parts;
                out.push(part);
            }
        }
        out
    }

    /// Replaces the rules of `dest` with copies of `parts` (from
    /// [`Book::validations_in`]) moved by each of `offsets` and cut to
    /// `dest`, as pasting and filling do. Formulas move with the copies.
    pub fn place_validations(
        &mut self,
        sheet: SheetId,
        dest: CellRange,
        parts: &[ValidationRule],
        offsets: &[(i64, i64)],
    ) {
        self.clear_validation(sheet, dest);
        let Some(grid) = self.grid_mut(sheet) else {
            return;
        };
        for part in parts {
            for &by in offsets {
                for range in &part.ranges {
                    if let Some(placed) = moved_into(range, by, &dest) {
                        let mut copy = part.anchored_at(placed.start);
                        copy.ranges = vec![placed];
                        add_rule(&mut grid.validations, copy);
                    }
                }
            }
        }
    }

    /// The text `f` of a rule on sheet `on` after cells were cut from the
    /// first place and pasted over the second.
    pub(super) fn formula_after_cut(
        &self,
        f: &str,
        on: SheetId,
        (from, source): (SheetId, CellRange),
        (to, dest): (SheetId, CellRange),
    ) -> String {
        let names = |prefix: Option<&str>, sheet: SheetId| match prefix {
            None => on == sheet,
            Some(name) => self.sheet_by_name(name) == Some(sheet),
        };
        formula::move_references_onto(
            f,
            &|p| names(p, from),
            source,
            offset(source.start, dest.start),
            (to != on).then(|| self.sheet_name(to)),
            None,
            &|p| names(p, to),
            dest,
        )
    }

    /// The text `f` of a rule that goes itself with cells cut from the
    /// first place and pasted over the second: it reads the cells it did,
    /// on another sheet naming the one it left.
    pub(super) fn formula_moved_along(
        &self,
        f: &str,
        (from, source): (SheetId, CellRange),
        (to, dest): (SheetId, CellRange),
    ) -> String {
        let on = |prefix: Option<&str>, sheet: SheetId| match prefix {
            None => from == sheet,
            Some(name) => self.sheet_by_name(name) == Some(sheet),
        };
        formula::move_references_onto(
            f,
            &|p| on(p, from),
            source,
            offset(source.start, dest.start),
            None,
            (from != to).then(|| self.sheet_name(from)),
            &|p| on(p, to),
            dest,
        )
    }

    /// Moves the rules of the cells cut from `source` on `from` to `dest`
    /// on `to`, in place of the rules there, and rewrites every rule that
    /// reads cells cut or pasted over, as Excel does: as written for the
    /// rule's first cell. A rule that moves goes on reading the cells it
    /// did, wherever it goes.
    pub fn move_validations(
        &mut self,
        from: SheetId,
        source: CellRange,
        to: SheetId,
        dest: CellRange,
    ) {
        let by = offset(source.start, dest.start);
        let mut moving = self.validations_in(from, source);
        self.clear_validation(from, source);
        self.clear_validation(to, dest);
        for sheet in self.sheet_ids() {
            let mut rules = self.validations(sheet).to_vec();
            let mut changed = false;
            for rule in &mut rules {
                let firsts = || rule.ranges.iter().map(|r| r.start);
                let corner = CellRef::new(
                    firsts().map(|c| c.row).min().unwrap_or(rule.anchor.row),
                    firsts().map(|c| c.col).min().unwrap_or(rule.anchor.col),
                );
                let was = rule.anchored_at(corner);
                let mut now = was.clone();
                for f in now.validation.formulas_mut() {
                    *f = self.formula_after_cut(f, sheet, (from, source), (to, dest));
                }
                if now != was {
                    *rule = now;
                    changed = true;
                }
            }
            if changed {
                self.set_validations(sheet, rules);
            }
        }
        for rule in &mut moving {
            for f in rule.validation.formulas_mut() {
                *f = self.formula_moved_along(f, (from, source), (to, dest));
            }
            rule.anchor = rule.anchor.offset(by.0, by.1);
        }
        if let Some(grid) = self.grid_mut(to) {
            for mut rule in moving {
                let landed = rule.ranges.iter();
                rule.ranges = landed.filter_map(|r| moved_into(r, by, &dest)).collect();
                if !rule.ranges.is_empty() {
                    add_rule(&mut grid.validations, rule);
                }
            }
        }
    }

    /// Every sheet's rules, to put back with [`Book::restore_validations`].
    pub fn validation_snapshot(&self) -> ValidationSnapshot {
        ValidationSnapshot(
            self.sheets
                .iter()
                .map(|s| (s.id, s.grid.validations.to_vec()))
                .collect(),
        )
    }

    /// Puts back rules from a snapshot, returning the ones they replaced.
    pub fn restore_validations(&mut self, snapshot: ValidationSnapshot) -> ValidationSnapshot {
        let current = self.validation_snapshot();
        for (sheet, rules) in snapshot.0 {
            if let Some(grid) = self.grid_mut(sheet) {
                grid.validations = rules.into();
            }
        }
        current
    }

    // ---- Checking ---------------------------------------------------------

    /// Whether typing `input` into a cell breaks the rule covering it:
    /// returns that rule's settings if so. A formula entered is checked by
    /// its result, and custom formulas see the entry in its cell. The book
    /// is left as it was.
    pub fn check_entry(
        &mut self,
        sheet: SheetId,
        at: CellRef,
        input: &str,
    ) -> Option<DataValidation> {
        let rule = self.validation_at(sheet, at)?.clone();
        if !rule.validation.restricts() {
            return None;
        }
        let in_place = input.starts_with('=') || rule.validation.kind == ValidationKind::Custom;
        let passes = if in_place {
            let previous = self.apply(&[(sheet, at, input.to_owned())]);
            let passes = self.passes(sheet, at, &rule, self.get(sheet, at));
            self.restore_inputs(&previous);
            passes
        } else {
            let value = CellValue::parse_input_in(input, self.date_system).map(|(value, _)| value);
            self.passes(sheet, at, &rule, value.as_ref())
        };
        (!passes).then_some(rule.validation)
    }

    /// Whether a cell's current value keeps to its rule. Empty cells and
    /// cells without a rule always do.
    pub fn is_valid(&self, sheet: SheetId, at: CellRef) -> bool {
        let (Some(rule), Some(value)) = (self.validation_at(sheet, at), self.get(sheet, at)) else {
            return true;
        };
        self.passes(sheet, at, rule, Some(value))
    }

    /// Cells in `range` holding values that break their rules, in
    /// row-major order ("Circle Invalid Data").
    pub fn invalid_cells(&self, sheet: SheetId, range: CellRange) -> Vec<CellRef> {
        if self.validations(sheet).is_empty() {
            return Vec::new();
        }
        let mut out: Vec<CellRef> = self
            .values_in(sheet, range)
            .map(|(at, _)| at)
            .filter(|at| !self.is_valid(sheet, *at))
            .collect();
        out.sort_unstable();
        out
    }

    /// The values a list rule offers on a cell, as they display, or `None`
    /// when the cell has no list rule.
    pub fn list_items(&self, sheet: SheetId, at: CellRef) -> Option<Vec<String>> {
        let rule = self.validation_at(sheet, at)?;
        (rule.validation.kind == ValidationKind::List).then(|| self.items(sheet, at, rule))
    }

    fn items(&self, sheet: SheetId, at: CellRef, rule: &ValidationRule) -> Vec<String> {
        let src = rule.formula_for(&rule.validation.formula1, at);
        let Ok(expr) = formula::parse_with(&src, &|n| self.worksheet_by_name(n)) else {
            return Vec::new();
        };
        let target = match &expr {
            Expr::Text(list) => {
                return list
                    .split(',')
                    .map(str::trim)
                    .filter(|i| !i.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
            Expr::Ref(r) => Some((sheet, CellRange::single(*r))),
            Expr::Range(r) => Some((sheet, *r)),
            Expr::SheetRef(s, r) => Some((*s, *r)),
            Expr::Name(name) => self.name_target(sheet, name),
            _ => None,
        };
        match target {
            Some((s, range)) => self
                .inputs_in(s, range)
                .into_iter()
                .filter_map(|(cell, _)| self.display(s, cell))
                .filter(|text| !text.is_empty())
                .take(MAX_LIST_ITEMS)
                .collect(),
            None => match formula::evaluate(&expr, self, sheet) {
                CellValue::Error(_) => Vec::new(),
                value => vec![value.to_string()],
            },
        }
    }

    /// A rule's formula evaluated for cell `at`.
    fn evaluate_for(
        &self,
        sheet: SheetId,
        at: CellRef,
        rule: &ValidationRule,
        f: &str,
    ) -> CellValue {
        let src = rule.formula_for(f, at);
        match formula::parse_with(&src, &|n| self.worksheet_by_name(n)) {
            Ok(expr) => formula::evaluate_cell(&expr, self, sheet, at).value,
            Err(_) => CellValue::Error(crate::CellError::Name),
        }
    }

    fn passes(
        &self,
        sheet: SheetId,
        at: CellRef,
        rule: &ValidationRule,
        value: Option<&CellValue>,
    ) -> bool {
        let v = &rule.validation;
        let custom = || match self.evaluate_for(sheet, at, rule, &v.formula1) {
            CellValue::Bool(b) => b,
            CellValue::Number(n) => n != 0.,
            _ => false,
        };
        let Some(value) = value else {
            return v.ignore_blank || (v.kind == ValidationKind::Custom && custom());
        };
        match v.kind {
            ValidationKind::Any => true,
            ValidationKind::Custom => custom(),
            ValidationKind::List => self
                .items(sheet, at, rule)
                .iter()
                .any(|item| validation::is_item(value, item)),
            kind => {
                let bound = |f: &str| match self.evaluate_for(sheet, at, rule, f) {
                    CellValue::Number(n) => Some(n),
                    CellValue::Text(t) => match CellValue::parse_input_in(&t, self.date_system) {
                        Some((CellValue::Number(n), _)) => Some(n),
                        _ => None,
                    },
                    _ => None,
                };
                let second = v.op.is_range().then(|| bound(&v.formula2)).flatten();
                validation::within(kind, v.op, value, (bound(&v.formula1), second))
            }
        }
    }

    // ---- Keeping rules in step ---------------------------------------------

    /// Moves rules for rows or columns inserted or deleted on `sheet`, and
    /// the references in every sheet's rules to cells there. Returns the
    /// rules as they were.
    pub(super) fn edit_lines_in_validations(
        &mut self,
        sheet: SheetId,
        edit: &LineEdit,
    ) -> ValidationSnapshot {
        let before = self.validation_snapshot();
        let after: Vec<(SheetId, Vec<ValidationRule>)> = before
            .0
            .iter()
            .map(|(id, rules)| {
                let moved = rules
                    .iter()
                    .filter_map(|r| self.rule_after_edit(*id, r, sheet, edit))
                    .collect();
                (*id, moved)
            })
            .collect();
        self.restore_validations(ValidationSnapshot(after));
        before
    }

    fn rule_after_edit(
        &self,
        rule_sheet: SheetId,
        rule: &ValidationRule,
        sheet: SheetId,
        edit: &LineEdit,
    ) -> Option<ValidationRule> {
        let mut rule = rule.clone();
        if rule_sheet == sheet {
            let ranges: Vec<CellRange> = rule
                .ranges
                .iter()
                .filter_map(|r| edit.map_range(*r))
                .collect();
            if ranges.is_empty() {
                return None;
            }
            if edit.map_cell(rule.anchor).is_none() {
                let at = rule.ranges.iter().find_map(|r| surviving(r, edit))?;
                rule = rule.anchored_at(at);
            }
            rule.anchor = edit.map_cell(rule.anchor)?;
            rule.ranges = ranges;
        }
        let on_edited_sheet = |name: Option<&str>| match name {
            None => rule_sheet == sheet,
            Some(name) => self.sheet_by_name(name) == Some(sheet),
        };
        for f in rule.validation.formulas_mut() {
            *f = formula::adjust_references(f, edit, &on_edited_sheet);
        }
        Some(rule)
    }

    /// Rewrites rule formulas for a renamed sheet (`Some(new)`) or a
    /// deleted one (`None`, references to it becoming `#REF!`).
    pub(super) fn rename_sheet_in_validations(&mut self, old: &str, new: Option<&str>) {
        for data in &mut self.sheets {
            for rule in &mut data.grid.validations {
                for f in rule.validation.formulas_mut() {
                    *f = formula::rename_sheet_references(f, old, new);
                }
            }
        }
    }
}

/// Moves the rules of a sorted sheet with their rows, as format layers
/// move (see [`sort::permute_layer`]).
pub(super) fn sort_rows(
    grid: &mut Grid,
    cols: (u32, u32),
    moved: &[u32],
    dest: &HashMap<u32, u32>,
) {
    for rule in &mut grid.validations {
        rule.ranges = rule
            .ranges
            .iter()
            .flat_map(|r| sort::permute_layer(*r, cols, moved, dest).unwrap_or_else(|| vec![*r]))
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use crate::validation::ValidationOp;
    use crate::{
        Axis, Book, CellRange, CellRef, DataValidation, LineEdit, SheetId, SortKey, ValidationKind,
    };

    const S: SheetId = SheetId(0);

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(at(a), at(b))
    }

    fn whole(lo: &str, hi: &str) -> DataValidation {
        DataValidation {
            op: ValidationOp::Between,
            formula1: lo.into(),
            formula2: hi.into(),
            ..DataValidation::new(ValidationKind::WholeNumber)
        }
    }

    fn custom(f: &str) -> DataValidation {
        DataValidation {
            formula1: f.into(),
            ..DataValidation::new(ValidationKind::Custom)
        }
    }

    fn set(book: &mut Book, cells: &str, v: DataValidation) {
        let r = range(cells);
        book.set_validation(S, &[r], r.start, v).unwrap();
    }

    fn ranges(book: &Book) -> Vec<Vec<String>> {
        book.validations(S)
            .iter()
            .map(|r| r.ranges().iter().map(ToString::to_string).collect())
            .collect()
    }

    #[test]
    fn whole_numbers_and_decimals_between_bounds() {
        let mut book = Book::new();
        set(&mut book, "A1:A10", whole("1", "10"));
        assert_eq!(book.check_entry(S, at("A1"), "5"), None);
        assert!(book.check_entry(S, at("A1"), "11").is_some());
        assert!(book.check_entry(S, at("A1"), "2.5").is_some());
        assert!(book.check_entry(S, at("A1"), "five").is_some());
        // Blank entries pass while blanks are ignored.
        assert_eq!(book.check_entry(S, at("A1"), ""), None);
        set(
            &mut book,
            "A1:A10",
            DataValidation {
                ignore_blank: false,
                ..whole("1", "10")
            },
        );
        assert!(book.check_entry(S, at("A1"), "").is_some());
        // Outside the rule anything goes.
        assert_eq!(book.check_entry(S, at("B1"), "99"), None);
        // A formula is checked by its result, and the book is unchanged.
        book.set_input(S, at("B1"), "4").unwrap();
        assert_eq!(book.check_entry(S, at("A2"), "=B1*2"), None);
        assert!(book.check_entry(S, at("A2"), "=B1*3").is_some());
        assert!(!book.is_occupied(S, at("A2")));
    }

    #[test]
    fn bounds_can_be_formulas_reading_cells() {
        let mut book = Book::new();
        book.set_input(S, at("D1"), "100").unwrap();
        set(
            &mut book,
            "A1:A5",
            DataValidation {
                op: ValidationOp::LessOrEqual,
                formula1: "$D$1".into(),
                ..DataValidation::new(ValidationKind::Decimal)
            },
        );
        assert_eq!(book.check_entry(S, at("A3"), "99.5"), None);
        book.set_input(S, at("D1"), "50").unwrap();
        assert!(book.check_entry(S, at("A3"), "99.5").is_some());
    }

    #[test]
    fn dates_times_and_text_lengths() {
        let mut book = Book::new();
        set(
            &mut book,
            "A1",
            DataValidation {
                op: ValidationOp::GreaterOrEqual,
                formula1: "DATE(2026,1,1)".into(),
                ..DataValidation::new(ValidationKind::Date)
            },
        );
        assert_eq!(book.check_entry(S, at("A1"), "2026-03-01"), None);
        assert!(book.check_entry(S, at("A1"), "2025-12-31").is_some());
        set(
            &mut book,
            "B1",
            DataValidation {
                formula1: "0.375".into(),
                formula2: "0.75".into(),
                ..DataValidation::new(ValidationKind::Time)
            },
        );
        assert_eq!(book.check_entry(S, at("B1"), "12:30"), None);
        assert!(book.check_entry(S, at("B1"), "20:00").is_some());
        set(
            &mut book,
            "C1",
            DataValidation {
                op: ValidationOp::LessOrEqual,
                formula1: "3".into(),
                ..DataValidation::new(ValidationKind::TextLength)
            },
        );
        assert_eq!(book.check_entry(S, at("C1"), "abc"), None);
        assert!(book.check_entry(S, at("C1"), "abcd").is_some());
    }

    #[test]
    fn lists_from_text_ranges_and_names() {
        let mut book = Book::new();
        set(&mut book, "A1:A9", DataValidation::list(&["Yes", "No"]));
        assert_eq!(book.list_items(S, at("A2")).unwrap(), ["Yes", "No"]);
        assert_eq!(book.check_entry(S, at("A2"), "no"), None);
        assert!(book.check_entry(S, at("A2"), "Maybe").is_some());
        assert_eq!(book.list_items(S, at("B2")), None);

        let other = book.add_sheet(Some("Lists"), None).unwrap();
        for (cell, v) in [("A1", "Red"), ("A2", "Green"), ("A4", "2026-11-07")] {
            book.set_input(other, at(cell), v).unwrap();
        }
        set(
            &mut book,
            "B1:B9",
            DataValidation {
                formula1: "Lists!$A$1:$A$5".into(),
                ..DataValidation::new(ValidationKind::List)
            },
        );
        assert_eq!(
            book.list_items(S, at("B1")).unwrap(),
            ["Red", "Green", "11/7/2026"]
        );
        assert_eq!(book.check_entry(S, at("B3"), "2026-11-07"), None);
        // The list follows its source.
        book.set_input(other, at("A3"), "Blue").unwrap();
        assert_eq!(book.check_entry(S, at("B3"), "Blue"), None);

        book.define_name("Colours", None, "Lists!$A$1:$A$2")
            .unwrap();
        set(
            &mut book,
            "C1",
            DataValidation {
                formula1: "Colours".into(),
                ..DataValidation::new(ValidationKind::List)
            },
        );
        assert_eq!(book.list_items(S, at("C1")).unwrap(), ["Red", "Green"]);
    }

    #[test]
    fn custom_formulas_know_their_cell() {
        let mut book = Book::new();
        set(&mut book, "A1:A10", custom("MOD(ROW(),2)=0"));
        assert_eq!(book.check_entry(S, at("A2"), "x"), None);
        assert!(book.check_entry(S, at("A3"), "x").is_some());
    }

    #[test]
    fn custom_formulas_are_relative_to_each_cell() {
        let mut book = Book::new();
        // Each entry in B must exceed the value beside it in A.
        set(&mut book, "B1:B5", custom("B1>A1"));
        book.set_input(S, at("A3"), "10").unwrap();
        assert_eq!(book.check_entry(S, at("B3"), "11"), None);
        assert!(book.check_entry(S, at("B3"), "9").is_some());
        // The formula sees the entry in its cell: no duplicates in C1:C5.
        set(&mut book, "C1:C5", custom("COUNTIF($C$1:$C$5,C1)=1"));
        book.set_input(S, at("C1"), "x").unwrap();
        assert!(book.check_entry(S, at("C2"), "x").is_some());
        assert_eq!(book.check_entry(S, at("C2"), "y"), None);
        assert!(!book.is_occupied(S, at("C2")));
    }

    #[test]
    fn existing_values_are_checked_for_circling() {
        let mut book = Book::new();
        for (cell, v) in [("A1", "5"), ("A2", "50"), ("A3", "x"), ("B1", "50")] {
            book.set_input(S, at(cell), v).unwrap();
        }
        set(&mut book, "A1:A9", whole("1", "10"));
        assert_eq!(book.invalid_cells(S, range("A1:Z99")), [at("A2"), at("A3")]);
        assert!(book.is_valid(S, at("A4")), "empty cells are not circled");
    }

    #[test]
    fn setting_a_rule_takes_cells_from_other_rules() {
        let mut book = Book::new();
        set(&mut book, "A1:C3", whole("1", "10"));
        set(&mut book, "B2", DataValidation::list(&["a"]));
        assert_eq!(book.validations(S).len(), 2);
        assert_eq!(ranges(&book)[0], ["A1:C1", "A3:C3", "A2", "C2"]);
        assert_eq!(
            book.validation_at(S, at("B2")).unwrap().validation().kind,
            ValidationKind::List
        );
        book.clear_validation(S, range("A1:C3"));
        assert!(book.validations(S).is_empty());
    }

    #[test]
    fn copies_move_their_formulas_and_merge() {
        let mut book = Book::new();
        set(&mut book, "B1:B2", custom("B1>A1"));
        let parts = book.validations_in(S, range("B1:B2"));
        assert_eq!(parts[0].anchor(), at("B1"));
        // Pasted twice down column D, replacing what D had.
        set(&mut book, "D1:D9", DataValidation::list(&["x"]));
        book.place_validations(S, range("D3:D6"), &parts, &[(2, 2), (4, 2)]);
        let pasted = book.validation_at(S, at("D5")).unwrap();
        assert_eq!(pasted.validation_for(at("D5")).formula1, "D5>C5");
        assert_eq!(
            book.validation_at(S, at("D9")).unwrap().validation().kind,
            ValidationKind::List
        );
        // Copies saying the same thing are one rule, joined with the source.
        assert_eq!(book.validations(S).len(), 2);
        assert!(book.validation_at(S, at("D3")) == book.validation_at(S, at("B1")));
    }

    #[test]
    fn rules_move_with_inserted_and_deleted_lines() {
        let mut book = Book::new();
        book.add_sheet(Some("Data"), None).unwrap();
        set(&mut book, "B2:B5", custom("B2>$A$1"));
        set(
            &mut book,
            "D1",
            DataValidation {
                formula1: "Data!$A$1:$A$3".into(),
                ..DataValidation::new(ValidationKind::List)
            },
        );
        let undo = book
            .edit_lines(S, LineEdit::insert(Axis::Rows, 0, 2))
            .unwrap();
        assert_eq!(ranges(&book), [vec!["B4:B7"], vec!["D3"]]);
        let rule = book.validation_at(S, at("B4")).unwrap();
        assert_eq!(rule.validation_for(at("B4")).formula1, "B4>$A$3");

        // Deleting the anchor's row keeps the rule for the rest.
        let undo2 = book
            .edit_lines(S, LineEdit::delete(Axis::Rows, 3, 1))
            .unwrap();
        assert_eq!(ranges(&book)[0], ["B4:B6"]);
        let rule = book.validation_at(S, at("B4")).unwrap();
        assert_eq!(rule.validation_for(at("B5")).formula1, "B5>$A$3");

        // Lines inserted on the source's sheet move the source.
        let data = book.sheet_by_name("Data").unwrap();
        let undo3 = book
            .edit_lines(data, LineEdit::insert(Axis::Rows, 0, 1))
            .unwrap();
        let list = book.validation_at(S, at("D3")).unwrap();
        assert_eq!(list.validation().formula1, "Data!$A$2:$A$4");

        // Undo puts everything back.
        book.undo_lines(undo3);
        assert_eq!(
            book.validations(S)[1].validation().formula1,
            "Data!$A$1:$A$3"
        );
        book.undo_lines(undo2);
        assert_eq!(ranges(&book)[0], ["B4:B7"]);
        book.undo_lines(undo);
        assert_eq!(ranges(&book), [vec!["B2:B5"], vec!["D1"]]);
        let rule = book.validation_at(S, at("B2")).unwrap();
        assert_eq!(rule.validation_for(at("B2")).formula1, "B2>$A$1");
    }

    #[test]
    fn rules_follow_renamed_and_deleted_sheets() {
        let mut book = Book::new();
        let data = book.add_sheet(Some("Data"), None).unwrap();
        set(
            &mut book,
            "A1",
            DataValidation {
                formula1: "Data!$A$1:$A$3".into(),
                ..DataValidation::new(ValidationKind::List)
            },
        );
        book.rename_sheet(data, "My Data").unwrap();
        assert_eq!(
            book.validations(S)[0].validation().formula1,
            "'My Data'!$A$1:$A$3"
        );
        book.remove_sheet(data).unwrap();
        assert_eq!(book.validations(S)[0].validation().formula1, "#REF!");
    }

    #[test]
    fn rules_move_with_sorted_rows() {
        let mut book = Book::new();
        for (cell, v) in [("A1", "3"), ("A2", "1"), ("A3", "2")] {
            book.set_input(S, at(cell), v).unwrap();
        }
        set(&mut book, "B1", DataValidation::list(&["three"]));
        let undo = book
            .sort(S, range("A1:B3"), &[SortKey::ascending(0)])
            .unwrap();
        assert!(book.validation_at(S, at("B3")).is_some());
        assert!(book.validation_at(S, at("B1")).is_none());
        book.undo_sort(undo);
        assert!(book.validation_at(S, at("B1")).is_some());
        assert!(book.validation_at(S, at("B3")).is_none());
    }

    #[test]
    fn bad_formulas_are_refused() {
        let mut book = Book::new();
        let r = range("A1");
        let err = book
            .set_validation(S, &[r], r.start, custom("1+"))
            .unwrap_err();
        assert!(err.to_string().starts_with("The formula is not valid"));
        assert!(book.validations(S).is_empty());
    }

    /// A date typed or written in a rule is a serial of the book's.
    #[test]
    fn dates_are_checked_in_the_book_s_date_system() {
        let mut book = Book::new();
        book.set_date_system(crate::DateSystem::From1904);
        let march = DataValidation {
            op: ValidationOp::Between,
            // 1 March 2024, and the end of the month as text.
            formula1: "43890".into(),
            formula2: "\"3/31/2024\"".into(),
            ..DataValidation::new(ValidationKind::Date)
        };
        book.set_validation(S, &[range("A1:A3")], at("A1"), march)
            .unwrap();
        assert!(book.check_entry(S, at("A1"), "3/4/2024").is_none());
        assert!(book.check_entry(S, at("A1"), "2/28/2024").is_some());
        assert!(book.check_entry(S, at("A1"), "4/1/2024").is_some());
    }

    /// Looking whether an entry may be made changes nothing, not even the
    /// digits precision as displayed would take.
    #[test]
    fn a_check_leaves_the_number_there_whole() {
        let mut book = Book::new();
        book.set_input(S, at("A1"), "1.26").unwrap();
        book.set_format(S, range("A1"), crate::NumberFormat::new("0.0"));
        book.read_precision_as_displayed();
        book.set_validation(S, &[range("A1")], at("A1"), whole("1", "9"))
            .unwrap();
        assert!(book.check_entry(S, at("A1"), "=5+20").is_some());
        assert_eq!(book.get(S, at("A1")), Some(&crate::CellValue::Number(1.26)));
    }
}
