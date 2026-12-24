//! Recommended Charts: which charts Excel 365 offers first for a block of
//! cells, and in what order, as its dialog was seen to answer for some
//! hundred and sixty blocks: names, months, days, years or plain numbers
//! down the side, one series to seven, two rows to a hundred. Between the
//! sizes tried the nearest tried stands. Excel's maps are left out, and
//! the charts it makes of the rows of a list added up, which are
//! PivotCharts.

use super::edit::Reading;
use super::{Chart, ChartForm, PlotKind, Series, SeriesForm, Source};
use crate::{Book, CellRange, CellRef, SheetId};

/// A chart Excel would recommend for some cells.
#[derive(Debug, Clone, PartialEq)]
pub struct Recommended {
    /// As the list names it.
    pub name: &'static str,
    /// What it is good for, in a sentence.
    pub about: &'static str,
    pub chart: Chart,
}

/// What names the points of the block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Along {
    /// Nothing: the block is numbers alone.
    Nothing,
    Names,
    /// Names that count: Item 1, Item 2.
    Counted,
    Months,
    Days,
    Years,
    /// Numbers, for the x of a scatter chart.
    Numbers,
}

/// The block, turned so that its series are counted by `series`.
#[derive(Debug, Clone, Copy)]
struct Block {
    along: Along,
    series: usize,
    points: usize,
    by_rows: bool,
    /// Names too long to stand under a column.
    long: bool,
    negative: bool,
    /// One series that shares out a whole.
    share: bool,
    /// The numbers beside the points go 1, 2, 3.
    numbered: bool,
    /// The numbers beside the points rise.
    rising: bool,
}

/// One thing to recommend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    Form(ChartForm),
    /// With the rows and columns the other way round.
    Turned(ChartForm),
    /// The first series along x, the others against it.
    Against(ChartForm),
    /// Each two series, one against the other.
    Pairs,
}

const COL: Pick = Pick::Form(ChartForm::ClusteredColumn);
const COL_T: Pick = Pick::Turned(ChartForm::ClusteredColumn);
const STACK: Pick = Pick::Form(ChartForm::StackedColumn);
const STACK_T: Pick = Pick::Turned(ChartForm::StackedColumn);
const FULL: Pick = Pick::Form(ChartForm::PercentColumn);
const FULL_T: Pick = Pick::Turned(ChartForm::PercentColumn);
const BAR: Pick = Pick::Form(ChartForm::ClusteredBar);
const BAR_T: Pick = Pick::Turned(ChartForm::ClusteredBar);
const STACK_BAR: Pick = Pick::Form(ChartForm::StackedBar);
const STACK_BAR_T: Pick = Pick::Turned(ChartForm::StackedBar);
const FULL_BAR: Pick = Pick::Form(ChartForm::PercentBar);
const PIE: Pick = Pick::Form(ChartForm::Pie);
const LINE: Pick = Pick::Form(ChartForm::Line);
const LINE_T: Pick = Pick::Turned(ChartForm::Line);
const AREA: Pick = Pick::Form(ChartForm::StackedArea);
/// A scatter chart with lines, over the days or the numbers.
const TRACE: Pick = Pick::Form(ChartForm::ScatterLinesMarkers);
const DOTS: Pick = Pick::Form(ChartForm::Scatter);
const AGAINST: Pick = Pick::Against(ChartForm::Scatter);
const BUBBLES: Pick = Pick::Against(ChartForm::Bubble);
const PAIRS: Pick = Pick::Pairs;
const FALLS: Pick = Pick::Form(ChartForm::Waterfall);
const FUNNEL: Pick = Pick::Form(ChartForm::Funnel);
const PARETO: Pick = Pick::Form(ChartForm::Pareto);
const COUNTS: Pick = Pick::Form(ChartForm::Histogram);

/// Letters from which a name lies better beside a bar.
const LONG: usize = 16;
/// Points up to which slices are told apart.
const SLICES: usize = 14;

impl Block {
    fn picks(self) -> Vec<Pick> {
        let mut picks = match self.along {
            Along::Names => self.names(),
            Along::Counted => self.counted(),
            Along::Months => self.months(),
            Along::Days => self.days(),
            Along::Years => self.years(),
            Along::Numbers => self.numbers(),
            Along::Nothing => self.nothing(),
        };
        if self.long {
            for pick in &mut picks {
                *pick = match *pick {
                    COL => BAR,
                    BAR => COL,
                    STACK => STACK_BAR,
                    STACK_BAR => STACK,
                    FULL => FULL_BAR,
                    other => other,
                };
            }
        }
        // Falls and rises of one thing after another.
        if self.negative {
            let after = picks.iter().rposition(|p| *p == PIE);
            let after = after.max(picks.iter().position(|p| *p == BAR));
            picks.insert(after.map_or(picks.len(), |n| n + 1), FALLS);
        }
        let turned = picks.contains(&Pick::Turned(ChartForm::ClusteredBar));
        let bare = self.along == Along::Nothing && self.series > 1;
        if (3..=20).contains(&self.points) && !bare {
            picks.push(FUNNEL);
            if turned {
                picks.push(Pick::Turned(ChartForm::Funnel));
            }
        }
        if self.points > 30 && self.series == 1 {
            picks.push(COUNTS);
        }
        if self.points >= 6 && self.along != Along::Days {
            picks.push(PARETO);
        }
        if self.points <= 2 {
            picks.retain(|p| !matches!(*p, PAIRS | BUBBLES));
        }
        if self.by_rows {
            // What is read across has no columns to set against others.
            picks.retain(|p| !matches!(*p, PAIRS | Pick::Against(_)));
        }
        picks
    }

    /// As many series as points, or so nearly that either may be which.
    fn square(self) -> bool {
        self.series == self.points || (self.series >= 7 && self.series + 1 == self.points)
    }

    fn names(self) -> Vec<Pick> {
        let nearly = self.series + 1 == self.points;
        match (self.series, self.points) {
            (1, n) if self.share && n <= 5 => vec![PIE, COL, BAR],
            (1, ..=5) => vec![COL, PIE, BAR],
            (1, ..=SLICES) => vec![COL, BAR, PIE],
            (1, _) => vec![COL, BAR],
            (2, 2) => vec![
                COL,
                COL_T,
                STACK,
                STACK_T,
                AGAINST,
                BAR,
                BAR_T,
                STACK_BAR,
                STACK_BAR_T,
                FULL,
                FULL_T,
            ],
            (2, ..=6) => vec![COL, STACK, AGAINST, BAR, STACK_BAR, FULL],
            (2, ..=19) => vec![COL, AGAINST, STACK, BAR, STACK_BAR, FULL],
            (2, ..=29) => vec![COL, AGAINST, STACK, BAR, FULL, STACK_BAR],
            (2, _) => vec![AGAINST, COL, STACK, BAR, FULL],
            (s, _) if self.square() => {
                let mut all = vec![
                    COL,
                    COL_T,
                    STACK,
                    STACK_T,
                    BAR,
                    BAR_T,
                    STACK_BAR,
                    STACK_BAR_T,
                ];
                match s {
                    3 => all.extend([BUBBLES, AGAINST, FULL, FULL_T]),
                    4 => {}
                    _ => all.push(AGAINST),
                }
                all
            }
            (3, _) if nearly => {
                vec![
                    COL, STACK, BAR, COL_T, STACK_BAR, STACK_T, AGAINST, BUBBLES, FULL,
                ]
            }
            (4, _) if nearly => {
                vec![COL, STACK, COL_T, BAR, STACK_T, STACK_BAR, PAIRS, AGAINST]
            }
            (_, _) if nearly => {
                vec![COL, STACK, COL_T, BAR, STACK_T, STACK_BAR, AGAINST, BAR_T]
            }
            (3, ..=19) => vec![COL, STACK, BAR, STACK_BAR, AGAINST, BUBBLES, FULL],
            (3, _) => vec![COL, STACK, AGAINST, BAR, BUBBLES, STACK_BAR, FULL],
            (4, _) => vec![COL, STACK, BAR, PAIRS, STACK_BAR, AGAINST],
            _ => vec![COL, STACK, BAR, STACK_BAR, AGAINST],
        }
    }

    fn counted(self) -> Vec<Pick> {
        match (self.series, self.points) {
            (1, ..=5) => vec![COL, LINE, PIE, BAR, AREA],
            (1, ..=SLICES) => vec![COL, LINE, BAR, PIE, AREA],
            (1, ..=29) => vec![COL, LINE, BAR, AREA],
            (1, ..=60) => vec![LINE, COL, BAR, AREA],
            (1, _) => vec![LINE, AREA, COL],
            (2, _) => vec![COL, LINE, STACK, AREA, BAR, STACK_BAR, AGAINST, FULL],
            (3, _) => vec![
                COL, LINE, STACK, AREA, BAR, STACK_BAR, AGAINST, BUBBLES, FULL,
            ],
            _ => vec![COL, LINE, STACK, AREA, BAR, STACK_BAR, PAIRS, AGAINST],
        }
    }

    fn months(self) -> Vec<Pick> {
        match (self.series, self.points) {
            (1, ..=8) => vec![COL, LINE, PIE, AREA],
            (1, 9) => vec![COL, LINE, AREA, PIE],
            (1, ..=SLICES) => vec![LINE, COL, AREA, PIE],
            (1, _) => vec![LINE, COL, AREA],
            (4.., _) if self.square() => {
                vec![COL, LINE, COL_T, STACK, AREA, STACK_T, BAR, STACK_BAR]
            }
            (2, ..=8) => vec![COL, LINE, STACK, AREA, AGAINST, FULL],
            (2, _) => vec![LINE, COL, AREA, STACK, AGAINST, FULL],
            (3, ..=8) => vec![COL, LINE, STACK, AREA, AGAINST, FULL, BUBBLES],
            (3, _) => vec![LINE, COL, AREA, STACK, AGAINST, BUBBLES, FULL],
            (_, ..=8) => vec![COL, LINE, STACK, AREA, PAIRS, AGAINST, FULL],
            _ => vec![LINE, COL, AREA, STACK, PAIRS, AGAINST, FULL],
        }
    }

    fn days(self) -> Vec<Pick> {
        let many = self.points >= 15;
        match self.series {
            1 if self.negative => vec![COL, LINE, TRACE, AREA, PIE],
            1 if self.points <= 8 => vec![LINE, COL, TRACE, AREA, PIE],
            1 if many => vec![LINE, TRACE, COL, AREA],
            1 => vec![LINE, COL, TRACE, AREA],
            2 if many => vec![LINE, AGAINST, AREA, COL, TRACE, STACK, FULL],
            2 => vec![LINE, COL, AGAINST, AREA, STACK, TRACE, FULL],
            4.. if self.square() => vec![
                LINE,
                COL_T,
                COL,
                AREA,
                STACK_T,
                STACK,
                BAR_T,
                PAIRS,
                TRACE,
                AGAINST,
                STACK_BAR_T,
            ],
            3 if self.points == 4 => {
                vec![
                    LINE, COL, AREA, STACK, TRACE, AGAINST, COL_T, STACK_T, BUBBLES,
                ]
            }
            3 if many => vec![LINE, AREA, COL, TRACE, AGAINST, STACK, BUBBLES],
            3 => vec![LINE, COL, AREA, STACK, TRACE, AGAINST, BUBBLES],
            _ if many => vec![LINE, AREA, COL, PAIRS, TRACE, STACK, AGAINST],
            _ => vec![LINE, COL, AREA, STACK, PAIRS, TRACE, AGAINST],
        }
    }

    fn years(self) -> Vec<Pick> {
        let many = self.points >= 20;
        match (self.series, self.points) {
            (1, ..=5) => vec![LINE, COL, TRACE, PIE, AREA],
            (1, ..=SLICES) => vec![LINE, COL, TRACE, AREA, PIE],
            (1, ..=19) => vec![LINE, COL, TRACE, AREA],
            (1, _) => vec![LINE, TRACE, COL, AREA],
            (2, _) if many => vec![LINE, AREA, COL, TRACE, STACK],
            (2, _) => vec![LINE, COL, AREA, STACK, TRACE, FULL],
            (3, _) => vec![LINE, COL, AREA, STACK, TRACE, BUBBLES],
            _ => vec![LINE, COL, AREA, STACK, TRACE],
        }
    }

    fn numbers(self) -> Vec<Pick> {
        match self.series {
            1 if self.numbered => vec![COL, BAR, PIE, TRACE, LINE],
            1 if self.rising => vec![TRACE, COL, BAR, LINE],
            1 if self.points >= 30 => vec![DOTS, COL, LINE, BAR, STACK, STACK_BAR],
            1 => vec![DOTS, COL, BAR, LINE, STACK, STACK_BAR],
            _ if self.points < 12 => {
                vec![COL, BAR, STACK_BAR, STACK, LINE, TRACE, FULL, FULL_BAR]
            }
            2 => vec![
                COL, BAR, LINE, TRACE, STACK_BAR, STACK, BUBBLES, FULL, FULL_BAR,
            ],
            _ => vec![COL, BAR, LINE, TRACE, STACK_BAR, STACK, FULL, FULL_BAR],
        }
    }

    fn nothing(self) -> Vec<Pick> {
        match (self.series, self.points) {
            (1, 1) => vec![COL, BAR, PIE],
            (1, _) if self.by_rows => vec![COL, BAR, LINE, PIE],
            (1, ..=5) => vec![COL, BAR, LINE, PIE, TRACE],
            (1, ..=11) => vec![COL, BAR, LINE, TRACE, PIE],
            (1, ..=29) => vec![COL, BAR, LINE, TRACE],
            (1, ..=30) => vec![COL, LINE, BAR, TRACE],
            (1, ..=40) => vec![LINE, COL, TRACE, BAR],
            (1, ..=60) => vec![LINE, TRACE, COL, BAR],
            (1, _) => vec![LINE, TRACE],
            _ if self.square() => vec![
                COL,
                COL_T,
                BAR,
                BAR_T,
                LINE,
                LINE_T,
                STACK,
                STACK_T,
                STACK_BAR,
                STACK_BAR_T,
                AGAINST,
                BUBBLES,
            ],
            (2, _) => vec![COL, BAR, LINE, STACK, STACK_BAR, AGAINST],
            _ => vec![COL, BAR, LINE, STACK, STACK_BAR, AGAINST, BUBBLES],
        }
    }
}

/// Whether `text` names a month, or a day of the week.
fn is_of_calendar(text: &str) -> bool {
    const NAMES: [&str; 19] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ];
    let text = text.trim().to_lowercase();
    NAMES
        .iter()
        .any(|n| *n == text || (text.len() == 3 && n.starts_with(&text)))
}

/// Whether `names` are one word with numbers that count up by one.
fn counts_up(names: &[String]) -> bool {
    let parts = |name: &str| {
        let word = name.trim_end_matches(|c: char| c.is_ascii_digit());
        let number: Option<u64> = name[word.len()..].parse().ok();
        number.map(|n| (word.to_owned(), n))
    };
    let parts: Option<Vec<(String, u64)>> = names.iter().map(|n| parts(n)).collect();
    parts.is_some_and(|p| {
        p.len() > 1
            && p.windows(2)
                .all(|w| w[0].0 == w[1].0 && w[0].1.checked_add(1) == Some(w[1].1))
    })
}

const fn name_of(form: ChartForm) -> &'static str {
    match form {
        ChartForm::ScatterLinesMarkers => "Scatter",
        form => form.name(),
    }
}

const fn about(form: ChartForm) -> &'static str {
    match form {
        ChartForm::ClusteredColumn => "Compares amounts side by side, when there are few of them.",
        ChartForm::StackedColumn => "Shows the parts of each total, and the totals beside another.",
        ChartForm::PercentColumn => "Shows how the share of each part differs between totals.",
        ChartForm::ClusteredBar => "Compares amounts, with room for long names beside them.",
        ChartForm::StackedBar => "Shows the parts of each total, with room for long names.",
        ChartForm::PercentBar => "Shows shares of each total, with room for long names.",
        ChartForm::Pie => "Shows the shares of one whole, when they are few.",
        ChartForm::Line => "Shows how amounts change over time, or along an order.",
        ChartForm::StackedArea => "Shows how a total and its parts change over time.",
        ChartForm::Scatter | ChartForm::ScatterLinesMarkers => {
            "Shows how one number goes with another."
        }
        ChartForm::Bubble => "Shows how two numbers go together, and a third by size.",
        ChartForm::Treemap => "Shows the shares of a whole and of its groups as tiles.",
        ChartForm::Sunburst => "Shows the shares of a whole and of its groups as rings.",
        ChartForm::Histogram => "Counts how many values fall in each range.",
        ChartForm::Pareto => "Ranks the largest amounts, with their running share.",
        ChartForm::Waterfall => "Shows how gains and losses add up to a total.",
        ChartForm::Funnel => "Shows what is left at each stage of a process.",
        _ => "",
    }
}

impl Book {
    /// The charts Excel recommends for the cells in `areas`, the best
    /// first; none where there is nothing to draw.
    pub fn recommended_charts(&self, sheet: SheetId, areas: &[CellRange]) -> Vec<Recommended> {
        let region: Vec<CellRange>;
        let whole = match areas {
            [area] if area.is_single() => {
                region = vec![self.current_region(sheet, area.start)];
                region.as_slice()
            }
            areas => areas,
        };
        // Words in more columns than one are levels; the last of them
        // names the points of the kinds that have none.
        let mut inner = whole.to_vec();
        let mut levels = 0;
        if let [area] = &mut inner[..] {
            levels = self.leading_words(sheet, *area);
            area.start.col += levels.saturating_sub(1);
        }
        let column = ChartForm::ClusteredColumn;
        let plain = Reading::default();
        let Some(mut base) = self.chart_reading(sheet, &inner, column, plain) else {
            return Vec::new();
        };
        // As many of both are read down first.
        let data = self.chart_data(sheet, &base);
        if data.plots[0].len() > 1 && data.plots[0].len() == data.plots[0][0].values.len() {
            let down = Reading {
                by_rows: Some(false),
                ..plain
            };
            if let Some(chart) = self.chart_reading(sheet, &inner, column, down) {
                base = chart;
            }
        }
        let (block, reading) = self.block(sheet, &base, &inner);
        let mut picks = block.picks();
        let grouped = levels > 1
            && base.plots[0].series.first().is_some_and(|_| {
                let column =
                    |col| CellRange::new(CellRef::new(whole[0].start.row, col), whole[0].end);
                self.has_groups(sheet, column(whole[0].start.col))
            });
        if grouped {
            let (tree, rings) = (
                Pick::Form(ChartForm::Treemap),
                Pick::Form(ChartForm::Sunburst),
            );
            match block.series {
                1 => picks.splice(1..1, [tree, rings]),
                _ => picks.splice(0..0, [rings, tree]),
            };
        }
        let mut found: Vec<Recommended> = Vec::new();
        let mut add = |form: ChartForm, chart: Option<Chart>| {
            if let Some(chart) = chart {
                found.push(Recommended {
                    name: name_of(form),
                    about: about(form),
                    chart,
                });
            }
        };
        add(column, self.with_rates(sheet, &inner, reading, block));
        // The numbers beside the points are series of their own here.
        let bare = |form: ChartForm| {
            block.along == Along::Numbers
                && (form == ChartForm::Line
                    || (block.series == 1 && form.grouping() == super::Grouping::Stacked))
        };
        for pick in picks {
            match pick {
                Pick::Form(form) if form.is_extended() => {
                    add(form, self.chart_from_areas(sheet, whole, form));
                }
                Pick::Form(form) if bare(form) => {
                    add(form, self.chart_reading(sheet, &inner, form, plain));
                }
                Pick::Form(form) => add(form, self.chart_reading(sheet, &inner, form, reading)),
                Pick::Turned(form) if form.is_extended() => {
                    let turned = Reading {
                        by_rows: Some(!block.by_rows),
                        ..reading
                    };
                    add(form, self.chart_reading(sheet, whole, form, turned));
                }
                Pick::Turned(form) => {
                    let turned = Reading {
                        by_rows: Some(!block.by_rows),
                        ..reading
                    };
                    add(form, self.chart_reading(sheet, &inner, form, turned));
                }
                Pick::Against(form) => add(form, self.against(sheet, &inner, block, form)),
                Pick::Pairs => {
                    let form = ChartForm::Scatter;
                    let shared = self.against(sheet, &inner, block, form);
                    add(form, shared.map(in_pairs));
                }
            }
        }
        found
    }

    /// What `base`, columns of the cells, says of the block, and how the
    /// charts of it read it.
    fn block(&self, sheet: SheetId, base: &Chart, areas: &[CellRange]) -> (Block, Reading) {
        let data = self.chart_data(sheet, base);
        let series = &data.plots[0];
        let spec = &base.plots[0].series[0];
        let row = |s: &Option<Source>| {
            let formula = s.as_ref().and_then(|s| s.formula.as_deref());
            formula.is_some_and(|f| self.chart_formula_is_row(sheet, f))
        };
        let first = &series[0];
        let mut block = Block {
            along: Along::Nothing,
            series: series.len(),
            points: first.values.len(),
            by_rows: row(&spec.values) || (series.len() > 1 && first.values.len() == 1),
            long: false,
            negative: false,
            share: false,
            numbered: false,
            rising: false,
        };
        let mut reading = Reading {
            labels: false,
            by_rows: Some(block.by_rows),
        };
        let mut from = 0;
        if spec.categories.is_some() {
            let names = &first.categories;
            let formula = spec.categories.as_ref().and_then(|s| s.formula.as_deref());
            let dates = formula
                .and_then(|f| self.chart_ranges(sheet, f))
                .and_then(|r| r.first().copied())
                .and_then(|(on, r)| self.format_at(on, r.start))
                .is_some_and(crate::NumberFormat::is_date);
            block.along = if dates {
                Along::Days
            } else if names.iter().all(|n| is_of_calendar(n)) {
                Along::Months
            } else if counts_up(names) {
                Along::Counted
            } else {
                Along::Names
            };
            block.long = block.along == Along::Names
                && names.iter().any(|n| n.trim().chars().count() >= LONG);
        } else if spec.name.is_some() && !block.by_rows && series.len() > 1 && areas.len() == 1 {
            // Numbers under a heading beside others: years, or an x.
            let xs: Vec<f64> = first.values.iter().copied().flatten().collect();
            let step = |by: &dyn Fn(f64) -> bool| xs.windows(2).all(|w| by(w[1] - w[0]));
            let year = |x: &f64| x.fract() == 0. && (1900. ..2200.).contains(x);
            block.along = match xs.iter().all(year) && step(&|d| d > 0.) {
                true => Along::Years,
                false => Along::Numbers,
            };
            block.numbered = xs.first() == Some(&1.) && step(&|d| d == 1.);
            block.rising = step(&|d| d > 0.);
            block.series -= 1;
            reading.labels = true;
            from = 1;
        }
        let values = || {
            series[from..]
                .iter()
                .flat_map(|s| s.values.iter().flatten())
        };
        block.negative = values().any(|v| *v < 0.);
        if block.series == 1 && !block.negative {
            let whole: f64 = values().sum();
            block.share = (whole - 1.).abs() < 1e-9 || (whole - 100.).abs() < 1e-9;
        }
        (block, reading)
    }

    /// Whether some neighbours down the first column of `range` are alike.
    fn has_groups(&self, sheet: SheetId, range: CellRange) -> bool {
        let last = self
            .used_range(sheet)
            .map_or(range.end.row, |u| u.end.row.min(range.end.row));
        let text = |row| {
            let value = self.get(sheet, CellRef::new(row, range.start.col));
            value.map(|v| v.to_string()).unwrap_or_default()
        };
        (range.start.row + 1..last).any(|row| {
            let next = text(row + 1);
            next.is_empty() || next == text(row)
        })
    }

    /// Amounts as columns and the percentages beside them as lines on an
    /// axis of their own, where the block has both, amounts first.
    fn with_rates(
        &self,
        sheet: SheetId,
        areas: &[CellRange],
        reading: Reading,
        block: Block,
    ) -> Option<Chart> {
        if block.series < 2 {
            return None;
        }
        let mut chart = self.chart_reading(sheet, areas, ChartForm::ClusteredColumn, reading)?;
        let data = self.chart_data(sheet, &chart);
        let rates: Vec<bool> = data.plots[0]
            .iter()
            .map(|s| s.format.as_ref().is_some_and(|f| f.is_percent()))
            .collect();
        if rates[0] || !rates.iter().any(|r| *r) || !rates.is_sorted() {
            return None;
        }
        let forms: Vec<SeriesForm> = chart
            .all_series()
            .zip(&rates)
            .map(|(s, rate)| SeriesForm {
                index: s.index,
                form: match rate {
                    true => ChartForm::Line,
                    false => ChartForm::ClusteredColumn,
                },
                secondary: *rate,
            })
            .collect();
        chart.set_series_forms(&forms);
        chart.style = chart.first_style();
        Some(chart)
    }

    /// A chart of the numbers alone, without what names the points.
    fn against(
        &self,
        sheet: SheetId,
        areas: &[CellRange],
        block: Block,
        form: ChartForm,
    ) -> Option<Chart> {
        let &[mut area] = areas else { return None };
        if !matches!(block.along, Along::Nothing | Along::Numbers) {
            area.start.col += 1;
        }
        if area.start.col >= area.end.col {
            return None;
        }
        let reading = Reading {
            labels: true,
            by_rows: Some(false),
        };
        let chart = self.chart_reading(sheet, &[area], form, reading)?;
        matches!(
            chart.plots[0].kind,
            PlotKind::Scatter { .. } | PlotKind::Bubble { .. }
        )
        .then_some(chart)
    }
}

/// A scatter chart whose series share an x, with the second against the
/// first instead, the fourth against the third, and so on.
fn in_pairs(mut chart: Chart) -> Chart {
    let kept = std::mem::take(&mut chart.plots[0].series);
    let mut kept = kept.into_iter();
    let mut series: Vec<Series> = kept.next().into_iter().collect();
    while let (Some(x), Some(mut y)) = (kept.next(), kept.next()) {
        y.categories = x.values;
        y.index = series.len() as u32;
        series.push(y);
    }
    chart.plots[0].series = series;
    chart
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is recommended for `rows`, words apart by commas.
    fn names(rows: &[&str]) -> String {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let mut last = CellRef::new(0, 0);
        for (r, row) in rows.iter().enumerate() {
            for (c, text) in row.split(',').enumerate() {
                last = CellRef::new(r as u32, c as u32);
                book.set_input(sheet, last, text).unwrap();
            }
        }
        let areas = [CellRange::new(CellRef::new(0, 0), last)];
        let found = book.recommended_charts(sheet, &areas);
        found.iter().map(|r| r.name).collect::<Vec<_>>().join("; ")
    }

    /// As Excel 365 answered for the same cells.
    #[test]
    fn what_excel_recommends_in_its_order() {
        let shapes: [(&[&str], &str); 13] = [
            (
                &["Name,Amount", "Alpha,52", "Bravo,40", "Cedar,45", "Drum,71"],
                "Clustered Column; Pie; Clustered Bar; Funnel",
            ),
            (
                &["Name,Share", "a,40%", "b,25%", "c,20%", "d,15%"],
                "Pie; Clustered Column; Clustered Bar; Funnel",
            ),
            (
                &["Name,Amount", "a,50", "b,-20", "c,35", "d,-8", "e,12"],
                "Clustered Column; Pie; Clustered Bar; Waterfall; Funnel",
            ),
            (
                &[
                    "Name,Amount,Cost",
                    "a,50,4",
                    "b,-20,6",
                    "c,35,-8",
                    "d,-8,3",
                    "e,12,5",
                ],
                "Clustered Column; Stacked Column; Scatter; Clustered Bar; Waterfall; Stacked Bar; \
                 100% Stacked Column; Funnel",
            ),
            (
                &[
                    "Name,Amount",
                    "A very long name of a region,5",
                    "Another very long name,9",
                    "The third very long name,3",
                    "The fourth very long name,7",
                ],
                "Clustered Bar; Pie; Clustered Column; Funnel",
            ),
            (
                &[
                    "Name,Sales,Margin",
                    "a,50000,12%",
                    "b,62000,15%",
                    "c,41000,9%",
                    "d,70000,18%",
                    "e,58000,11%",
                ],
                "Clustered Column; Clustered Column; Stacked Column; Scatter; Clustered Bar; \
                 Stacked Bar; 100% Stacked Column; Funnel",
            ),
            (
                &["Day,Amount", "2026-01-01,5", "2026-01-02,9", "2026-01-03,3"],
                "Line; Clustered Column; Scatter; Stacked Area; Pie; Funnel",
            ),
            (
                &["Year,Amount", "2010,5", "2011,9", "2012,3", "2013,8"],
                "Line; Clustered Column; Scatter; Pie; Stacked Area; Funnel",
            ),
            (
                &["Month,Amount", "Jan,5", "Feb,9", "Mar,3"],
                "Clustered Column; Line; Pie; Stacked Area; Funnel",
            ),
            (
                &["X,Y", "1.5,9", "2.7,12", "3.1,14", "4.8,20"],
                "Scatter; Clustered Column; Clustered Bar; Line; Funnel",
            ),
            (
                &["5,9,4", "12,7,8", "6,14,3"],
                "Clustered Column; Clustered Column; Clustered Bar; Clustered Bar; Line; Line; \
                 Stacked Column; Stacked Column; Stacked Bar; Stacked Bar; Scatter; Bubble",
            ),
            (
                &[
                    "Region,City,Amount",
                    "Europe,Paris,40",
                    "Europe,Rome,25",
                    "Asia,Tokyo,52",
                    "Asia,Delhi,30",
                ],
                "Clustered Column; Treemap; Sunburst; Pie; Clustered Bar; Funnel",
            ),
            (&["a,b", "c,d"], ""),
        ];
        for (rows, expected) in shapes {
            let found = names(rows);
            assert_eq!(found, expected, "{rows:?}");
        }
    }

    #[test]
    fn each_reads_the_cells_as_excels_does() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let rows = [
            ["Name", "Amount", "Cost", "Profit"],
            ["a", "52", "31", "77"],
            ["b", "40", "23", "58"],
            ["c", "45", "38", "91"],
            ["d", "71", "12", "49"],
        ];
        for (r, row) in rows.iter().enumerate() {
            for (c, text) in row.iter().enumerate() {
                let at = CellRef::new(r as u32, c as u32);
                book.set_input(sheet, at, text).unwrap();
            }
        }
        let areas = [CellRange::new(CellRef::new(0, 0), CellRef::new(4, 3))];
        let found = book.recommended_charts(sheet, &areas);
        let reads = |s: &Series| {
            [&s.name, &s.categories, &s.values, &s.sizes].map(|part| {
                let formula = part.as_ref().and_then(|p| p.formula.clone());
                formula.unwrap_or_default().replace("Sheet1!", "")
            })
        };
        let of = |n: usize| {
            let chart = &found[n].chart;
            (
                found[n].name,
                chart.all_series().count(),
                reads(chart.all_series().next().unwrap()).join(" "),
            )
        };
        assert_eq!(
            of(0),
            (
                "Clustered Column",
                3,
                "$B$1 $A$2:$A$5 $B$2:$B$5 ".to_owned()
            )
        );
        // With the rows as series.
        assert_eq!(
            of(3),
            (
                "Clustered Column",
                4,
                "$A$2 $B$1:$D$1 $B$2:$D$2 ".to_owned()
            )
        );
        assert_eq!(
            of(6),
            ("Scatter", 2, "$C$1 $B$2:$B$5 $C$2:$C$5 ".to_owned())
        );
        assert_eq!(
            of(7),
            ("Bubble", 1, "$C$1 $B$2:$B$5 $C$2:$C$5 $D$2:$D$5".to_owned())
        );
    }
}
