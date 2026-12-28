//! Conditional formats on a sheet: keeping their rules, moving them with
//! inserted and deleted lines, and working out what they do to each cell
//! from the cells' current values.

use std::cell::OnceCell;
use std::fmt;

use super::Book;
use super::insert_cells::{coalesce, conditional_after_lines};
use crate::conditional::{
    BarAxis, BarDirection, BarLook, ConditionalLook, ConditionalRule, DataBar, IconLook, IconSet,
    Rule, ScalePoint, Threshold, ThresholdKind, TimePeriod, anchor_of, blend, fill_missing,
    percentile, subtract,
};
use crate::format::{serial_to_datetime, weekday};
use crate::formula::{self, BinaryOp, EqualCounts, Expr, RelativeFormula};
use crate::{
    CellRange, CellRef, CellValue, Comparison, FormulaError, LineEdit, SheetId, StylePatch,
};

/// Why a conditional format could not be added or changed.
#[derive(Debug, Clone, PartialEq)]
pub enum RuleError {
    /// The rule applies to no cells.
    NoRanges,
    /// One of its formulas does not parse.
    Formula(FormulaError),
    /// A number the rule needs is missing or out of range.
    Invalid(&'static str),
    NoSuchSheet,
    NoSuchRule,
}

impl fmt::Display for RuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoRanges => f.write_str("The rule applies to no cells"),
            Self::Formula(e) => write!(f, "{e}"),
            Self::Invalid(why) => f.write_str(why),
            Self::NoSuchSheet => f.write_str("That sheet no longer exists"),
            Self::NoSuchRule => f.write_str("That rule no longer exists"),
        }
    }
}

impl std::error::Error for RuleError {}

/// Working out a sheet's conditional formats: each rule's parsed formulas
/// and the statistics of its ranges (averages, ranks, scale ends) are
/// worked out the first time a cell needs them and kept. It reflects the
/// book as it was when made; make a new one after the book changes.
#[derive(Debug)]
pub struct ConditionalEval {
    pub(super) sheet: SheetId,
    prepared: Vec<OnceCell<Prepared>>,
}

/// What a rule needs, worked out once for all its cells.
#[derive(Debug)]
struct Prepared {
    /// The rule's formulas, in [`Rule::formulas`] order, or the formula it
    /// implies.
    formulas: Vec<RelativeFormula>,
    stats: Stats,
}

#[derive(Debug)]
enum Stats {
    None,
    /// The lowest number a top rule takes (the highest, for bottom rules).
    Cutoff(Option<f64>),
    /// The bound an average rule compares with.
    Average(Option<f64>),
    /// How often each value occurs.
    Counts(Box<EqualCounts>),
    /// Resolved thresholds of a scale, bar or icon set, lowest first.
    Points(Option<Vec<f64>>),
    /// Today's serial, for time periods.
    Today(f64),
}

/// A formula's result as a condition: nonzero numbers, TRUE and the text
/// "TRUE" hold.
fn truthy(value: &CellValue) -> bool {
    match value {
        CellValue::Number(n) => *n != 0.,
        CellValue::Bool(b) => *b,
        CellValue::Text(t) => t.eq_ignore_ascii_case("true"),
        CellValue::Error(_) | CellValue::Picture(_) => false,
    }
}

fn literal(value: CellValue) -> Expr {
    match value {
        CellValue::Number(n) => Expr::Number(n),
        CellValue::Text(t) => Expr::Text(t),
        CellValue::Bool(b) => Expr::Bool(b),
        CellValue::Error(e) => Expr::Error(e),
        // No formula can write one.
        CellValue::Picture(_) => Expr::Error(crate::CellError::Value),
    }
}

/// What one rule does to a cell it matches.
enum Effect {
    Format,
    Fill(crate::Color),
    Bar(BarLook, bool),
    Icon(IconLook, bool),
}

impl Book {
    /// The sheet's conditional formats, highest priority first.
    pub fn conditional_rules(&self, sheet: SheetId) -> &[ConditionalRule] {
        self.grid(sheet).map_or(&[], |g| g.conditional.as_slice())
    }

    /// Replaces the sheet's conditional formats as they are, for loading
    /// and undo. Unlike [`Book::add_conditional_rule`] nothing is checked:
    /// formulas that do not parse just never match.
    pub fn set_conditional_rules(&mut self, sheet: SheetId, rules: Vec<ConditionalRule>) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.conditional = rules.into();
        }
    }

    /// Checks that a rule can go on `sheet`: it covers some cells, its
    /// formulas parse and its numbers make sense.
    pub fn check_conditional_rule(&self, rule: &ConditionalRule) -> Result<(), RuleError> {
        if rule.ranges.is_empty() {
            return Err(RuleError::NoRanges);
        }
        for f in rule.rule.formulas() {
            self.check_formula(f).map_err(RuleError::Formula)?;
        }
        match &rule.rule {
            Rule::Top { rank: 0, .. } => Err(RuleError::Invalid("Rank must be at least 1")),
            Rule::Top {
                percent: true,
                rank: 101..,
                ..
            } => Err(RuleError::Invalid("A percentage can be at most 100")),
            Rule::Average { std_dev: 4.., .. } => {
                Err(RuleError::Invalid("Choose 1, 2 or 3 standard deviations"))
            }
            Rule::ColorScale(points) if !(2..=3).contains(&points.len()) => Err(
                RuleError::Invalid("A colour scale has two or three colours"),
            ),
            Rule::IconSet(set) if set.thresholds.len() != set.style.count() => Err(
                RuleError::Invalid("An icon set needs a threshold for each icon"),
            ),
            Rule::CellIs { op, second, .. } if op.is_range() && second.is_none() => {
                Err(RuleError::Invalid("Between needs two values"))
            }
            _ => Ok(()),
        }
    }

    /// Adds a conditional format to `sheet`, ahead of the others, as new
    /// rules are in other spreadsheets.
    pub fn add_conditional_rule(
        &mut self,
        sheet: SheetId,
        rule: ConditionalRule,
    ) -> Result<(), RuleError> {
        self.check_conditional_rule(&rule)?;
        let grid = self.grid_mut(sheet).ok_or(RuleError::NoSuchSheet)?;
        grid.conditional.insert(0, rule);
        Ok(())
    }

    /// Puts a conditional format in `sheet` at `index` of its rules (in
    /// priority order), or last when there are fewer.
    pub fn insert_conditional_rule(
        &mut self,
        sheet: SheetId,
        index: usize,
        rule: ConditionalRule,
    ) -> Result<(), RuleError> {
        self.check_conditional_rule(&rule)?;
        let grid = self.grid_mut(sheet).ok_or(RuleError::NoSuchSheet)?;
        let at = index.min(grid.conditional.len());
        grid.conditional.insert(at, rule);
        Ok(())
    }

    /// Replaces the rule at `index` (in priority order).
    pub fn replace_conditional_rule(
        &mut self,
        sheet: SheetId,
        index: usize,
        rule: ConditionalRule,
    ) -> Result<(), RuleError> {
        self.check_conditional_rule(&rule)?;
        let grid = self.grid_mut(sheet).ok_or(RuleError::NoSuchSheet)?;
        let slot = grid
            .conditional
            .get_mut(index)
            .ok_or(RuleError::NoSuchRule)?;
        *slot = rule;
        Ok(())
    }

    /// Removes the rule at `index`, returning it.
    pub fn remove_conditional_rule(
        &mut self,
        sheet: SheetId,
        index: usize,
    ) -> Option<ConditionalRule> {
        let grid = self.grid_mut(sheet)?;
        (index < grid.conditional.len()).then(|| grid.conditional.remove(index))
    }

    /// Swaps the rule at `index` with the one before it (`up`) or after it,
    /// changing which wins. Returns whether it moved.
    pub fn move_conditional_rule(&mut self, sheet: SheetId, index: usize, up: bool) -> bool {
        let Some(grid) = self.grid_mut(sheet) else {
            return false;
        };
        let other = if up {
            index.checked_sub(1)
        } else {
            Some(index + 1)
        };
        match other {
            Some(other) if index.max(other) < grid.conditional.len() => {
                grid.conditional.swap(index, other);
                true
            }
            _ => false,
        }
    }

    /// Takes the cells of `within` out of every rule's ranges (`None`: every
    /// rule goes). Rules left with no cells are removed, and formulas of
    /// rules whose top-left corner moved are rewritten for the new one.
    /// Returns whether anything changed.
    pub fn clear_conditional_rules(&mut self, sheet: SheetId, within: Option<CellRange>) -> bool {
        let Some(grid) = self.grid_mut(sheet) else {
            return false;
        };
        let Some(cut) = within else {
            let had = !grid.conditional.is_empty();
            grid.conditional.clear();
            return had;
        };
        let mut changed = false;
        let rules = std::mem::take(&mut grid.conditional);
        grid.conditional = rules
            .into_iter()
            .filter_map(|mut rule| {
                let ranges: Vec<CellRange> =
                    rule.ranges.iter().flat_map(|r| subtract(*r, cut)).collect();
                if ranges == rule.ranges {
                    return Some(rule);
                }
                changed = true;
                if ranges.is_empty() {
                    return None;
                }
                rule.apply_to(ranges);
                Some(rule)
            })
            .collect();
        changed
    }

    /// Copies the conditional formats of `source` on sheet `from` to
    /// `dest` on sheet `to`, repeated over it as painted formats are
    /// (see [`crate::paint::images`]), in place of those `dest` had. Each
    /// rule with cells in `source` gives one over their images, its
    /// formulas rewritten for where it lands; a pivot table's rules stay
    /// its own. As in Excel the copies come ahead of the sheet's rules,
    /// but one that reads as a rule it touches does grows that rule
    /// instead, in its place. Returns whether anything changed.
    pub fn copy_conditional_rules(
        &mut self,
        from: SheetId,
        source: CellRange,
        to: SheetId,
        dest: CellRange,
    ) -> bool {
        let rules = self.conditional_rules(from).to_vec();
        self.place_conditional_rules(&rules, source, to, dest, false)
    }

    /// [`Self::copy_conditional_rules`] for `rules` read from their sheet
    /// before. With `keep`, those `dest` had stay, under the copies.
    pub(crate) fn place_conditional_rules(
        &mut self,
        rules: &[ConditionalRule],
        source: CellRange,
        to: SheetId,
        dest: CellRange,
        keep: bool,
    ) -> bool {
        let mut copies = Vec::new();
        for rule in rules {
            if rule.pivot.is_some() {
                continue;
            }
            let parts: Vec<CellRange> = rule
                .ranges
                .iter()
                .filter_map(|r| r.intersection(&source))
                .collect();
            if parts.is_empty() {
                continue;
            }
            let ranges: Vec<CellRange> = parts
                .iter()
                .flat_map(|part| crate::paint::images(source, dest, *part))
                .collect();
            if ranges.is_empty() {
                continue;
            }
            let mut copy = rule.clone();
            let anchor = anchor_of(&ranges);
            rebase(&mut copy, rule.anchor(), anchor_of(&parts));
            // The first image of the parts' corner is the copy's corner.
            let corner = anchor_of(&parts);
            let landed = CellRef::new(
                dest.start.row + (corner.row - source.start.row),
                dest.start.col + (corner.col - source.start.col),
            );
            rebase(&mut copy, corner, landed);
            rebase(&mut copy, landed, anchor);
            copy.ranges = ranges;
            copies.push(copy);
        }
        let cleared = !keep && self.clear_conditional_rules(to, Some(dest));
        let Some(grid) = self.grid_mut(to) else {
            return cleared;
        };
        let changed = cleared || !copies.is_empty();
        let mut rules = std::mem::take(&mut grid.conditional).to_vec();
        copies.retain(|copy| !rules.iter_mut().any(|rule| grow(rule, copy)));
        // Ahead of the sheet's other rules, in their own order.
        rules.splice(0..0, copies);
        grid.conditional = rules.into();
        changed
    }

    /// Starts working out the conditional formats of `sheet` for the book
    /// as it is now.
    pub fn conditional_eval(&self, sheet: SheetId) -> ConditionalEval {
        ConditionalEval {
            sheet,
            prepared: (0..self.conditional_rules(sheet).len())
                .map(|_| OnceCell::new())
                .collect(),
        }
    }

    /// What the sheet's conditional formats do to the cell at `at`, or
    /// `None` when no rule applies to it.
    pub fn conditional_look(&self, eval: &ConditionalEval, at: CellRef) -> Option<ConditionalLook> {
        let sheet = eval.sheet;
        let mut look = ConditionalLook::default();
        let mut any = false;
        let rules = &self.grid(sheet)?.conditional;
        for &i in rules.hits(at).iter() {
            let (i, rule) = (i as usize, &rules[i as usize]);
            let Some(cell) = eval.prepared.get(i) else {
                continue;
            };
            let prepared = cell.get_or_init(|| self.prepare(sheet, rule));
            let Some(effect) = self.effect(sheet, rule, prepared, at) else {
                continue;
            };
            any = true;
            match effect {
                Effect::Format => {
                    fill_missing(&mut look.style, &rule.format);
                    if look.number_format.is_none() {
                        look.number_format.clone_from(&rule.number_format);
                    }
                }
                Effect::Fill(color) => {
                    let fill = StylePatch {
                        fill: Some(Some(color)),
                        ..StylePatch::default()
                    };
                    fill_missing(&mut look.style, &fill);
                }
                Effect::Bar(bar, show) if look.bar.is_none() => {
                    look.bar = Some(bar);
                    look.hide_value |= !show;
                }
                Effect::Icon(icon, show) if look.icon.is_none() => {
                    look.icon = Some(icon);
                    look.hide_value |= !show;
                }
                Effect::Bar(..) | Effect::Icon(..) => {}
            }
            if rule.stop_if_true {
                break;
            }
        }
        any.then_some(look)
    }

    /// [`Book::conditional_look`] for one cell, working everything out
    /// afresh.
    pub fn conditional_at(&self, sheet: SheetId, at: CellRef) -> Option<ConditionalLook> {
        self.conditional_look(&self.conditional_eval(sheet), at)
    }

    /// The numbers in a rule's ranges, sorted.
    fn numbers_in(&self, sheet: SheetId, ranges: &[CellRange]) -> Vec<f64> {
        let mut out = Vec::new();
        for range in ranges {
            self.for_each_number(sheet, *range, &mut |n| out.push(n));
        }
        out.sort_by(f64::total_cmp);
        out
    }

    fn for_each_number(&self, sheet: SheetId, range: CellRange, f: &mut dyn FnMut(f64)) {
        use formula::CellSource;
        self.for_each_in(sheet, range, &mut |v| {
            if let CellValue::Number(n) = v {
                f(*n);
            }
        });
    }

    fn prepare(&self, sheet: SheetId, rule: &ConditionalRule) -> Prepared {
        let anchor = rule.anchor();
        let texts: Vec<String> = match rule.rule.implied_formula(anchor) {
            Some(f) => vec![f],
            None => rule.rule.formulas().into_iter().cloned().collect(),
        };
        let formulas: Vec<RelativeFormula> = texts
            .iter()
            .map(|t| RelativeFormula::new(self, t, anchor))
            .collect();
        let stats = match &rule.rule {
            Rule::Top {
                bottom,
                percent,
                rank,
            } => {
                let numbers = self.numbers_in(sheet, &rule.ranges);
                let n = numbers.len();
                let k = if *percent {
                    (n * *rank as usize / 100).max(1)
                } else {
                    *rank as usize
                };
                let k = k.clamp(1, n.max(1));
                let cutoff = if *bottom {
                    numbers.get(k - 1)
                } else {
                    n.checked_sub(k).and_then(|i| numbers.get(i))
                };
                Stats::Cutoff(cutoff.copied())
            }
            Rule::Average {
                below,
                or_equal: _,
                std_dev,
            } => {
                let numbers = self.numbers_in(sheet, &rule.ranges);
                let bound = (!numbers.is_empty()).then(|| {
                    let n = numbers.len() as f64;
                    let mean = numbers.iter().sum::<f64>() / n;
                    let var = numbers.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
                    let off = f64::from(*std_dev) * var.sqrt();
                    if *below { mean - off } else { mean + off }
                });
                Stats::Average(bound)
            }
            Rule::Duplicates { .. } => {
                let mut counts = EqualCounts::of(self.date_system());
                let (mut cells, mut filled) = (0u64, 0u64);
                for range in &rule.ranges {
                    cells += u64::from(range.rows()) * u64::from(range.cols());
                    formula::CellSource::for_each_in(self, sheet, *range, &mut |v| {
                        counts.add(v);
                        filled += 1;
                    });
                }
                counts.finish(cells.saturating_sub(filled).try_into().unwrap_or(u32::MAX));
                Stats::Counts(Box::new(counts))
            }
            Rule::TimePeriod(_) => {
                let today = Expr::Call("TODAY".into(), Box::default());
                match formula::evaluate(&today, self, sheet) {
                    CellValue::Number(n) => Stats::Today(n.floor()),
                    _ => Stats::None,
                }
            }
            Rule::ColorScale(points) => {
                let thresholds: Vec<&Threshold> = points.iter().map(|p| &p.threshold).collect();
                // The colours are laid along the thresholds from the lowest,
                // whatever order those are given in.
                let mut at = self.resolve(sheet, rule, &thresholds, &formulas);
                if let Some(at) = &mut at {
                    at.sort_by(f64::total_cmp);
                }
                Stats::Points(at)
            }
            Rule::DataBar(bar) => {
                Stats::Points(self.resolve(sheet, rule, &[&bar.min, &bar.max], &formulas))
            }
            Rule::IconSet(set) => {
                let thresholds: Vec<&Threshold> =
                    set.thresholds.iter().map(|t| &t.threshold).collect();
                Stats::Points(self.resolve(sheet, rule, &thresholds, &formulas))
            }
            _ => Stats::None,
        };
        Prepared { formulas, stats }
    }

    /// The numbers `thresholds` stand for, given the rule's formulas for
    /// those that have one (in order). `None` when the ranges hold no
    /// numbers or a threshold's formula gives something else.
    fn resolve(
        &self,
        sheet: SheetId,
        rule: &ConditionalRule,
        thresholds: &[&Threshold],
        formulas: &[RelativeFormula],
    ) -> Option<Vec<f64>> {
        let numbers = self.numbers_in(sheet, &rule.ranges);
        let (min, max) = (*numbers.first()?, *numbers.last()?);
        let anchor = rule.anchor();
        let mut formulas = formulas.iter();
        thresholds
            .iter()
            .map(|t| {
                match t.kind {
                    ThresholdKind::Min => return Some(min),
                    ThresholdKind::Max => return Some(max),
                    ThresholdKind::AutoMin => return Some(min.min(0.)),
                    ThresholdKind::AutoMax => return Some(max.max(0.)),
                    _ => {}
                }
                let value = match formulas.next()?.value(self, sheet, anchor)? {
                    CellValue::Number(n) => n,
                    _ => return None,
                };
                Some(match t.kind {
                    ThresholdKind::Percent => min + (max - min) * value / 100.,
                    ThresholdKind::Percentile => percentile(&numbers, value / 100.)?,
                    _ => value,
                })
            })
            .collect()
    }

    /// What `rule` does to the cell at `at`, or `None` if it does not match.
    fn effect(
        &self,
        sheet: SheetId,
        rule: &ConditionalRule,
        prepared: &Prepared,
        at: CellRef,
    ) -> Option<Effect> {
        let value = self.get(sheet, at);
        let number = match value {
            Some(CellValue::Number(n)) => Some(*n),
            _ => None,
        };
        let holds = |yes: bool| yes.then_some(Effect::Format);
        match (&rule.rule, &prepared.stats) {
            (Rule::CellIs { op, .. }, _) => {
                if matches!(value, Some(CellValue::Error(_))) {
                    return None;
                }
                let first = prepared.formulas.first()?.value(self, sheet, at)?;
                let compare = |op: BinaryOp, with: &CellValue| {
                    let test =
                        Expr::Binary(op, Box::new(Expr::Ref(at)), Box::new(literal(with.clone())));
                    matches!(formula::evaluate(&test, self, sheet), CellValue::Bool(true))
                };
                let yes = match op {
                    Comparison::Equal => compare(BinaryOp::Eq, &first),
                    Comparison::NotEqual => compare(BinaryOp::Ne, &first),
                    Comparison::Greater => compare(BinaryOp::Gt, &first),
                    Comparison::Less => compare(BinaryOp::Lt, &first),
                    Comparison::GreaterOrEqual => compare(BinaryOp::Ge, &first),
                    Comparison::LessOrEqual => compare(BinaryOp::Le, &first),
                    Comparison::Between | Comparison::NotBetween => {
                        let second = prepared.formulas.get(1)?.value(self, sheet, at)?;
                        let within = |lo: &CellValue, hi: &CellValue| {
                            compare(BinaryOp::Ge, lo) && compare(BinaryOp::Le, hi)
                        };
                        let between = within(&first, &second) || within(&second, &first);
                        between == (*op == Comparison::Between)
                    }
                };
                holds(yes)
            }
            (Rule::Blanks { not }, _) => {
                // Spaces alone are blank; an error is not.
                let blank = match value {
                    None => true,
                    Some(CellValue::Text(t)) => t.bytes().all(|b| b == b' '),
                    Some(_) => false,
                };
                holds(blank != *not)
            }
            (Rule::Expression(_) | Rule::Text { .. } | Rule::Errors { .. }, _) => {
                let result = prepared.formulas.first()?.value(self, sheet, at)?;
                holds(truthy(&result))
            }
            (Rule::Top { bottom, .. }, Stats::Cutoff(Some(cutoff))) => {
                let n = number?;
                holds(if *bottom { n <= *cutoff } else { n >= *cutoff })
            }
            (
                Rule::Average {
                    below,
                    or_equal,
                    std_dev,
                },
                Stats::Average(Some(bound)),
            ) => {
                let n = number?;
                // So many standard deviations away counts as past them.
                holds(match (below, *or_equal || *std_dev > 0) {
                    (false, false) => n > *bound,
                    (false, true) => n >= *bound,
                    (true, false) => n < *bound,
                    (true, true) => n <= *bound,
                })
            }
            (Rule::Duplicates { unique }, Stats::Counts(counts)) => {
                let count = counts.count(value?);
                holds(if *unique { count <= 1 } else { count > 1 })
            }
            (Rule::TimePeriod(period), Stats::Today(today)) => {
                let system = self.date_system();
                // Text that reads as a date is one too.
                let day = match value? {
                    CellValue::Text(t) => formula::text_as_number(t, system)?,
                    _ => number?,
                };
                holds(in_period(
                    *period,
                    system.to_1900(day.floor()),
                    system.to_1900(*today),
                ))
            }
            (Rule::ColorScale(points), Stats::Points(Some(at_points))) => {
                Some(Effect::Fill(scale_color(points, at_points, number?)))
            }
            (Rule::DataBar(bar), Stats::Points(Some(ends))) => {
                let look = bar_look(bar, number?, ends[0], ends[1]);
                Some(Effect::Bar(look, bar.show_value))
            }
            (Rule::IconSet(set), Stats::Points(Some(starts))) => {
                let (style, index) = set.icon(icon_index(set, starts, number?))?;
                let icon = IconLook { style, index };
                Some(Effect::Icon(icon, set.show_value))
            }
            _ => None,
        }
    }

    /// Moves the conditional formats of `sheet` for an insertion or
    /// deletion of lines (see [`conditional_after_lines`]).
    pub(super) fn shift_conditional(&mut self, sheet: SheetId, edit: &LineEdit) {
        let Some(rules) = self.grid(sheet).map(|g| g.conditional.clone()) else {
            return;
        };
        if rules.is_empty() {
            return;
        }
        let on_sheet =
            |name: Option<&str>| name.is_none_or(|n| self.sheet_by_name(n) == Some(sheet));
        let moved = rules
            .into_iter()
            .flat_map(|rule| conditional_after_lines(rule, edit, &on_sheet))
            .collect();
        self.set_conditional_rules(sheet, moved);
    }

    /// Moves the conditional formats of cells cut from `source` on `from`
    /// to `dest` on `to`, in place of those there, and rewrites every
    /// sheet's rules that read cells cut or pasted over, as Excel does: as
    /// written for the rule's first cell, by the rules of
    /// [`formula::move_references_onto`]. The part of a rule that moves
    /// goes on reading the cells it did. A pivot table's rules stay its
    /// own. Returns the rules of the sheets it changed, as they were.
    pub fn move_conditional_formats(
        &mut self,
        from: SheetId,
        source: CellRange,
        to: SheetId,
        dest: CellRange,
    ) -> Vec<(SheetId, Vec<ConditionalRule>)> {
        let by = (
            i64::from(dest.start.row) - i64::from(source.start.row),
            i64::from(dest.start.col) - i64::from(source.start.col),
        );
        let follow = |rule: &mut ConditionalRule, on: SheetId| {
            for f in rule.rule.formulas_mut() {
                *f = self.formula_after_cut(f, on, (from, source), (to, dest));
            }
        };
        let part = |rule: &ConditionalRule, ranges: Vec<CellRange>| {
            let mut part = rule.clone();
            if ranges != rule.ranges {
                rebase(&mut part, rule.anchor(), anchor_of(&ranges));
                part.ranges = ranges;
            }
            part
        };
        // For each sheet, its rules after the move.
        let mut after: Vec<(SheetId, Vec<ConditionalRule>)> = Vec::new();
        let mut landed = Vec::new();
        for sheet in self.sheet_ids() {
            let mut now = Vec::new();
            for rule in self.conditional_rules(sheet) {
                let own = rule.pivot.is_some();
                let mut stay = rule.ranges.clone();
                let mut moving = Vec::new();
                if sheet == from && !own {
                    moving.extend(stay.iter().filter_map(|r| r.intersection(&source)));
                    stay = stay.iter().flat_map(|r| subtract(*r, source)).collect();
                }
                if sheet == to && !own {
                    stay = stay.iter().flat_map(|r| subtract(*r, dest)).collect();
                }
                if !stay.is_empty() {
                    let mut stays = part(rule, stay);
                    follow(&mut stays, sheet);
                    now.push(stays);
                }
                if !moving.is_empty() {
                    let mut moved = part(rule, moving);
                    for f in moved.rule.formulas_mut() {
                        *f = self.formula_moved_along(f, (from, source), (to, dest));
                    }
                    for r in &mut moved.ranges {
                        *r = CellRange::new(r.start.offset(by.0, by.1), r.end.offset(by.0, by.1));
                    }
                    if to == from {
                        now.push(moved);
                    } else {
                        landed.push(moved);
                    }
                }
            }
            after.push((sheet, now));
        }
        // From another sheet, ahead of the rules there, as a copy's are.
        if let Some((_, rules)) = after.iter_mut().find(|(s, _)| *s == to) {
            rules.splice(0..0, landed);
        }
        let mut before = Vec::new();
        for (sheet, now) in after {
            let was = self.conditional_rules(sheet);
            if now != was {
                before.push((sheet, was.to_vec()));
                self.set_conditional_rules(sheet, now);
            }
        }
        before
    }

    /// Rewrites references to sheet `old` in every rule's formulas (see
    /// [`formula::rename_sheet_references`]).
    pub(super) fn rename_sheet_in_conditional(&mut self, old: &str, new: Option<&str>) {
        for data in &mut self.sheets {
            for rule in &mut data.grid.conditional {
                for f in rule.rule.formulas_mut() {
                    *f = formula::rename_sheet_references(f, old, new);
                }
            }
        }
    }
}

/// Formula text written for `from`, rewritten for `to`.
fn shifted(text: &str, from: CellRef, to: CellRef) -> String {
    let dr = i64::from(to.row) - i64::from(from.row);
    let dc = i64::from(to.col) - i64::from(from.col);
    if (dr, dc) == (0, 0) {
        text.to_owned()
    } else {
        // Past the sheet's edge references go round it, as in Excel.
        formula::shift_references_wrapping(text, dr, dc)
    }
}

/// The part of `rule` inside `source` with its cells turned round the
/// source's corner, rows for columns, its formulas reading what they did
/// from its first cell, as Excel's transposed paste brings it.
pub(crate) fn transposed_rule(
    rule: &ConditionalRule,
    source: CellRange,
) -> Option<ConditionalRule> {
    let parts: Vec<CellRange> = rule
        .ranges
        .iter()
        .filter_map(|r| r.intersection(&source))
        .collect();
    if parts.is_empty() {
        return None;
    }
    let mut turned = rule.clone();
    let corner = anchor_of(&parts);
    rebase(&mut turned, rule.anchor(), corner);
    rebase(&mut turned, corner, corner.transposed(source.start));
    turned.ranges = parts.iter().map(|r| r.transposed(source.start)).collect();
    Some(turned)
}

/// Gives `rule` the cells of `copy` too, when the two say the same of
/// their cells and lie side by side. Returns whether it did.
fn grow(rule: &mut ConditionalRule, copy: &ConditionalRule) -> bool {
    let beside = |a: &CellRange, b: &CellRange| {
        let meet = |a0: u32, a1: u32, b0: u32, b1: u32| a0 <= b1 && b0 <= a1;
        let next = |a0: u32, a1: u32, b0: u32, b1: u32| a1 + 1 == b0 || b1 + 1 == a0;
        let rows = (a.start.row, a.end.row, b.start.row, b.end.row);
        let cols = (a.start.col, a.end.col, b.start.col, b.end.col);
        let along =
            |f: &dyn Fn(u32, u32, u32, u32) -> bool, s: (u32, u32, u32, u32)| f(s.0, s.1, s.2, s.3);
        (along(&next, rows) && along(&meet, cols)) || (along(&meet, rows) && along(&next, cols))
    };
    let apart = |r: &CellRange| copy.ranges.iter().all(|c| c.intersection(r).is_none());
    let touches = |r: &CellRange| copy.ranges.iter().any(|c| beside(c, r));
    if !rule.ranges.iter().all(apart) || !rule.ranges.iter().any(touches) {
        return false;
    }
    let mut same = copy.clone();
    rebase(&mut same, copy.anchor(), rule.anchor());
    same.ranges.clone_from(&rule.ranges);
    if same != *rule {
        return false;
    }
    let from = rule.anchor();
    rule.ranges.extend(&copy.ranges);
    rule.ranges = coalesce(std::mem::take(&mut rule.ranges));
    let to = rule.anchor();
    rebase(rule, from, to);
    true
}

impl ConditionalRule {
    /// Gives the rule other cells (never none). When their top-left corner
    /// is another its formulas are rewritten for it.
    pub fn apply_to(&mut self, ranges: Vec<CellRange>) {
        let (from, to) = (self.anchor(), anchor_of(&ranges));
        self.ranges = ranges;
        rebase(self, from, to);
    }
}

/// Rewrites a rule's formulas, written for `from`, for `to`.
fn rebase(rule: &mut ConditionalRule, from: CellRef, to: CellRef) {
    for f in rule.rule.formulas_mut() {
        *f = shifted(f, from, to);
    }
}

/// Whether the day `day` falls in `period`, today being `today`, both as
/// 1900 serials. Weeks start on Sunday.
fn in_period(period: TimePeriod, day: f64, today: f64) -> bool {
    let week = today - weekday(today) as f64;
    let month = |serial: f64| serial_to_datetime(serial).map(|d| d.year * 12 + i64::from(d.month));
    let months_from_now = |offset: i64| match (month(day), month(today)) {
        (Some(d), Some(t)) => d == t + offset,
        _ => false,
    };
    match period {
        TimePeriod::Yesterday => day == today - 1.,
        TimePeriod::Today => day == today,
        TimePeriod::Tomorrow => day == today + 1.,
        TimePeriod::Last7Days => (today - 6. ..=today).contains(&day),
        TimePeriod::LastWeek => (week - 7. ..week).contains(&day),
        TimePeriod::ThisWeek => (week..week + 7.).contains(&day),
        TimePeriod::NextWeek => (week + 7. ..week + 14.).contains(&day),
        TimePeriod::LastMonth => months_from_now(-1),
        TimePeriod::ThisMonth => months_from_now(0),
        TimePeriod::NextMonth => months_from_now(1),
    }
}

/// The colour of `n` on a scale whose colours sit at `at`.
fn scale_color(points: &[ScalePoint], at: &[f64], n: f64) -> crate::Color {
    // At the last colour's place or past it, even when that is also the
    // first's.
    if at.last().is_some_and(|last| n >= *last) {
        return points[points.len() - 1].color;
    }
    if n <= at[0] {
        return points[0].color;
    }
    for (i, pair) in at.windows(2).enumerate() {
        let (lo, hi) = (pair[0], pair[1]);
        if n <= hi {
            let t = if hi > lo { (n - lo) / (hi - lo) } else { 1. };
            return blend(points[i].color, points[i + 1].color, t);
        }
    }
    points[points.len() - 1].color
}

/// The data bar a cell holding `n` draws, for a bar whose ends work out
/// to `lo` and `hi`, placed as Excel 2010 and later place it (measured
/// from pictures of its cells):
///
/// - With the axis where the numbers put it and zero between `lo` and
///   `hi`, every bar grows from the axis, half the shortest length plus
///   its share of the rest by how far its number is from zero. The axis
///   sits the shortest length plus the longest negative share in from the
///   left, or at the left edge when nothing is below zero, and zero draws
///   half the shortest bar to the right of it.
/// - With the axis in the middle, each half of the cell is scaled as a
///   whole bar, from zero to the farther of `lo` and `hi`.
/// - Otherwise (no axis, or every number on one side of zero with the
///   axis automatic) bars grow from the left edge, from the shortest
///   length at `lo` to the longest at `hi`.
///
/// Right to left mirrors it. Bars of negative numbers take the negative
/// colours wherever they grow.
fn bar_look(bar: &DataBar, n: f64, lo: f64, hi: f64) -> BarLook {
    let shortest = f64::from(bar.min_length.min(100)) / 100.;
    let spread = (f64::from(bar.max_length.min(100)) / 100. - shortest).max(0.);
    let negative = n < 0.;
    let grow = |base: f64, len: f64, left: bool| {
        if left {
            (base - len, base, true)
        } else {
            (base, base + len, false)
        }
    };
    let ((start, end, leftward), axis) = match bar.axis {
        BarAxis::Midpoint => {
            let far = lo.abs().max(hi.abs());
            let t = if far > 0. {
                (n.abs() / far).min(1.)
            } else {
                0.
            };
            (
                grow(0.5, 0.5 * (shortest + spread * t), negative),
                Some(0.5),
            )
        }
        BarAxis::Automatic if lo <= 0. && 0. <= hi && lo < hi => {
            let k = spread / (hi - lo);
            let axis = if lo < 0. { shortest - k * lo } else { 0. };
            let len = shortest / 2. + k * n.clamp(lo, hi).abs();
            (grow(axis, len, negative), (lo < 0.).then_some(axis))
        }
        _ => {
            let t = if hi > lo {
                ((n - lo) / (hi - lo)).clamp(0., 1.)
            } else if n >= hi {
                1.
            } else {
                0.
            };
            ((0., shortest + spread * t, false), None)
        }
    };
    let clamp = |x: f64| x.clamp(0., 1.) as f32;
    let (mut start, mut end, mut leftward) = (clamp(start), clamp(end), leftward);
    let mut axis = axis.map(clamp);
    if bar.direction == BarDirection::RightToLeft {
        (start, end) = (1. - end, 1. - start);
        leftward = !leftward;
        axis = axis.map(|a| 1. - a);
    }
    let (color, border) = if negative {
        (
            bar.negative_color.unwrap_or(bar.color),
            bar.negative_border_color.or(bar.border_color),
        )
    } else {
        (bar.color, bar.border_color)
    };
    BarLook {
        start,
        end,
        color,
        border,
        gradient: bar.gradient,
        leftward,
        with_sheet: bar.direction == BarDirection::Context,
        axis: axis.map(|a| (a, bar.axis_color.unwrap_or(crate::Color::rgb(0)))),
    }
}

/// Which icon `n` gets: the last whose threshold it reaches.
fn icon_index(set: &IconSet, starts: &[f64], n: f64) -> usize {
    let mut index = 0;
    for (i, (t, start)) in set.thresholds.iter().zip(starts).enumerate().skip(1) {
        if n > *start || (t.inclusive && n == *start) {
            index = i;
        }
    }
    if set.reverse {
        set.thresholds.len() - 1 - index
    } else {
        index
    }
}

#[cfg(test)]
mod tests {
    use crate::conditional::{IconThreshold, TextMatch};
    use crate::{
        Axis, Book, CellRange, CellRef, Color, Comparison, ConditionalRule, DataBar, IconSet,
        IconStyle, LineEdit, Rule, ScalePoint, SheetId, StylePatch, Threshold, ThresholdKind,
        TimePeriod,
    };

    const S: SheetId = SheetId(0);
    const RED: Color = Color::rgb(0xFFC7CE);

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(at(a), at(b))
    }

    fn red_fill() -> StylePatch {
        StylePatch {
            fill: Some(Some(RED)),
            ..StylePatch::default()
        }
    }

    fn bold() -> StylePatch {
        StylePatch {
            bold: Some(true),
            ..StylePatch::default()
        }
    }

    fn rule(ranges: &str, rule: Rule) -> ConditionalRule {
        ConditionalRule::new(ranges.split(' ').map(range).collect(), rule, red_fill())
    }

    fn cell_is(op: Comparison, value: &str) -> Rule {
        Rule::CellIs {
            op,
            value: value.into(),
            second: None,
        }
    }

    fn book(inputs: &[(&str, &str)]) -> Book {
        let mut book = Book::new();
        for (cell, input) in inputs {
            book.set_input(S, at(cell), input).unwrap();
        }
        book
    }

    /// The cells of `cells` (a range) the book's rules format.
    fn matching(book: &Book, cells: &str) -> Vec<String> {
        let eval = book.conditional_eval(S);
        let r = range(cells);
        let mut out = Vec::new();
        for row in r.start.row..=r.end.row {
            for col in r.start.col..=r.end.col {
                let cell = CellRef::new(row, col);
                if book.conditional_look(&eval, cell).is_some() {
                    out.push(cell.to_string());
                }
            }
        }
        out
    }

    fn fill_at(book: &Book, cell: &str) -> Option<Color> {
        book.conditional_at(S, at(cell))?.style.fill?
    }

    /// 1..=10 down A1:A10.
    fn ten() -> Book {
        let mut book = Book::new();
        for i in 1..=10 {
            book.set_input(S, CellRef::new(i - 1, 0), &i.to_string())
                .unwrap();
        }
        book
    }

    #[test]
    fn cell_value_comparisons() {
        let mut book = book(&[
            ("A1", "5"),
            ("A2", "10"),
            ("A3", "15"),
            ("A4", "abc"),
            ("A5", "=1/0"),
            ("B1", "10"),
        ]);
        book.add_conditional_rule(S, rule("A1:A6", cell_is(Comparison::Greater, "10")))
            .unwrap();
        assert_eq!(
            matching(&book, "A1:A6"),
            ["A3", "A4"],
            "text sorts after numbers"
        );

        let check = |book: &mut Book, r: Rule| {
            book.set_conditional_rules(S, Vec::new());
            book.add_conditional_rule(S, rule("A1:A6", r)).unwrap();
            matching(book, "A1:A6")
        };
        // An empty cell is less than 10, as in Excel; errors never match.
        assert_eq!(
            check(&mut book, cell_is(Comparison::Less, "10")),
            ["A1", "A6"]
        );
        assert_eq!(check(&mut book, cell_is(Comparison::Equal, "$B$1")), ["A2"]);
        assert_eq!(
            check(&mut book, cell_is(Comparison::Equal, "\"ABC\"")),
            ["A4"],
            "text compares ignoring case"
        );
        assert_eq!(
            check(&mut book, cell_is(Comparison::NotEqual, "10")),
            ["A1", "A3", "A4", "A6"]
        );
        assert_eq!(
            check(&mut book, cell_is(Comparison::GreaterOrEqual, "10")),
            ["A2", "A3", "A4"]
        );
        assert_eq!(
            check(&mut book, cell_is(Comparison::LessOrEqual, "10")),
            ["A1", "A2", "A6"]
        );
        let between = |op, a: &str, b: &str| Rule::CellIs {
            op,
            value: a.into(),
            second: Some(b.into()),
        };
        assert_eq!(
            check(&mut book, between(Comparison::Between, "15", "6")),
            ["A2", "A3"],
            "either order"
        );
        assert_eq!(
            check(&mut book, between(Comparison::NotBetween, "6", "15")),
            ["A1", "A4", "A6"]
        );
        // A relative value reads beside each cell; an empty cell equals an
        // empty cell.
        book.set_input(S, at("B2"), "10").unwrap();
        assert_eq!(
            check(&mut book, cell_is(Comparison::Equal, "B1")),
            ["A2", "A6"]
        );
    }

    #[test]
    fn formatting_follows_recalculation() {
        let mut book = book(&[("A1", "1"), ("A2", "=A1*10")]);
        book.add_conditional_rule(S, rule("A2", cell_is(Comparison::Greater, "50")))
            .unwrap();
        assert!(book.conditional_at(S, at("A2")).is_none());
        book.set_input(S, at("A1"), "6").unwrap();
        assert_eq!(fill_at(&book, "A2"), Some(RED));
    }

    #[test]
    fn formulas_read_relative_to_each_cell() {
        let mut book = book(&[
            ("A1", "x"),
            ("B1", "150"),
            ("A2", "y"),
            ("B2", "50"),
            ("A3", "z"),
            ("B3", "101"),
        ]);
        // As if typed for the top-left cell: column B of each cell's row.
        book.add_conditional_rule(S, rule("A1:B3", Rule::Expression("$B1>100".into())))
            .unwrap();
        assert_eq!(matching(&book, "A1:B3"), ["A1", "B1", "A3", "B3"]);

        // Fully relative: each cell's own value.
        book.set_conditional_rules(S, Vec::new());
        book.add_conditional_rule(S, rule("B1:B3", Rule::Expression("B1<B$1".into())))
            .unwrap();
        assert_eq!(matching(&book, "A1:B3"), ["B2", "B3"]);

        // Functions, names and ranges move too.
        book.define_name("Limit", None, "100").unwrap();
        book.set_conditional_rules(S, Vec::new());
        book.add_conditional_rule(
            S,
            rule(
                "C1:C3",
                Rule::Expression("AND(SUM($B1:B1)>Limit, ISTEXT(A1))".into()),
            ),
        )
        .unwrap();
        assert_eq!(matching(&book, "C1:C3"), ["C1", "C3"]);

        // A formula that does not parse cannot be added.
        assert!(
            book.add_conditional_rule(S, rule("A1", Rule::Expression("1+".into())))
                .is_err()
        );
        // Text results and errors are false.
        book.set_conditional_rules(S, vec![rule("A1:A2", Rule::Expression("A1".into()))]);
        assert!(matching(&book, "A1:A2").is_empty());
    }

    #[test]
    fn text_blank_and_error_rules() {
        let mut book = book(&[
            ("A1", "Apple pie"),
            ("A2", "pineapple"),
            ("A3", "banana"),
            ("A4", "   "),
            ("A5", "=NA()"),
            ("A6", "42"),
        ]);
        let text = |op, t: &str| Rule::Text { op, text: t.into() };
        let mut check = |r: Rule| {
            book.set_conditional_rules(S, vec![rule("A1:A7", r)]);
            matching(&book, "A1:A7")
        };
        assert_eq!(check(text(TextMatch::Contains, "APPLE")), ["A1", "A2"]);
        assert_eq!(
            check(text(TextMatch::NotContains, "apple")),
            ["A3", "A4", "A5", "A6", "A7"]
        );
        assert_eq!(check(text(TextMatch::BeginsWith, "apple")), ["A1"]);
        assert_eq!(check(text(TextMatch::EndsWith, "APPLE")), ["A2"]);
        assert_eq!(
            check(text(TextMatch::Contains, "4")),
            ["A6"],
            "numbers as text"
        );
        assert_eq!(check(Rule::Blanks { not: false }), ["A4", "A7"]);
        assert_eq!(
            check(Rule::Blanks { not: true }),
            ["A1", "A2", "A3", "A5", "A6"],
            "an error is not blank, as in Excel"
        );
        assert_eq!(check(Rule::Errors { not: false }), ["A5"]);
        assert_eq!(
            check(Rule::Errors { not: true }),
            ["A1", "A2", "A3", "A4", "A6", "A7"]
        );
    }

    #[test]
    fn top_bottom_and_average() {
        let mut book = ten();
        book.set_input(S, at("A11"), "text").unwrap();
        let mut check = |r: Rule| {
            book.set_conditional_rules(S, vec![rule("A1:A11", r)]);
            matching(&book, "A1:A11")
        };
        let top = |bottom, percent, rank| Rule::Top {
            bottom,
            percent,
            rank,
        };
        assert_eq!(check(top(false, false, 3)), ["A8", "A9", "A10"]);
        assert_eq!(check(top(true, false, 2)), ["A1", "A2"]);
        assert_eq!(check(top(false, true, 25)), ["A9", "A10"], "25% of 10 is 2");
        assert_eq!(check(top(false, true, 5)), ["A10"], "at least one");
        assert_eq!(
            check(top(false, false, 50)).len(),
            10,
            "more than there are"
        );

        let average = |below, or_equal, std_dev| Rule::Average {
            below,
            or_equal,
            std_dev,
        };
        // The average is 5.5 and the standard deviation about 2.87.
        assert_eq!(
            check(average(false, false, 0)),
            ["A6", "A7", "A8", "A9", "A10"]
        );
        assert_eq!(
            check(average(true, false, 0)),
            ["A1", "A2", "A3", "A4", "A5"]
        );
        assert_eq!(check(average(false, false, 1)), ["A9", "A10"]);
        assert_eq!(check(average(true, false, 1)), ["A1", "A2"]);

        // Equal to the average counts with `or_equal`.
        let mut book = book_of(&["1", "2", "3"]);
        book.set_conditional_rules(S, vec![rule("A1:A3", average(false, true, 0))]);
        assert_eq!(matching(&book, "A1:A3"), ["A2", "A3"]);
    }

    fn book_of(values: &[&str]) -> Book {
        let mut book = Book::new();
        for (i, v) in values.iter().enumerate() {
            book.set_input(S, CellRef::new(i as u32, 0), v).unwrap();
        }
        book
    }

    #[test]
    fn duplicates_and_unique_values() {
        let mut book = book_of(&["a", "A", "b", "1", "1", "", "TRUE"]);
        book.set_input(S, at("C1"), "b").unwrap();
        // Both ranges count together.
        book.set_conditional_rules(
            S,
            vec![rule("A1:A7 C1", Rule::Duplicates { unique: false })],
        );
        assert_eq!(
            matching(&book, "A1:C7"),
            ["A1", "C1", "A2", "A3", "A4", "A5"]
        );
        book.set_conditional_rules(S, vec![rule("A1:A7", Rule::Duplicates { unique: true })]);
        assert_eq!(matching(&book, "A1:A7"), ["A3", "A7"], "blanks are neither");
    }

    #[test]
    fn dates_in_a_period() {
        let mut book = Book::new();
        for (i, offset) in [-8, -1, 0, 1, 6, 40].into_iter().enumerate() {
            book.set_input(S, CellRef::new(i as u32, 0), &format!("=TODAY()+{offset}"))
                .unwrap();
        }
        let mut check = |p: TimePeriod| {
            book.set_conditional_rules(S, vec![rule("A1:A6", Rule::TimePeriod(p))]);
            matching(&book, "A1:A6")
        };
        assert_eq!(check(TimePeriod::Yesterday), ["A2"]);
        assert_eq!(check(TimePeriod::Today), ["A3"]);
        assert_eq!(check(TimePeriod::Tomorrow), ["A4"]);
        assert_eq!(check(TimePeriod::Last7Days), ["A2", "A3"]);
        assert!(check(TimePeriod::ThisWeek).contains(&"A3".to_owned()));
        assert!(check(TimePeriod::ThisMonth).contains(&"A3".to_owned()));
        assert!(!check(TimePeriod::NextMonth).contains(&"A3".to_owned()));
        let next_week = check(TimePeriod::NextWeek);
        assert!(!next_week.contains(&"A3".to_owned()) && !next_week.contains(&"A6".to_owned()));
    }

    #[test]
    fn priority_and_stop_if_true() {
        let mut book = ten();
        let yellow = Color::rgb(0xFFFF00);
        let over5 = ConditionalRule::new(
            vec![range("A1:A10")],
            cell_is(Comparison::Greater, "5"),
            StylePatch {
                fill: Some(Some(yellow)),
                bold: Some(true),
                ..StylePatch::default()
            },
        );
        book.add_conditional_rule(S, over5).unwrap();
        // Added later, so it comes first and wins where both set the fill.
        book.add_conditional_rule(S, rule("A1:A10", cell_is(Comparison::Greater, "8")))
            .unwrap();
        let a9 = book.conditional_at(S, at("A9")).unwrap();
        assert_eq!(a9.style.fill, Some(Some(RED)));
        assert_eq!(a9.style.bold, Some(true), "both apply");
        assert_eq!(fill_at(&book, "A6"), Some(yellow));
        assert!(book.conditional_at(S, at("A5")).is_none());

        let mut rules = book.conditional_rules(S).to_vec();
        rules[0].stop_if_true = true;
        book.set_conditional_rules(S, rules);
        assert_eq!(book.conditional_at(S, at("A9")).unwrap().style.bold, None);
        assert_eq!(
            book.conditional_at(S, at("A6")).unwrap().style.bold,
            Some(true),
            "stops only where it matches"
        );

        // Reordering changes which wins.
        assert!(book.move_conditional_rule(S, 0, false));
        assert!(!book.move_conditional_rule(S, 1, false));
        assert_eq!(fill_at(&book, "A9"), Some(yellow));
        book.replace_conditional_rule(S, 0, rule("A1", Rule::Blanks { not: true }))
            .unwrap();
        assert_eq!(book.conditional_rules(S)[0].ranges, [range("A1")]);
        assert!(book.remove_conditional_rule(S, 1).is_some());
        assert!(book.remove_conditional_rule(S, 1).is_none());
        assert_eq!(matching(&book, "A1:A10"), ["A1"]);
    }

    fn scale(points: &[(Threshold, u32)]) -> Rule {
        Rule::ColorScale(
            points
                .iter()
                .map(|(t, c)| ScalePoint {
                    threshold: t.clone(),
                    color: Color::rgb(*c),
                })
                .collect(),
        )
    }

    #[test]
    fn color_scales_blend_between_their_points() {
        let mut book = book_of(&["0", "50", "100", "25", "x"]);
        book.set_conditional_rules(
            S,
            vec![rule(
                "A1:A5",
                scale(&[(Threshold::min(), 0x000000), (Threshold::max(), 0xFF0000)]),
            )],
        );
        assert_eq!(fill_at(&book, "A1"), Some(Color::rgb(0x000000)));
        assert_eq!(fill_at(&book, "A2"), Some(Color::rgb(0x800000)));
        assert_eq!(fill_at(&book, "A3"), Some(Color::rgb(0xFF0000)));
        assert_eq!(fill_at(&book, "A4"), Some(Color::rgb(0x400000)));
        assert!(book.conditional_at(S, at("A5")).is_none(), "text has none");

        // Three colours, with a percentile midpoint (the median, 37.5).
        book.set_conditional_rules(
            S,
            vec![rule(
                "A1:A5",
                scale(&[
                    (Threshold::min(), 0xFF0000),
                    (Threshold::percentile(50.), 0xFFFFFF),
                    (Threshold::max(), 0x0000FF),
                ]),
            )],
        );
        assert_eq!(fill_at(&book, "A2"), Some(Color::rgb(0xCCCCFF)));
        assert_eq!(fill_at(&book, "A4"), Some(Color::rgb(0xFFAAAA)));

        // Numbers, percents and formulas; values outside take the ends.
        book.set_input(S, at("B1"), "80").unwrap();
        book.set_conditional_rules(
            S,
            vec![rule(
                "A1:A5",
                scale(&[
                    (Threshold::new(ThresholdKind::Number, "20"), 0x000000),
                    (Threshold::new(ThresholdKind::Formula, "$B$1"), 0x0000FF),
                ]),
            )],
        );
        assert_eq!(fill_at(&book, "A1"), Some(Color::rgb(0x000000)));
        assert_eq!(fill_at(&book, "A2"), Some(Color::rgb(0x000080)));
        assert_eq!(fill_at(&book, "A3"), Some(Color::rgb(0x0000FF)));
        book.set_conditional_rules(
            S,
            vec![rule(
                "A1:A5",
                scale(&[
                    (Threshold::percent(50.), 0x000000),
                    (Threshold::max(), 0x00FF00),
                ]),
            )],
        );
        assert_eq!(fill_at(&book, "A4"), Some(Color::rgb(0x000000)));
        assert_eq!(fill_at(&book, "A3"), Some(Color::rgb(0x00FF00)));

        // A dxf rule above a scale wins the fill.
        book.add_conditional_rule(S, rule("A3", cell_is(Comparison::Greater, "0")))
            .unwrap();
        assert_eq!(fill_at(&book, "A3"), Some(RED));
    }

    #[test]
    fn data_bars_and_icon_sets() {
        let mut book = book_of(&["0", "50", "100", "x"]);
        let mut bar = DataBar::new(Color::rgb(0x638EC6));
        bar.show_value = false;
        book.set_conditional_rules(S, vec![rule("A1:A4", Rule::DataBar(bar))]);
        let fraction = |book: &Book, cell| {
            book.conditional_at(S, at(cell))
                .and_then(|l| l.bar)
                .map(|b| b.length())
        };
        assert_eq!(fraction(&book, "A1"), Some(DataBar::MIN_LENGTH));
        assert!((fraction(&book, "A2").unwrap() - 0.5).abs() < 1e-6);
        assert_eq!(fraction(&book, "A3"), Some(DataBar::MAX_LENGTH));
        assert_eq!(fraction(&book, "A4"), None);
        assert!(book.conditional_at(S, at("A2")).unwrap().hide_value);

        let mut set = IconSet::new(IconStyle::Arrows3);
        book.set_conditional_rules(S, vec![rule("A1:A4", Rule::IconSet(set.clone()))]);
        let icon = |book: &Book, cell| {
            book.conditional_at(S, at(cell))
                .and_then(|l| l.icon)
                .map(|i| i.index)
        };
        assert_eq!(
            ["A1", "A2", "A3", "A4"].map(|c| icon(&book, c)),
            [Some(0), Some(1), Some(2), None]
        );
        // `>` rather than `>=`, and reversed.
        set.thresholds[1] = IconThreshold {
            threshold: Threshold::new(ThresholdKind::Number, "50"),
            inclusive: false,
        };
        set.reverse = true;
        book.set_conditional_rules(S, vec![rule("A1:A4", Rule::IconSet(set))]);
        assert_eq!(
            ["A1", "A2", "A3"].map(|c| icon(&book, c)),
            [Some(2), Some(2), Some(0)]
        );
    }

    #[test]
    fn rules_move_with_inserted_and_deleted_lines() {
        let mut book = book(&[("B2", "200"), ("B5", "50"), ("B6", "300")]);
        book.add_conditional_rule(S, rule("A2:B6", Rule::Expression("$B2>100".into())))
            .unwrap();
        book.add_conditional_rule(S, rule("D1:D3 F5", cell_is(Comparison::Greater, "$B$6")))
            .unwrap();
        let before = book.conditional_rules(S).to_vec();
        assert_eq!(matching(&book, "A1:B9"), ["A2", "B2", "A6", "B6"]);

        let undo = book
            .edit_lines(S, LineEdit::insert(Axis::Rows, 0, 2))
            .unwrap();
        let rules = book.conditional_rules(S);
        assert_eq!(rules[1].ranges, [range("A4:B8")]);
        assert_eq!(rules[1].rule, Rule::Expression("$B4>100".into()));
        assert_eq!(rules[0].ranges, [range("D3:D5"), range("F7")]);
        assert_eq!(rules[0].rule, cell_is(Comparison::Greater, "$B$8"));
        assert_eq!(matching(&book, "A1:B9"), ["A4", "B4", "A8", "B8"]);
        book.undo_lines(undo);
        assert_eq!(book.conditional_rules(S), before);

        // Deleting the rule's first rows moves its corner, and the formula
        // follows: each cell still reads its own row.
        let undo = book
            .edit_lines(S, LineEdit::delete(Axis::Rows, 0, 2)) // rows 1 and 2
            .unwrap();
        let rules = book.conditional_rules(S);
        assert_eq!(rules[1].ranges, [range("A1:B4")]);
        assert_eq!(rules[1].rule, Rule::Expression("$B1>100".into()));
        assert_eq!(rules[0].ranges, [range("D1"), range("F3")]);
        assert_eq!(matching(&book, "A1:B9"), ["A4", "B4"]);
        book.undo_lines(undo);
        assert_eq!(book.conditional_rules(S), before);

        // Deleting every cell of a rule removes it; references to deleted
        // cells become #REF!.
        book.edit_lines(S, LineEdit::delete(Axis::Cols, 0, 2))
            .unwrap();
        let rules = book.conditional_rules(S);
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].ranges, [range("B1:B3"), range("D5")]);
        assert_eq!(rules[0].rule, cell_is(Comparison::Greater, "#REF!"));
    }

    #[test]
    fn whole_columns_keep_their_formulas_when_rows_go_in_at_the_top() {
        let mut book = book(&[("A1", "1"), ("A2", "9")]);
        let column = CellRange::new(at("A1"), CellRef::new(crate::MAX_ROWS - 1, 0));
        let r = ConditionalRule::new(vec![column], Rule::Expression("A1>5".into()), bold());
        book.add_conditional_rule(S, r).unwrap();
        book.edit_lines(S, LineEdit::insert(Axis::Rows, 0, 1))
            .unwrap();
        let rules = book.conditional_rules(S);
        assert_eq!(rules[0].ranges, [column]);
        assert_eq!(rules[0].rule, Rule::Expression("A1>5".into()));
        assert_eq!(matching(&book, "A1:A4"), ["A3"]);
    }

    /// As Excel 365 rewrites `=SUM(D1:D3)>SUM($A$4:$A$6)` on D2:D9, and a
    /// rule that ends just before the new row.
    #[test]
    fn rules_reading_across_new_and_deleted_lines_split() {
        let sums = Rule::Expression("SUM(D1:D3)>SUM($A$4:$A$6)".into());
        let after = |edit: LineEdit| {
            let mut book = Book::new();
            book.add_conditional_rule(S, rule("D2:D9", sums.clone()))
                .unwrap();
            book.edit_lines(S, edit).unwrap();
            let rules = book.conditional_rules(S).iter();
            rules
                .map(|r| {
                    let ranges: Vec<String> = r.ranges.iter().map(ToString::to_string).collect();
                    let Rule::Expression(f) = &r.rule else {
                        panic!("still a formula")
                    };
                    format!("{}: {f}", ranges.join(" "))
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            after(LineEdit::insert(Axis::Rows, 2, 1)),
            [
                "D2:D3: SUM(D1:D4)>SUM($A$5:$A$7)",
                "D4: SUM(D2:D5)>SUM($A$5:$A$7)",
                "D5:D10: SUM(D4:D6)>SUM($A$5:$A$7)",
            ]
        );
        assert_eq!(
            after(LineEdit::insert(Axis::Rows, 4, 2)),
            [
                "D2:D3 D8:D11: SUM(D1:D3)>SUM($A$4:$A$8)",
                "D4:D6: SUM(D3:D7)>SUM($A$4:$A$8)",
                "D7: SUM(D4:D8)>SUM($A$4:$A$8)",
            ]
        );
        assert_eq!(
            after(LineEdit::delete(Axis::Rows, 2, 1)),
            [
                "D2: SUM(D1:D2)>SUM($A$3:$A$5)",
                "D3: SUM(D3:D4)>SUM($A$3:$A$5)",
                "D4:D8: SUM(D3:D5)>SUM($A$3:$A$5)",
            ]
        );

        let mut book = Book::new();
        book.add_conditional_rule(S, rule("B3:B8", Rule::Expression("B3>A3".into())))
            .unwrap();
        book.edit_lines(S, LineEdit::insert(Axis::Rows, 8, 1))
            .unwrap();
        assert_eq!(book.conditional_rules(S)[0].ranges, [range("B3:B9")]);
    }

    /// ROW() and COLUMN() give the cell the rule is worked out for, and
    /// references go round the sheet's edges.
    #[test]
    fn formulas_know_their_cell() {
        let mut book = ten();
        book.add_conditional_rule(S, rule("A1:B6", Rule::Expression("MOD(ROW(),3)=0".into())))
            .unwrap();
        assert_eq!(matching(&book, "A1:B9"), ["A3", "B3", "A6", "B6"]);
        book.clear_conditional_rules(S, None);
        let own = Rule::Expression("INDEX($A$1:$A$9,ROW())=COLUMN()+1".into());
        book.add_conditional_rule(S, rule("A1:B6", own)).unwrap();
        assert_eq!(matching(&book, "A1:B9"), ["A2", "B3"]);

        // `=B1>A1` copied one column left reads the last column.
        book.clear_conditional_rules(S, None);
        book.add_conditional_rule(S, rule("B1:B3", Rule::Expression("A1>B1".into())))
            .unwrap();
        book.copy_conditional_rules(S, range("B1:B3"), S, range("A1:A3"));
        let rules = book.conditional_rules(S);
        assert_eq!(rules[0].rule, Rule::Expression("XFD1>A1".into()));
        book.set_input(S, at("XFD2"), "9").unwrap();
        assert_eq!(matching(&book, "A1:B3"), ["B1", "A2", "B2", "B3"]);
    }

    /// What Excel 365 marks, cell by cell.
    #[test]
    fn duplicates_are_what_countif_finds() {
        let marked = |inputs: &[&str]| {
            let mut book = Book::new();
            for (i, input) in inputs.iter().enumerate() {
                book.set_input(S, CellRef::new(i as u32, 0), input).unwrap();
            }
            let last = CellRef::new(inputs.len() as u32 - 1, 0);
            let all = CellRange::new(CellRef::new(0, 0), last);
            let twice = Rule::Duplicates { unique: false };
            book.add_conditional_rule(S, ConditionalRule::new(vec![all], twice, bold()))
                .unwrap();
            matching(&book, &all.to_string()).join(" ")
        };
        // Text that reads as a number equals it.
        assert_eq!(marked(&["2", "'2", "'02", "'$2", "3"]), "A1 A2 A3 A4");
        assert_eq!(marked(&["50%", "'50%", "0.5"]), "A1 A2 A3");
        // Numbers agree to 15 digits.
        assert_eq!(marked(&["=0.1+0.2", "0.3"]), "A1 A2");
        // Text is a pattern for the others, but not the other way round.
        assert_eq!(marked(&["b*", "bcd"]), "A1");
        assert_eq!(marked(&["abc", "a~?c"]), "");
        assert_eq!(marked(&["'>1", "2"]), "");
        // Errors of a kind are alike; text naming one, or TRUE, is text.
        assert_eq!(marked(&["=NA()", "=1/0", "=1/0", "'#N/A"]), "A2 A3");
        assert_eq!(marked(&["TRUE", "'TRUE"]), "");
        // Empty text equals a blank cell, which is not marked itself.
        assert_eq!(marked(&["=\"\"", ""]), "A1");
        assert_eq!(marked(&["=\"\"", "x"]), "");
    }

    #[test]
    fn averages_blanks_and_true_as_excel_has_them() {
        // Exactly one deviation from the average is past it.
        let mut book = book(&[("A1", "0"), ("A2", "2")]);
        for below in [false, true] {
            let one = Rule::Average {
                below,
                or_equal: false,
                std_dev: 1,
            };
            book.add_conditional_rule(S, rule("A1:A2", one)).unwrap();
            let cell = if below { "A1" } else { "A2" };
            assert_eq!(matching(&book, "A1:A2"), [cell]);
            book.clear_conditional_rules(S, None);
        }

        let blanks = [
            ("B1", "' "),
            ("B2", "=CHAR(160)"),
            ("B3", "=CHAR(9)"),
            ("B4", "=\"\""),
            ("B5", "=NA()"),
        ];
        for (cell, input) in blanks {
            book.set_input(S, at(cell), input).unwrap();
        }
        book.add_conditional_rule(S, rule("B1:B6", Rule::Blanks { not: false }))
            .unwrap();
        assert_eq!(matching(&book, "B1:B6"), ["B1", "B4", "B6"]);
        book.clear_conditional_rules(S, None);
        book.add_conditional_rule(S, rule("B1:B6", Rule::Blanks { not: true }))
            .unwrap();
        assert_eq!(matching(&book, "B1:B6"), ["B2", "B3", "B5"]);
        book.clear_conditional_rules(S, None);

        for (formula, holds) in [("\"true\"", true), ("\"1\"", false), ("\" TRUE\"", false)] {
            book.add_conditional_rule(S, rule("D1", Rule::Expression(formula.into())))
                .unwrap();
            assert_eq!(!matching(&book, "D1").is_empty(), holds, "{formula}");
            book.clear_conditional_rules(S, None);
        }
    }

    /// Rules give a cell a number format, the first that has one winning,
    /// and take its fill whole from one rule.
    #[test]
    fn rules_give_number_formats_and_whole_fills() {
        use crate::{FillPattern, NumberFormat};
        let mut book = book(&[("A1", "5")]);
        let holds = || Rule::Expression("A1>1".into());
        let mut lines = rule("A1", holds());
        lines.format.fill_pattern = Some(FillPattern::LightUp);
        lines.format.fill_background = Some(Some(RED));
        lines.number_format = Some(NumberFormat::new("0.0"));
        book.add_conditional_rule(S, lines.clone()).unwrap();
        let look = book.conditional_at(S, at("A1")).unwrap();
        assert_eq!(look.style, lines.format);
        assert_eq!(look.number_format, lines.number_format);
        book.add_conditional_rule(S, rule("A1", holds())).unwrap();
        let mut other = ConditionalRule::new(vec![range("A1")], holds(), bold());
        other.number_format = Some(NumberFormat::new("0.00"));
        book.add_conditional_rule(S, other.clone()).unwrap();
        let look = book.conditional_at(S, at("A1")).unwrap();
        assert_eq!(
            (look.style.fill, look.style.fill_pattern),
            (Some(Some(RED)), None)
        );
        assert_eq!(look.number_format, other.number_format);
    }

    #[test]
    fn dates_written_as_text_fall_in_periods() {
        let mut book = book(&[("A1", "=TODAY()"), ("A2", "=TEXT(TODAY(),\"yyyy-mm-dd\")")]);
        book.set_input(S, at("A3"), "=\"x\"&A2").unwrap();
        book.add_conditional_rule(S, rule("A1:A3", Rule::TimePeriod(TimePeriod::Today)))
            .unwrap();
        assert_eq!(matching(&book, "A1:A3"), ["A1", "A2"]);
    }

    /// Thresholds out of order are sorted, the colours staying as given;
    /// where they are all alike the last colour shows.
    #[test]
    fn scales_with_thresholds_out_of_order() {
        let mut book = ten();
        let number = |n: &str| Threshold::new(ThresholdKind::Number, n);
        let points = [(number("9"), 0xC80000), (number("1"), 0x00C800)];
        book.add_conditional_rule(S, rule("A1:A10", scale(&points)))
            .unwrap();
        assert_eq!(fill_at(&book, "A1"), Some(Color::rgb(0xC80000)));
        assert_eq!(fill_at(&book, "A5"), Some(Color::rgb(0x646400)));
        assert_eq!(fill_at(&book, "A9"), Some(Color::rgb(0x00C800)));
        book.clear_conditional_rules(S, None);
        let ends = [(Threshold::min(), 0xC80000), (Threshold::max(), 0x00C800)];
        book.add_conditional_rule(S, rule("A3", scale(&ends)))
            .unwrap();
        assert_eq!(fill_at(&book, "A3"), Some(Color::rgb(0x00C800)));
    }

    /// Excel's answers, over COM.
    #[test]
    fn a_copied_rule_grows_the_one_it_touches() {
        let mut b = book(&[]);
        let s = b.first_sheet();
        let scale = scale(&[(Threshold::min(), 0xFF0000), (Threshold::max(), 0x00FF00)]);
        b.set_conditional_rules(
            s,
            vec![
                rule("B2:B9", scale),
                rule("E2:E9", Rule::Expression("E2>$A2".into())),
            ],
        );
        let ranges = |b: &Book| -> Vec<String> {
            let rules = b.conditional_rules(s).iter();
            rules.map(ConditionalRule::ranges_text).collect()
        };
        // Below: one scale over both, not two.
        b.copy_conditional_rules(s, range("B2:E9"), s, range("B10:E17"));
        assert_eq!(ranges(&b), ["B2:B17", "E2:E17"]);
        // Into itself it changes nothing.
        b.copy_conditional_rules(s, range("B2:E2"), s, range("B4:E6"));
        assert_eq!(ranges(&b), ["B2:B17", "E2:E17"]);
        // Above, the formula is the new corner's.
        b.copy_conditional_rules(s, range("B2:E2"), s, range("B1:E1"));
        assert_eq!(ranges(&b), ["B1:B17", "E1:E17"]);
        assert_eq!(*b.conditional_rules(s)[1].rule.formulas()[0], "E1>$A1");
        // Away from them, rules of their own, ahead.
        b.copy_conditional_rules(s, range("B2:E9"), s, range("J2:M9"));
        assert_eq!(ranges(&b), ["J2:J9", "M2:M9", "B1:B17", "E1:E17"]);
    }

    /// Excel's answers, over COM.
    #[test]
    fn rules_go_with_cells_cut() {
        let rules = |book: &Book, sheet| -> Vec<String> {
            let rules = book.conditional_rules(sheet).iter();
            rules
                .map(|r| format!("{}: {}", r.ranges_text(), r.rule.formulas()[0]))
                .collect()
        };
        let made = || {
            let mut book = book(&[]);
            let sheet = book.first_sheet();
            for (at, f) in [("B3:D8", "B3>A3"), ("C2:C12", "C2>$F$4")] {
                book.add_conditional_rule(sheet, rule(at, Rule::Expression(f.into())))
                    .unwrap();
            }
            let mut all = book.conditional_rules(sheet).to_vec();
            all.sort_by_key(|r| r.ranges[0].start);
            book.set_conditional_rules(sheet, all);
            (book, sheet)
        };
        // The whole of one and part of the other.
        let (mut b, s) = made();
        let was = rules(&b, s);
        let before = b.move_conditional_formats(s, range("B3:D8"), s, range("H5:J10"));
        assert_eq!(
            rules(&b, s),
            ["C2 C9:C12: C2>$F$4", "I5:I10: I5>$F$4", "H5:J10: H5>A3"]
        );
        for (sheet, rules) in before {
            b.set_conditional_rules(sheet, rules);
        }
        assert_eq!(rules(&b, s), was);
        // Over cells with a rule, which gives way.
        let (mut b, s) = made();
        b.move_conditional_formats(s, range("H1:H2"), s, range("C4:C5"));
        assert_eq!(rules(&b, s)[1], "B3:D3 B4:B5 D4:D5 B6:D8: B3>A3");
        // To another sheet, reading the one it left.
        let (mut b, s) = made();
        let other = b.add_sheet(Some("Other"), None).unwrap();
        b.move_conditional_formats(s, range("B3:D8"), other, range("A1:C6"));
        assert_eq!(rules(&b, s), ["C2 C9:C12: C2>$F$4"]);
        let name = b.sheet_name(s).to_owned();
        assert_eq!(
            rules(&b, other),
            [
                format!("B1:B6: B1>{name}!$F$4"),
                format!("A1:C6: A1>{name}!A3")
            ]
        );
    }

    #[test]
    fn clearing_rules_from_cells() {
        let mut book = book(&[("B1", "1"), ("B2", "200"), ("B3", "300")]);
        book.add_conditional_rule(S, rule("A1:B3", Rule::Expression("$B1>100".into())))
            .unwrap();
        book.add_conditional_rule(S, rule("D1", Rule::Blanks { not: false }))
            .unwrap();
        assert!(!book.clear_conditional_rules(S, Some(range("F1:F9"))));
        // Clearing the top row moves the corner to A2, and the formula with it.
        assert!(book.clear_conditional_rules(S, Some(range("A1:D1"))));
        let rules = book.conditional_rules(S);
        assert_eq!(rules.len(), 1, "D1's rule had no other cells");
        assert_eq!(rules[0].ranges, [range("A2:B3")]);
        assert_eq!(rules[0].rule, Rule::Expression("$B2>100".into()));
        assert_eq!(matching(&book, "A1:B3"), ["A2", "B2", "A3", "B3"]);

        // A hole in the middle leaves the cells around it.
        assert!(book.clear_conditional_rules(S, Some(range("A3"))));
        assert_eq!(
            book.conditional_rules(S)[0].ranges,
            [range("A2:B2"), range("B3")]
        );
        assert!(book.clear_conditional_rules(S, None));
        assert!(book.conditional_rules(S).is_empty());
    }

    #[test]
    fn renaming_and_removing_sheets_rewrites_rule_formulas() {
        let mut book = Book::new();
        let data = book.add_sheet(Some("Data"), None).unwrap();
        book.set_input(data, at("A1"), "5").unwrap();
        book.set_input(S, at("A1"), "7").unwrap();
        book.add_conditional_rule(S, rule("A1", cell_is(Comparison::Greater, "Data!$A$1")))
            .unwrap();
        assert!(book.conditional_at(S, at("A1")).is_some());
        book.rename_sheet(data, "Q1 Data").unwrap();
        assert_eq!(
            book.conditional_rules(S)[0].rule,
            cell_is(Comparison::Greater, "'Q1 Data'!$A$1")
        );
        assert!(book.conditional_at(S, at("A1")).is_some());
        book.remove_sheet(data).unwrap();
        assert_eq!(
            book.conditional_rules(S)[0].rule,
            cell_is(Comparison::Greater, "#REF!")
        );
        assert!(book.conditional_at(S, at("A1")).is_none());
    }

    #[test]
    fn rules_are_checked() {
        let mut book = Book::new();
        let bad = [
            ConditionalRule::new(Vec::new(), Rule::Blanks { not: false }, bold()),
            rule(
                "A1",
                Rule::Top {
                    bottom: false,
                    percent: false,
                    rank: 0,
                },
            ),
            rule(
                "A1",
                Rule::CellIs {
                    op: Comparison::Between,
                    value: "1".into(),
                    second: None,
                },
            ),
            rule("A1", scale(&[(Threshold::min(), 0)])),
        ];
        for r in bad {
            assert!(book.add_conditional_rule(S, r).is_err());
        }
        assert!(book.conditional_rules(S).is_empty());
        assert!(
            book.add_conditional_rule(SheetId(9), rule("A1", Rule::Blanks { not: false }))
                .is_err()
        );
    }
}
