//! Colour scales, data bars and icon sets as the New Formatting Rule
//! dialog edits them (`rule_dialog.rs`): the options of Excel's dialog for
//! each (the scale's points, the bar's ends, fill, border, negative bars,
//! axis and direction, the icon set's style, order, thresholds and
//! icons), set on a copy of the rule while its threshold values are typed
//! in the dialog's fields.

use zcel_core::{
    CellValue, Color, DataBar, DateSystem, IconSet, IconStyle, Rule, ScalePoint, Threshold,
    ThresholdKind,
};

use super::icon_glyph;
use crate::state::Writing;

/// How many threshold values the dialog can ask for: an icon set's five.
pub(super) const VALUES: usize = 5;

/// A colour of a scale or a bar that the dialog picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Slot {
    /// A colour scale's point, lowest first.
    Point(usize),
    BarFill,
    BarBorder,
    NegativeFill,
    NegativeBorder,
    Axis,
}

/// A scale, bar or icon set being edited in the dialog: the rule with
/// every option chosen so far (threshold values as they were until OK
/// reads the fields).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Graded {
    pub(super) rule: Rule,
}

impl Graded {
    /// The dialog's view of a scale, bar or icon set; `None` for other
    /// rules.
    pub(super) fn of(rule: &Rule) -> Option<Self> {
        matches!(
            rule,
            Rule::ColorScale(_) | Rule::DataBar(_) | Rule::IconSet(_)
        )
        .then(|| Self { rule: rule.clone() })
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
    /// `writing`.
    pub(super) fn texts(&self, writing: Writing) -> [String; VALUES] {
        let mut out: [String; VALUES] = Default::default();
        for (field, t) in self.thresholds() {
            out[field] = value_text(t, writing);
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
    pub(super) fn kinds(&self, field: usize) -> &'static [ThresholdKind] {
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

    /// Makes a field's threshold of `kind`. Returns the text the field
    /// should start from when the kind newly takes a value and the field
    /// has none (`typed`).
    pub(super) fn set_kind(
        &mut self,
        field: usize,
        kind: ThresholdKind,
        typed: &str,
    ) -> Option<String> {
        let last = self.thresholds().last().map_or(0, |(f, _)| *f);
        let t = self.threshold_mut(field)?;
        let had_value = t.kind.has_value();
        t.kind = kind;
        if !kind.has_value() {
            t.value.clear();
            return None;
        }
        if had_value && !typed.trim().is_empty() {
            return None;
        }
        Some(
            match kind {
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
    /// formulas as `writing` has them, dates as serials in `dates`), or why they will not do.
    pub(super) fn build(
        &self,
        texts: &[&str],
        writing: Writing,
        dates: DateSystem,
    ) -> Result<Rule, String> {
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
            t.value = threshold_value(t.kind, text, writing, dates)?;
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
    }

    pub(super) fn bar_mut(&mut self) -> Option<&mut DataBar> {
        match &mut self.rule {
            Rule::DataBar(bar) => Some(bar),
            _ => None,
        }
    }

    /// A solid border in the bar's colour (`on`), or none; with none,
    /// negative bars have no border of their own either.
    pub(super) fn set_border(&mut self, on: bool) {
        if let Some(b) = self.bar_mut()
            && b.border_color.is_some() != on
        {
            b.border_color = on.then_some(b.color);
            b.negative_border_color = None;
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
    }
}

/// How the dialog names a threshold kind, in Excel's words.
pub(super) fn kind_label(kind: ThresholdKind) -> &'static str {
    match kind {
        ThresholdKind::Min => "Lowest Value",
        ThresholdKind::Max => "Highest Value",
        ThresholdKind::AutoMin | ThresholdKind::AutoMax => "Automatic",
        ThresholdKind::Number => "Number",
        ThresholdKind::Percent => "Percent",
        ThresholdKind::Percentile => "Percentile",
        ThresholdKind::Formula => "Formula",
    }
}

/// A threshold's value as its field shows it: a number as it is, anything
/// else as a formula as `writing` has them.
fn value_text(t: &Threshold, writing: Writing) -> String {
    if !t.kind.has_value() {
        return String::new();
    }
    match CellValue::parse_input(&t.value) {
        Some(CellValue::Number(_)) => t.value.clone(),
        _ if t.value.is_empty() => String::new(),
        _ => format!("={}", writing.shown(&t.value)),
    }
}

/// The value typed for a threshold of `kind`, as the rule keeps it: a
/// number, or with `=` a formula, which a formula threshold also takes
/// without one. Percents and percentiles run from 0 to 100.
fn threshold_value(
    kind: ThresholdKind,
    typed: &str,
    writing: Writing,
    dates: DateSystem,
) -> Result<String, String> {
    let what = kind_label(kind).to_lowercase();
    if typed.is_empty() || typed == "=" {
        return Err(format!("Type a {what} for each threshold"));
    }
    if let Some(f) = typed.strip_prefix('=') {
        return Ok(writing.typed(f.trim()));
    }
    let value = CellValue::parse_input_in(typed, dates).map(|(value, _)| value);
    match value {
        Some(CellValue::Number(n)) => {
            let percentage = matches!(kind, ThresholdKind::Percent | ThresholdKind::Percentile);
            if percentage && !(0. ..=100.).contains(&n) {
                return Err(format!("A {what} runs from 0 to 100"));
            }
            Ok(zcel_core::format_general(n))
        }
        _ if kind == ThresholdKind::Formula => Ok(writing.typed(typed)),
        _ => Err(format!(
            "Type a number, or a formula starting with =, for each {what}"
        )),
    }
}

/// The icons Excel's custom icon list offers: each icon of every style
/// once.
pub(super) fn every_icon() -> Vec<(IconStyle, u8)> {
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

/// An icon style by the name Excel's dialog gives it.
pub(super) fn style_name(style: IconStyle) -> &'static str {
    match style {
        IconStyle::Arrows3 => "3 Arrows (Colored)",
        IconStyle::ArrowsGray3 => "3 Arrows (Gray)",
        IconStyle::Flags3 => "3 Flags",
        IconStyle::TrafficLights3 => "3 Traffic Lights (Unrimmed)",
        IconStyle::TrafficLightsRimmed3 => "3 Traffic Lights (Rimmed)",
        IconStyle::Signs3 => "3 Signs",
        IconStyle::Symbols3 => "3 Symbols (Circled)",
        IconStyle::SymbolsUncircled3 => "3 Symbols (Uncircled)",
        IconStyle::Arrows4 => "4 Arrows (Colored)",
        IconStyle::ArrowsGray4 => "4 Arrows (Gray)",
        IconStyle::RedToBlack4 => "Red To Black",
        IconStyle::Rating4 => "4 Ratings",
        IconStyle::TrafficLights4 => "4 Traffic Lights",
        IconStyle::Arrows5 => "5 Arrows (Colored)",
        IconStyle::ArrowsGray5 => "5 Arrows (Gray)",
        IconStyle::Rating5 => "5 Ratings",
        IconStyle::Quarters5 => "5 Quarters",
        IconStyle::Triangles3 => "3 Triangles",
        IconStyle::Stars3 => "3 Stars",
        IconStyle::Boxes5 => "5 Boxes",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ThresholdKind::{AutoMax, AutoMin, Formula, Max, Min, Number, Percent, Percentile};
    use zcel_core::formula::FormulaLocale;
    use zcel_core::{BarAxis, BarDirection};

    const EN: Writing = Writing::a1(FormulaLocale::EnUs);

    fn texts(g: &Graded) -> Vec<String> {
        g.texts(EN).to_vec()
    }

    fn build(g: &Graded, texts: &[&str]) -> Result<Rule, String> {
        g.build(texts, EN, DateSystem::From1900)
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
        assert_eq!(g.set_kind(0, Number, ""), Some("0".to_owned()));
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
        assert_eq!(g.kinds(1), [Number, Percent, Formula, Percentile]);
        assert_eq!(g.kinds(0)[0], ThresholdKind::Min);
        assert_eq!(g.kinds(2)[0], ThresholdKind::Max);
        // A typed value stays when the kind changes.
        assert_eq!(g.set_kind(1, Percent, "50"), None);
        assert_eq!(g.threshold(1).unwrap().kind, ThresholdKind::Percent);
        assert_eq!(g.set_kind(2, Number, ""), Some("0".to_owned()));
        assert_eq!(
            g.set_kind(2, Formula, ""),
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
        assert_eq!(g.kinds(0)[..3], [AutoMin, Min, Number]);
        assert_eq!(g.kinds(1)[..3], [AutoMax, Max, Number]);
        assert_eq!(g.set_kind(0, Min, ""), None);
        assert_eq!(g.set_kind(0, Number, ""), Some("0".to_owned()));
        // The maximum as a percent starts at 100.
        assert_eq!(g.set_kind(1, Percent, ""), Some("100".to_owned()));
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
        g.set_kind(0, Number, "");
        g.set_kind(1, Percent, "");
        g.set_border(false);
        g.set_color(Slot::NegativeFill, Color::rgb(0x7030A0));
        g.bar_mut().unwrap().axis = BarAxis::Midpoint;
        g.set_color(Slot::Axis, Color::rgb(0x00B050));
        assert_eq!(build(&g, &["-30", "80"]).unwrap(), excels_rule("C"));
        // E: right to left, a black border and yellow negative borders.
        let mut g = Graded::of(&menu).unwrap();
        g.bar_mut().unwrap().direction = BarDirection::RightToLeft;
        g.set_color(Slot::BarBorder, Color::rgb(0));
        g.set_color(Slot::NegativeBorder, Color::rgb(0xFFFF00));
        assert_eq!(build(&g, &["", ""]).unwrap(), excels_rule("E"));
        // B: lowest and highest, solid, a red border, negative bars like
        // positive ones, no axis, bar only, in green.
        let mut g = Graded::of(&Rule::DataBar(DataBar::excel(Color::rgb(0x63C384)))).unwrap();
        g.set_kind(0, Min, "");
        g.set_kind(1, Max, "");
        g.bar_mut().unwrap().gradient = false;
        g.set_border(false);
        g.set_border(true);
        g.set_color(Slot::BarBorder, Color::rgb(0xFF0000));
        g.bar_mut().unwrap().negative_color = None;
        g.bar_mut().unwrap().axis = BarAxis::None;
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
        g.set_kind(1, Number, "33");
        g.set_kind(2, Percentile, "67");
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
        g.set_kind(0, Number, "");
        g.set_kind(1, Percent, "");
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
        g.set_kind(1, Formula, "50");
        g.set_color(Slot::Point(1), Color::rgb(0x123456));
        g.set_kind(2, Percentile, "");
        assert_eq!(build(&g, &["", "=$N$2", "95"]).unwrap(), excels_rule("H"));
    }

    #[test]
    fn icon_thresholds_take_operators_kinds_and_icons_of_their_own() {
        let mut g = Graded::of(&Rule::IconSet(IconSet::new(IconStyle::Arrows3))).unwrap();
        assert_eq!(texts(&g)[..3], ["", "33", "67"], "the first is not shown");
        assert_eq!(g.typed_fields(), [1, 2]);
        g.icons_mut().unwrap().thresholds[1].inclusive = false;
        assert_eq!(g.set_kind(1, Formula, "33"), None, "a typed value stays");
        assert_eq!(g.set_kind(2, Number, "67"), None);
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
        assert!(every_icon().len() > 20);
    }

    #[test]
    fn values_and_formulas_are_shown_and_typed_in_the_formula_language() {
        let de = Writing::a1(FormulaLocale::DeDe);
        let t = Threshold::new(ThresholdKind::Formula, "MAX(1.5,$A$1)");
        assert_eq!(value_text(&t, de), "=MAX(1,5;$A$1)");
        assert_eq!(
            threshold_value(
                ThresholdKind::Formula,
                "=MAX(1,5;$A$1)",
                de,
                DateSystem::From1900
            )
            .unwrap(),
            "MAX(1.5,$A$1)"
        );
        assert_eq!(value_text(&Threshold::percent(25.), de), "25");
        assert_eq!(
            threshold_value(ThresholdKind::Number, "1e3", EN, DateSystem::From1900).unwrap(),
            "1000"
        );
        assert!(threshold_value(ThresholdKind::Percent, "-1", EN, DateSystem::From1900).is_err());
        assert!(threshold_value(ThresholdKind::Number, "=", EN, DateSystem::From1900).is_err());
    }
}
