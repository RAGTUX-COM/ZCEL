//! Colour scales, data bars and icon sets in the rule bar: the options of
//! Excel's Edit Formatting Rule dialog for each (the scale's points, the
//! bar's ends, fill, border, negative bars, axis and direction, the icon
//! set's style, order, thresholds and icons), set on a copy of the rule
//! while its threshold values are typed in the bar's fields.

use gpui::{
    Context, Div, MouseButton, MouseDownEvent, SharedString, Stateful, Window, div, prelude::*, px,
    rgb,
};
use zcel_core::formula::FormulaLocale;
use zcel_core::{
    BarAxis, BarDirection, CellValue, Color, DataBar, IconSet, IconStyle, Rule, ScalePoint,
    StylePatch, Threshold, ThresholdKind,
};

use super::{Field, ROW_H, Workbook, icon_glyph};
use crate::workbook::document::Notice;
use crate::workbook::format_cells::{BASES, STANDARD};
use crate::workbook::styling::color;
use crate::workbook::tokens::TokenStyle;
use crate::workbook::{colors, dialog};

/// How many threshold values the bar can ask for: an icon set's five.
pub(super) const VALUES: usize = 5;
const VALUE_W: f32 = 96.;
const SWATCH: f32 = 16.;

/// The colours the picker offers: the palette's base and standard colours
/// and those of Excel's conditional formatting presets.
const PICKS: [u32; 31] = [
    BASES[0],
    BASES[1],
    BASES[2],
    BASES[3],
    BASES[4],
    BASES[5],
    BASES[6],
    BASES[7],
    BASES[8],
    BASES[9],
    STANDARD[0],
    STANDARD[1],
    STANDARD[2],
    STANDARD[3],
    STANDARD[4],
    STANDARD[5],
    STANDARD[6],
    STANDARD[7],
    STANDARD[8],
    STANDARD[9],
    0x638EC6,
    0x63C384,
    0xFF555A,
    0xFFB628,
    0x008AEF,
    0xD6007B,
    0xF8696B,
    0xFFEB84,
    0x63BE7B,
    0x5A8AC6,
    0xFCFCFF,
];

/// What the picker under the bar is choosing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Slot {
    /// A colour scale's point, lowest first.
    Point(usize),
    BarFill,
    BarBorder,
    NegativeFill,
    NegativeBorder,
    Axis,
    /// The icon of an icon set's threshold, lowest first.
    Icon(usize),
}

/// A scale, bar or icon set being edited in the bar: the rule with every
/// option chosen so far (threshold values as they were until Save reads
/// the fields) and the picker that is open, if any.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Graded {
    pub(super) rule: Rule,
    pub(super) slot: Option<Slot>,
}

impl Graded {
    /// The bar's view of a scale, bar or icon set; `None` for other rules.
    pub(super) fn of(rule: &Rule) -> Option<Self> {
        matches!(
            rule,
            Rule::ColorScale(_) | Rule::DataBar(_) | Rule::IconSet(_)
        )
        .then(|| Self {
            rule: rule.clone(),
            slot: None,
        })
    }

    pub(super) fn label(&self) -> &'static str {
        match &self.rule {
            Rule::ColorScale(_) => "Format cells by a colour scale",
            Rule::DataBar(_) => "Format cells with a data bar",
            _ => "Format cells with icons",
        }
    }

    /// The thresholds the fields hold, by field: a scale's points, a bar's
    /// two ends, and an icon set's thresholds past the first (whose value
    /// is not used).
    fn thresholds(&self) -> Vec<(usize, &Threshold)> {
        match &self.rule {
            Rule::ColorScale(points) => points.iter().map(|p| &p.threshold).enumerate().collect(),
            Rule::DataBar(bar) => vec![(0, &bar.min), (1, &bar.max)],
            Rule::IconSet(set) => set
                .thresholds
                .iter()
                .map(|t| &t.threshold)
                .enumerate()
                .skip(1)
                .collect(),
            _ => Vec::new(),
        }
    }

    fn threshold_mut(&mut self, field: usize) -> Option<&mut Threshold> {
        match &mut self.rule {
            Rule::ColorScale(points) => points.get_mut(field).map(|p| &mut p.threshold),
            Rule::DataBar(bar) => match field {
                0 => Some(&mut bar.min),
                1 => Some(&mut bar.max),
                _ => None,
            },
            Rule::IconSet(set) if field > 0 => {
                set.thresholds.get_mut(field).map(|t| &mut t.threshold)
            }
            _ => None,
        }
    }

    /// The threshold of a field, if the rule has one there.
    pub(super) fn threshold(&self, field: usize) -> Option<&Threshold> {
        self.thresholds()
            .into_iter()
            .find(|(f, _)| *f == field)
            .map(|(_, t)| t)
    }

    /// The fields' texts for the rule's threshold values, formulas in
    /// `locale`.
    pub(super) fn texts(&self, locale: FormulaLocale) -> [String; VALUES] {
        let mut out: [String; VALUES] = Default::default();
        for (field, t) in self.thresholds() {
            out[field] = value_text(t, locale);
        }
        out
    }

    /// The fields that take a value, in order, for Tab.
    pub(super) fn typed_fields(&self) -> Vec<usize> {
        self.thresholds()
            .into_iter()
            .filter(|(_, t)| t.kind.has_value())
            .map(|(f, _)| f)
            .collect()
    }

    /// The kinds a field's threshold can be, as Excel's dialog lists them.
    fn kinds(&self, field: usize) -> &'static [ThresholdKind] {
        use ThresholdKind::*;
        let last = self.thresholds().last().map_or(0, |(f, _)| *f);
        match &self.rule {
            Rule::ColorScale(_) if field == 0 => &[Min, Number, Percent, Formula, Percentile],
            Rule::ColorScale(_) if field == last => &[Max, Number, Percent, Formula, Percentile],
            Rule::DataBar(_) if field == 0 => &[AutoMin, Min, Number, Percent, Formula, Percentile],
            Rule::DataBar(_) => &[AutoMax, Max, Number, Percent, Formula, Percentile],
            _ => &[Number, Percent, Formula, Percentile],
        }
    }

    /// Moves a field's threshold to the next kind Excel offers. Returns the
    /// text the field should start from when the kind newly takes a value
    /// and the field has none (`typed`).
    pub(super) fn cycle_kind(&mut self, field: usize, typed: &str) -> Option<String> {
        let kinds = self.kinds(field);
        let last = self.thresholds().last().map_or(0, |(f, _)| *f);
        let t = self.threshold_mut(field)?;
        let at = kinds
            .iter()
            .position(|k| *k == t.kind)
            .unwrap_or(kinds.len() - 1);
        let next = kinds[(at + 1) % kinds.len()];
        let had_value = t.kind.has_value();
        t.kind = next;
        if !next.has_value() {
            t.value.clear();
            return None;
        }
        if had_value && !typed.trim().is_empty() {
            return None;
        }
        Some(
            match next {
                ThresholdKind::Formula => "=",
                ThresholdKind::Percent | ThresholdKind::Percentile if field == 0 => "0",
                ThresholdKind::Percent | ThresholdKind::Percentile if field == last => "100",
                ThresholdKind::Percent | ThresholdKind::Percentile => "50",
                _ => "0",
            }
            .to_owned(),
        )
    }

    /// The rule with the values typed in the fields (`texts`, by field,
    /// formulas in `locale`), or why they will not do.
    pub(super) fn build(&self, texts: &[&str], locale: FormulaLocale) -> Result<Rule, String> {
        let mut out = self.clone();
        let fields: Vec<usize> = self.thresholds().iter().map(|(f, _)| *f).collect();
        for field in fields {
            let text = texts.get(field).copied().unwrap_or_default().trim();
            let Some(t) = out.threshold_mut(field) else {
                continue;
            };
            if !t.kind.has_value() {
                continue;
            }
            t.value = threshold_value(t.kind, text, locale)?;
        }
        Ok(out.rule)
    }

    /// 2 or 3 points of a colour scale: a third goes in the middle at the
    /// 50th percentile in Excel's yellow, as Excel's dialog puts it.
    pub(super) fn set_points(&mut self, n: usize) {
        if let Rule::ColorScale(points) = &mut self.rule {
            match (points.len(), n) {
                (2, 3) => points.insert(
                    1,
                    ScalePoint {
                        threshold: Threshold::percentile(50.),
                        color: Color::rgb(0xFFEB84),
                    },
                ),
                (3, 2) => {
                    points.remove(1);
                }
                _ => {}
            }
        }
        self.slot = None;
    }

    pub(super) fn bar_mut(&mut self) -> Option<&mut DataBar> {
        match &mut self.rule {
            Rule::DataBar(bar) => Some(bar),
            _ => None,
        }
    }

    /// A solid border in the bar's colour, or none; with none, negative
    /// bars have no border of their own either.
    pub(super) fn toggle_border(&mut self) {
        if let Some(b) = self.bar_mut() {
            b.border_color = match b.border_color {
                Some(_) => None,
                None => Some(b.color),
            };
            b.negative_border_color = None;
        }
        self.slot = None;
    }

    /// Negative bars filled like positive ones, or in red, Excel's own.
    pub(super) fn toggle_negative_fill(&mut self) {
        if let Some(b) = self.bar_mut() {
            b.negative_color = match b.negative_color {
                Some(_) => None,
                None => Some(Color::rgb(0xFF0000)),
            };
        }
        self.slot = None;
    }

    /// Negative bars bordered like positive ones, or in red.
    pub(super) fn toggle_negative_border(&mut self) {
        if let Some(b) = self.bar_mut() {
            b.negative_border_color = match b.negative_border_color {
                Some(_) => None,
                None => Some(Color::rgb(0xFF0000)),
            };
        }
        self.slot = None;
    }

    /// The axis where the numbers put it, in the middle, or none.
    pub(super) fn next_axis(&mut self) {
        if let Some(b) = self.bar_mut() {
            b.axis = match b.axis {
                BarAxis::Automatic => BarAxis::Midpoint,
                BarAxis::Midpoint => BarAxis::None,
                BarAxis::None => BarAxis::Automatic,
            };
        }
        self.slot = None;
    }

    /// Bars growing as the sheet reads, left to right, or right to left.
    pub(super) fn next_direction(&mut self) {
        if let Some(b) = self.bar_mut() {
            let all = BarDirection::ALL;
            let at = all.iter().position(|(d, _)| *d == b.direction).unwrap_or(0);
            b.direction = all[(at + 1) % all.len()].0;
        }
    }

    pub(super) fn icons_mut(&mut self) -> Option<&mut IconSet> {
        match &mut self.rule {
            Rule::IconSet(set) => Some(set),
            _ => None,
        }
    }

    /// The colour a slot holds (`None` for an icon, or "same as positive").
    pub(super) fn color(&self, slot: Slot) -> Option<Color> {
        match (&self.rule, slot) {
            (Rule::ColorScale(points), Slot::Point(i)) => points.get(i).map(|p| p.color),
            (Rule::DataBar(bar), Slot::BarFill) => Some(bar.color),
            (Rule::DataBar(bar), Slot::BarBorder) => bar.border_color,
            (Rule::DataBar(bar), Slot::NegativeFill) => bar.negative_color,
            (Rule::DataBar(bar), Slot::NegativeBorder) => bar.negative_border_color,
            (Rule::DataBar(bar), Slot::Axis) => Some(bar.axis_color.unwrap_or(Color::rgb(0))),
            _ => None,
        }
    }

    pub(super) fn set_color(&mut self, slot: Slot, c: Color) {
        match (&mut self.rule, slot) {
            (Rule::ColorScale(points), Slot::Point(i)) => {
                if let Some(p) = points.get_mut(i) {
                    p.color = c;
                }
            }
            (Rule::DataBar(bar), Slot::BarFill) => bar.color = c,
            (Rule::DataBar(bar), Slot::BarBorder) => bar.border_color = Some(c),
            (Rule::DataBar(bar), Slot::NegativeFill) => bar.negative_color = Some(c),
            (Rule::DataBar(bar), Slot::NegativeBorder) => bar.negative_border_color = Some(c),
            (Rule::DataBar(bar), Slot::Axis) => bar.axis_color = Some(c),
            _ => {}
        }
        self.slot = None;
    }

    /// Changes an icon set's style, keeping its thresholds when the new
    /// style has as many icons, and dropping icons picked one by one.
    pub(super) fn set_style(&mut self, style: IconStyle) {
        if let Some(set) = self.icons_mut() {
            let mut next = IconSet::new(style);
            if set.thresholds.len() == next.thresholds.len() {
                next.thresholds = std::mem::take(&mut set.thresholds);
            }
            next.reverse = set.reverse;
            next.show_value = set.show_value;
            *set = next;
        }
        self.slot = None;
    }

    /// The icon shown beside threshold `row` (lowest first), as it is
    /// drawn: reversed sets give the lowest numbers the last icon.
    pub(super) fn icon_of_row(&self, row: usize) -> Option<(IconStyle, usize)> {
        let Rule::IconSet(set) = &self.rule else {
            return None;
        };
        let n = set.thresholds.len();
        set.icon(if set.reverse { n - 1 - row } else { row })
    }

    /// Gives threshold `row` its own icon (or none), making the set a
    /// custom one as Excel does.
    pub(super) fn set_icon(&mut self, row: usize, icon: Option<(IconStyle, u8)>) {
        if let Some(set) = self.icons_mut() {
            let n = set.thresholds.len();
            let style = set.style;
            let custom = set
                .custom
                .get_or_insert_with(|| (0..n).map(|i| Some((style, i as u8))).collect());
            let at = if set.reverse { n - 1 - row } else { row };
            if let Some(slot) = custom.get_mut(at) {
                *slot = icon;
            }
            // Picked back to the style's own icons, it is not custom.
            if custom
                .iter()
                .enumerate()
                .all(|(i, c)| *c == Some((style, i as u8)))
            {
                set.custom = None;
            }
        }
        self.slot = None;
    }

    /// How many rows the bar takes for the rule.
    pub(super) fn rows(&self) -> usize {
        let body = match &self.rule {
            Rule::ColorScale(points) => points.len(),
            Rule::DataBar(_) => 2,
            Rule::IconSet(set) => set.thresholds.len(),
            _ => 0,
        };
        1 + body + usize::from(self.slot.is_some())
    }
}

/// How the bar names a threshold kind.
fn kind_label(kind: ThresholdKind) -> &'static str {
    match kind {
        ThresholdKind::Min => "Lowest value",
        ThresholdKind::Max => "Highest value",
        ThresholdKind::AutoMin | ThresholdKind::AutoMax => "Automatic",
        ThresholdKind::Number => "Number",
        ThresholdKind::Percent => "Percent",
        ThresholdKind::Percentile => "Percentile",
        ThresholdKind::Formula => "Formula",
    }
}

/// A threshold's value as its field shows it: a number as it is, anything
/// else as a formula in `locale`.
fn value_text(t: &Threshold, locale: FormulaLocale) -> String {
    if !t.kind.has_value() {
        return String::new();
    }
    match CellValue::parse_input(&t.value) {
        Some(CellValue::Number(_)) => t.value.clone(),
        _ if t.value.is_empty() => String::new(),
        _ => format!("={}", locale.localize(&t.value)),
    }
}

/// The value typed for a threshold of `kind`, as the rule keeps it: a
/// number, or with `=` a formula, which a formula threshold also takes
/// without one. Percents and percentiles run from 0 to 100.
fn threshold_value(
    kind: ThresholdKind,
    typed: &str,
    locale: FormulaLocale,
) -> Result<String, String> {
    let what = kind_label(kind).to_lowercase();
    if typed.is_empty() || typed == "=" {
        return Err(format!("Type a {what} for each threshold"));
    }
    if let Some(f) = typed.strip_prefix('=') {
        return Ok(locale.delocalize(f.trim()).into_owned());
    }
    match CellValue::parse_input(typed) {
        Some(CellValue::Number(n)) => {
            let percentage = matches!(kind, ThresholdKind::Percent | ThresholdKind::Percentile);
            if percentage && !(0. ..=100.).contains(&n) {
                return Err(format!("A {what} runs from 0 to 100"));
            }
            Ok(zcel_core::format_general(n))
        }
        _ if kind == ThresholdKind::Formula => Ok(locale.delocalize(typed).into_owned()),
        _ => Err(format!(
            "Type a number, or a formula starting with =, for each {what}"
        )),
    }
}

/// The icons Excel's custom icon list offers: each icon of every style
/// once.
fn every_icon() -> Vec<(IconStyle, u8)> {
    let mut out: Vec<(IconStyle, u8)> = Vec::new();
    for (style, _) in IconStyle::ALL {
        for i in 0..style.count() {
            let glyph = icon_glyph(style, i);
            if !out
                .iter()
                .any(|(s, j)| icon_glyph(*s, usize::from(*j)) == glyph)
            {
                out.push((style, i as u8));
            }
        }
    }
    out
}

/// How the bar names an icon style.
fn style_label(style: IconStyle) -> String {
    let glyphs: String = (0..style.count())
        .rev()
        .map(|i| icon_glyph(style, i).0)
        .collect();
    format!("{} {glyphs}", style.name())
}

impl Workbook {
    /// Opens the bar on a scale, bar or icon set: the rule at `editing`,
    /// with its options and values, so Save changes it in place.
    pub(super) fn open_graded(
        &mut self,
        graded: Graded,
        editing: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let texts = graded.texts(self.state.formula_locale());
        let ui = &mut self.conditional;
        for (buffer, text) in ui.values.iter_mut().zip(texts) {
            *buffer = zcel_core::TextBuffer::new(text);
        }
        ui.pending = None;
        ui.graded = Some(graded);
        ui.editing = editing;
        ui.panel = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Saves the scale, bar or icon set the bar describes.
    pub(super) fn apply_graded(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ui = &self.conditional;
        let Some(graded) = &ui.graded else {
            return;
        };
        let texts: Vec<&str> = ui.values.iter().map(|b| b.text()).collect();
        let rule = match graded.build(&texts, self.state.formula_locale()) {
            Ok(rule) => rule,
            Err(e) => {
                self.notice = Some(Notice::error(e));
                cx.notify();
                return;
            }
        };
        let editing = ui.editing;
        let mut result = Ok(());
        self.update(cx, |s| {
            result = match editing {
                Some(index) => {
                    s.replace_conditional_rule(index, rule, StylePatch::default(), false)
                }
                None => s.add_conditional_rule(rule, StylePatch::default(), false),
            };
        });
        match result {
            Ok(()) => self.close_rule_bar(window, cx),
            Err(e) => {
                self.notice = Some(Notice::error(e));
                cx.notify();
            }
        }
    }

    fn graded_mut(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Graded)) {
        if let Some(g) = &mut self.conditional.graded {
            f(g);
        }
        cx.notify();
    }

    /// The bar's rows for a scale, bar or icon set.
    pub(super) fn render_graded_bar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let graded = self.conditional.graded.clone()?;
        let row = || div().h(px(ROW_H)).flex().items_center().gap_1().px_2();
        let muted = |text: &'static str| {
            div()
                .px_1()
                .text_color(colors::fg3())
                .whitespace_nowrap()
                .child(text)
        };
        let mut head = row().child(
            div()
                .pr_1()
                .text_color(colors::fg3())
                .whitespace_nowrap()
                .child(graded.label()),
        );
        let mut body: Vec<Div> = Vec::new();
        match &graded.rule {
            Rule::ColorScale(points) => {
                let n = points.len();
                for (label, size) in [("2-Color Scale", 2), ("3-Color Scale", 3)] {
                    head = head.child(
                        dialog::choice(label, n == size, cx, move |this, _, cx| {
                            this.graded_mut(cx, |g| g.set_points(size));
                        })
                        .type_body(),
                    );
                }
                for i in 0..n {
                    let name = match i {
                        0 => "Minimum",
                        i if i + 1 == n => "Maximum",
                        _ => "Midpoint",
                    };
                    body.push(
                        row()
                            .child(div().w(px(70.)).text_color(colors::fg3()).child(name))
                            .child(self.kind_button(&graded, i, cx))
                            .child(self.value_field(&graded, i, window, cx))
                            .child(muted("Color"))
                            .child(self.color_swatch(&graded, Slot::Point(i), cx)),
                    );
                }
            }
            Rule::DataBar(bar) => {
                head = head
                    .child(muted("Minimum"))
                    .child(self.kind_button(&graded, 0, cx))
                    .child(self.value_field(&graded, 0, window, cx))
                    .child(muted("Maximum"))
                    .child(self.kind_button(&graded, 1, cx))
                    .child(self.value_field(&graded, 1, window, cx));
                let gradient = bar.gradient;
                let border = bar.border_color.is_some();
                let direction = bar.direction;
                let show = bar.show_value;
                body.push(
                    row()
                        .child(muted("Fill"))
                        .child(self.cycle_button(
                            if gradient { "Gradient" } else { "Solid" },
                            cx,
                            |g| {
                                if let Some(b) = g.bar_mut() {
                                    b.gradient ^= true;
                                }
                            },
                        ))
                        .child(self.color_swatch(&graded, Slot::BarFill, cx))
                        .child(muted("Border"))
                        .child(self.cycle_button(
                            if border { "Solid border" } else { "No border" },
                            cx,
                            Graded::toggle_border,
                        ))
                        .when(border, |d| {
                            d.child(self.color_swatch(&graded, Slot::BarBorder, cx))
                        })
                        .child(muted("Direction"))
                        .child(self.cycle_button(
                            match direction {
                                BarDirection::Context => "Context",
                                BarDirection::LeftToRight => "Left-to-right",
                                BarDirection::RightToLeft => "Right-to-left",
                            },
                            cx,
                            Graded::next_direction,
                        ))
                        .child(self.toggle_button("Show bar only", !show, cx, |g| {
                            if let Some(b) = g.bar_mut() {
                                b.show_value ^= true;
                            }
                        })),
                );
                let same_fill = bar.negative_color.is_none();
                let same_border = bar.negative_border_color.is_none();
                let axis = bar.axis;
                body.push(
                    row()
                        .child(muted("Negative fill"))
                        .child(self.toggle_button(
                            "Same as positive",
                            same_fill,
                            cx,
                            Graded::toggle_negative_fill,
                        ))
                        .when(!same_fill, |d| {
                            d.child(self.color_swatch(&graded, Slot::NegativeFill, cx))
                        })
                        .when(border, |d| {
                            d.child(muted("border"))
                                .child(self.toggle_button(
                                    "Same as positive",
                                    same_border,
                                    cx,
                                    Graded::toggle_negative_border,
                                ))
                                .when(!same_border, |d| {
                                    d.child(self.color_swatch(&graded, Slot::NegativeBorder, cx))
                                })
                        })
                        .child(muted("Axis"))
                        .child(self.cycle_button(
                            match axis {
                                BarAxis::Automatic => "Automatic",
                                BarAxis::Midpoint => "Cell midpoint",
                                BarAxis::None => "None",
                            },
                            cx,
                            Graded::next_axis,
                        ))
                        .when(axis != BarAxis::None, |d| {
                            d.child(self.color_swatch(&graded, Slot::Axis, cx))
                        }),
                );
            }
            Rule::IconSet(set) => {
                let style = set.style;
                head = head
                    .child(self.cycle_button(style_label(style), cx, move |g| {
                        let all = IconStyle::ALL;
                        let at = all.iter().position(|(s, _)| *s == style).unwrap_or(0);
                        g.set_style(all[(at + 1) % all.len()].0);
                    }))
                    .child(
                        self.toggle_button("Reverse Icon Order", set.reverse, cx, |g| {
                            if let Some(s) = g.icons_mut() {
                                s.reverse ^= true;
                            }
                        }),
                    )
                    .child(
                        self.toggle_button("Show Icon Only", !set.show_value, cx, |g| {
                            if let Some(s) = g.icons_mut() {
                                s.show_value ^= true;
                            }
                        }),
                    );
                // Highest icon first, as Excel's dialog lists them.
                for i in (0..set.thresholds.len()).rev() {
                    let mut line = row().child(self.icon_button(&graded, i, cx));
                    if i == 0 {
                        line = line.child(muted("otherwise"));
                    } else {
                        let inclusive = set.thresholds[i].inclusive;
                        line = line
                            .child(muted("when value is"))
                            .child(self.cycle_button(
                                if inclusive { ">=" } else { ">" },
                                cx,
                                move |g| {
                                    if let Some(s) = g.icons_mut() {
                                        s.thresholds[i].inclusive ^= true;
                                    }
                                },
                            ))
                            .child(self.value_field(&graded, i, window, cx))
                            .child(self.kind_button(&graded, i, cx));
                    }
                    body.push(line);
                }
            }
            _ => {}
        }
        head = head
            .child(div().flex_1())
            .child(self.bar_button(
                if self.conditional.editing.is_some() {
                    "Save"
                } else {
                    "Add Rule"
                },
                cx,
                Self::apply_graded,
            ))
            .child(self.bar_button("\u{d7}", cx, Self::close_rule_bar));
        let picker = graded.slot.map(|slot| match slot {
            Slot::Icon(i) => self.icon_picker(i, cx),
            slot => self.color_picker(&graded, slot, cx),
        });
        Some(
            div()
                .flex()
                .flex_col()
                .bg(colors::bg4())
                .border_b_1()
                .border_color(colors::stroke1())
                .type_body()
                .child(head)
                .children(body)
                .children(picker),
        )
    }

    /// A button showing a choice; a click moves to the next.
    fn cycle_button(
        &self,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
        change: impl Fn(&mut Graded) + 'static,
    ) -> Div {
        self.bar_button(label, cx, move |this, _, cx| this.graded_mut(cx, &change))
    }

    /// A button that is on or off.
    #[track_caller]
    fn toggle_button(
        &self,
        label: &'static str,
        on: bool,
        cx: &mut Context<Self>,
        change: impl Fn(&mut Graded) + 'static,
    ) -> Stateful<Div> {
        dialog::choice(label, on, cx, move |this, _, cx| {
            this.graded_mut(cx, &change)
        })
    }

    /// The kind of a field's threshold; a click moves to the next kind.
    fn kind_button(&self, graded: &Graded, field: usize, cx: &mut Context<Self>) -> Div {
        let kind = graded
            .threshold(field)
            .map_or(ThresholdKind::Number, |t| t.kind);
        self.bar_button(kind_label(kind), cx, move |this, window, cx| {
            let typed = this.conditional.values[field].text().to_owned();
            let mut start = None;
            if let Some(g) = &mut this.conditional.graded {
                start = g.cycle_kind(field, &typed);
            }
            if let Some(text) = start {
                this.conditional.values[field] = zcel_core::TextBuffer::new(text);
            }
            let typed_kind = this
                .conditional
                .graded
                .as_ref()
                .and_then(|g| g.threshold(field))
                .is_some_and(|t| t.kind.has_value());
            if typed_kind {
                window.focus(this.conditional.focus_handle(Field::Value(field)), cx);
            }
            cx.notify();
        })
    }

    /// The value field of a threshold, or a blank of its width when its
    /// kind takes no value.
    fn value_field(
        &self,
        graded: &Graded,
        field: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        if graded.threshold(field).is_some_and(|t| t.kind.has_value()) {
            div().child(self.render_rule_field(Field::Value(field), VALUE_W, window, cx))
        } else {
            div().w(px(VALUE_W))
        }
    }

    /// A swatch of a slot's colour; a click opens the picker for it.
    fn color_swatch(&self, graded: &Graded, slot: Slot, cx: &mut Context<Self>) -> Div {
        let c = graded.color(slot).unwrap_or(Color::rgb(0xFFFFFF));
        let open = graded.slot == Some(slot);
        div()
            .size(px(SWATCH))
            .flex_none()
            .radius_medium()
            .bg(color(c))
            .border_2()
            .border_color(if open {
                colors::stroke_focus()
            } else {
                colors::stroke_control()
            })
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.graded_mut(cx, |g| {
                        g.slot = if g.slot == Some(slot) {
                            None
                        } else {
                            Some(slot)
                        }
                    });
                }),
            )
    }

    /// The icon beside a threshold; a click opens the icon list for it.
    fn icon_button(&self, graded: &Graded, row: usize, cx: &mut Context<Self>) -> Div {
        let open = graded.slot == Some(Slot::Icon(row));
        let icon = graded.icon_of_row(row);
        div()
            .w(px(28.))
            .h(px(ROW_H - 8.))
            .flex()
            .items_center()
            .justify_center()
            .radius_medium()
            .border_1()
            .border_color(if open {
                colors::stroke_focus()
            } else {
                colors::stroke_control()
            })
            .bg(colors::bg1())
            .cursor_pointer()
            .child(match icon {
                Some((style, i)) => {
                    let (glyph, c) = icon_glyph(style, i);
                    div().text_color(rgb(c)).child(glyph)
                }
                None => div().text_color(colors::fg3()).child("\u{2205}"),
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.graded_mut(cx, |g| {
                        g.slot = if g.slot == Some(Slot::Icon(row)) {
                            None
                        } else {
                            Some(Slot::Icon(row))
                        }
                    });
                }),
            )
    }

    /// The colours a slot can take, in a row under the bar.
    fn color_picker(&self, graded: &Graded, slot: Slot, cx: &mut Context<Self>) -> Div {
        let current = graded.color(slot).map(Color::to_rgb);
        div()
            .h(px(ROW_H))
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .children(PICKS.map(|c| {
                div()
                    .size(px(SWATCH))
                    .flex_none()
                    .radius_medium()
                    .bg(rgb(c))
                    .border_2()
                    .border_color(if current == Some(c) {
                        colors::stroke_focus()
                    } else {
                        colors::stroke_control()
                    })
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.graded_mut(cx, |g| g.set_color(slot, Color::rgb(c)));
                        }),
                    )
            }))
    }

    /// Every icon, and none, for a threshold of an icon set.
    fn icon_picker(&self, row: usize, cx: &mut Context<Self>) -> Div {
        let pick = |label: Div, icon: Option<(IconStyle, u8)>, cx: &mut Context<Self>| {
            div()
                .w(px(20.))
                .flex()
                .justify_center()
                .radius_medium()
                .cursor_pointer()
                .hover(|d| d.bg(colors::bg1_hover()))
                .child(label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.graded_mut(cx, |g| g.set_icon(row, icon));
                    }),
                )
        };
        let mut out = div()
            .h(px(ROW_H))
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .child(pick(
                div().text_color(colors::fg3()).child("\u{2205}"),
                None,
                cx,
            ));
        for (style, i) in every_icon() {
            let (glyph, c) = icon_glyph(style, usize::from(i));
            out = out.child(pick(
                div().text_color(rgb(c)).child(glyph),
                Some((style, i)),
                cx,
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: FormulaLocale = FormulaLocale::EnUs;

    fn texts(g: &Graded) -> Vec<String> {
        g.texts(EN).to_vec()
    }

    fn build(g: &Graded, texts: &[&str]) -> Result<Rule, String> {
        g.build(texts, EN)
    }

    #[test]
    fn a_three_colour_scale_shows_its_points_and_takes_typed_values() {
        let rule = Rule::ColorScale(vec![
            ScalePoint {
                threshold: Threshold::min(),
                color: Color::rgb(0xF8696B),
            },
            ScalePoint {
                threshold: Threshold::new(ThresholdKind::Formula, "$N$2"),
                color: Color::rgb(0xFFEB84),
            },
            ScalePoint {
                threshold: Threshold::percentile(95.),
                color: Color::rgb(0x63BE7B),
            },
        ]);
        let mut g = Graded::of(&rule).unwrap();
        assert_eq!(texts(&g)[..3], ["", "=$N$2", "95"]);
        assert_eq!(g.typed_fields(), [1, 2]);
        assert_eq!(build(&g, &["", "=$N$2", "95"]).unwrap(), rule);
        // The lowest value becomes a number, which starts at 0.
        assert_eq!(g.cycle_kind(0, ""), Some("0".to_owned()));
        assert_eq!(g.threshold(0).unwrap().kind, ThresholdKind::Number);
        let Rule::ColorScale(points) = build(&g, &["-10", "=$N$2", "95"]).unwrap() else {
            panic!()
        };
        assert_eq!(
            points[0].threshold,
            Threshold::new(ThresholdKind::Number, "-10")
        );
        assert!(
            build(&g, &["-10", "=$N$2", "120"]).is_err(),
            "a percentile past 100"
        );
        assert!(build(&g, &["", "=$N$2", "95"]).is_err(), "no number");
        assert!(build(&g, &["abc", "=$N$2", "95"]).is_err(), "not a number");
        // Two colours drop the midpoint; three put it back at the 50th
        // percentile in Excel's yellow.
        g.set_points(2);
        assert_eq!(g.thresholds().len(), 2);
        g.set_points(3);
        assert_eq!(g.threshold(1), Some(&Threshold::percentile(50.)));
        assert_eq!(g.color(Slot::Point(1)), Some(Color::rgb(0xFFEB84)));
        g.set_color(Slot::Point(2), Color::rgb(0x5A8AC6));
        assert_eq!(g.color(Slot::Point(2)), Some(Color::rgb(0x5A8AC6)));
    }

    #[test]
    fn the_middle_point_of_a_scale_has_no_lowest_or_highest_kind() {
        let mut g = Graded::of(&Rule::ColorScale(vec![
            ScalePoint {
                threshold: Threshold::min(),
                color: Color::rgb(0),
            },
            ScalePoint {
                threshold: Threshold::percentile(50.),
                color: Color::rgb(0),
            },
            ScalePoint {
                threshold: Threshold::max(),
                color: Color::rgb(0),
            },
        ]))
        .unwrap();
        let mut seen = Vec::new();
        for _ in 0..4 {
            g.cycle_kind(1, "50");
            seen.push(g.threshold(1).unwrap().kind);
        }
        assert_eq!(
            seen,
            [
                ThresholdKind::Number,
                ThresholdKind::Percent,
                ThresholdKind::Formula,
                ThresholdKind::Percentile
            ]
        );
        // The maximum's kinds go from the highest value round.
        g.cycle_kind(2, "");
        assert_eq!(g.threshold(2).unwrap().kind, ThresholdKind::Number);
        g.cycle_kind(2, "0");
        assert_eq!(
            g.cycle_kind(2, ""),
            Some("=".to_owned()),
            "a formula starts with ="
        );
    }

    #[test]
    fn a_data_bar_offers_automatic_ends_and_keeps_every_option_set() {
        let mut g = Graded::of(&Rule::DataBar(DataBar::excel(Color::rgb(0x638EC6)))).unwrap();
        assert_eq!(texts(&g)[..2], ["", ""]);
        assert!(g.typed_fields().is_empty());
        // Automatic, then lowest, then a number.
        g.cycle_kind(0, "");
        assert_eq!(g.threshold(0).unwrap().kind, ThresholdKind::Min);
        assert_eq!(g.cycle_kind(0, ""), Some("0".to_owned()));
        // The maximum as a percent starts at 100.
        g.cycle_kind(1, "");
        g.cycle_kind(1, "");
        assert_eq!(g.cycle_kind(1, ""), Some("100".to_owned()));
        let bar = g.bar_mut().unwrap();
        bar.gradient = false;
        bar.axis = BarAxis::Midpoint;
        bar.direction = BarDirection::RightToLeft;
        bar.show_value = false;
        g.set_color(Slot::NegativeFill, Color::rgb(0x7030A0));
        g.set_color(Slot::Axis, Color::rgb(0x00B050));
        let Rule::DataBar(bar) = build(&g, &["-30", "80"]).unwrap() else {
            panic!()
        };
        assert_eq!(bar.min, Threshold::new(ThresholdKind::Number, "-30"));
        assert_eq!(bar.max, Threshold::new(ThresholdKind::Percent, "80"));
        assert_eq!(
            (bar.gradient, bar.axis, bar.direction, bar.show_value),
            (false, BarAxis::Midpoint, BarDirection::RightToLeft, false)
        );
        assert_eq!(bar.negative_color, Some(Color::rgb(0x7030A0)));
        assert_eq!(bar.axis_color, Some(Color::rgb(0x00B050)));
        assert_eq!(g.rows(), 3);
        g.slot = Some(Slot::BarFill);
        assert_eq!(g.rows(), 4, "the picker takes a row");
    }

    fn excel_oracle(file: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zcel_io/tests/fixtures/excel-oracle")
            .join(file)
    }

    /// The rule Excel wrote on `col` of `cf-options.xlsx`, where
    /// `make-cond-formats.ps1` set it through Excel's object model.
    fn excels_rule(col: &str) -> Rule {
        let book = zcel_io::load(&excel_oracle("cf-options.xlsx"))
            .unwrap()
            .book;
        let ranges = format!("{col}1:{col}7");
        book.conditional_rules(book.first_sheet())
            .iter()
            .find(|r| r.ranges_text() == ranges)
            .unwrap()
            .rule
            .clone()
    }

    /// The menu's bar edited in the bar as Excel's dialog was used for
    /// `cf-options.xlsx`'s columns C and E is the bar Excel wrote.
    #[test]
    fn a_bar_edited_as_in_excels_dialog_is_the_bar_excel_wrote() {
        let menu = Rule::DataBar(DataBar::excel(Color::rgb(0x638EC6)));
        // C: a number and a percent, no border, purple negative bars and
        // a green axis in the middle.
        let mut g = Graded::of(&menu).unwrap();
        g.cycle_kind(0, "");
        g.cycle_kind(0, "");
        g.cycle_kind(1, "");
        g.cycle_kind(1, "");
        g.cycle_kind(1, "");
        g.toggle_border();
        g.set_color(Slot::NegativeFill, Color::rgb(0x7030A0));
        g.next_axis();
        g.set_color(Slot::Axis, Color::rgb(0x00B050));
        assert_eq!(build(&g, &["-30", "80"]).unwrap(), excels_rule("C"));
        // E: right to left, a black border and yellow negative borders.
        let mut g = Graded::of(&menu).unwrap();
        g.next_direction();
        g.next_direction();
        g.set_color(Slot::BarBorder, Color::rgb(0));
        g.set_color(Slot::NegativeBorder, Color::rgb(0xFFFF00));
        assert_eq!(build(&g, &["", ""]).unwrap(), excels_rule("E"));
        // B: lowest and highest, solid, a red border, negative bars like
        // positive ones, no axis, bar only, in green.
        let mut g = Graded::of(&Rule::DataBar(DataBar::excel(Color::rgb(0x63C384)))).unwrap();
        g.cycle_kind(0, "");
        g.cycle_kind(1, "");
        g.bar_mut().unwrap().gradient = false;
        g.toggle_border();
        g.toggle_border();
        g.set_color(Slot::BarBorder, Color::rgb(0xFF0000));
        g.toggle_negative_fill();
        g.next_axis();
        g.next_axis();
        g.bar_mut().unwrap().show_value = false;
        let Rule::DataBar(mut ours) = build(&g, &["", ""]).unwrap() else {
            panic!()
        };
        let Rule::DataBar(excels) = excels_rule("B") else {
            panic!()
        };
        // Excel keeps no axis colour where there is no axis.
        ours.axis_color = None;
        assert_eq!(ours, excels);
    }

    /// Icon sets and scales edited as Excel's dialog was used for
    /// `cf-options.xlsx` are the rules Excel wrote.
    #[test]
    fn icons_and_scales_edited_as_in_excels_dialog_are_what_excel_wrote() {
        // I: 3 arrows reversed, icons only, `>` 0 as a number and the 80th
        // percentile.
        let mut g = Graded::of(&Rule::IconSet(IconSet::new(IconStyle::Arrows3))).unwrap();
        let set = g.icons_mut().unwrap();
        set.reverse = true;
        set.show_value = false;
        set.thresholds[1].inclusive = false;
        g.cycle_kind(1, "33");
        g.cycle_kind(1, "33");
        g.cycle_kind(1, "33");
        g.cycle_kind(2, "67");
        g.cycle_kind(2, "67");
        assert_eq!(build(&g, &["", "0", "80"]).unwrap(), excels_rule("I"));
        // J: Excel's default icons with icons of their own.
        let mut g = Graded::of(&Rule::IconSet(IconSet::new(IconStyle::TrafficLights3))).unwrap();
        g.set_icon(0, None);
        g.set_icon(1, Some((IconStyle::RedToBlack4, 2)));
        g.set_icon(2, Some((IconStyle::ArrowsGray3, 1)));
        assert_eq!(build(&g, &["", "33", "67"]).unwrap(), excels_rule("J"));
        // G: Excel's 2-colour scale from a number to a percent.
        let mut g = Graded::of(&Rule::ColorScale(vec![
            ScalePoint {
                threshold: Threshold::min(),
                color: Color::rgb(0xFCFCFF),
            },
            ScalePoint {
                threshold: Threshold::max(),
                color: Color::rgb(0x63BE7B),
            },
        ]))
        .unwrap();
        g.cycle_kind(0, "");
        g.cycle_kind(1, "");
        g.cycle_kind(1, "");
        assert_eq!(build(&g, &["-10", "90"]).unwrap(), excels_rule("G"));
        // H: the menu's 3-colour scale, a formula in the middle in another
        // colour and the 95th percentile at the top.
        let mut g = Graded::of(&Rule::ColorScale(vec![
            ScalePoint {
                threshold: Threshold::min(),
                color: Color::rgb(0xF8696B),
            },
            ScalePoint {
                threshold: Threshold::max(),
                color: Color::rgb(0x63BE7B),
            },
        ]))
        .unwrap();
        g.set_points(3);
        for _ in 0..3 {
            g.cycle_kind(1, "50");
        }
        g.set_color(Slot::Point(1), Color::rgb(0x123456));
        for _ in 0..4 {
            g.cycle_kind(2, "");
        }
        assert_eq!(build(&g, &["", "=$N$2", "95"]).unwrap(), excels_rule("H"));
    }

    #[test]
    fn icon_thresholds_take_operators_kinds_and_icons_of_their_own() {
        let mut g = Graded::of(&Rule::IconSet(IconSet::new(IconStyle::Arrows3))).unwrap();
        assert_eq!(texts(&g)[..3], ["", "33", "67"], "the first is not shown");
        assert_eq!(g.typed_fields(), [1, 2]);
        g.icons_mut().unwrap().thresholds[1].inclusive = false;
        assert_eq!(g.cycle_kind(1, "33"), None, "a typed value stays");
        assert_eq!(g.cycle_kind(2, "67"), None);
        g.cycle_kind(2, "67");
        g.cycle_kind(2, "67");
        assert_eq!(g.threshold(2).unwrap().kind, ThresholdKind::Number);
        let Rule::IconSet(set) = build(&g, &["", "=$N$3", "80"]).unwrap() else {
            panic!()
        };
        assert_eq!(
            set.thresholds[1].threshold,
            Threshold::new(ThresholdKind::Formula, "$N$3")
        );
        assert!(!set.thresholds[1].inclusive);
        assert_eq!(
            set.thresholds[2].threshold,
            Threshold::new(ThresholdKind::Number, "80")
        );
        // A formula kind takes a formula without `=` too.
        assert!(build(&g, &["", "$N$3", "80"]).is_ok());

        // An icon of its own makes the set custom, and the style's own
        // icons back make it plain again.
        g.set_icon(0, None);
        g.set_icon(1, Some((IconStyle::RedToBlack4, 2)));
        assert_eq!(g.icon_of_row(0), None);
        assert_eq!(g.icon_of_row(1), Some((IconStyle::RedToBlack4, 2)));
        g.set_icon(0, Some((IconStyle::Arrows3, 0)));
        g.set_icon(1, Some((IconStyle::Arrows3, 1)));
        assert!(g.icons_mut().unwrap().custom.is_none());
        // Reversed, the lowest row shows the highest icon, and picking for
        // it picks that icon.
        g.icons_mut().unwrap().reverse = true;
        assert_eq!(g.icon_of_row(0), Some((IconStyle::Arrows3, 2)));
        g.set_icon(0, Some((IconStyle::Stars3, 2)));
        let custom = g.icons_mut().unwrap().custom.clone().unwrap();
        assert_eq!(custom[2], Some((IconStyle::Stars3, 2)));

        // Another style of as many icons keeps the thresholds; of more,
        // takes its own.
        g.set_style(IconStyle::Flags3);
        let set = g.icons_mut().unwrap();
        assert_eq!((set.custom.clone(), set.reverse), (None, true));
        assert_eq!(set.thresholds[1].threshold.kind, ThresholdKind::Formula);
        g.set_style(IconStyle::Quarters5);
        assert_eq!(g.thresholds().len(), 4);
        assert_eq!(g.rows(), 6);
        assert!(every_icon().len() > 20);
        assert!(style_label(IconStyle::Arrows3).starts_with("3Arrows"));
    }

    #[test]
    fn values_and_formulas_are_shown_and_typed_in_the_formula_language() {
        let de = FormulaLocale::DeDe;
        let t = Threshold::new(ThresholdKind::Formula, "MAX(1.5,$A$1)");
        assert_eq!(value_text(&t, de), "=MAX(1,5;$A$1)");
        assert_eq!(
            threshold_value(ThresholdKind::Formula, "=MAX(1,5;$A$1)", de).unwrap(),
            "MAX(1.5,$A$1)"
        );
        assert_eq!(value_text(&Threshold::percent(25.), de), "25");
        assert_eq!(
            threshold_value(ThresholdKind::Number, "1e3", EN).unwrap(),
            "1000"
        );
        assert!(threshold_value(ThresholdKind::Percent, "-1", EN).is_err());
        assert!(threshold_value(ThresholdKind::Number, "=", EN).is_err());
    }
}
