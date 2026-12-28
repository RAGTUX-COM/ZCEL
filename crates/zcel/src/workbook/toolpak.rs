//! Data > Data Analysis: the list of the Analysis ToolPak's tools, and
//! the dialog of each. The dialogs are one form that shows the boxes a
//! tool has ([`Kind::fields`], [`Kind::checks`]), in the order of Excel's.
//! The labels and their access keys are Excel's, read from the tables its
//! add-in keeps its dialogs in (`Library\Analysis\PROCDB.XLAM`, the sheet
//! `RES_en-US`); how the boxes are laid out is zcel's.
//! The tool runs on another thread (`state/toolpak.rs`) while its dialog
//! waits (`working.rs`).

use gpui::{
    Context, Div, PromptLevel, SharedString, Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::toolpak::{
    Distribution, GroupedBy, Input, Random as RandomNumbers, Samples, SamplingMethod, TTest, Tool,
};
use zcel_core::{CellRange, CellRef, TextBuffer};

use super::dialog_field::{column, disabled_choice, error_line, heading, labelled, row};
use super::forms::Form;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, dialog, widgets};
use crate::state::{ToolEnd, ToolJob, ToolMade, ToolOutput};

actions!(zcel, [DataAnalysis]);

const LIST_WIDTH: f32 = 420.;
const LIST_HEIGHT: f32 = 240.;
const WIDTH: f32 = 440.;
const LABEL_W: f32 = 230.;
const FIELD_W: f32 = 160.;

const BAD_RANGE: &str = "Reference isn't valid.";

/// The tools, in the order of Excel's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    AnovaSingle,
    AnovaReplicated,
    AnovaPlain,
    Correlation,
    Covariance,
    Describe,
    Smoothing,
    FTest,
    Fourier,
    Histogram,
    MovingAverage,
    Random,
    Rank,
    Regression,
    Sampling,
    TPaired,
    TEqual,
    TUnequal,
    ZTest,
}

use Kind::*;

const KINDS: [Kind; 19] = [
    AnovaSingle,
    AnovaReplicated,
    AnovaPlain,
    Correlation,
    Covariance,
    Describe,
    Smoothing,
    FTest,
    Fourier,
    Histogram,
    MovingAverage,
    Random,
    Rank,
    Regression,
    Sampling,
    TPaired,
    TEqual,
    TUnequal,
    ZTest,
];

/// The boxes typed into, of all the tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Input,
    First,
    Second,
    InputY,
    InputX,
    Bins,
    RowsPerSample,
    Difference,
    Variance1,
    Variance2,
    Alpha,
    Damping,
    Interval,
    Variables,
    Count,
    /// The parameters of a distribution, which name them.
    Param1,
    Param2,
    Param3,
    Param4,
    Param5,
    Seed,
    Period,
    Samples,
    Confidence,
    Largest,
    Smallest,
    OutRange,
    OutSheet,
}

const FIELDS: usize = Field::OutSheet as usize + 1;

impl Field {
    /// The box's label, with its access key.
    fn label(self) -> &'static str {
        match self {
            Self::Input => "&Input Range:",
            Self::First => "Variable &1 Range:",
            Self::Second => "Variable &2 Range:",
            Self::InputY => "Input &Y Range:",
            Self::InputX => "Input &X Range:",
            Self::Bins => "&Bin Range:",
            Self::RowsPerSample => "&Rows per sample:",
            Self::Difference => "Hypoth&esized Mean Difference:",
            Self::Variance1 => "Variable 1 &Variance (known):",
            Self::Variance2 => "Variable 2 Va&riance (known):",
            Self::Alpha => "&Alpha:",
            Self::Damping => "&Damping factor:",
            Self::Interval => "I&nterval:",
            Self::Variables => "Number of &Variables:",
            Self::Count => "Number of Random Num&bers:",
            Self::Seed => "&Random Seed:",
            Self::Period => "Period:",
            Self::Samples => "Number of Samples:",
            Self::Confidence => "Confidence Level:",
            Self::Largest => "Kth Largest:",
            Self::Smallest => "Kth Smallest:",
            Self::OutRange => "Output Range:",
            Self::OutSheet => "New Worksheet Ply:",
            Self::Param1 | Self::Param2 | Self::Param3 | Self::Param4 | Self::Param5 => "",
        }
    }

    /// Whether a press on the grid goes into the box.
    fn is_range(self) -> bool {
        matches!(
            self,
            Self::Input
                | Self::First
                | Self::Second
                | Self::InputY
                | Self::InputX
                | Self::Bins
                | Self::OutRange
        )
    }
}

/// The boxes ticked, of all the tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Check {
    Labels,
    ZeroConstant,
    Level,
    Summary,
    Largest,
    Smallest,
    Pareto,
    Cumulative,
    Chart,
    Errors,
    Inverse,
    Residuals,
    ResidualPlots,
    Standardized,
    LinePlots,
    Probability,
}

const CHECKS: usize = Check::Probability as usize + 1;

/// The distributions, with the names of their parameters.
const DISTRIBUTIONS: [(&str, &[&str]); 7] = [
    ("Uniform", &["B&etween", "&and"]),
    ("Normal", &["M&ean =", "&Standard deviation ="]),
    ("Bernoulli", &["p V&alue ="]),
    ("Binomial", &["p V&alue =", "&Number of trials ="]),
    ("Poisson", &["&Lambda ="]),
    (
        "Patterned",
        &[
            "&From",
            "&to",
            "in &steps of",
            "repeating &each number",
            "repeating the seq&uence",
        ],
    ),
    ("Discrete", &["Value and Probability &Input Range:"]),
];

/// What stands after the boxes of a pattern that say how often.
const TIMES: &str = "times";

const PATTERNED: usize = 5;
const DISCRETE: usize = 6;
const PARAMS: [Field; 5] = [
    Field::Param1,
    Field::Param2,
    Field::Param3,
    Field::Param4,
    Field::Param5,
];

/// What a distribution's boxes say at first.
fn parameters(distribution: usize) -> &'static [&'static str] {
    match distribution {
        0 | 1 => &["0", "1"],
        PATTERNED => &["", "", "1", "1", "1"],
        _ => &[""],
    }
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            AnovaSingle => "Anova: Single Factor",
            AnovaReplicated => "Anova: Two-Factor With Replication",
            AnovaPlain => "Anova: Two-Factor Without Replication",
            Correlation => "Correlation",
            Covariance => "Covariance",
            Describe => "Descriptive Statistics",
            Smoothing => "Exponential Smoothing",
            FTest => "F-Test Two-Sample for Variances",
            Fourier => "Fourier Analysis",
            Histogram => "Histogram",
            MovingAverage => "Moving Average",
            Random => "Random Number Generation",
            Rank => "Rank and Percentile",
            Regression => "Regression",
            Sampling => "Sampling",
            TPaired => "t-Test: Paired Two Sample for Means",
            TEqual => "t-Test: Two-Sample Assuming Equal Variances",
            TUnequal => "t-Test: Two-Sample Assuming Unequal Variances",
            ZTest => "z-Test: Two Sample for Means",
        }
    }

    /// The ranges the tool reads.
    fn ranges(self) -> &'static [Field] {
        match self {
            FTest | TPaired | TEqual | TUnequal | ZTest => &[Field::First, Field::Second],
            Regression => &[Field::InputY, Field::InputX],
            Histogram => &[Field::Input, Field::Bins],
            Random => &[],
            _ => &[Field::Input],
        }
    }

    /// The numbers it asks under them.
    fn fields(self) -> &'static [Field] {
        match self {
            AnovaReplicated => &[Field::RowsPerSample, Field::Alpha],
            AnovaSingle | AnovaPlain | FTest => &[Field::Alpha],
            TPaired | TEqual | TUnequal => &[Field::Difference, Field::Alpha],
            ZTest => &[
                Field::Difference,
                Field::Variance1,
                Field::Variance2,
                Field::Alpha,
            ],
            Smoothing => &[Field::Damping],
            MovingAverage => &[Field::Interval],
            _ => &[],
        }
    }

    /// Whether it asks which way the variables lie.
    fn grouped(self) -> bool {
        matches!(
            self,
            AnovaSingle | Correlation | Covariance | Describe | Rank
        )
    }

    /// The boxes about its input.
    fn input_checks(self) -> &'static [Check] {
        match self {
            // Its labels are always there.
            AnovaReplicated | Random => &[],
            Regression => &[Check::Labels, Check::ZeroConstant],
            _ => &[Check::Labels],
        }
    }

    /// The boxes about its results.
    fn checks(self) -> &'static [Check] {
        match self {
            Describe => &[Check::Summary],
            Histogram => &[Check::Pareto, Check::Cumulative, Check::Chart],
            Smoothing | MovingAverage => &[Check::Chart, Check::Errors],
            Fourier => &[Check::Inverse],
            Regression => &[
                Check::Residuals,
                Check::Standardized,
                Check::ResidualPlots,
                Check::LinePlots,
                Check::Probability,
            ],
            _ => &[],
        }
    }

    /// The label of one of its boxes; the z-Test has an access key of its
    /// own for the difference.
    fn label(self, field: Field) -> &'static str {
        match (self, field) {
            (ZTest, Field::Difference) => "H&ypothesized Mean Difference:",
            _ => field.label(),
        }
    }

    fn check_label(self, check: Check) -> &'static str {
        match check {
            Check::Labels if self.grouped() || matches!(self, Fourier | MovingAverage) => {
                "&Labels in First Row"
            }
            Check::Labels => "&Labels",
            Check::ZeroConstant => "Constant is &Zero",
            Check::Level if self == Describe => "Co&nfidence Level for Mean:",
            Check::Level => "Con&fidence Level:",
            Check::Summary => "&Summary statistics",
            Check::Largest => "Kth L&argest:",
            Check::Smallest => "Kth S&mallest:",
            Check::Pareto => "P&areto (sorted histogram)",
            Check::Cumulative => "Cu&mulative Percentage",
            Check::Chart => "&Chart Output",
            Check::Errors => "&Standard Errors",
            Check::Inverse => "I&nverse",
            Check::Residuals => "&Residuals",
            Check::Standardized => "S&tandardized Residuals",
            Check::ResidualPlots => "Resi&dual Plots",
            Check::LinePlots => "L&ine Fit Plots",
            Check::Probability => "&Normal Probability Plots",
        }
    }

    /// Whether the results must be on the input's sheet, as those of
    /// formulas beside it are in Excel.
    fn stays(self) -> bool {
        matches!(self, Smoothing | MovingAverage)
    }
}

/// Where the results go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Output {
    Range,
    Sheet,
    Book,
}

/// The Data Analysis dialog: the tool chosen in its list.
pub(super) struct ToolList {
    at: usize,
}

/// The dialog of a tool.
pub(super) struct ToolForm {
    kind: Kind,
    texts: [TextBuffer; FIELDS],
    checks: [bool; CHECKS],
    field: Field,
    by: GroupedBy,
    /// Sampling at random, not every so many.
    at_random: bool,
    distribution: usize,
    output: Output,
    /// Where a drag over the grid began.
    pointed: Option<CellRef>,
    error: Option<String>,
}

impl ToolForm {
    pub(super) fn new(kind: Kind, selected: Option<String>) -> Self {
        let mut d = Self {
            kind,
            texts: Default::default(),
            checks: [false; CHECKS],
            field: kind.ranges().first().copied().unwrap_or(Field::Variables),
            by: GroupedBy::Columns,
            at_random: false,
            distribution: 0,
            output: match kind.stays() {
                true => Output::Range,
                false => Output::Sheet,
            },
            pointed: None,
            error: None,
        };
        for (field, text) in [
            (Field::Alpha, "0.05"),
            (Field::Confidence, "95"),
            (Field::Largest, "1"),
            (Field::Smallest, "1"),
        ] {
            d.set(field, text);
        }
        if let Some(text) = selected.filter(|_| !kind.ranges().is_empty()) {
            d.set(d.field, &text);
        }
        d.choose_distribution(0);
        d.enter(d.field);
        d
    }

    fn set(&mut self, field: Field, text: &str) {
        self.texts[field as usize] = TextBuffer::new(text.to_owned());
    }

    fn choose_distribution(&mut self, at: usize) {
        self.distribution = at;
        for (i, field) in PARAMS.into_iter().enumerate() {
            self.set(field, parameters(at).get(i).copied().unwrap_or_default());
        }
    }

    pub(super) fn buffer(&mut self) -> &mut TextBuffer {
        &mut self.texts[self.field as usize]
    }

    pub(super) fn buffer_ref(&self) -> &TextBuffer {
        &self.texts[self.field as usize]
    }

    fn text(&self, field: Field) -> &str {
        self.texts[field as usize].text().trim()
    }

    fn on(&self, check: Check) -> bool {
        self.checks[check as usize]
    }

    /// Puts the caret in a box; one that belongs to a choice makes it.
    fn enter(&mut self, field: Field) {
        self.field = field;
        self.pointed = None;
        match field {
            Field::OutRange => self.output = Output::Range,
            Field::OutSheet => self.output = Output::Sheet,
            Field::Period => self.at_random = false,
            Field::Samples => self.at_random = true,
            Field::Confidence => self.checks[Check::Level as usize] = true,
            Field::Largest => self.checks[Check::Largest as usize] = true,
            Field::Smallest => self.checks[Check::Smallest as usize] = true,
            _ => {}
        }
        self.buffer().select_all();
    }

    fn refuse(&mut self, field: Field, error: String) {
        self.enter(field);
        self.error = Some(error);
    }

    /// Whether a press on the grid goes into the box typed in.
    fn takes_cells(&self) -> bool {
        self.field.is_range()
            || (self.kind == Random && self.distribution == DISCRETE && self.field == Field::Param1)
    }
}

/// A box that cannot be read, and why.
type Refusal = (Field, String);

impl Workbook {
    pub(super) fn on_toolpak_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &DataAnalysis, window, cx| {
            this.open_form(Form::Tools(ToolList { at: 0 }), window, cx);
        }))
    }

    /// OK in the list: the chosen tool's dialog, reading the cells
    /// selected if there are several.
    fn open_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::Tools(list)) = &self.forms.dialog else {
            return;
        };
        let selection = self.state.selection();
        let selected = (!selection.is_single() && !self.state.several_areas())
            .then(|| self.absolute_reference(selection, false));
        let form = ToolForm::new(KINDS[list.at], selected);
        self.show_form(Form::Tool(Box::new(form)), None, window, cx);
    }

    /// Rank and Percentile's dialog, asking for the ranks of `input` at
    /// `output`.
    #[cfg(test)]
    pub(super) fn show_rank(
        &mut self,
        input: &str,
        output: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut form = ToolForm::new(Rank, Some(input.to_owned()));
        form.enter(Field::OutRange);
        form.texts[Field::OutRange as usize] = TextBuffer::new(output.to_owned());
        self.show_form(Form::Tool(Box::new(form)), None, window, cx);
    }

    fn choose_tool(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some(Form::Tools(list)) = &mut self.forms.dialog {
            list.at = at;
            cx.notify();
        }
    }

    pub(super) fn tool_list_panel(
        &self,
        d: &ToolList,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let rows: Vec<_> = (KINDS.iter().enumerate())
            .map(|(i, kind)| {
                widgets::row(i, kind.name(), i == d.at, true, cx, move |this, _, cx| {
                    this.choose_tool(i, cx);
                })
                .on_click(cx.listener(
                    move |this, e: &gpui::ClickEvent, window, cx| {
                        if e.click_count() > 1 {
                            this.open_tool(window, cx);
                        }
                    },
                ))
            })
            .collect();
        let list = widgets::list_box("Analysis Tools", LIST_HEIGHT).children(rows);
        self.form_panel("Data Analysis", LIST_WIDTH, window, cx)
            .child(column().child(dialog::label("&Analysis Tools")).child(list))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::open_tool),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.open_tool(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }

    /// Whether a press on the grid goes to a tool's dialog.
    pub(super) fn tool_takes_cells(&self) -> bool {
        matches!(&self.forms.dialog, Some(Form::Tool(d)) if d.takes_cells())
    }

    /// A press on `cell`, or a drag to it with `extend`, for a tool's
    /// dialog: the reference goes into its box.
    pub(super) fn point_tool(
        &mut self,
        cell: CellRef,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from = match &self.forms.dialog {
            Some(Form::Tool(d)) => d.pointed.filter(|_| extend).unwrap_or(cell),
            _ => return,
        };
        let text = self.absolute_reference(CellRange::new(from, cell), false);
        if let Some(Form::Tool(d)) = &mut self.forms.dialog {
            d.error = None;
            d.pointed = Some(from);
            *d.buffer() = TextBuffer::new(text);
        }
        self.dialog_keys.enter_field();
        window.focus(&self.forms.focus, cx);
        cx.notify();
    }

    fn edit_tool(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut ToolForm)) {
        if let Some(Form::Tool(d)) = &mut self.forms.dialog {
            d.error = None;
            f(d);
            cx.notify();
        }
    }

    fn tool_range(&self, d: &ToolForm, field: Field) -> Result<Input, Refusal> {
        let (sheet, range) = self
            .state
            .forecast_range(d.text(field))
            .ok_or_else(|| (field, BAD_RANGE.to_owned()))?;
        Ok(Input { sheet, range })
    }

    /// The number in a box. One that must be there is NaN where it is not
    /// a number, for the tool to refuse in Excel's words.
    fn tool_number(&self, d: &ToolForm, field: Field) -> f64 {
        self.state.typed_number(d.text(field)).unwrap_or(f64::NAN)
    }

    /// The number in a box that may be left empty for `default`.
    fn tool_number_or(&self, d: &ToolForm, field: Field, default: f64) -> f64 {
        match d.text(field) {
            "" => default,
            _ => self.tool_number(d, field),
        }
    }

    /// The whole number in a box, at least 1.
    fn tool_count(&self, d: &ToolForm, field: Field, what: &str) -> Result<u32, Refusal> {
        let n = self.tool_number(d, field);
        match n >= 1. && n <= f64::from(u32::MAX) && n.fract() == 0. {
            true => Ok(n as u32),
            false => Err((
                field,
                format!("{what} must be an integer greater than zero."),
            )),
        }
    }

    fn tool_samples(&self, d: &ToolForm) -> Result<Samples, Refusal> {
        Ok(Samples {
            first: self.tool_range(d, Field::First)?,
            second: self.tool_range(d, Field::Second)?,
            labels: d.on(Check::Labels),
            alpha: self.tool_number(d, Field::Alpha),
        })
    }

    fn tool_output(&self, d: &ToolForm) -> Result<ToolOutput, Refusal> {
        Ok(match d.output {
            Output::Range => {
                let out = self.tool_range(d, Field::OutRange)?;
                ToolOutput::Range(out.sheet, out.range.start)
            }
            Output::Sheet => ToolOutput::Sheet(d.text(Field::OutSheet).to_owned()),
            Output::Book => ToolOutput::Book,
        })
    }

    fn random_asked(&self, d: &ToolForm) -> Result<Tool, Refusal> {
        let number = |field: Field| self.tool_number(d, field);
        let kind = match d.distribution {
            0 => Distribution::Uniform {
                from: number(Field::Param1),
                to: number(Field::Param2),
            },
            1 => Distribution::Normal {
                mean: number(Field::Param1),
                deviation: number(Field::Param2),
            },
            2 => Distribution::Bernoulli {
                p: number(Field::Param1),
            },
            3 => Distribution::Binomial {
                p: number(Field::Param1),
                trials: number(Field::Param2),
            },
            4 => Distribution::Poisson {
                lambda: number(Field::Param1),
            },
            PATTERNED => Distribution::Patterned {
                from: number(Field::Param1),
                to: number(Field::Param2),
                step: number(Field::Param3),
                each: self.tool_count(d, Field::Param4, "The times to repeat each number")?,
                sequence: self.tool_count(d, Field::Param5, "The times to repeat the sequence")?,
            },
            _ => Distribution::Discrete {
                input: self.tool_range(d, Field::Param1)?,
            },
        };
        // Left empty, as many as the output range has room for.
        let room = match d.output {
            Output::Range => Some(self.tool_range(d, Field::OutRange)?.range),
            _ => None,
        };
        let size = |field: Field, room: Option<u32>, what: &str| match d.text(field) {
            "" => Ok(room.unwrap_or(1)),
            _ => self.tool_count(d, field, what),
        };
        Ok(Tool::Random(RandomNumbers {
            variables: size(
                Field::Variables,
                room.map(|r| r.cols()),
                "Number of variables",
            )?,
            count: size(
                Field::Count,
                room.map(|r| r.rows()),
                "Number of random numbers",
            )?,
            kind,
            seed: match d.text(Field::Seed) {
                "" => None,
                _ => Some(number(Field::Seed)),
            },
            chance: chance(),
        }))
    }

    /// What the dialog asks for.
    fn tool_asked(&self, d: &ToolForm) -> Result<Tool, Refusal> {
        let number = |field: Field| self.tool_number(d, field);
        let input = || self.tool_range(d, Field::Input);
        let labels = d.on(Check::Labels);
        let ticked = |check: Check, field: Field| d.on(check).then(|| number(field));
        let (by, alpha) = (d.by, number(Field::Alpha));
        let t_test = |kind: TTest| -> Result<Tool, Refusal> {
            Ok(Tool::TTest {
                kind,
                samples: self.tool_samples(d)?,
                difference: self.tool_number_or(d, Field::Difference, 0.),
            })
        };
        Ok(match d.kind {
            AnovaSingle => Tool::AnovaSingle {
                input: input()?,
                by,
                labels,
                alpha,
            },
            AnovaReplicated => Tool::AnovaReplicated {
                input: input()?,
                rows_per_sample: self.tool_count(d, Field::RowsPerSample, "Rows per sample")?,
                alpha,
            },
            AnovaPlain => Tool::AnovaPlain {
                input: input()?,
                labels,
                alpha,
            },
            Correlation => Tool::Correlation {
                input: input()?,
                by,
                labels,
            },
            Covariance => Tool::Covariance {
                input: input()?,
                by,
                labels,
            },
            Describe => Tool::Describe(zcel_core::toolpak::Describe {
                input: input()?,
                by,
                labels,
                summary: d.on(Check::Summary),
                largest: ticked(Check::Largest, Field::Largest),
                smallest: ticked(Check::Smallest, Field::Smallest),
                confidence: ticked(Check::Level, Field::Confidence),
            }),
            Smoothing => Tool::Smoothing {
                input: input()?,
                labels,
                damping: self.tool_number_or(d, Field::Damping, 0.3),
                chart: d.on(Check::Chart),
                errors: d.on(Check::Errors),
            },
            FTest => Tool::FTest(self.tool_samples(d)?),
            Fourier => Tool::Fourier {
                input: input()?,
                labels,
                inverse: d.on(Check::Inverse),
            },
            Histogram => Tool::Histogram(zcel_core::toolpak::Histogram {
                input: input()?,
                bins: match d.text(Field::Bins) {
                    "" => None,
                    _ => Some(self.tool_range(d, Field::Bins)?),
                },
                labels,
                pareto: d.on(Check::Pareto),
                cumulative: d.on(Check::Cumulative),
                chart: d.on(Check::Chart),
            }),
            MovingAverage => Tool::MovingAverage {
                input: input()?,
                labels,
                interval: self.tool_number_or(d, Field::Interval, 3.),
                chart: d.on(Check::Chart),
                errors: d.on(Check::Errors),
            },
            Random => self.random_asked(d)?,
            Rank => Tool::Rank {
                input: input()?,
                by,
                labels,
            },
            Regression => Tool::Regression(zcel_core::toolpak::Regression {
                y: self.tool_range(d, Field::InputY)?,
                x: self.tool_range(d, Field::InputX)?,
                labels,
                zero_constant: d.on(Check::ZeroConstant),
                confidence: match d.on(Check::Level) {
                    true => number(Field::Confidence),
                    false => 95.,
                },
                residuals: d.on(Check::Residuals),
                standardized: d.on(Check::Standardized),
                residual_plots: d.on(Check::ResidualPlots),
                line_plots: d.on(Check::LinePlots),
                probability_plot: d.on(Check::Probability),
            }),
            Sampling => Tool::Sampling {
                input: input()?,
                labels,
                method: match d.at_random {
                    true => SamplingMethod::Random {
                        count: number(Field::Samples),
                        seed: chance(),
                    },
                    false => SamplingMethod::Periodic {
                        period: number(Field::Period),
                    },
                },
            },
            TPaired => t_test(TTest::Paired)?,
            TEqual => t_test(TTest::EqualVariances)?,
            TUnequal => t_test(TTest::UnequalVariances)?,
            ZTest => Tool::ZTest {
                samples: self.tool_samples(d)?,
                difference: self.tool_number_or(d, Field::Difference, 0.),
                variances: (number(Field::Variance1), number(Field::Variance2)),
            },
        })
    }

    /// OK in a tool's dialog.
    fn apply_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Not again while it works.
        let Some(Form::Tool(d)) = &self.forms.dialog else {
            return;
        };
        let asked = self
            .tool_output(d)
            .and_then(|output| Ok((self.tool_asked(d)?, output)));
        let Some(Form::Tool(d)) = self.forms.dialog.take() else {
            return;
        };
        match asked {
            Ok((tool, output)) => self.start_tool(d, tool, output, window, cx),
            Err((field, e)) => self.refuse_tool(d, Some(field), e, window, cx),
        }
    }

    /// Shows a tool's dialog again with why it cannot run.
    fn refuse_tool(
        &mut self,
        mut d: Box<ToolForm>,
        field: Option<Field>,
        error: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        d.refuse(field.unwrap_or(d.field), error);
        self.replace_form(Form::Tool(d), window, cx);
    }

    fn start_tool(
        &mut self,
        d: Box<ToolForm>,
        tool: Tool,
        output: ToolOutput,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut job = Ok(None);
        self.apply(cx, |s| job = s.prepare_tool(tool, output));
        match job {
            Ok(Some(job)) => self.work_tool(d, job, window, cx),
            Ok(None) => self.close_form(window, cx),
            Err(e) => self.refuse_tool(d, None, e, window, cx),
        }
    }

    /// Runs a tool, asking first where its results would go over
    /// something.
    fn work_tool(
        &mut self,
        d: Box<ToolForm>,
        job: ToolJob,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = job.name();
        self.work(
            title,
            Form::Tool(d),
            move |watch| job.run(watch),
            |this, made, asked, window, cx| {
                let Form::Tool(d) = asked else { return };
                match made {
                    Ok(Some(ToolMade::Written(written))) => {
                        let mut end = ToolEnd::Done;
                        this.apply(cx, |s| end = s.finish_tool(*written));
                        match end {
                            ToolEnd::Done => this.close_form(window, cx),
                            ToolEnd::Book(book) => {
                                this.close_form(window, cx);
                                cx.defer(move |cx| {
                                    super::document::open_window(cx, *book, None, None);
                                });
                            }
                            ToolEnd::Changed(tool, output) => {
                                this.start_tool(d, tool, output, window, cx);
                            }
                        }
                    }
                    Ok(Some(ToolMade::Overwrites(question, job))) => {
                        this.ask_to_overwrite(d, question, *job, window, cx);
                    }
                    Ok(None) => this.replace_form(Form::Tool(d), window, cx),
                    Err(e) => this.refuse_tool(d, None, e, window, cx),
                }
            },
            window,
            cx,
        );
    }

    /// Asks over the tool's dialog, which holds the workbook's other
    /// windows until the answer.
    fn ask_to_overwrite(
        &mut self,
        d: Box<ToolForm>,
        question: String,
        job: ToolJob,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let answer = window.prompt(
            PromptLevel::Warning,
            job.name(),
            Some(&question),
            &["OK", "Cancel"],
            cx,
        );
        self.replace_form(Form::Tool(d), window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let agreed = answer.await == Ok(0);
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(Form::Tool(d)) = this.forms.dialog.take() else {
                    return;
                };
                match agreed {
                    true => this.work_tool(d, job, window, cx),
                    false => this.close_form(window, cx),
                }
            });
        })
        .detach();
    }

    fn tool_field(
        &self,
        d: &ToolForm,
        field: Field,
        name: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = name.replace('&', "");
        self.dialog_field(
            TextTarget::Form,
            name.trim_end_matches([':', '=', ' ']),
            self.tool_text(d, field),
            d.field == field,
            false,
            window,
            cx,
            move |this, _, cx| this.edit_tool(cx, |d| d.enter(field)),
        )
        .w(px(FIELD_W))
    }

    fn tool_text<'a>(&self, d: &'a ToolForm, field: Field) -> &'a str {
        d.texts[field as usize].text()
    }

    /// A box with its label in front.
    fn tool_row(
        &self,
        d: &ToolForm,
        field: Field,
        label: &'static str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let written = labelled(dialog::label(label), LABEL_W);
        row()
            .child(written)
            .child(self.tool_field(d, field, label, window, cx))
    }

    fn tool_check(&self, d: &ToolForm, check: Check, cx: &mut Context<Self>) -> Stateful<Div> {
        // With the variables in rows their labels are in a column.
        let label = match check {
            Check::Labels if d.kind.grouped() && d.by == GroupedBy::Rows => {
                "&Labels in first column"
            }
            _ => d.kind.check_label(check),
        };
        dialog::checkbox(label, d.on(check), cx, move |this, _, cx| {
            this.edit_tool(cx, |d| {
                d.checks[check as usize] = !d.checks[check as usize];
            });
        })
    }

    /// A box ticked for the number beside it to count.
    fn tool_check_row(
        &self,
        d: &ToolForm,
        check: Check,
        field: Field,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let ticked = self.tool_check(d, check, cx);
        let label = d.kind.check_label(check);
        let mut boxes = row()
            .child(div().w(px(LABEL_W)).child(ticked))
            .child(self.tool_field(d, field, label, window, cx));
        if check == Check::Level {
            boxes = boxes.child("%");
        }
        boxes
    }

    /// Where the results go.
    fn tool_outputs(&self, d: &ToolForm, window: &Window, cx: &mut Context<Self>) -> Div {
        let choice = |label: &'static str, output: Output, cx: &mut Context<Self>| {
            dialog::choice(label, d.output == output, cx, move |this, _, cx| {
                this.edit_tool(cx, |d| match output {
                    Output::Range => d.enter(Field::OutRange),
                    Output::Sheet => d.enter(Field::OutSheet),
                    Output::Book => {
                        d.output = output;
                        // Typing goes on in a box still there.
                        if matches!(d.field, Field::OutRange | Field::OutSheet) {
                            d.field = d.kind.ranges().first().copied().unwrap_or(Field::Variables);
                        }
                    }
                });
            })
        };
        let beside = |choice: Stateful<Div>, field: Stateful<Div>| {
            row().child(div().w(px(LABEL_W)).child(choice)).child(field)
        };
        if d.kind.stays() {
            let field = self.tool_field(d, Field::OutRange, "Output Range:", window, cx);
            let label = labelled(dialog::label("&Output Range:"), LABEL_W);
            return column()
                .child(row().child(label).child(field))
                .child(disabled_choice("New Worksheet Ply:", false))
                .child(disabled_choice("New Workbook", false));
        }
        let mut range = choice("&Output Range:", Output::Range, cx);
        let range_field = self.tool_field(d, Field::OutRange, "Output Range:", window, cx);
        let mut sheet = choice("New Worksheet &Ply:", Output::Sheet, cx);
        let sheet_field = self.tool_field(d, Field::OutSheet, "New Worksheet Ply:", window, cx);
        let mut book = choice("New &Workbook", Output::Book, cx);
        dialog::join([&mut range, &mut sheet, &mut book]);
        column()
            .child(beside(range, range_field))
            .child(beside(sheet, sheet_field))
            .child(book)
    }

    /// The distribution of Random Number Generation and its parameters.
    fn tool_distribution(&self, d: &ToolForm, window: &Window, cx: &mut Context<Self>) -> Div {
        let names: Vec<SharedString> = (DISTRIBUTIONS.iter())
            .map(|(name, _)| SharedString::new_static(name))
            .collect();
        let label = labelled(dialog::label("&Distribution:"), LABEL_W);
        let combo = widgets::combo(
            "Distribution",
            &names,
            Some(d.distribution),
            &[],
            FIELD_W,
            cx,
            |this, at, _, cx| {
                this.edit_tool(cx, |d| {
                    d.choose_distribution(at);
                    d.enter(Field::Param1);
                });
            },
        );
        let (_, parameters) = DISTRIBUTIONS[d.distribution];
        let mut boxes = column()
            .child(row().child(label).child(combo))
            .child(heading("Parameters"));
        for (field, label) in PARAMS.into_iter().zip(parameters) {
            let mut boxed = self.tool_row(d, field, label, window, cx);
            if matches!(field, Field::Param4 | Field::Param5) {
                boxed = boxed.child(TIMES);
            }
            boxes = boxes.child(boxed);
        }
        // A pattern draws nothing.
        if d.distribution != PATTERNED {
            boxes = boxes.child(self.tool_row(d, Field::Seed, Field::Seed.label(), window, cx));
        }
        boxes
    }

    fn tool_sampling(&self, d: &ToolForm, window: &Window, cx: &mut Context<Self>) -> Div {
        let choice = |label: &'static str, field: Field, cx: &mut Context<Self>| {
            let chosen = d.at_random == (field == Field::Samples);
            dialog::choice(label, chosen, cx, move |this, _, cx| {
                this.edit_tool(cx, |d| d.enter(field));
            })
        };
        // Each choice has its number under it, as in Excel.
        let mut periodic = choice("P&eriodic", Field::Period, cx);
        let period = self.tool_row(d, Field::Period, Field::Period.label(), window, cx);
        let mut random = choice("&Random", Field::Samples, cx);
        let samples = self.tool_row(d, Field::Samples, Field::Samples.label(), window, cx);
        dialog::join([&mut periodic, &mut random]);
        column()
            .child(heading("Sampling Method"))
            .child(periodic)
            .child(period)
            .child(random)
            .child(samples)
    }

    pub(super) fn tool_panel(
        &self,
        d: &ToolForm,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let kind = d.kind;
        let mut input = column().child(heading(match kind {
            Random => "Numbers",
            _ => "Input",
        }));
        for &field in kind.ranges() {
            input = input.child(self.tool_row(d, field, field.label(), window, cx));
        }
        if kind == Random {
            for field in [Field::Variables, Field::Count] {
                input = input.child(self.tool_row(d, field, field.label(), window, cx));
            }
            input = input.child(self.tool_distribution(d, window, cx));
        }
        if kind.grouped() {
            let choice = |label: &'static str, by: GroupedBy, cx: &mut Context<Self>| {
                dialog::choice(label, d.by == by, cx, move |this, _, cx| {
                    this.edit_tool(cx, |d| d.by = by);
                })
            };
            let columns = choice("&Columns", GroupedBy::Columns, cx);
            let rows = choice("&Rows", GroupedBy::Rows, cx);
            input = input.child(
                row()
                    .child(div().w(px(LABEL_W)).child("Grouped By:"))
                    .child(dialog::group("Grouped By", [columns, rows])),
            );
        }
        for &field in kind.fields() {
            input = input.child(self.tool_row(d, field, kind.label(field), window, cx));
        }
        for &check in kind.input_checks() {
            input = input.child(self.tool_check(d, check, cx));
        }
        if kind == Regression {
            input =
                input.child(self.tool_check_row(d, Check::Level, Field::Confidence, window, cx));
        }
        if kind == Sampling {
            input = input.child(self.tool_sampling(d, window, cx));
        }
        let mut output = column()
            .child(heading("Output options"))
            .child(self.tool_outputs(d, window, cx));
        for &check in kind.checks() {
            output = output.child(self.tool_check(d, check, cx));
        }
        if kind == Describe {
            for (check, field) in [
                (Check::Level, Field::Confidence),
                (Check::Largest, Field::Largest),
                (Check::Smallest, Field::Smallest),
            ] {
                output = output.child(self.tool_check_row(d, check, field, window, cx));
            }
        }
        self.form_panel(kind.name(), WIDTH, window, cx)
            .child(div().flex().flex_col().gap_2().child(input).child(output))
            .children(error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_tool),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.apply_tool(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

/// A seed no two runs share.
fn chance() -> u32 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.map_or(1, |d| d.as_nanos() as u32)
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::Role;
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::{Book, CellValue};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn at(cell: &str) -> CellRef {
        cell.parse().unwrap()
    }

    /// A window over two columns of numbers with labels.
    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let rows = ["x y", "3 10.5", "5 12.25", "8 9", "2 14", "9 11"];
        for (row, line) in rows.into_iter().enumerate() {
            for (col, text) in line.split(' ').enumerate() {
                let at = CellRef::new(row as u32, col as u32);
                book.set_input(sheet, at, text).unwrap();
            }
        }
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        (wb, vcx)
    }

    fn press(vcx: &mut VisualTestContext, keys: &str) {
        vcx.simulate_keystrokes(keys);
        vcx.run_until_parked();
    }

    /// Opens the dialog of a tool with `selected` in its first box.
    fn show(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, kind: Kind, selected: &str) {
        wb.update_in(vcx, |wb, window, cx| {
            let selected = (!selected.is_empty()).then(|| selected.to_owned());
            let form = Form::Tool(Box::new(ToolForm::new(kind, selected)));
            wb.show_form(form, None, window, cx);
        });
        vcx.run_until_parked();
    }

    fn edit(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, f: impl FnOnce(&mut ToolForm)) {
        wb.update(vcx, |wb, cx| wb.edit_tool(cx, f));
        vcx.run_until_parked();
    }

    fn error(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Option<String> {
        wb.read_with(vcx, |wb, _| match &wb.forms.dialog {
            Some(Form::Tool(d)) => d.error.clone(),
            _ => None,
        })
    }

    fn value(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, cell: &str) -> Option<CellValue> {
        wb.read_with(vcx, |wb, _| wb.state.value(at(cell)).cloned())
    }

    fn text(text: &str) -> Option<CellValue> {
        Some(CellValue::Text(text.into()))
    }

    #[gpui::test]
    fn the_list_leads_to_a_tool_and_its_results(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.select(at("A1"), false);
                s.select(at("B6"), true);
            });
        });
        vcx.dispatch_action(DataAnalysis);
        vcx.run_until_parked();
        let nodes = seen::last_frame();
        assert!(
            nodes
                .iter()
                .any(|n| n.role == Role::Dialog && n.label == "Data Analysis")
        );
        let listed: Vec<String> = (nodes.iter())
            .filter(|n| n.role == Role::ListBoxOption)
            // The ribbon's gallery of cell styles comes after it.
            .take(KINDS.len())
            .map(|n| n.label.to_string())
            .collect();
        assert_eq!(listed, KINDS.map(|k| k.name().to_owned()));
        // Descriptive Statistics is the sixth.
        press(vcx, "down down down down down enter");
        wb.read_with(vcx, |wb, _| {
            let Some(Form::Tool(d)) = &wb.forms.dialog else {
                panic!("closed");
            };
            assert_eq!(d.kind, Describe);
            assert_eq!(d.text(Field::Input), "$A$1:$B$6");
        });
        press(vcx, "alt-l alt-s enter");
        assert!(wb.read_with(vcx, |wb, _| wb.forms.dialog.is_none()));
        // On a sheet of its own, before the other.
        assert_eq!(value(&wb, vcx, "A1"), text("x"));
        assert_eq!(value(&wb, vcx, "C1"), text("y"));
        assert_eq!(value(&wb, vcx, "A3"), text("Mean"));
        assert_eq!(value(&wb, vcx, "B3"), Some(CellValue::Number(5.4)));
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.undo()));
        assert_eq!(value(&wb, vcx, "A3"), Some(CellValue::Number(5.)));
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.book.sheet_ids().len(), 1);
        });
    }

    #[gpui::test]
    fn every_tool_has_a_dialog_with_names_for_all_in_it(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        for kind in KINDS {
            show(&wb, vcx, kind, "$A$1:$A$6");
            let nodes = seen::last_frame();
            let has = |role: Role, label: &str| {
                assert!(
                    nodes.iter().any(|n| n.role == role && n.label == label),
                    "{}: {label}",
                    kind.name()
                );
            };
            has(Role::Dialog, kind.name());
            has(Role::RadioButton, "New Workbook");
            has(Role::TextInput, "Output Range");
            for &field in kind.ranges().iter().chain(kind.fields()) {
                let label = field.label().replace('&', "");
                has(Role::TextInput, label.trim_end_matches(':'));
            }
            for &check in kind.input_checks().iter().chain(kind.checks()) {
                has(Role::CheckBox, &kind.check_label(check).replace('&', ""));
            }
            // No two controls answer to one access key.
            let mut keys: Vec<String> = Vec::new();
            for node in nodes.iter().filter(|n| n.role != Role::Dialog) {
                if let Some(key) = node.shortcut.as_ref().map(ToString::to_string) {
                    assert!(!keys.contains(&key), "{}: {key} twice", kind.name());
                    keys.push(key);
                }
            }
            press(vcx, "escape");
            assert!(wb.read_with(vcx, |wb, _| wb.forms.dialog.is_none()));
        }
    }

    #[gpui::test]
    fn cells_pointed_at_go_into_the_box(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        show(&wb, vcx, Regression, "");
        wb.update_in(vcx, |wb, window, cx| {
            assert!(wb.tool_takes_cells());
            wb.point_tool(at("B1"), false, window, cx);
            wb.point_tool(at("B6"), true, window, cx);
        });
        edit(&wb, vcx, |d| {
            assert_eq!(d.text(Field::InputY), "$B$1:$B$6");
            d.enter(Field::InputX);
        });
        wb.update_in(vcx, |wb, window, cx| {
            wb.point_tool(at("A1"), false, window, cx);
            wb.point_tool(at("A6"), true, window, cx);
        });
        edit(&wb, vcx, |d| {
            d.checks[Check::Labels as usize] = true;
            d.checks[Check::LinePlots as usize] = true;
            d.enter(Field::OutRange);
        });
        wb.update_in(vcx, |wb, window, cx| {
            wb.point_tool(at("D1"), false, window, cx);
        });
        press(vcx, "enter");
        assert_eq!(error(&wb, vcx), None);
        assert_eq!(value(&wb, vcx, "D1"), text("SUMMARY OUTPUT"));
        assert_eq!(value(&wb, vcx, "D18"), text("x"));
        wb.read_with(vcx, |wb, _| {
            let charts = wb.state.book.drawings(wb.state.sheet()).count();
            assert_eq!(charts, 1);
        });
    }

    #[gpui::test]
    fn a_refusal_keeps_the_dialog_open(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        show(&wb, vcx, Correlation, "$A$1:$B$6");
        press(vcx, "enter");
        let why = "Input range contains non-numeric data.";
        assert_eq!(error(&wb, vcx).as_deref(), Some(why));
        edit(&wb, vcx, |d| {
            d.set(Field::Input, "nowhere at all");
        });
        press(vcx, "enter");
        assert_eq!(error(&wb, vcx).as_deref(), Some(BAD_RANGE));
        press(vcx, "escape");
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.book.sheet_ids().len(), 1);
        });
    }

    #[gpui::test]
    fn results_over_data_are_asked_about(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let ask = |wb: &Entity<Workbook>, vcx: &mut VisualTestContext| {
            show(wb, vcx, Rank, "$A$2:$A$6");
            edit(wb, vcx, |d| {
                d.enter(Field::OutRange);
                d.set(Field::OutRange, "$B$1");
            });
            press(vcx, "enter");
            assert!(vcx.has_pending_prompt());
        };
        ask(&wb, vcx);
        vcx.simulate_prompt_answer("Cancel");
        vcx.run_until_parked();
        assert_eq!(value(&wb, vcx, "B1"), text("y"));
        ask(&wb, vcx);
        vcx.simulate_prompt_answer("OK");
        vcx.run_until_parked();
        assert_eq!(value(&wb, vcx, "B1"), text("Point"));
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.undo()));
        assert_eq!(value(&wb, vcx, "B1"), text("y"));
    }

    #[gpui::test]
    fn random_numbers_fill_the_output_range(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        show(&wb, vcx, Random, "");
        edit(&wb, vcx, |d| {
            d.set(Field::Seed, "5");
            d.choose_distribution(2);
            d.set(Field::Param1, "0.5");
            d.enter(Field::OutRange);
            d.set(Field::OutRange, "D1:E3");
        });
        press(vcx, "enter");
        assert_eq!(error(&wb, vcx), None);
        for cell in ["D1", "E1", "D3", "E3"] {
            assert!(value(&wb, vcx, cell).is_some(), "{cell}");
        }
        assert_eq!(value(&wb, vcx, "D4"), None);
    }
}
