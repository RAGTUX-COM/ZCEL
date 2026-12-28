//! Conditional formatting in the grid: the Format menu's Conditional
//! Formatting commands, the bar under the formula bar that asks for a
//! highlighting rule's value and format, the New Formatting Rule dialog
//! (`rule_dialog.rs`), the panel listing a sheet's rules, and the data
//! bars and icons cells draw.

use std::borrow::Cow;

use gpui::{
    App, Context, Div, FocusHandle, Menu, MenuItem, MouseButton, MouseDownEvent, SharedString,
    Stateful, Window, actions, div, linear_color_stop, linear_gradient, prelude::*, px, rgb,
};
use zcel_core::{
    Border, BorderStyle, CellRef, CellStyle, CellValue, Color, Comparison, ConditionalRule,
    DataBar, DateSystem, IconSet, IconStyle, Rule, ScalePoint, StylePatch, TextBuffer, TextMatch,
    Threshold, TimePeriod,
};

mod graded;
mod rule_dialog;

use rule_dialog::{RuleDialog, RuleType, Style};

use super::a11y_shell::Press;
use super::controls::{self, Glyph};
use super::dialog_field::{glyph_button, row};
use super::document::Notice;
use super::styling::{color, styled_text};
use super::text_input::{Surface, TextTarget};
use super::{Cancel, Confirm, LINE_H, TabNext, TabPrev, Workbook, colors, dialog, widgets};
use crate::state::{BoxStyle, Writing};
use crate::workbook::tokens::TokenStyle;

actions!(
    zcel,
    [
        HighlightGreaterThan,
        HighlightLessThan,
        HighlightBetween,
        HighlightEqualTo,
        HighlightTextContains,
        HighlightDateOccurring,
        HighlightDuplicates,
        HighlightUnique,
        HighlightTopItems,
        HighlightTopPercent,
        HighlightBottomItems,
        HighlightBottomPercent,
        HighlightAboveAverage,
        HighlightBelowAverage,
        /// Opens the New Formatting Rule dialog; the More Rules of each
        /// list open it on that list's kind of rule.
        NewRule,
        MoreHighlightRules,
        MoreTopBottomRules,
        MoreDataBarRules,
        MoreColorScaleRules,
        MoreIconSetRules,
        ScaleGreenYellowRed,
        ScaleRedYellowGreen,
        ScaleGreenWhiteRed,
        ScaleRedWhiteGreen,
        ScaleBlueWhiteRed,
        ScaleWhiteRed,
        ScaleWhiteGreen,
        BarsBlue,
        BarsGreen,
        BarsRed,
        BarsOrange,
        IconsArrows,
        IconsTrafficLights,
        IconsSymbols,
        IconsFlags,
        IconsRatings,
        IconsQuarters,
        ClearRulesInSelection,
        ClearRulesOnSheet,
        ManageRules,
    ]
);

/// Height of the rule bar.
const ROW_H: f32 = 32.;
const FIELD_W: f32 = 160.;
/// Excel's manager is 850 wide with its frame; its list 173 high with
/// rows 30 high. Its columns are narrowed a little, as the box of Stop If
/// True carries its words here.
const PANEL_W: f32 = 850.;
const PANEL_CONTEXT: &str = "RulesManager";
const LIST_H: f32 = 173.;
const RULE_H: f32 = 30.;
const RULE_W: f32 = 240.;
const FORMAT_W: f32 = 200.;
const APPLIES_W: f32 = 240.;
const RULE_BUTTON_W: f32 = 107.;
const SHOW_W: f32 = 150.;
const FIELD_CONTEXT: &str = "RuleField";

/// The formats Excel offers for highlighting rules: name, fill, text
/// colour, and whether the fill is a border instead.
const PRESETS: [(&str, Option<u32>, Option<u32>); 7] = [
    (
        "Light red fill with dark red text",
        Some(0xFFC7CE),
        Some(0x9C0006),
    ),
    (
        "Yellow fill with dark yellow text",
        Some(0xFFEB9C),
        Some(0x9C5700),
    ),
    (
        "Green fill with dark green text",
        Some(0xC6EFCE),
        Some(0x006100),
    ),
    ("Light red fill", Some(0xFFC7CE), None),
    ("Red text", None, Some(0x9C0006)),
    ("Red border", None, None),
    ("Bold", None, None),
];

fn preset(index: usize) -> StylePatch {
    let (name, fill, text) = PRESETS[index % PRESETS.len()];
    let mut patch = StylePatch {
        fill: fill.map(|c| Some(Color::rgb(c))),
        font_color: text.map(|c| Some(Color::rgb(c))),
        ..StylePatch::default()
    };
    match name {
        "Red border" => {
            let red = Border {
                style: BorderStyle::Thin,
                color: Some(Color::rgb(0xFF0000)),
            };
            patch = StylePatch::borders(Some(red));
        }
        "Bold" => patch.bold = Some(true),
        _ => {}
    }
    patch
}

/// A rule waiting in the bar for its value and format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    Compare(Comparison),
    Text(TextMatch),
    Top { bottom: bool, percent: bool },
    Average { below: bool },
    Duplicates { unique: bool },
    Dates,
}

impl Pending {
    fn label(self) -> &'static str {
        match self {
            Self::Compare(Comparison::Greater) => "Format cells greater than",
            Self::Compare(Comparison::Less) => "Format cells less than",
            Self::Compare(Comparison::Between) => "Format cells between",
            Self::Compare(_) => "Format cells equal to",
            Self::Text(_) => "Format cells containing",
            Self::Top {
                bottom: false,
                percent: false,
            } => "Format the top items",
            Self::Top {
                bottom: false,
                percent: true,
            } => "Format the top percent",
            Self::Top {
                bottom: true,
                percent: false,
            } => "Format the bottom items",
            Self::Top { bottom: true, .. } => "Format the bottom percent",
            Self::Average { below: false } => "Format cells above average",
            Self::Average { below: true } => "Format cells below average",
            Self::Duplicates { unique: false } => "Format duplicate values",
            Self::Duplicates { unique: true } => "Format unique values",
            Self::Dates => "Format dates occurring",
        }
    }

    /// How many values the bar asks for.
    fn fields(self) -> usize {
        match self {
            Self::Compare(op) if op.is_range() => 2,
            Self::Compare(_) | Self::Text(_) | Self::Top { .. } => 1,
            Self::Average { .. } | Self::Duplicates { .. } | Self::Dates => 0,
        }
    }

    /// What the value field starts with.
    fn initial(self) -> &'static str {
        match self {
            Self::Top { .. } => "10",
            _ => "",
        }
    }

    /// The rule for the values typed, formulas as `writing` has them.
    fn rule(
        self,
        first: &str,
        second: &str,
        period: TimePeriod,
        writing: Writing,
        dates: DateSystem,
    ) -> Result<Rule, String> {
        let first = first.trim();
        Ok(match self {
            Self::Compare(op) => Rule::CellIs {
                op,
                value: comparand(first, writing, dates)?,
                second: op
                    .is_range()
                    .then(|| comparand(second.trim(), writing, dates))
                    .transpose()?,
            },
            Self::Text(op) => Rule::Text {
                op,
                text: first.to_owned(),
            },
            Self::Top { bottom, percent } => Rule::Top {
                bottom,
                percent,
                rank: first
                    .parse()
                    .ok()
                    .filter(|n| *n >= 1)
                    .ok_or("Type how many (a whole number from 1)")?,
            },
            Self::Average { below } => Rule::Average {
                below,
                or_equal: false,
                std_dev: 0,
            },
            Self::Duplicates { unique } => Rule::Duplicates { unique },
            Self::Dates => Rule::TimePeriod(period),
        })
    }
}

/// A value typed for a comparison, as a formula: `=…` is a formula,
/// numbers and booleans stand for themselves and anything else is text.
/// A formula is typed as `writing` has them, and a date is a serial in `dates`.
fn comparand(typed: &str, writing: Writing, dates: DateSystem) -> Result<String, String> {
    if typed.is_empty() {
        return Err("Type a value to compare with".into());
    }
    if let Some(f) = typed.strip_prefix('=') {
        return Ok(writing.typed(f.trim()));
    }
    let value = CellValue::parse_input_in(typed, dates).map(|(value, _)| value);
    Ok(match value {
        Some(CellValue::Number(n)) => zcel_core::format_general(n),
        Some(CellValue::Bool(b)) => if b { "TRUE" } else { "FALSE" }.to_owned(),
        _ => format!("\"{}\"", typed.replace('"', "\"\"")),
    })
}

/// Whether the Edit Formatting Rule dialog can show `rule`: every kind
/// but those a file held that zcel does not know.
fn editable(rule: &Rule) -> bool {
    !matches!(rule, Rule::Foreign { .. } | Rule::ForeignX14(_))
}

/// `rule` with its formulas as `writing` writes them, for the rules list.
fn localized(rule: &Rule, writing: Writing) -> Cow<'_, Rule> {
    if writing.is_plain() {
        return Cow::Borrowed(rule);
    }
    let local = |f: &str| writing.shown(f);
    Cow::Owned(match rule {
        Rule::CellIs { op, value, second } => Rule::CellIs {
            op: *op,
            value: local(value),
            second: second.as_deref().map(local),
        },
        Rule::Expression(f) => Rule::Expression(local(f)),
        _ => return Cow::Borrowed(rule),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Field {
    First,
    Second,
}

/// The rule bar, the New Formatting Rule dialog and the rules panel.
pub(super) struct ConditionalUi {
    pending: Option<Pending>,
    first: TextBuffer,
    second: TextBuffer,
    first_focus: FocusHandle,
    second_focus: FocusHandle,
    /// The format chosen: a preset by index, or `PRESETS.len()` for
    /// `custom_format`.
    preset: usize,
    custom_format: Option<StylePatch>,
    period: usize,
    stop_if_true: bool,
    /// The rules manager is open.
    panel: bool,
    /// The rule selected in it.
    selected: Option<usize>,
    panel_focus: FocusHandle,
    /// The New (or Edit) Formatting Rule dialog, open.
    dialog: Option<RuleDialog>,
    pub(super) dialog_focus: FocusHandle,
}

impl ConditionalUi {
    /// Whether the rules manager or the New Formatting Rule dialog is
    /// open over the grid.
    pub(super) fn is_modal(&self) -> bool {
        self.panel || self.dialog.is_some()
    }

    /// The text of the dialog's current field.
    pub(super) fn dialog_buffer(&mut self) -> Option<&mut TextBuffer> {
        self.dialog.as_mut()?.buffer()
    }

    pub(super) fn dialog_buffer_ref(&self) -> Option<&TextBuffer> {
        self.dialog.as_ref()?.buffer_ref()
    }

    pub(super) fn new(cx: &App) -> Self {
        Self {
            pending: None,
            first: TextBuffer::default(),
            second: TextBuffer::default(),
            first_focus: cx.focus_handle(),
            second_focus: cx.focus_handle(),
            preset: 0,
            custom_format: None,
            period: 1,
            stop_if_true: false,
            panel: false,
            selected: None,
            panel_focus: cx.focus_handle(),
            dialog: None,
            dialog_focus: cx.focus_handle(),
        }
    }

    /// The format the bar would give a rule.
    fn format(&self) -> StylePatch {
        match &self.custom_format {
            Some(custom) if self.preset == PRESETS.len() => *custom,
            _ => preset(self.preset),
        }
    }

    /// Height the rule bar takes from the grid.
    pub(super) fn height(&self) -> f32 {
        if self.pending.is_some() { ROW_H } else { 0. }
    }

    pub(super) fn buffer(&mut self, field: Field) -> &mut TextBuffer {
        match field {
            Field::First => &mut self.first,
            Field::Second => &mut self.second,
        }
    }

    pub(super) fn buffer_ref(&self, field: Field) -> &TextBuffer {
        match field {
            Field::First => &self.first,
            Field::Second => &self.second,
        }
    }

    pub(super) fn focus_handle(&self, field: Field) -> &FocusHandle {
        match field {
            Field::First => &self.first_focus,
            Field::Second => &self.second_focus,
        }
    }
}

/// A colour scale through `colors`, lowest first; three colours put the
/// middle one at the 50th percentile, as Excel's do.
fn scale(colors: &[u32]) -> Rule {
    let thresholds = match colors.len() {
        3 => vec![
            Threshold::min(),
            Threshold::percentile(50.),
            Threshold::max(),
        ],
        _ => vec![Threshold::min(), Threshold::max()],
    };
    Rule::ColorScale(
        thresholds
            .into_iter()
            .zip(colors)
            .map(|(threshold, c)| ScalePoint {
                threshold,
                color: Color::rgb(*c),
            })
            .collect(),
    )
}

/// The Conditional Formatting submenu of the Format menu.
pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::separator(),
        MenuItem::submenu(Menu {
            disabled: false,
            name: "Conditional Formatting".into(),
            items: vec![
                MenuItem::submenu(Menu {
                    disabled: false,
                    name: "Highlight Cells Rules".into(),
                    items: vec![
                        MenuItem::action("Greater Than…", HighlightGreaterThan),
                        MenuItem::action("Less Than…", HighlightLessThan),
                        MenuItem::action("Between…", HighlightBetween),
                        MenuItem::action("Equal To…", HighlightEqualTo),
                        MenuItem::action("Text That Contains…", HighlightTextContains),
                        MenuItem::action("A Date Occurring…", HighlightDateOccurring),
                        MenuItem::action("Duplicate Values…", HighlightDuplicates),
                        MenuItem::action("Unique Values…", HighlightUnique),
                        MenuItem::separator(),
                        MenuItem::action("More Rules…", MoreHighlightRules),
                    ],
                }),
                MenuItem::submenu(Menu {
                    disabled: false,
                    name: "Top/Bottom Rules".into(),
                    items: vec![
                        MenuItem::action("Top Items…", HighlightTopItems),
                        MenuItem::action("Top Percent…", HighlightTopPercent),
                        MenuItem::action("Bottom Items…", HighlightBottomItems),
                        MenuItem::action("Bottom Percent…", HighlightBottomPercent),
                        MenuItem::action("Above Average…", HighlightAboveAverage),
                        MenuItem::action("Below Average…", HighlightBelowAverage),
                        MenuItem::separator(),
                        MenuItem::action("More Rules…", MoreTopBottomRules),
                    ],
                }),
                MenuItem::submenu(Menu {
                    disabled: false,
                    name: "Color Scales".into(),
                    items: vec![
                        MenuItem::action("Green - Yellow - Red", ScaleGreenYellowRed),
                        MenuItem::action("Red - Yellow - Green", ScaleRedYellowGreen),
                        MenuItem::action("Green - White - Red", ScaleGreenWhiteRed),
                        MenuItem::action("Red - White - Green", ScaleRedWhiteGreen),
                        MenuItem::action("Blue - White - Red", ScaleBlueWhiteRed),
                        MenuItem::action("White - Red", ScaleWhiteRed),
                        MenuItem::action("White - Green", ScaleWhiteGreen),
                        MenuItem::separator(),
                        MenuItem::action("More Rules…", MoreColorScaleRules),
                    ],
                }),
                MenuItem::submenu(Menu {
                    disabled: false,
                    name: "Data Bars".into(),
                    items: vec![
                        MenuItem::action("Blue", BarsBlue),
                        MenuItem::action("Green", BarsGreen),
                        MenuItem::action("Red", BarsRed),
                        MenuItem::action("Orange", BarsOrange),
                        MenuItem::separator(),
                        MenuItem::action("More Rules…", MoreDataBarRules),
                    ],
                }),
                MenuItem::submenu(Menu {
                    disabled: false,
                    name: "Icon Sets".into(),
                    items: vec![
                        MenuItem::action("3 Arrows", IconsArrows),
                        MenuItem::action("3 Traffic Lights", IconsTrafficLights),
                        MenuItem::action("3 Symbols", IconsSymbols),
                        MenuItem::action("3 Flags", IconsFlags),
                        MenuItem::action("4 Ratings", IconsRatings),
                        MenuItem::action("5 Quarters", IconsQuarters),
                        MenuItem::separator(),
                        MenuItem::action("More Rules…", MoreIconSetRules),
                    ],
                }),
                MenuItem::separator(),
                MenuItem::action("New Rule…", NewRule),
                MenuItem::action("Manage Rules…", ManageRules),
                MenuItem::separator(),
                MenuItem::action("Clear Rules from Selected Cells", ClearRulesInSelection),
                MenuItem::action("Clear Rules from Entire Sheet", ClearRulesOnSheet),
            ],
        }),
    ]
}

/// The icon a cell draws for icon `index` (lowest first) of `style`: a
/// glyph and its colour (see [`IconStyle::glyph`]).
fn icon_glyph(style: IconStyle, index: usize) -> (&'static str, u32) {
    style.glyph(index)
}

impl Workbook {
    /// The data bar and icon a cell draws for its conditional formats, and
    /// whether its value is hidden.
    pub(super) fn conditional_extras(&self, cell: CellRef) -> (Vec<Div>, bool) {
        let Some(look) = self.state.conditional_look(cell) else {
            return (Vec::new(), false);
        };
        let width = self.state.col_width(cell.col);
        let height = self.state.row_height(cell.row);
        let mut extras = Vec::new();
        let rtl = self.state.right_to_left();
        if let Some(bar) = look.bar.map(|bar| bar.on_sheet(rtl)) {
            // The bar's area, inset from the cell's edges and gridlines.
            let across = (width - 4.).max(0.);
            if bar.length() > 0. {
                let fill = if bar.gradient {
                    let (base, tip) = (color(bar.color), color(bar.tip_color()));
                    let angle = if bar.leftward { 270. } else { 90. };
                    linear_gradient(
                        angle,
                        linear_color_stop(base, 0.),
                        linear_color_stop(tip, 1.),
                    )
                } else {
                    color(bar.color).into()
                };
                extras.push(
                    div()
                        .absolute()
                        .left(px(2. + across * bar.start))
                        .top(px(2.))
                        .h(px((height - 5.).max(1.)))
                        .w(px(across * bar.length()))
                        .bg(fill)
                        .when_some(bar.border, |d, b| d.border_1().border_color(color(b))),
                );
            }
            if let Some((axis, axis_color)) = bar.axis {
                extras.push(
                    div()
                        .absolute()
                        .left(px(2. + across * axis))
                        .top_0()
                        .h(px((height - 1.).max(1.)))
                        .w(px(1.))
                        .border_l_1()
                        .border_dashed()
                        .border_color(color(axis_color)),
                );
            }
        }
        if let Some(icon) = look.icon {
            let (glyph, c) = icon_glyph(icon.style, icon.index);
            extras.push(
                div()
                    .absolute()
                    .left(px(3.))
                    .top_0()
                    .h(px(height - 1.))
                    .flex()
                    .items_center()
                    .text_color(rgb(c))
                    .child(glyph),
            );
        }
        (extras, look.hide_value)
    }

    /// The Conditional Formatting commands, which work wherever the focus is.
    pub(super) fn conditional_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        macro_rules! ask {
            ($root:expr, { $($action:ty => $pending:expr),* $(,)? }) => {
                $root$(.on_action(cx.listener(|this, _: &$action, window, cx| {
                    this.open_rule_bar($pending, window, cx)
                })))*
            };
        }
        macro_rules! apply {
            ($root:expr, { $($action:ty => $rule:expr),* $(,)? }) => {
                $root$(.on_action(cx.listener(|this, _: &$action, _, cx| {
                    this.add_rule($rule, StylePatch::default(), false, cx)
                })))*
            };
        }
        let root = ask!(root, {
            HighlightGreaterThan => Pending::Compare(Comparison::Greater),
            HighlightLessThan => Pending::Compare(Comparison::Less),
            HighlightBetween => Pending::Compare(Comparison::Between),
            HighlightEqualTo => Pending::Compare(Comparison::Equal),
            HighlightTextContains => Pending::Text(TextMatch::Contains),
            HighlightDateOccurring => Pending::Dates,
            HighlightDuplicates => Pending::Duplicates { unique: false },
            HighlightUnique => Pending::Duplicates { unique: true },
            HighlightTopItems => Pending::Top { bottom: false, percent: false },
            HighlightTopPercent => Pending::Top { bottom: false, percent: true },
            HighlightBottomItems => Pending::Top { bottom: true, percent: false },
            HighlightBottomPercent => Pending::Top { bottom: true, percent: true },
            HighlightAboveAverage => Pending::Average { below: false },
            HighlightBelowAverage => Pending::Average { below: true },
        });
        let root = apply!(root, {
            ScaleGreenYellowRed => scale(&[0xF8696B, 0xFFEB84, 0x63BE7B]),
            ScaleRedYellowGreen => scale(&[0x63BE7B, 0xFFEB84, 0xF8696B]),
            ScaleGreenWhiteRed => scale(&[0xF8696B, 0xFCFCFF, 0x63BE7B]),
            ScaleRedWhiteGreen => scale(&[0x63BE7B, 0xFCFCFF, 0xF8696B]),
            ScaleBlueWhiteRed => scale(&[0xF8696B, 0xFCFCFF, 0x5A8AC6]),
            ScaleWhiteRed => scale(&[0xFCFCFF, 0xF8696B]),
            ScaleWhiteGreen => scale(&[0xFCFCFF, 0x63BE7B]),
            BarsBlue => Rule::DataBar(DataBar::excel(Color::rgb(0x638EC6))),
            BarsGreen => Rule::DataBar(DataBar::excel(Color::rgb(0x63C384))),
            BarsRed => Rule::DataBar(DataBar::excel(Color::rgb(0xFF555A))),
            BarsOrange => Rule::DataBar(DataBar::excel(Color::rgb(0xFFB628))),
            IconsArrows => Rule::IconSet(IconSet::new(IconStyle::Arrows3)),
            IconsTrafficLights => Rule::IconSet(IconSet::new(IconStyle::TrafficLights3)),
            IconsSymbols => Rule::IconSet(IconSet::new(IconStyle::Symbols3)),
            IconsFlags => Rule::IconSet(IconSet::new(IconStyle::Flags3)),
            IconsRatings => Rule::IconSet(IconSet::new(IconStyle::Rating4)),
            IconsQuarters => Rule::IconSet(IconSet::new(IconStyle::Quarters5)),
        });
        root.on_action(cx.listener(|this, _: &ClearRulesInSelection, _, cx| {
            this.clear_rules(false, cx);
        }))
        .on_action(cx.listener(|this, _: &ClearRulesOnSheet, _, cx| this.clear_rules(true, cx)))
        .on_action(cx.listener(|this, _: &ManageRules, window, cx| {
            if !this.is_modal() && this.state.commit() {
                this.conditional.panel = true;
                this.conditional.selected =
                    (!this.state.conditional_rules().is_empty()).then_some(0);
                window.focus(&this.conditional.panel_focus, cx);
            }
            cx.notify();
        }))
        .on_action(cx.listener(|this, _: &NewRule, window, cx| {
            this.new_rule_dialog(RuleType::Values, Style::TwoColor, window, cx);
        }))
        .on_action(cx.listener(|this, _: &MoreHighlightRules, window, cx| {
            this.new_rule_dialog(RuleType::Contain, Style::TwoColor, window, cx);
        }))
        .on_action(cx.listener(|this, _: &MoreTopBottomRules, window, cx| {
            this.new_rule_dialog(RuleType::Ranked, Style::TwoColor, window, cx);
        }))
        .on_action(cx.listener(|this, _: &MoreDataBarRules, window, cx| {
            this.new_rule_dialog(RuleType::Values, Style::DataBar, window, cx);
        }))
        .on_action(cx.listener(|this, _: &MoreColorScaleRules, window, cx| {
            this.new_rule_dialog(RuleType::Values, Style::TwoColor, window, cx);
        }))
        .on_action(cx.listener(|this, _: &MoreIconSetRules, window, cx| {
            this.new_rule_dialog(RuleType::Values, Style::IconSets, window, cx);
        }))
    }

    fn add_rule(&mut self, rule: Rule, format: StylePatch, stop: bool, cx: &mut Context<Self>) {
        let mut result = Ok(());
        self.update(cx, |s| result = s.add_conditional_rule(rule, format, stop));
        if let Err(e) = result {
            self.notice = Some(Notice::error(e));
        }
    }

    fn clear_rules(&mut self, whole_sheet: bool, cx: &mut Context<Self>) {
        let mut cleared = false;
        self.update(cx, |s| cleared = s.clear_conditional_rules(whole_sheet));
        if !cleared {
            self.notice = Some(Notice::info(if whole_sheet {
                "This sheet has no conditional formatting"
            } else {
                "The selection has no conditional formatting"
            }));
        }
    }

    fn open_rule_bar(&mut self, pending: Pending, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        let ui = &mut self.conditional;
        ui.pending = Some(pending);
        ui.first = TextBuffer::new(pending.initial());
        ui.second = TextBuffer::default();
        ui.stop_if_true = false;
        if ui.preset == PRESETS.len() && ui.custom_format.is_none() {
            ui.preset = 0;
        }
        if pending.fields() > 0 {
            window.focus(&ui.first_focus, cx);
        } else {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// Format… on the bar: builds the rule's format in the Format Cells
    /// dialog, starting from the format chosen so far.
    fn choose_rule_format(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let initial = self.conditional.format();
        self.open_format_for_rule(&initial, window, cx);
    }

    /// The format the Format Cells dialog built for the rule: the New
    /// Formatting Rule dialog's when that is open, or else the bar's.
    pub(super) fn take_conditional_format(
        &mut self,
        format: StylePatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.conditional.dialog.is_some() {
            self.rule_format_done(Some(format), window, cx);
            return;
        }
        let ui = &mut self.conditional;
        ui.custom_format = Some(format);
        ui.preset = PRESETS.len();
        if ui.pending.is_some_and(|p| p.fields() > 0) {
            window.focus(&ui.first_focus, cx);
        } else {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn close_rule_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.conditional.pending = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The cell the formulas of a new rule are written for: the top-left
    /// one of what is selected.
    fn new_rule_anchor(&self) -> CellRef {
        ConditionalRule::new(
            self.state.areas(),
            Rule::Blanks { not: false },
            StylePatch::default(),
        )
        .anchor()
    }

    /// How the formulas of the rule written for `anchor` are shown and
    /// typed.
    fn rule_writing(&self, anchor: CellRef) -> Writing {
        self.state.writing_at(anchor)
    }

    /// Adds the rule the bar describes to the selection.
    fn apply_rule_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ui = &self.conditional;
        let Some(pending) = ui.pending else {
            return;
        };
        let period = TimePeriod::ALL[ui.period % TimePeriod::ALL.len()].0;
        let writing = self.rule_writing(self.new_rule_anchor());
        let dates = self.state.book.date_system();
        let rule = match pending.rule(ui.first.text(), ui.second.text(), period, writing, dates) {
            Ok(rule) => rule,
            Err(e) => {
                self.notice = Some(Notice::error(e));
                cx.notify();
                return;
            }
        };
        let (format, stop) = (ui.format(), ui.stop_if_true);
        let mut result = Ok(());
        self.update(cx, |s| result = s.add_conditional_rule(rule, format, stop));
        match result {
            Ok(()) => self.close_rule_bar(window, cx),
            Err(e) => {
                self.notice = Some(Notice::error(e));
                cx.notify();
            }
        }
    }

    // ---- Rendering -------------------------------------------------------

    pub(super) fn render_rule_bar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let pending = self.conditional.pending?;
        let mut row = div()
            .h(px(ROW_H))
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .bg(colors::bg4())
            .border_b_1()
            .border_color(colors::stroke1())
            .child(
                div()
                    .pr_1()
                    .text_color(colors::fg3())
                    .whitespace_nowrap()
                    .child(pending.label()),
            );
        if pending.fields() > 0 {
            row = row.child(self.render_rule_field(Field::First, FIELD_W, window, cx));
        }
        if pending.fields() > 1 {
            row = row
                .child(div().px_1().text_color(colors::fg3()).child("and"))
                .child(self.render_rule_field(Field::Second, FIELD_W, window, cx));
        }
        if pending == Pending::Dates {
            let (_, name) = TimePeriod::ALL[self.conditional.period % TimePeriod::ALL.len()];
            row = row.child(self.bar_button(name, cx, |this, _, cx| {
                this.conditional.period = (this.conditional.period + 1) % TimePeriod::ALL.len();
                cx.notify();
            }));
        }
        let format = self.conditional.format();
        let custom = self.conditional.preset == PRESETS.len();
        let mut sample = CellStyle::default();
        format.apply(&mut sample);
        let swatch = styled_text(div(), &sample)
            .px_2()
            .py_0p5()
            .radius_medium()
            .border_1()
            .border_color(
                sample
                    .borders
                    .top
                    .and_then(|b| b.color)
                    .map_or(colors::stroke_control(), color),
            )
            .bg(sample.fill.map_or(colors::bg1(), color))
            .type_body()
            .whitespace_nowrap()
            .child(if custom {
                "Custom format"
            } else {
                PRESETS[self.conditional.preset % PRESETS.len()].0
            })
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    // Cycle the presets, and the custom format when there is one.
                    let n = PRESETS.len() + usize::from(this.conditional.custom_format.is_some());
                    this.conditional.preset = (this.conditional.preset + 1) % n;
                    cx.notify();
                }),
            );
        let stop = self.conditional.stop_if_true;
        Some(
            row.child(div().px_1().text_color(colors::fg3()).child("with"))
                .child(swatch)
                .child(
                    self.bar_button("Stop if true", cx, |this, _, cx| {
                        this.conditional.stop_if_true ^= true;
                        cx.notify();
                    })
                    .when(stop, |d| {
                        d.bg(colors::bg1_selected())
                            .border_color(colors::stroke_accessible())
                            .text_color(colors::brand_fg())
                    }),
                )
                .child(self.bar_button("Format\u{2026}", cx, Self::choose_rule_format))
                .child(div().flex_1())
                .child(self.bar_button("Add Rule", cx, Self::apply_rule_bar))
                .child(self.bar_button("\u{d7}", cx, Self::close_rule_bar)),
        )
    }

    /// A clickable label. Clicks keep the focus where it is.
    fn bar_button(
        &self,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Div {
        div()
            .px_2()
            .py_0p5()
            .radius_medium()
            .border_1()
            .border_color(colors::stroke_control())
            .bg(colors::bg1())
            .whitespace_nowrap()
            .type_body()
            .child(label.into())
            .cursor_pointer()
            .hover(|d| d.bg(colors::bg1_hover()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    on_click(this, window, cx);
                }),
            )
    }

    fn render_rule_field(
        &self,
        field: Field,
        width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let focus = self.conditional.focus_handle(field).clone();
        let focused = focus.is_focused(window);
        let buffer = self.conditional.buffer_ref(field);
        let content = if focused {
            self.text_view(
                Surface::Field(TextTarget::Conditional(field)),
                LINE_H,
                window,
                cx,
            )
        } else {
            div()
                .whitespace_nowrap()
                .child(SharedString::from(buffer.text().to_owned()))
        };
        let el = div()
            .key_context(FIELD_CONTEXT)
            .track_focus(&focus)
            .w(px(width))
            .h(px(ROW_H - 8.))
            .px_1()
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(colors::bg1())
            .border_1()
            .border_color(if focused {
                colors::stroke_focus()
            } else {
                colors::stroke_control()
            })
            .cursor_text()
            .child(content)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.apply_rule_bar(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_rule_bar(window, cx)))
            .on_action(
                cx.listener(|this, _: &TabNext, window, cx| this.switch_rule_field(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &TabPrev, window, cx| this.switch_rule_field(window, cx)),
            );
        let takes_cells = matches!(self.conditional.pending, Some(Pending::Compare(_)));
        if focused && takes_cells {
            super::dialog::offer(super::range_pick::Offer {
                target: TextTarget::Conditional(field),
                name: "Rule value".into(),
                style: BoxStyle {
                    from: Some(self.new_rule_anchor()),
                    ..BoxStyle::FORMULA
                },
                dialog: None,
            });
        }
        let el = super::range_pick::keys(el, true, cx);
        let el = super::dialog::field(
            el,
            match field {
                Field::First => "Value",
                Field::Second => "Second value",
            },
            buffer.text(),
            false,
            false,
            cx,
            // A bar's fields have GPUI's focus themselves.
            move |this, window, cx| window.focus(this.conditional.focus_handle(field), cx),
        );
        self.text_field(el, TextTarget::Conditional(field), cx)
    }

    fn switch_rule_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.conditional.pending.is_some_and(|p| p.fields() > 1) {
            let to = if self.conditional.first_focus.is_focused(window) {
                Field::Second
            } else {
                Field::First
            };
            window.focus(self.conditional.focus_handle(to), cx);
            cx.notify();
        }
    }

    /// A small picture of what a rule does.
    fn rule_swatch(rule: &ConditionalRule) -> Div {
        let swatch = div()
            .w(px(96.))
            .h(px(18.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .border_1()
            .border_color(colors::stroke1())
            .type_body();
        match &rule.rule {
            Rule::ColorScale(points) => swatch.children(
                points
                    .iter()
                    .map(|p| div().flex_1().h_full().bg(color(p.color))),
            ),
            Rule::DataBar(bar) => swatch.justify_start().child(
                div()
                    .w(px(60.))
                    .h(px(12.))
                    .ml_0p5()
                    .bg(color(bar.color))
                    .opacity(0.8),
            ),
            Rule::IconSet(set) => swatch.gap_1().children((0..set.style.count()).map(|i| {
                let (glyph, c) = icon_glyph(set.style, i);
                div().text_color(rgb(c)).child(glyph)
            })),
            _ => {
                let mut style = CellStyle::default();
                rule.format.apply(&mut style);
                styled_text(swatch, &style)
                    .when_some(style.fill, |d, fill| d.bg(color(fill)))
                    .when_some(style.borders.top, |d, b| {
                        d.border_color(b.color.map_or(colors::auto_border(), color))
                    })
                    .child("AaBbCcYyZz")
            }
        }
    }

    fn close_rules_manager(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.conditional.panel = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Excel's Conditional Formatting Rules Manager: the sheet's rules in
    /// the order they apply, with the buttons that make, edit, copy,
    /// delete and move a rule over the list, and OK, Close and Apply
    /// under it. It is not drawn while the New Formatting Rule dialog is
    /// open over it, and comes back when that closes.
    pub(super) fn render_rules_panel(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !self.conditional.panel || self.conditional.dialog.is_some() {
            return None;
        }
        let rules = self.state.conditional_rules();
        let count = rules.len();
        let selected = self.conditional.selected.filter(|i| *i < count);
        let cell = |width: f32| div().w(px(width)).flex_none().overflow_hidden();
        // zcel lists the rules of the sheet shown, Excel's This Worksheet.
        let show = row()
            .child(widgets::disabled_label("&Show formatting rules for:"))
            .child(widgets::disabled_combo(
                "Show formatting rules for",
                "This Worksheet",
                SHOW_W,
            ));
        // The list is made first, so that the keys start in it; the
        // buttons that act on its selection stand over it.
        let header = div()
            .flex()
            .flex_none()
            .px_1()
            .h(px(controls::LIST_ROW_H + 3.))
            .items_center()
            .border_b_1()
            .border_color(colors::stroke1())
            .child(cell(RULE_W).child("Rule (applied in order shown)"))
            .child(cell(FORMAT_W).child("Format"))
            .child(cell(APPLIES_W).child("Applies to"))
            .child("Stop If True");
        let list = widgets::list_box("Rules", LIST_H);
        let mut rows: Vec<Stateful<Div>> = Vec::with_capacity(count);
        for (i, rule) in rules.iter().enumerate() {
            let text = localized(&rule.rule, self.rule_writing(rule.anchor())).to_string();
            let name = format!("{text}, {}", rule.ranges_text());
            let on = selected == Some(i);
            let option = dialog::option(div(), i, name, on, on, cx, move |this, _, cx| {
                this.conditional.selected = Some(i);
                cx.notify();
            });
            // A rule that sets no format (a scale, a bar, icons) cannot
            // stop the ones after it: Excel greys its box.
            let stop = if rule.rule.has_format() {
                dialog::checkbox("Stop If True", rule.stop_if_true, cx, move |this, _, cx| {
                    this.apply(cx, |s| s.toggle_stop_if_true(i));
                })
            } else {
                dialog::disabled_checkbox("Stop If True", false)
            };
            rows.push(
                controls::list_row(option, on, false)
                    .h(px(RULE_H))
                    .cursor_pointer()
                    .child(
                        cell(RULE_W)
                            .whitespace_nowrap()
                            .child(SharedString::from(text)),
                    )
                    .child(cell(FORMAT_W).child(Self::rule_swatch(rule)))
                    .child(
                        cell(APPLIES_W)
                            .whitespace_nowrap()
                            .child(SharedString::from(rule.ranges_text())),
                    )
                    .child(div().id(("rule-stop", i)).child(stop))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.conditional.selected = Some(i);
                            if event.click_count >= 2 {
                                this.edit_rule_dialog(i, window, cx);
                            }
                            cx.notify();
                        }),
                    ),
            );
        }
        let list = list.child(header).children(rows);
        let chosen = selected.map(|i| (i, editable(&rules[i].rule)));
        let new = dialog::button("&New Rule\u{2026}", cx, |this, window, cx| {
            this.new_rule_dialog(RuleType::Values, Style::TwoColor, window, cx);
        });
        let edit = match chosen {
            Some((i, true)) => dialog::button("&Edit Rule\u{2026}", cx, move |this, window, cx| {
                this.edit_rule_dialog(i, window, cx);
            }),
            _ => dialog::disabled_button("&Edit Rule\u{2026}"),
        };
        let delete = match chosen {
            Some((i, _)) => dialog::button("&Delete Rule", cx, move |this, _, cx| {
                this.apply(cx, |s| s.remove_conditional_rule(i));
                let left = this.state.conditional_rules().len();
                this.conditional.selected = (left > 0).then(|| i.min(left - 1));
            }),
            None => dialog::disabled_button("&Delete Rule"),
        };
        // The copy goes in over the rule copied, and is the one selected.
        let duplicate = match chosen {
            Some((i, _)) => dialog::button("Dupli&cate Rule", cx, move |this, _, cx| {
                this.apply(cx, |s| s.duplicate_conditional_rule(i));
            }),
            None => dialog::disabled_button("Dupli&cate Rule"),
        };
        let mover = |up: bool| -> Option<Press> {
            let (i, _) = chosen?;
            let can = if up { i > 0 } else { i + 1 < count };
            can.then(|| -> Press {
                std::rc::Rc::new(
                    move |this: &mut Workbook, _: &mut Window, cx: &mut Context<Workbook>| {
                        this.apply(cx, |s| s.move_conditional_rule(i, up));
                        this.conditional.selected = Some(if up { i - 1 } else { i + 1 });
                    },
                )
            })
        };
        let bar = row()
            .mt_1()
            .gap(px(controls::BUTTON_GAP - 2.))
            .children([new, edit, delete, duplicate].map(|b| b.min_w(px(RULE_BUTTON_W))))
            .child(glyph_button("Move Up", Glyph::ChevronUp, cx, mover(true)))
            .child(glyph_button(
                "Move Down",
                Glyph::ChevronDown,
                cx,
                mover(false),
            ));
        let empty = (count == 0).then(|| {
            div()
                .p_3()
                .text_color(colors::fg3())
                .child("This sheet has no conditional formatting rules.")
        });
        // Each change is made as it is asked for, a step of Undo each:
        // OK and Close both close, and nothing waits for Apply.
        let buttons = dialog::buttons([
            dialog::default_button("OK", cx, Self::close_rules_manager),
            dialog::button("Close", cx, Self::close_rules_manager),
            dialog::disabled_button("&Apply"),
        ]);
        let panel = dialog::panel(
            "Conditional Formatting Rules Manager",
            PANEL_W,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .key_context(PANEL_CONTEXT)
        .track_focus(&self.conditional.panel_focus)
        .child(show.mt_1())
        .child(bar)
        .child(div().mt_1().child(list.children(empty)))
        .child(buttons)
        .on_action(cx.listener(|this, _: &Confirm, window, cx| {
            this.close_rules_manager(window, cx);
        }))
        .on_action(cx.listener(|this, _: &Cancel, window, cx| {
            this.close_rules_manager(window, cx);
        }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(panel),
        )
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::formula::FormulaLocale;

    use super::*;

    const EN: Writing = Writing::a1(FormulaLocale::EnUs);
    const D: DateSystem = DateSystem::From1900;

    #[test]
    fn typed_values_become_formulas() {
        assert_eq!(comparand("100", EN, D).unwrap(), "100");
        assert_eq!(comparand("1,000", EN, D).unwrap(), "1000");
        assert_eq!(comparand("3/4/2024", EN, D).unwrap(), "45355");
        let from_1904 = comparand("3/4/2024", EN, DateSystem::From1904);
        assert_eq!(from_1904.unwrap(), "43893");
        assert_eq!(comparand("=$B$1*2", EN, D).unwrap(), "$B$1*2");
        assert_eq!(comparand("true", EN, D).unwrap(), "TRUE");
        assert_eq!(
            comparand("say \"hi\"", EN, D).unwrap(),
            "\"say \"\"hi\"\"\""
        );
        assert!(comparand("", EN, D).is_err());
    }

    #[test]
    fn pending_rules_build_from_the_bar() {
        let today = TimePeriod::Today;
        let between = Pending::Compare(Comparison::Between);
        assert_eq!(
            between.rule("1", "abc", today, EN, D).unwrap(),
            Rule::CellIs {
                op: Comparison::Between,
                value: "1".into(),
                second: Some("\"abc\"".into()),
            }
        );
        assert!(between.rule("1", "", today, EN, D).is_err());
        let top = Pending::Top {
            bottom: true,
            percent: true,
        };
        assert_eq!(
            top.rule("15", "", today, EN, D).unwrap(),
            Rule::Top {
                bottom: true,
                percent: true,
                rank: 15
            }
        );
        assert!(top.rule("0", "", today, EN, D).is_err());
        assert_eq!(
            Pending::Dates
                .rule("", "", TimePeriod::LastWeek, EN, D)
                .unwrap(),
            Rule::TimePeriod(TimePeriod::LastWeek)
        );
        for p in [between, top, Pending::Dates] {
            assert!(!p.label().is_empty());
        }
    }

    #[test]
    fn rules_are_shown_and_typed_in_the_formula_language() {
        let de = Writing::a1(FormulaLocale::DeDe);
        assert_eq!(comparand("=SUMME(A1;2,5)", de, D).unwrap(), "SUM(A1,2.5)");
        let rule = Rule::Expression("IF(A1>0.5,TRUE,FALSE)".into());
        assert_eq!(
            localized(&rule, de).to_string(),
            "Formula: =WENN(A1>0,5;WAHR;FALSCH)"
        );
        let cell_is = Rule::CellIs {
            op: Comparison::Between,
            value: "MAX(1.5,A1)".into(),
            second: Some("\"a,b\"".into()),
        };
        assert!(matches!(localized(&cell_is, EN), Cow::Borrowed(_)));
    }

    #[test]
    fn presets_and_icons() {
        assert_eq!(
            preset(0).fill,
            Some(Some(Color::rgb(0xFFC7CE))),
            "Excel's light red"
        );
        assert!(preset(5).top.is_some() && preset(5).fill.is_none());
        assert_eq!(preset(6).bold, Some(true));
        for (style, _) in IconStyle::ALL {
            for i in 0..style.count() {
                assert!(!icon_glyph(style, i).0.is_empty());
            }
        }
        let Rule::ColorScale(points) = scale(&[1, 2, 3]) else {
            panic!();
        };
        assert_eq!(points[1].threshold, Threshold::percentile(50.));
    }

    #[gpui::test]
    fn the_rules_manager_is_excels_dialog(cx: &mut gpui::TestAppContext) {
        use gpui::accesskit::{Role, Toggled};

        use crate::workbook::a11y_shell::{Access, seen};
        use crate::workbook::key_bindings;

        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) =
            cx.add_window_view(|_, cx| Workbook::new(zcel_core::Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            wb.add_rule(Rule::Duplicates { unique: false }, preset(0), false, cx);
            wb.add_rule(scale(&[1, 2, 3]), StylePatch::default(), false, cx);
        });
        vcx.run_until_parked();
        assert_eq!(
            wb.read_with(vcx, |wb, _| wb.state.conditional_rules().len()),
            2
        );
        vcx.dispatch_action(ManageRules);
        vcx.run_until_parked();
        let of = |role: Role, name: &str| -> Access {
            seen::last_frame()
                .into_iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        assert!(
            seen::last_frame().iter().any(
                |a| a.role == Role::Dialog && a.label == "Conditional Formatting Rules Manager"
            )
        );
        of(Role::ListBox, "Rules");
        assert!(of(Role::ComboBox, "Show formatting rules for").disabled);
        for name in ["Apply", "Move Up"] {
            assert!(of(Role::Button, name).disabled, "{name}");
        }
        for name in ["New Rule\u{2026}", "Edit Rule\u{2026}", "Duplicate Rule"] {
            assert!(!of(Role::Button, name).disabled, "{name}");
        }
        assert_eq!(
            of(Role::Button, "Delete Rule").shortcut.as_deref(),
            Some("Alt+D")
        );
        of(Role::Button, "OK");
        of(Role::Button, "Close");
        // The first rule is selected; Move Down puts it second, and the
        // selection goes with it, so Move Up wakes.
        let first = wb.read_with(vcx, |wb, _| wb.state.conditional_rules()[0].rule.clone());
        wb.update(vcx, |wb, cx| {
            assert_eq!(wb.conditional.selected, Some(0));
            wb.apply(cx, |s| s.move_conditional_rule(0, false));
            wb.conditional.selected = Some(1);
        });
        vcx.run_until_parked();
        assert!(!of(Role::Button, "Move Up").disabled);
        assert!(of(Role::Button, "Move Down").disabled);
        assert_eq!(
            wb.read_with(vcx, |wb, _| wb.state.conditional_rules()[1].rule.clone()),
            first
        );
        // Stop If True is a box in each row a format rule has.
        assert!(seen::last_frame().iter().any(|a| a.role == Role::CheckBox
            && a.label == "Stop If True"
            && !a.disabled
            && a.toggled == Some(Toggled::False)));
        // Alt+D deletes the selected rule; Escape closes.
        vcx.simulate_keystrokes("alt-d");
        vcx.run_until_parked();
        assert_eq!(
            wb.read_with(vcx, |wb, _| wb.state.conditional_rules().len()),
            1
        );
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(!wb.read_with(vcx, |wb, _| wb.conditional.is_modal()));
    }
}
