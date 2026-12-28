//! Excel's New Formatting Rule dialog, which is its Edit Formatting Rule
//! dialog too: the list of rule types over the description of the one
//! selected, where a rule of every kind is made. The words, the lists,
//! what the dialog starts with and the rule each setting makes were read
//! from Excel's own dialog (`tools/oracle/windows/make-new-rules.ps1`).
//! This file is what the dialog holds and the rule it makes; `view.rs`
//! draws it.

mod view;

use gpui::ElementId;
use zcel_core::formula::FormulaLocale;
use zcel_core::{
    CellRef, Color, Comparison, ConditionalRule, DataBar, DateSystem, IconSet, IconStyle, Rule,
    ScalePoint, StylePatch, TextBuffer, TextMatch, Threshold, TimePeriod,
};

use super::comparand;
use super::graded::{Graded, VALUES};
use crate::state::Writing;

/// The rule types of the dialog's list, in Excel's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RuleType {
    Values,
    Contain,
    Ranked,
    Average,
    Unique,
    Formula,
}

impl RuleType {
    /// Each type with Excel's words for it.
    pub(super) const ALL: [(Self, &'static str); 6] = [
        (Self::Values, "Format all cells based on their values"),
        (Self::Contain, "Format only cells that contain"),
        (Self::Ranked, "Format only top or bottom ranked values"),
        (
            Self::Average,
            "Format only values that are above or below average",
        ),
        (Self::Unique, "Format only unique or duplicate values"),
        (
            Self::Formula,
            "Use a formula to determine which cells to format",
        ),
    ];
}

/// The Format Style of a rule by the cells' values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Style {
    TwoColor,
    ThreeColor,
    DataBar,
    IconSets,
}

impl Style {
    pub(super) const ALL: [(Self, &'static str); 4] = [
        (Self::TwoColor, "2-Color Scale"),
        (Self::ThreeColor, "3-Color Scale"),
        (Self::DataBar, "Data Bar"),
        (Self::IconSets, "Icon Sets"),
    ];

    /// The rule Excel's dialog starts the style with.
    fn rule(self) -> Rule {
        let point = |threshold, rgb| ScalePoint {
            threshold,
            color: Color::rgb(rgb),
        };
        match self {
            Self::TwoColor => Rule::ColorScale(vec![
                point(Threshold::min(), SCALE_LOW),
                point(Threshold::max(), SCALE_HIGH),
            ]),
            Self::ThreeColor => Rule::ColorScale(vec![
                point(Threshold::min(), 0xF8696B),
                point(Threshold::percentile(50.), SCALE_MIDDLE),
                point(Threshold::max(), 0x63BE7B),
            ]),
            Self::DataBar => {
                // The menu's bar, filled solid and with no border.
                let mut bar = DataBar::excel(Color::rgb(BAR));
                (bar.gradient, bar.border_color) = (false, None);
                bar.negative_border_color = None;
                Rule::DataBar(bar)
            }
            Self::IconSets => Rule::IconSet(IconSet::new(IconStyle::TrafficLights3)),
        }
    }

    fn of(rule: &Rule) -> Self {
        match rule {
            Rule::ColorScale(points) if points.len() > 2 => Self::ThreeColor,
            Rule::DataBar(_) => Self::DataBar,
            Rule::IconSet(_) => Self::IconSets,
            _ => Self::TwoColor,
        }
    }
}

/// The colours Excel's dialog starts a 2-colour scale with, the middle of
/// a 3-colour one, and a data bar.
const SCALE_LOW: u32 = 0xFF7128;
const SCALE_HIGH: u32 = 0xFFEF9C;
pub(super) const SCALE_MIDDLE: u32 = 0xFFEB84;
pub(super) const BAR: u32 = 0x638EC6;

/// What "Format only cells with" lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Contain {
    CellValue,
    Text,
    Dates,
    Blanks,
    NoBlanks,
    Errors,
    NoErrors,
}

impl Contain {
    pub(super) const ALL: [(Self, &'static str); 7] = [
        (Self::CellValue, "Cell Value"),
        (Self::Text, "Specific Text"),
        (Self::Dates, "Dates Occurring"),
        (Self::Blanks, "Blanks"),
        (Self::NoBlanks, "No Blanks"),
        (Self::Errors, "Errors"),
        (Self::NoErrors, "No Errors"),
    ];
}

/// The comparisons of a Cell Value rule, in the order and words of
/// Excel's list.
pub(super) const COMPARISONS: [(Comparison, &str); 8] = [
    (Comparison::Between, "between"),
    (Comparison::NotBetween, "not between"),
    (Comparison::Equal, "equal to"),
    (Comparison::NotEqual, "not equal to"),
    (Comparison::Greater, "greater than"),
    (Comparison::Less, "less than"),
    (Comparison::GreaterOrEqual, "greater than or equal to"),
    (Comparison::LessOrEqual, "less than or equal to"),
];

pub(super) const TEXT_MATCHES: [(TextMatch, &str); 4] = [
    (TextMatch::Contains, "containing"),
    (TextMatch::NotContains, "not containing"),
    (TextMatch::BeginsWith, "beginning with"),
    (TextMatch::EndsWith, "ending with"),
];

pub(super) const PERIODS: [(TimePeriod, &str); 10] = [
    (TimePeriod::Yesterday, "Yesterday"),
    (TimePeriod::Today, "Today"),
    (TimePeriod::Tomorrow, "Tomorrow"),
    (TimePeriod::Last7Days, "In the last 7 days"),
    (TimePeriod::LastWeek, "Last week"),
    (TimePeriod::ThisWeek, "This week"),
    (TimePeriod::NextWeek, "Next week"),
    (TimePeriod::LastMonth, "Last month"),
    (TimePeriod::ThisMonth, "This month"),
    (TimePeriod::NextMonth, "Next month"),
];

/// What "Format values that are" lists: Excel's words, then whether the
/// values are below the average, whether equal ones count, and how many
/// standard deviations away they are.
pub(super) const AVERAGES: [(&str, bool, bool, u32); 10] = [
    ("above", false, false, 0),
    ("below", true, false, 0),
    ("equal or above", false, true, 0),
    ("equal or below", true, true, 0),
    ("1 std dev above", false, false, 1),
    ("1 std dev below", true, false, 1),
    ("2 std dev above", false, false, 2),
    ("2 std dev below", true, false, 2),
    ("3 std dev above", false, false, 3),
    ("3 std dev below", true, false, 3),
];

/// A text field of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::workbook) enum Field {
    /// The value a cell is compared with, or the text looked for.
    First,
    /// The second value of "between".
    Second,
    /// How many values rank.
    Rank,
    Formula,
    /// A threshold of a scale, bar or icon set (see `graded`).
    Value(usize),
}

/// What Excel says of an entry it cannot take, in its own words.
const NEEDS_VALUE: &str = "You must enter a value.";
const NEEDS_FORMULA: &str = "Enter a formula.";
const RANK_RANGE: &str = "Enter a whole number between 1 and 1000.";
const PERCENT_RANGE: &str = "Enter a whole number between 1 and 100.";

/// The dialog, open: every rule type's settings are kept while it is, so
/// going from one type to another and back loses nothing.
pub(super) struct RuleDialog {
    /// The rule being edited, by its place among the sheet's; a new rule
    /// has none.
    pub(super) editing: Option<usize>,
    pub(super) kind: RuleType,
    /// The scale, bar or icon set of a rule by the cells' values.
    pub(super) graded: Graded,
    /// Its threshold values as typed.
    pub(super) values: [TextBuffer; VALUES],
    pub(super) contain: Contain,
    pub(super) comparison: Comparison,
    pub(super) text_match: TextMatch,
    pub(super) period: TimePeriod,
    pub(super) first: TextBuffer,
    pub(super) second: TextBuffer,
    pub(super) bottom: bool,
    pub(super) percent: bool,
    pub(super) rank: TextBuffer,
    /// The place in [`AVERAGES`].
    pub(super) average: usize,
    pub(super) unique: bool,
    pub(super) formula: TextBuffer,
    /// The format of the rule; one with nothing set is Excel's "No Format
    /// Set".
    pub(super) format: StylePatch,
    /// Kept for a rule being edited: the Rules Manager sets it.
    stop_if_true: bool,
    /// What a date typed as a value counts from, as the workbook has it.
    pub(super) dates: DateSystem,
    /// The cell the rule's formulas are written for.
    pub(super) anchor: CellRef,
    /// The field with the caret.
    pub(super) field: Option<Field>,
    pub(super) error: Option<String>,
    /// Negative Value and Axis Settings, open over the dialog: the bar as
    /// its OK will leave it.
    pub(super) negative: Option<DataBar>,
    /// The control the keyboard was on when a dialog opened over this
    /// one.
    pub(super) held: Option<(ElementId, bool)>,
    /// The dialog has just opened, and its list takes the focus.
    pub(super) opening: bool,
}

impl RuleDialog {
    /// The dialog as New Rule opens it, on `kind` and, for a rule by the
    /// cells' values, on `style`.
    pub(super) fn new(kind: RuleType, style: Style) -> Self {
        let mut d = Self {
            editing: None,
            kind,
            graded: Graded { rule: style.rule() },
            values: Default::default(),
            contain: Contain::CellValue,
            comparison: Comparison::Between,
            text_match: TextMatch::Contains,
            period: TimePeriod::Yesterday,
            first: TextBuffer::default(),
            second: TextBuffer::default(),
            bottom: false,
            percent: false,
            rank: TextBuffer::new("10"),
            average: 0,
            unique: false,
            formula: TextBuffer::default(),
            format: StylePatch::default(),
            stop_if_true: false,
            dates: DateSystem::From1900,
            anchor: CellRef::new(0, 0),
            field: None,
            error: None,
            negative: None,
            held: None,
            opening: true,
        };
        d.fill_values(Writing::a1(FormulaLocale::EnUs));
        d
    }

    /// The dialog as Edit Rule opens it on the rule at `index`, formulas
    /// as `writing` has them; `None` for a rule of a kind zcel does not know.
    pub(super) fn of(rule: &ConditionalRule, index: usize, writing: Writing) -> Option<Self> {
        let mut d = Self::new(RuleType::Values, Style::of(&rule.rule));
        d.editing = Some(index);
        d.format = rule.format;
        d.stop_if_true = rule.stop_if_true;
        let contains = |d: &mut Self, contain| {
            d.kind = RuleType::Contain;
            d.contain = contain;
        };
        match &rule.rule {
            Rule::ColorScale(_) | Rule::DataBar(_) | Rule::IconSet(_) => {
                d.graded = Graded::of(&rule.rule)?;
                d.fill_values(writing);
            }
            Rule::CellIs { op, value, second } => {
                contains(&mut d, Contain::CellValue);
                d.comparison = *op;
                d.first = TextBuffer::new(shown(value, writing));
                let second = second.as_deref().map(|s| shown(s, writing));
                d.second = TextBuffer::new(second.unwrap_or_default());
            }
            Rule::Text { op, text } => {
                contains(&mut d, Contain::Text);
                d.text_match = *op;
                d.first = TextBuffer::new(text.clone());
            }
            Rule::TimePeriod(period) => {
                contains(&mut d, Contain::Dates);
                d.period = *period;
            }
            Rule::Blanks { not: false } => contains(&mut d, Contain::Blanks),
            Rule::Blanks { not: true } => contains(&mut d, Contain::NoBlanks),
            Rule::Errors { not: false } => contains(&mut d, Contain::Errors),
            Rule::Errors { not: true } => contains(&mut d, Contain::NoErrors),
            Rule::Top {
                bottom,
                percent,
                rank,
            } => {
                d.kind = RuleType::Ranked;
                (d.bottom, d.percent) = (*bottom, *percent);
                d.rank = TextBuffer::new(rank.to_string());
            }
            Rule::Average {
                below,
                or_equal,
                std_dev,
            } => {
                d.kind = RuleType::Average;
                // A distance in standard deviations has no "or equal".
                let key = (*below, *or_equal && *std_dev == 0, (*std_dev).min(3));
                let at = AVERAGES.iter().position(|(_, b, e, n)| (*b, *e, *n) == key);
                d.average = at.unwrap_or(0);
            }
            Rule::Duplicates { unique } => {
                d.kind = RuleType::Unique;
                d.unique = *unique;
            }
            Rule::Expression(f) => {
                d.kind = RuleType::Formula;
                d.formula = TextBuffer::new(format!("={}", writing.shown(f)));
            }
            Rule::Foreign { .. } | Rule::ForeignX14(_) => return None,
        }
        d.field = d.fields().first().copied();
        Some(d)
    }

    /// Excel's name for the dialog.
    pub(super) fn title(&self) -> &'static str {
        if self.editing.is_some() {
            "Edit Formatting Rule"
        } else {
            "New Formatting Rule"
        }
    }

    pub(super) fn style(&self) -> Style {
        Style::of(&self.graded.rule)
    }

    /// Puts the threshold values of the scale, bar or icon set in their
    /// fields.
    fn fill_values(&mut self, writing: Writing) {
        let texts = self.graded.texts(writing);
        for (buffer, text) in self.values.iter_mut().zip(texts) {
            *buffer = TextBuffer::new(text);
        }
    }

    /// Selects a rule type of the list; its first field takes the caret.
    pub(super) fn set_type(&mut self, kind: RuleType) {
        self.kind = kind;
        self.error = None;
        self.enter(self.fields().first().copied());
    }

    /// Chooses a Format Style, which starts as Excel's dialog starts it;
    /// but a scale whose points or colours were set keeps its two ends
    /// when it gains or loses its midpoint.
    pub(super) fn set_style(&mut self, style: Style, writing: Writing) {
        let from = self.style();
        if from == style {
            return;
        }
        self.keep_values(writing);
        let scales = matches!(
            (from, style),
            (Style::TwoColor, Style::ThreeColor) | (Style::ThreeColor, Style::TwoColor)
        );
        if scales && self.graded.rule != from.rule() {
            self.graded
                .set_points(if style == Style::ThreeColor { 3 } else { 2 });
        } else {
            self.graded.rule = style.rule();
        }
        self.fill_values(writing);
        self.error = None;
        self.enter(self.fields().first().copied());
    }

    /// Takes into the rule the threshold values typed that will do, so
    /// that a change of its shape moves them with their thresholds.
    pub(super) fn keep_values(&mut self, writing: Writing) {
        let texts: Vec<&str> = self.values.iter().map(TextBuffer::text).collect();
        if let Ok(rule) = self.graded.build(&texts, writing, self.dates) {
            self.graded.rule = rule;
        }
    }

    /// Runs `change` on the scale, bar or icon set, the values typed kept
    /// with their thresholds through it.
    pub(super) fn regrade(&mut self, writing: Writing, change: impl FnOnce(&mut Graded)) {
        self.keep_values(writing);
        change(&mut self.graded);
        self.fill_values(writing);
        if self.field.is_some_and(|f| !self.fields().contains(&f)) {
            self.field = None;
        }
    }

    /// Makes `field` the one with the caret, its text selected.
    pub(super) fn enter(&mut self, field: Option<Field>) {
        self.field = field;
        if let Some(b) = self.buffer() {
            b.select_all();
        }
    }

    /// The fields the dialog shows now, in the order Tab goes.
    pub(super) fn fields(&self) -> Vec<Field> {
        match self.kind {
            RuleType::Values => {
                let typed = self.graded.typed_fields().into_iter().map(Field::Value);
                // An icon set lists its highest threshold first.
                if self.style() == Style::IconSets {
                    typed.rev().collect()
                } else {
                    typed.collect()
                }
            }
            RuleType::Contain => match self.contain {
                Contain::CellValue if self.comparison.is_range() => {
                    vec![Field::First, Field::Second]
                }
                Contain::CellValue | Contain::Text => vec![Field::First],
                _ => Vec::new(),
            },
            RuleType::Ranked => vec![Field::Rank],
            RuleType::Formula => vec![Field::Formula],
            RuleType::Average | RuleType::Unique => Vec::new(),
        }
    }

    fn buffer_of(&self, field: Field) -> &TextBuffer {
        match field {
            Field::First => &self.first,
            Field::Second => &self.second,
            Field::Rank => &self.rank,
            Field::Formula => &self.formula,
            Field::Value(i) => &self.values[i.min(VALUES - 1)],
        }
    }

    /// The text of the field with the caret, if the dialog shows it.
    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        let field = self.field.filter(|f| self.fields().contains(f))?;
        Some(self.buffer_of(field))
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        let field = self.field.filter(|f| self.fields().contains(f))?;
        Some(match field {
            Field::First => &mut self.first,
            Field::Second => &mut self.second,
            Field::Rank => &mut self.rank,
            Field::Formula => &mut self.formula,
            Field::Value(i) => &mut self.values[i.min(VALUES - 1)],
        })
    }

    /// Whether the rule lays a format over the cells, which Format… sets,
    /// and not a scale, a bar or icons.
    pub(super) fn has_format(&self) -> bool {
        self.kind != RuleType::Values
    }

    /// The rule the dialog describes with its format, formulas typed in
    /// `writing`; or the field that will not do, and what Excel says of
    /// it.
    pub(super) fn build(
        &self,
        writing: Writing,
    ) -> Result<(Rule, StylePatch), (Option<Field>, String)> {
        let at = |field| move |said: String| (Some(field), said);
        let rule = match self.kind {
            RuleType::Values => {
                let texts: Vec<&str> = self.values.iter().map(TextBuffer::text).collect();
                let rule = self.graded.build(&texts, writing, self.dates);
                return Ok((rule.map_err(|e| (None, e))?, StylePatch::default()));
            }
            RuleType::Contain => match self.contain {
                Contain::CellValue => {
                    let value = |field| {
                        let typed = self.buffer_of(field).text().trim();
                        if typed.is_empty() {
                            return Err((Some(field), NEEDS_VALUE.to_owned()));
                        }
                        comparand(typed, writing, self.dates).map_err(at(field))
                    };
                    let op = self.comparison;
                    Rule::CellIs {
                        op,
                        value: value(Field::First)?,
                        second: op.is_range().then(|| value(Field::Second)).transpose()?,
                    }
                }
                Contain::Text => {
                    let text = self.first.text();
                    if text.is_empty() {
                        return Err((Some(Field::First), NEEDS_VALUE.to_owned()));
                    }
                    Rule::Text {
                        op: self.text_match,
                        text: text.to_owned(),
                    }
                }
                Contain::Dates => Rule::TimePeriod(self.period),
                Contain::Blanks => Rule::Blanks { not: false },
                Contain::NoBlanks => Rule::Blanks { not: true },
                Contain::Errors => Rule::Errors { not: false },
                Contain::NoErrors => Rule::Errors { not: true },
            },
            RuleType::Ranked => {
                let (most, said) = if self.percent {
                    (100, PERCENT_RANGE)
                } else {
                    (1000, RANK_RANGE)
                };
                let rank: Option<u32> = self.rank.text().trim().parse().ok();
                Rule::Top {
                    bottom: self.bottom,
                    percent: self.percent,
                    rank: rank
                        .filter(|n| (1..=most).contains(n))
                        .ok_or_else(|| (Some(Field::Rank), said.to_owned()))?,
                }
            }
            RuleType::Average => {
                let (_, below, or_equal, std_dev) = AVERAGES[self.average % AVERAGES.len()];
                Rule::Average {
                    below,
                    or_equal,
                    std_dev,
                }
            }
            RuleType::Unique => Rule::Duplicates {
                unique: self.unique,
            },
            RuleType::Formula => {
                let typed = self.formula.text().trim();
                let f = typed.strip_prefix('=').unwrap_or(typed).trim();
                if f.is_empty() {
                    return Err((Some(Field::Formula), NEEDS_FORMULA.to_owned()));
                }
                Rule::Expression(writing.typed(f))
            }
        };
        Ok((rule, self.format))
    }

    /// Whether the rule keeps the ones after it from the cells it
    /// matches, as it did before it was edited.
    pub(super) fn stops(&self) -> bool {
        self.stop_if_true && self.has_format()
    }
}

/// A rule's value as its field shows it: a quoted string as the text, a
/// number or a boolean as it is, and anything else as a formula in
/// `writing`.
fn shown(formula: &str, writing: Writing) -> String {
    if let Some(inner) = formula.strip_prefix('"').and_then(|f| f.strip_suffix('"')) {
        return inner.replace("\"\"", "\"");
    }
    if is_plain(formula) {
        return formula.to_owned();
    }
    format!("={}", writing.shown(formula))
}

/// Whether `formula` is a number or a boolean by itself. One that would
/// read as something else when typed without its `=` is not: `3/4/2024`
/// divides, and is a date without it.
pub(super) fn is_plain(formula: &str) -> bool {
    let number = formula.strip_suffix('%').unwrap_or(formula);
    let digits = number.contains(|c: char| c.is_ascii_digit());
    (digits && number.parse::<f64>().is_ok())
        || ["TRUE", "FALSE"]
            .iter()
            .any(|b| formula.eq_ignore_ascii_case(b))
}

#[cfg(test)]
mod tests;
